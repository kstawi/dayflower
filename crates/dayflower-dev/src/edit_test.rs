// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `edit-test`: every kind of change Dayflower makes, on throwaway events of its own: created a month ahead at 6:00,
//! without guests or notifications, checked against Google's own view after each step, and all deleted at the end,
//! even on failure.

use dayflower_core::editing::{EditScope, EventEdit, EventTarget};
use dayflower_core::model::{
    AutoDeclineMode, CalendarEvent, EventKey, EventKind, EventTime, ReminderSettings,
    WorkingLocationType, WorkspaceDetails,
};
use dayflower_core::providers::{CalendarConnection, CancellationToken, EventChange};
use dayflower_core::storage::CalendarStore;
use dayflower_core::text::equals_ignoring_case;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};

use crate::commands::{Failure, Tool, option};

const PREFIX: &str = "Dayflower test (safe to delete)";

/// What the steps share: the connection, the calendar, the test day, and what's been created so far.
struct Test<'a> {
    tool: &'a Tool,
    connection: Box<dyn CalendarConnection>,
    account_id: String,
    calendar_id: String,
    zone: String,
    day: Date,
    range_from: Timestamp,
    range_to: Timestamp,
    created: Vec<String>,
    failures: usize,
    cancel: CancellationToken,
}

pub(crate) fn run(tool: &Tool) -> Result<u8, Failure> {
    let wanted = option(&tool.args, "--account");
    let account = tool
        .store
        .accounts()?
        .into_iter()
        .find(|a| wanted.is_none_or(|email| a.email == email))
        .ok_or_else(|| Failure::sequence("Sequence contains no matching element"))?;
    let calendar = tool
        .store
        .calendars(Some(&account.id))?
        .into_iter()
        .find(|c| c.is_primary)
        .ok_or_else(|| Failure::sequence("Sequence contains no matching element"))?;
    let connection = tool.connect(&account)?;
    // The PC's zone by its IANA name, as .NET converts Windows' own name.
    let zone = tool.local.iana_name().unwrap_or("UTC").to_owned();
    let today = Timestamp::now()
        .to_zoned_datetime(tool.local.clone())
        .date();
    let day = today + 30.days();
    let range_from = day
        .to_zoned_datetime(tool.local.clone())
        .map_err(|e| Failure::new("ArgumentException", e.to_string()))?
        .timestamp()
        - jiff::SignedDuration::from_hours(24);
    let range_to = range_from + jiff::SignedDuration::from_hours(24 * 9);
    say!(
        "Account {}, calendar {}, test day {}, zone {zone}",
        account.email,
        calendar.name,
        day.strftime("%Y-%m-%d")
    );

    let mut test = Test {
        tool,
        connection,
        account_id: account.id.clone(),
        calendar_id: calendar.id,
        zone,
        day,
        range_from,
        range_to,
        created: Vec::new(),
        failures: 0,
        cancel: CancellationToken::new(),
    };

    if let Err(failure) = test.steps(&account.email) {
        say!("  FAIL  {}: {}", failure.kind, failure.message);
        test.failures += 1;
    }
    test.clean_up()?;

    if test.failures == 0 {
        say!("All checks passed.");
        Ok(0)
    } else {
        say!("{} checks failed.", test.failures);
        Ok(4)
    }
}

