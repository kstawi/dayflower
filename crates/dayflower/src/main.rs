// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Step 1 of docs/RUST-PORT.md, the Slint trial: Dayflower's main window with made-up events, to judge Slint on the
//! Windows 11 look and on dragging and resizing events. `--theme=light` or `--theme=dark` overrides Windows'
//! choice; `--busy` adds 26 events; `--renderer=femtovg` draws with Slint's OpenGL renderer instead of the software
//! one.

mod demo;
mod lanes;
mod platform;

use std::cell::RefCell;
use std::rc::Rc;

use slint::{Color, Model, ModelRc, SharedString, VecModel};

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    platform::select_backend(args.iter().find_map(|arg| arg.strip_prefix("--renderer=")))?;
    let app = create(&args)?;
    app.on_start_drag({
        let app = app.as_weak();
        move || {
            use slint::winit_030::WinitWindowAccessor;
            if let Some(app) = app.upgrade() {
                // A drag that Windows refuses (the button already released) just leaves the window where it is.
                app.window()
                    .with_winit_window(|window| window.drag_window().ok());
            }
        }
    });
    app.on_start_resize({
        let app = app.as_weak();
        move |direction| {
            use slint::winit_030::WinitWindowAccessor;
            use slint::winit_030::winit::window::ResizeDirection;

            let direction = match direction.as_str() {
                "n" => ResizeDirection::North,
                "s" => ResizeDirection::South,
                "e" => ResizeDirection::East,
                "w" => ResizeDirection::West,
                "ne" => ResizeDirection::NorthEast,
                "nw" => ResizeDirection::NorthWest,
                "se" => ResizeDirection::SouthEast,
                "sw" => ResizeDirection::SouthWest,
                _ => return,
            };
            if let Some(app) = app.upgrade() {
                app.window()
                    .with_winit_window(|window| window.drag_resize_window(direction).ok());
            }
        }
    });
    // Moves between screens with different scaling land where Windows puts them (see platform.rs). The native window
    // exists by the time it gets its first event, so the hook goes in then.
    {
        use slint::winit_030::WinitWindowAccessor;
        let mut hooked = false;
        app.window().on_winit_window_event(move |window, event| {
            if !hooked {
                hooked = platform::follow_scale_changes(window);
            }
            platform::scale_changed(window, event)
        });
    }
    app.run()
}

/// The demo week: its timed events, and whether their calendar is ticked in the side pane.
struct Week {
    events: Vec<demo::Event>,
    shown: bool,
}