impl Test<'_> {
    /// `day` at `hour:minute` in the PC's own time, with the PC's zone.
    fn at(&self, day: Date, hour: i8, minute: i8) -> Result<EventTime, Failure> {
        let moment = self
            .tool
            .local
            .to_zoned_datetime(day.at(hour, minute, 0, 0))
            .map_err(|e| Failure::new("ArgumentException", e.to_string()))?;
        Ok(EventTime::at(moment, Some(&self.zone)))
    }

    fn check(&mut self, ok: bool, what: &str) {
        say!("  {}  {what}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            self.failures += 1;
        }
    }

    /// This test's events at Google, by start.
    fn mine(&self) -> Result<Vec<CalendarEvent>, Failure> {
        let mut events: Vec<CalendarEvent> = self
            .connection
            .expanded_events(
                &self.calendar_id,
                self.range_from,
                self.range_to,
                &self.cancel,
            )?
            .into_iter()
            .filter(|e| e.summary.as_deref().is_some_and(|s| s.starts_with(PREFIX)))
            .collect();
        events.sort_by_key(|e| e.start.earliest_utc());
        Ok(events)
    }

    /// Events as `MM-dd HH:mm` (or `MM-dd` all day) in the PC's own time and what follows the prefix.
    fn show(&self, events: &[CalendarEvent]) -> String {
        events
            .iter()
            .map(|e| {
                let when = match &e.start {
                    EventTime::At { moment, .. } => self
                        .tool
                        .local_time(moment.timestamp())
                        .get(5..16)
                        .unwrap_or_default()
                        .to_owned(),
                    EventTime::Day(date) => date.strftime("%m-%d").to_string(),
                };
                let rest = e.summary.as_deref().unwrap_or_default();
                format!(
                    "{when} {}",
                    rest.get(PREFIX.len()..).unwrap_or_default().trim()
                )
            })
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// The event the changes end with; the events they made are noted for cleaning up.
    fn added(&mut self, changes: &[EventChange]) -> Result<CalendarEvent, Failure> {
        for change in changes {
            if let Some(update) = &change.update
                && !self.created.contains(&change.event_id)
                && !update.event.is_occurrence_override()
            {
                self.created.push(change.event_id.clone());
            }
        }
        last_event(changes)
    }

    /// One occurrence of `series`, the one at `hour:minute` on `day`, as long as the series' events.
    fn occurrence_of(
        &self,
        series: &CalendarEvent,
        day: Date,
        hour: i8,
        minute: i8,
    ) -> Result<EventTarget, Failure> {
        let start = self.at(day, hour, minute)?;
        let length = series
            .end
            .earliest_utc()
            .duration_since(series.start.earliest_utc());
        // C#'s `DateTimeOffset` plus a length keeps the start's offset.
        let EventTime::At { moment, .. } = &start else {
            return Err(Failure::new(
                "InvalidOperationException",
                "Nullable object must have a value.",
            ));
        };
        let end_moment =
            (moment.timestamp() + length).to_zoned_datetime(TimeZone::fixed(moment.offset()));
        let end = EventTime::at(end_moment, Some(&self.zone));
        Ok(target(series.clone(), Some(start.clone()), start, end))
    }

    fn create(&mut self, edit: &EventEdit) -> Result<CalendarEvent, Failure> {
        let changes = self
            .connection
            .create_event(&self.calendar_id, edit, false, &self.cancel)?;
        self.added(&changes)
    }

    fn update(
        &self,
        target: &EventTarget,
        edit: &EventEdit,
        scope: EditScope,
    ) -> Result<Vec<EventChange>, Failure> {
        Ok(self
            .connection
            .update_event(target, edit, scope, false, &self.cancel)?)
    }

    fn delete(&self, target: &EventTarget, scope: EditScope) -> Result<Vec<EventChange>, Failure> {
        Ok(self
            .connection
            .delete_event(target, scope, false, &self.cancel)?)
    }

    /// `series` moved to 6:30-7:00 on the test day, as the series is after "all events" moves it.
    fn moved_series(&self, series: &CalendarEvent) -> Result<CalendarEvent, Failure> {
        let mut moved = series.clone();
        moved.start = self.at(self.day, 6, 30)?;
        moved.end = self.at(self.day, 7, 0)?;
        Ok(moved)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the C# test's steps, in its order, one after another"
    )]
    fn steps(&mut self, email: &str) -> Result<(), Failure> {
        let day = self.day;
        let quiet = ReminderSettings {
            use_default: false,
            overrides: Vec::new(),
        };
        let starts_at =
            |e: &CalendarEvent, t: &EventTime| e.start.earliest_utc() == t.earliest_utc();
        let ends_with = |e: &CalendarEvent, text: &str| {
            e.summary.as_deref().unwrap_or_default().ends_with(text)
        };
        let named = |text: &str| Some(format!("{PREFIX} {text}"));

        say!("One-off event");
        let one_off = self.create(&EventEdit {
            summary: named("one-off"),
            start: Some(self.at(day, 6, 0)?),
            end: Some(self.at(day, 6, 30)?),
            meet: Some(true),
            reminders: Some(quiet.clone()),
            color_id: Some("5".to_owned()),
            description: Some("Created by dayflower-dev edit-test.".to_owned()),
            ..EventEdit::default()
        })?;
        self.check(
            one_off.hangout_link.is_some(),
            "created with a Google Meet link",
        );
        self.check(one_off.color_id.as_deref() == Some("5"), "colour set");

        let target_one = target(
            one_off.clone(),
            None,
            one_off.start.clone(),
            one_off.end.clone(),
        );
        let renamed = first_event(&self.update(
            &target_one,
            &EventEdit {
                summary: named("one-off renamed"),
                location: Some("Nowhere".to_owned()),
                ..EventEdit::default()
            },
            EditScope::ThisEvent,
        )?)?;
        // C#'s `renamed.Summary!.EndsWith(…)`: without a summary the steps stop here.
        let renamed_summary = renamed.summary.as_deref().ok_or_else(null_reference)?;
        self.check(
            renamed_summary.ends_with("renamed") && renamed.location.as_deref() == Some("Nowhere"),
            "renamed and located",
        );
        self.check(
            renamed.description.as_deref() == Some("Created by dayflower-dev edit-test.")
                && renamed.hangout_link.is_some(),
            "untouched fields kept",
        );

        let seven = self.at(day, 7, 0)?;
        let quarter_to = self.at(day, 7, 45)?;
        let moved = first_event(&self.update(
            &target_one,
            &EventEdit {
                start: Some(seven.clone()),
                end: Some(quarter_to.clone()),
                meet: Some(false),
                color_id: Some(String::new()),
                ..EventEdit::default()
            },
            EditScope::ThisEvent,
        )?)?;
        self.check(
            starts_at(&moved, &seven) && moved.end.earliest_utc() == quarter_to.earliest_utc(),
            "moved to 7:00-7:45",
        );
        self.check(
            moved.hangout_link.is_none() && moved.color_id.is_none(),
            "Meet and colour removed",
        );

        let gone = self.delete(&target_one, EditScope::ThisEvent)?;
        self.check(single(&gone)?.is_removed(), "deleted");
        self.forget(&one_off.key.event_id);

        let all_day = self.create(&EventEdit {
            summary: named("all-day"),
            start: Some(EventTime::all_day(day)),
            end: Some(EventTime::all_day(day + 2.days())),
            is_busy: Some(false),
            reminders: Some(quiet.clone()),
            ..EventEdit::default()
        })?;
        self.check(
            all_day.start == EventTime::all_day(day)
                && all_day.end == EventTime::all_day(day + 2.days())
                && !all_day.is_busy,
            "two-day all-day event, free",
        );

        say!("Repeating event: daily at 6:00, five times");
        let series = self.create(&EventEdit {
            summary: named("daily"),
            start: Some(self.at(day, 6, 0)?),
            end: Some(self.at(day, 6, 30)?),
            recurrence: Some(vec!["RRULE:FREQ=DAILY;COUNT=5".to_owned()]),
            reminders: Some(quiet.clone()),
            ..EventEdit::default()
        })?;
        let list = self.mine()?;
        let shown = self.show(&list);
        self.check(
            list.iter().filter(|e| ends_with(e, "daily")).count() == 5,
            &format!("five occurrences: {shown}"),
        );

        self.update(
            &self.occurrence_of(&series, day + 1.day(), 6, 0)?,
            &EventEdit {
                summary: named("daily #2 only"),
                ..EventEdit::default()
            },
            EditScope::ThisEvent,
        )?;
        let eight = self.at(day + 2.days(), 8, 0)?;
        self.update(
            &self.occurrence_of(&series, day + 2.days(), 6, 0)?,
            &EventEdit {
                start: Some(eight.clone()),
                end: Some(self.at(day + 2.days(), 8, 30)?),
                ..EventEdit::default()
            },
            EditScope::ThisEvent,
        )?;
        let list = self.mine()?;
        let shown = self.show(&list);
        self.check(
            list.iter().filter(|e| ends_with(e, "#2 only")).count() == 1,
            "this event: second renamed alone",
        );
        self.check(
            list.iter().any(|e| starts_at(e, &eight)),
            &format!("this event: third moved to 8:00: {shown}"),
        );

        // Moving the fourth from 6:00 to 6:30 with "all events" moves the series by half an hour.
        self.update(
            &self.occurrence_of(&series, day + 3.days(), 6, 0)?,
            &EventEdit {
                start: Some(self.at(day + 3.days(), 6, 30)?),
                end: Some(self.at(day + 3.days(), 7, 0)?),
                ..EventEdit::default()
            },
            EditScope::AllEvents,
        )?;
        let list = self.mine()?;
        let shown = self.show(&list);
        let first_half_past = self.at(day, 6, 30)?;
        let last_half_past = self.at(day + 4.days(), 6, 30)?;
        self.check(
            list.iter().any(|e| starts_at(e, &first_half_past))
                && list.iter().any(|e| starts_at(e, &last_half_past)),
            &format!("all events: series now at 6:30: {shown}"),
        );

        let moved_series = self.moved_series(&series)?;
        let split = self.update(
            &self.occurrence_of(&moved_series, day + 3.days(), 6, 30)?,
            &EventEdit {
                summary: named("daily following"),
                ..EventEdit::default()
            },
            EditScope::ThisAndFollowing,
        )?;
        let continuation = self.added(&split)?;
        let list = self.mine()?;
        let shown = self.show(&list);
        self.check(
            list.iter().filter(|e| ends_with(e, "following")).count() == 2,
            &format!("this and following: last two renamed: {shown}"),
        );
        self.check(
            list.iter()
                .filter(|e| e.summary.as_deref().unwrap_or_default().contains("daily"))
                .count()
                == 5,
            "this and following: still five in all",
        );
        let rule = single(&continuation.recurrence)?;
        self.check(
            rule.contains("COUNT=2"),
            &format!("continuation repeats twice: {rule}"),
        );

        let series_now = self.connection.occurrences(
            &self.calendar_id,
            &series.key.event_id,
            self.range_from,
            self.range_to,
            &self.cancel,
        )?;
        let first = series_now
            .first()
            .ok_or_else(|| Failure::sequence("Sequence contains no elements"))?;
        self.delete(
            &target(
                moved_series.clone(),
                first.original_start.clone(),
                first.start.clone(),
                first.end.clone(),
            ),
            EditScope::ThisEvent,
        )?;
        let list = self.mine()?;
        let shown = self.show(&list);
        self.check(
            !list
                .iter()
                .any(|e| starts_at(e, &first_half_past) && ends_with(e, "daily")),
            &format!("delete this event: first gone: {shown}"),
        );

        self.delete(
            &self.occurrence_of(&continuation, day + 4.days(), 6, 30)?,
            EditScope::ThisAndFollowing,
        )?;
        let list = self.mine()?;
        let shown = self.show(&list);
        self.check(
            list.iter().filter(|e| ends_with(e, "following")).count() == 1,
            &format!("delete this and following: one left: {shown}"),
        );

        self.delete(
            &self.occurrence_of(&continuation, day + 3.days(), 6, 30)?,
            EditScope::AllEvents,
        )?;
        self.delete(
            &self.occurrence_of(&moved_series, day + 1.day(), 6, 30)?,
            EditScope::AllEvents,
        )?;
        self.forget(&continuation.key.event_id);
        self.forget(&series.key.event_id);
        let list = self.mine()?;
        let shown = self.show(&list);
        self.check(
            list.iter()
                .all(|e| !e.summary.as_deref().unwrap_or_default().contains("daily")),
            &format!("delete all events: both series gone: {shown}"),
        );

        say!("Free/busy");
        let busy = self.connection.free_busy(
            &[email.to_owned()],
            self.range_from,
            self.range_to,
            &self.cancel,
        )?;
        let mine = busy
            .iter()
            .find(|(address, _)| equals_ignoring_case(address, email))
            .map(|(_, free_busy)| free_busy);
        self.check(
            mine.is_some_and(|m| !m.is_unknown),
            &format!(
                "own availability readable ({} busy periods)",
                mine.map(|m| m.busy.len().to_string()).unwrap_or_default()
            ),
        );

        if email.len() >= 10
            && email
                .get(email.len() - 10..)
                .is_some_and(|end| end.eq_ignore_ascii_case("@gmail.com"))
        {
            say!("Workspace event types: skipped (Gmail account)");
        } else {
            say!("Workspace event types (declining nothing)");
            let focus = self.create(&EventEdit {
                summary: named("focus"),
                start: Some(self.at(day + 5.days(), 6, 0)?),
                end: Some(self.at(day + 5.days(), 7, 0)?),
                kind: Some(EventKind::FocusTime),
                workspace: Some(WorkspaceDetails {
                    auto_decline: AutoDeclineMode::None,
                    ..WorkspaceDetails::default()
                }),
                ..EventEdit::default()
            })?;
            self.check(focus.kind == EventKind::FocusTime, "focus time created");
            let place = self.create(&EventEdit {
                summary: named("working location"),
                start: Some(EventTime::all_day(day + 5.days())),
                end: Some(EventTime::all_day(day + 6.days())),
                kind: Some(EventKind::WorkingLocation),
                workspace: Some(WorkspaceDetails {
                    location: Some(WorkingLocationType::Custom),
                    location_label: Some("Test place".to_owned()),
                    ..WorkspaceDetails::default()
                }),
                ..EventEdit::default()
            })?;
            self.check(
                place.kind == EventKind::WorkingLocation
                    && place
                        .workspace
                        .as_ref()
                        .and_then(|w| w.location_label.as_deref())
                        == Some("Test place"),
                "working location created",
            );
            let away = self.create(&EventEdit {
                summary: named("out of office"),
                start: Some(self.at(day + 6.days(), 6, 0)?),
                end: Some(self.at(day + 6.days(), 7, 0)?),
                kind: Some(EventKind::OutOfOffice),
                workspace: Some(WorkspaceDetails {
                    auto_decline: AutoDeclineMode::None,
                    decline_message: Some("Test".to_owned()),
                    ..WorkspaceDetails::default()
                }),
                ..EventEdit::default()
            })?;
            self.check(
                away.kind == EventKind::OutOfOffice
                    && away
                        .workspace
                        .as_ref()
                        .and_then(|w| w.decline_message.as_deref())
                        == Some("Test"),
                "out of office created",
            );
        }

        Ok(())
    }

    /// C#'s `List.Remove`: the first one, if it's there.
    fn forget(&mut self, id: &str) {
        if let Some(at) = self.created.iter().position(|known| known == id) {
            self.created.remove(at);
        }
    }

    /// Whatever is left of the test events goes.
    fn clean_up(&mut self) -> Result<(), Failure> {
        for e in self.mine()? {
            let id = e.recurring_event_id.clone().unwrap_or(e.key.event_id);
            if !self.created.contains(&id) {
                self.created.push(id);
            }
        }

        let (start, end) = (self.at(self.day, 6, 0)?, self.at(self.day, 7, 0)?);
        for id in &self.created {
            let leftover = CalendarEvent::new(
                EventKey::new(&self.account_id, &self.calendar_id, id),
                start.clone(),
                end.clone(),
            );
            match self.delete(
                &target(leftover, None, start.clone(), end.clone()),
                EditScope::ThisEvent,
            ) {
                Ok(_) => say!("  cleaned up {id}"),
                // 404 and 410 mean it was already gone.
                Err(failure)
                    if failure.message.contains("410") || failure.message.contains("404") => {}
                Err(failure) => say!("  couldn't clean up {id}: {}", failure.message),
            }
        }

        let left = self.mine()?;
        if left.is_empty() {
            say!("No test events left.");
        } else {
            say!("Still there: {}", self.show(&left));
        }
        Ok(())
    }
}