/// The window with the demo week, wired so moving, resizing, opening and deleting events and hiding their calendar
/// update it.
fn create(args: &[String]) -> Result<AppWindow, slint::PlatformError> {
    let app = AppWindow::new()?;

    if let Some(scheme) = args.iter().find_map(|arg| arg.strip_prefix("--theme=")) {
        app.set_color_scheme_override(scheme.into());
    }
    let theme = app.global::<Theme>();
    if let Some(accent) = platform::accent() {
        theme.set_accent_for_light(accent.for_light);
        theme.set_accent_for_dark(accent.for_dark);
        theme.set_accent_text_for_light(accent.text_for_light);
        theme.set_accent_text_for_dark(accent.text_for_dark);
    }
    theme.set_animations(platform::animations_enabled());

    app.set_period_title(demo::PERIOD_TITLE.into());
    app.set_days(day_headers());
    app.set_today(demo::TODAY);
    app.set_now_minutes(demo::NOW_MINUTES);

    app.set_month_title(demo::PERIOD_TITLE.into());
    app.set_weekdays(ModelRc::new(VecModel::from_iter(
        demo::MINI_WEEKDAYS.map(SharedString::from),
    )));
    app.set_month_days(mini_days());
    app.set_selected_day(i32::try_from(demo::MINI_TODAY).unwrap_or(-1));
    app.set_account(demo::ACCOUNT.into());
    let calendars = Rc::new(VecModel::from_iter(demo::CALENDARS.map(|(name, color)| {
        CalendarEntry {
            name: name.into(),
            color: rgb(color),
            visible: true,
        }
    })));
    app.set_calendars(ModelRc::from(Rc::clone(&calendars)));
    app.set_sync_status(demo::SYNC_STATUS.into());

    let week = Rc::new(RefCell::new(Week {
        events: demo::timed_events(args.iter().any(|arg| arg == "--busy")),
        shown: true,
    }));
    show(&app, &week.borrow());

    app.on_event_moved({
        let week = Rc::clone(&week);
        let app = app.as_weak();
        move |id, day, start, end| {
            if let Some(event) = week.borrow_mut().events.iter_mut().find(|e| e.id == id) {
                event.day = day;
                event.start = start;
                event.end = end;
            }
            if let Some(app) = app.upgrade() {
                show(&app, &week.borrow());
            }
        }
    });
    app.on_event_opened({
        let week = Rc::clone(&week);
        let app = app.as_weak();
        move |id| {
            if let (Some(app), Some(details)) = (app.upgrade(), details(&week.borrow(), id)) {
                app.set_details(details);
            }
        }
    });
    app.on_event_deleted({
        let week = Rc::clone(&week);
        let app = app.as_weak();
        move |id| {
            week.borrow_mut().events.retain(|e| e.id != id);
            if let Some(app) = app.upgrade() {
                show(&app, &week.borrow());
            }
        }
    });
    app.on_calendar_toggled({
        let app = app.as_weak();
        move |index, visible| {
            let Ok(row) = usize::try_from(index) else {
                return;
            };
            if let Some(mut entry) = calendars.row_data(row) {
                entry.visible = visible;
                calendars.set_row_data(row, entry);
            }
            // Every demo event is on the first calendar.
            if row == 0 {
                week.borrow_mut().shown = visible;
                if let Some(app) = app.upgrade() {
                    show(&app, &week.borrow());
                }
            }
        }
    });
    // Join never opens a made-up meeting address, so the trial leaves `join` unwired.

    Ok(app)
}

/// Puts the week's events in the grid, or none while their calendar is hidden.
fn show(app: &AppWindow, week: &Week) {
    if week.shown {
        app.set_events(event_items(&week.events));
        app.set_all_day(all_day_items());
    } else {
        app.set_events(ModelRc::default());
        app.set_all_day(ModelRc::default());
    }
}

fn day_headers() -> ModelRc<DayHeader> {
    let days: Vec<DayHeader> = (0..)
        .zip(demo::DAY_NAMES.iter().zip(demo::LONG_DAY_NAMES))
        .map(|(day, (name, long_name))| {
            let number = demo::FIRST_DAY_NUMBER + day;
            DayHeader {
                name: (*name).into(),
                number: number.to_string().into(),
                today: day == demo::TODAY,
                // As the C# grid names its day buttons (TimeText.LongDate).
                spoken: format!("{long_name}, {number} {}", demo::MONTH).into(),
            }
        })
        .collect();
    ModelRc::new(VecModel::from(days))
}

fn mini_days() -> ModelRc<MiniDay> {
    let days: Vec<MiniDay> = demo::mini_month()
        .into_iter()
        .zip(demo::LONG_DAY_NAMES.iter().cycle())
        .enumerate()
        .map(|(index, (day, weekday))| MiniDay {
            number: day.number.to_string().into(),
            in_month: day.in_month,
            today: index == demo::MINI_TODAY,
            spoken: format!("{weekday}, {} {} 2026", day.number, day.month).into(),
        })
        .collect();
    ModelRc::new(VecModel::from(days))
}

fn all_day_items() -> ModelRc<AllDayItem> {
    let items: Vec<AllDayItem> = demo::all_day_events()
        .into_iter()
        .map(|event| {
            let when = all_day_when(event.first_day, event.last_day);
            AllDayItem {
                id: event.id,
                title: event.title.into(),
                spoken: format!("{}, {when}", event.title).into(),
                when: when.into(),
                first_day: event.first_day,
                last_day: event.last_day,
                color: rgb(event.color),
            }
        })
        .collect();
    ModelRc::new(VecModel::from(items))
}

/// The events as the grid draws them, each day's clashing events placed side by side.
fn event_items(events: &[demo::Event]) -> ModelRc<EventItem> {
    let items: Vec<EventItem> = (0..7)
        .flat_map(|day| {
            let of_day: Vec<&demo::Event> = events.iter().filter(|e| e.day == day).collect();
            let spans: Vec<(i32, i32)> = of_day.iter().map(|e| (e.start, e.end)).collect();
            let placements = lanes::place(&spans);
            of_day
                .into_iter()
                .zip(placements)
                .map(|(event, placement)| event_item(event, placement))
        })
        .collect();
    ModelRc::new(VecModel::from(items))
}

fn event_item(event: &demo::Event, placement: lanes::Placement) -> EventItem {
    let (start, end) = (hhmm(event.start), hhmm(event.end));
    let short = event.end - event.start < demo::SHORT_EVENT_MINUTES;
    let join_window = event.start - demo::JOIN_LEAD_MINUTES..event.end;
    let when = when(event.day, event.start, event.end);

    EventItem {
        id: event.id,
        title: event.title.as_str().into(),
        label: if short {
            format!("{}, {start}", event.title).into()
        } else {
            event.title.as_str().into()
        },
        time_text: if short {
            SharedString::new()
        } else {
            format!("{start} – {end}").into()
        },
        // As the C# grid names its event buttons: the title, then when.
        spoken: format!("{}, {when}", event.title).into(),
        when: when.into(),
        day: event.day,
        start: event.start,
        end: event.end,
        lane: placement.lane,
        lanes: placement.lanes,
        color: rgb(event.color),
        join: event.meeting && event.day == demo::TODAY && join_window.contains(&demo::NOW_MINUTES),
    }
}

/// The details popup's contents for a timed or all-day event, or `None` if it's gone.
fn details(week: &Week, id: i32) -> Option<EventDetails> {
    let (title, color, when, meeting) = match week.events.iter().find(|e| e.id == id) {
        Some(event) => (
            event.title.clone(),
            event.color,
            when(event.day, event.start, event.end),
            event.meeting,
        ),
        None => demo::all_day_events()
            .into_iter()
            .find(|e| e.id == id)
            .map(|e| {
                let when = all_day_when(e.first_day, e.last_day);
                (e.title.to_owned(), e.color, when, false)
            })?,
    };
    let lines: Vec<DetailLine> = demo::detail_lines(&title, when, meeting)
        .into_iter()
        .map(|(glyph, text)| DetailLine {
            glyph: glyph.into(),
            text: text.into(),
        })
        .collect();
    Some(EventDetails {
        id,
        title: title.into(),
        color: rgb(color),
        join_label: if meeting {
            "Join Google Meet".into()
        } else {
            SharedString::new()
        },
        lines: ModelRc::new(VecModel::from(lines)),
    })
}

// shortcut: fixed English, day-first formats for the demo week; the regional formats of the C# TimeText arrive with
// the Core port (step 2).

/// "Tuesday, 17 November · 16:15 – 17:00", as the C# app's TimeText.When writes a timed event this year.
fn when(day: i32, start: i32, end: i32) -> String {
    let long_day = usize::try_from(day)
        .ok()
        .and_then(|day| demo::LONG_DAY_NAMES.get(day))
        .copied()
        .unwrap_or_default();
    format!(
        "{long_day}, {} {} · {} – {}",
        demo::FIRST_DAY_NUMBER + day,
        demo::MONTH,
        hhmm(start),
        hhmm(end)
    )
}