fn target(
    event: CalendarEvent,
    original_start: Option<EventTime>,
    occurrence_start: EventTime,
    occurrence_end: EventTime,
) -> EventTarget {
    EventTarget {
        event,
        original_start,
        occurrence_start,
        occurrence_end,
    }
}

/// The event of the last change, as C#'s `changes.Last().Event!`.
fn last_event(changes: &[EventChange]) -> Result<CalendarEvent, Failure> {
    changes
        .last()
        .ok_or_else(|| Failure::sequence("Sequence contains no elements"))?
        .update
        .as_ref()
        .map(|update| update.event.clone())
        .ok_or_else(null_reference)
}

/// What C# throws on reaching through a `null`.
fn null_reference() -> Failure {
    Failure::new(
        "NullReferenceException",
        "Object reference not set to an instance of an object.",
    )
}

/// The event of the first change, as C#'s `changes[0].Event!`.
fn first_event(changes: &[EventChange]) -> Result<CalendarEvent, Failure> {
    changes
        .first()
        .ok_or_else(|| {
            Failure::new(
                "ArgumentOutOfRangeException",
                "Index was out of range. Must be non-negative and less than the size of the collection. (Parameter 'index')",
            )
        })?
        .update
        .as_ref()
        .map(|update| update.event.clone())
        .ok_or_else(null_reference)
}

/// LINQ's `Single`.
fn single<T>(items: &[T]) -> Result<&T, Failure> {
    match items {
        [one] => Ok(one),
        [] => Err(Failure::sequence("Sequence contains no elements")),
        _ => Err(Failure::sequence("Sequence contains more than one element")),
    }
}