/// "21 Nov – 22 Nov · All day".
fn all_day_when(first_day: i32, last_day: i32) -> String {
    let date = |day: i32| format!("{} {}", demo::FIRST_DAY_NUMBER + day, demo::SHORT_MONTH);
    if first_day == last_day {
        format!("{} · All day", date(first_day))
    } else {
        format!("{} – {} · All day", date(first_day), date(last_day))
    }
}

fn hhmm(minutes: i32) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

fn rgb(value: u32) -> Color {
    let [_, r, g, b] = value.to_be_bytes();
    Color::from_rgb_u8(r, g, b)
}

#[cfg(test)]
mod tests {
    use i_slint_backend_testing::{ElementHandle, ElementRoot};
    use slint::platform::{Key, PointerEventButton, WindowEvent};
    use slint::{ComponentHandle, LogicalPosition, LogicalSize};

    use super::*;

    /// Theme.hour-height.
    const HOUR: f32 = 48.0;

    enum Grab {
        Middle,
        BottomEdge,
    }

    fn event(app: &AppWindow, title: &str) -> EventItem {
        app.get_events()
            .iter()
            .find(|e| e.title == title)
            .unwrap_or_else(|| panic!("{title:?} is in the demo week"))
    }

    fn element(app: &AppWindow, label: &str) -> ElementHandle {
        ElementHandle::find_by_accessible_label(app, label)
            .next()
            .unwrap_or_else(|| {
                let labels: Vec<String> = app
                    .root_element()
                    .query_descendants()
                    .find_all()
                    .iter()
                    .filter_map(|e| {
                        e.accessible_label()
                            .map(|l| format!("{:?} {l}", e.accessible_role()))
                    })
                    .collect();
                panic!("an element is labelled {label:?}; labels: {labels:#?}")
            })
    }

    /// Presses the element a screen reader calls `label`, moves by `by` in ten steps, as a hand would, and
    /// releases.
    fn drag(app: &AppWindow, label: &str, grab: Grab, by: (f32, f32)) {
        let element = element(app, label);
        let (origin, size) = (element.absolute_position(), element.size());
        let start = match grab {
            Grab::Middle => LogicalPosition::new(origin.x + size.width / 2.0, origin.y + 8.0),
            Grab::BottomEdge => {
                LogicalPosition::new(origin.x + size.width / 2.0, origin.y + size.height - 2.0)
            }
        };
        let window = app.window();
        let button = PointerEventButton::Left;
        // A hand hovers before it presses.
        window.dispatch_event(WindowEvent::PointerMoved { position: start });
        window.dispatch_event(WindowEvent::PointerPressed {
            position: start,
            button,
        });
        let mut position = start;
        for step in 1..=10u8 {
            let done = f32::from(step) / 10.0;
            position = LogicalPosition::new(start.x + by.0 * done, start.y + by.1 * done);
            window.dispatch_event(WindowEvent::PointerMoved { position });
        }
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
    }

    fn press(app: &AppWindow, key: impl Into<SharedString>) {
        let text = key.into();
        app.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        app.window()
            .dispatch_event(WindowEvent::KeyReleased { text });
    }

    fn window() -> AppWindow {
        let app = create(&[]).expect("the window builds");
        app.window().set_size(LogicalSize::new(1280.0, 800.0));
        app.show().expect("the window shows");
        app
    }

    // One test: the testing backend can be set up once per process.
    #[test]
    fn the_window_answers_the_pointer_and_the_keyboard() {
        i_slint_backend_testing::init_no_event_loop();
        let app = window();

        // An hour down, same day.
        drag(
            &app,
            "Design review, Tuesday, 17 November · 16:15 – 17:00",
            Grab::Middle,
            (0.0, HOUR),
        );
        let moved = event(&app, "Design review");
        assert_eq!(
            (moved.day, moved.start, moved.end),
            (1, 17 * 60 + 15, 18 * 60)
        );

        // 11 px is 13.75 minutes: past the 6 px threshold, and it snaps to a quarter hour.
        drag(
            &app,
            "Team lunch, Friday, 20 November · 12:00 – 13:00",
            Grab::Middle,
            (0.0, 11.0),
        );
        let nudged = event(&app, "Team lunch");
        assert_eq!((nudged.start, nudged.end), (12 * 60 + 15, 13 * 60 + 15));

        // 5 px is under the threshold: nothing moves, and the press is a click, which opens the details.
        drag(
            &app,
            "Dentist, Wednesday, 18 November · 15:00 – 15:30",
            Grab::Middle,
            (0.0, 5.0),
        );
        assert_eq!(event(&app, "Dentist").start, 15 * 60);
        assert!(app.get_details_open());
        assert_eq!(app.get_details().title, "Dentist");

        // Esc closes them.
        press(&app, Key::Escape);
        assert!(!app.get_details_open());

        // One column left: Friday's Retro moves to Thursday at the same time.
        let column = element(&app, "Friday, 20 November").absolute_position().x
            - element(&app, "Thursday, 19 November").absolute_position().x;
        drag(
            &app,
            "Retro, Friday, 20 November · 16:00 – 17:00",
            Grab::Middle,
            (-column, 0.0),
        );
        let retro = event(&app, "Retro");
        assert_eq!((retro.day, retro.start, retro.end), (3, 16 * 60, 17 * 60));
        assert!(!app.get_details_open());

        // The bottom edge, half an hour down: only the end changes.
        drag(
            &app,
            "Roadmap review, Monday, 16 November · 11:00 – 12:00",
            Grab::BottomEdge,
            (0.0, HOUR / 2.0),
        );
        let longer = event(&app, "Roadmap review");
        assert_eq!((longer.start, longer.end), (11 * 60, 12 * 60 + 30));

        // A click shows when the event is, and Delete removes it.
        drag(
            &app,
            "Lunch with Sam, Monday, 16 November · 13:00 – 14:00",
            Grab::Middle,
            (0.0, 0.0),
        );
        let details = app.get_details();
        assert_eq!(details.title, "Lunch with Sam");
        assert_eq!(
            details.lines.row_data(0).map(|line| line.text),
            Some("Monday, 16 November · 13:00 – 14:00".into())
        );
        // The testing backend gives positions inside a popup from the popup's corner, so a pointer click can't
        // aim at Delete here; the real-window check clicks it.
        element(&app, "Delete event").invoke_accessible_default_action();
        assert!(!app.get_details_open());
        assert!(app.get_events().iter().all(|e| e.title != "Lunch with Sam"));

        // With the popup gone, Ctrl+F still puts typing into the search box.
        app.window().dispatch_event(WindowEvent::KeyPressed {
            text: Key::Control.into(),
        });
        press(&app, "f");
        app.window().dispatch_event(WindowEvent::KeyReleased {
            text: Key::Control.into(),
        });
        press(&app, "x");
        let search = ElementHandle::find_by_accessible_label(&app, "Search events")
            .find(|e| {
                e.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::TextInput)
            })
            .expect("the search box is a text input");
        assert_eq!(search.accessible_value(), Some("x".into()));

        // Unticking the calendar hides its events, timed and all-day; ticking it brings them back.
        let calendar = ElementHandle::find_by_accessible_label(&app, demo::ACCOUNT)
            .find(|e| {
                e.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Checkbox)
            })
            .expect("the calendar has a check box");
        calendar.invoke_accessible_default_action();
        assert_eq!(calendar.accessible_checked(), Some(false));
        assert_eq!(
            (app.get_events().row_count(), app.get_all_day().row_count()),
            (0, 0)
        );
        calendar.invoke_accessible_default_action();
        assert!(app.get_events().row_count() > 0 && app.get_all_day().row_count() == 1);

        // In a fresh window, Tab reaches the first hand-drawn button, the side pane's, and Enter presses it.
        let fresh = window();
        assert!(fresh.get_pane_open());
        press(&fresh, Key::Tab);
        press(&fresh, Key::Return);
        assert!(!fresh.get_pane_open());
    }
}
