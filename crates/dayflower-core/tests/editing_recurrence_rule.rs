// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `RecurrenceRuleTests` from the C# tests, one to one. C# passes .NET's en-US culture; here the English names are
//! written out.

mod common;

use common::{WARSAW, at, date};
use dayflower_core::calendar::{CalendarSystem, DateNames};
use dayflower_core::editing::{RecurrenceRule, RepeatFrequency, WeekOfMonth};
use dayflower_core::model::EventTime;
use jiff::civil::Weekday;

fn english() -> DateNames {
    let list = |names: &str| names.split(' ').map(str::to_owned).collect::<Vec<_>>();
    let months =
        "January February March April May June July August September October November December";
    let abbreviated = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec";
    DateNames {
        calendar: CalendarSystem::Gregorian,
        day_names: list("Sunday Monday Tuesday Wednesday Thursday Friday Saturday")
            .try_into()
            .unwrap(),
        month_names: list(months).try_into().unwrap(),
        month_genitive_names: list(months).try_into().unwrap(),
        abbreviated_month_names: list(abbreviated).try_into().unwrap(),
        abbreviated_month_genitive_names: list(abbreviated).try_into().unwrap(),
    }
}

/// Friday 6 November 2026, 10:00 in Warsaw.
fn friday10() -> EventTime {
    EventTime::at(at("2026-11-06T10:00:00+01:00"), Some(WARSAW))
}

#[test]
fn rules_are_read_and_described() {
    let rows = [
        ("RRULE:FREQ=DAILY", "Daily"),
        (
            "RRULE:FREQ=WEEKLY;BYDAY=MO,WE",
            "Weekly on Monday and Wednesday",
        ),
        (
            "RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR",
            "Weekly on weekdays",
        ),
        (
            "RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=FR",
            "Every 2 weeks on Friday",
        ),
        ("RRULE:FREQ=MONTHLY", "Monthly on day 6"),
        (
            "RRULE:FREQ=MONTHLY;BYDAY=1FR",
            "Monthly on the first Friday",
        ),
        (
            "RRULE:FREQ=MONTHLY;BYDAY=-1FR",
            "Monthly on the last Friday",
        ),
        ("RRULE:FREQ=YEARLY", "Annually on 6 November"),
        ("RRULE:FREQ=DAILY;COUNT=10", "Daily, 10 times"),
        (
            "RRULE:FREQ=WEEKLY;BYDAY=FR;UNTIL=20261218T225959Z",
            "Weekly on Friday, until 18 Dec",
        ),
        ("RRULE:FREQ=WEEKLY;WKST=SU;BYDAY=FR", "Weekly on Friday"),
    ];
    for (rrule, description) in rows {
        let rule = RecurrenceRule::parse(rrule, &friday10())
            .unwrap()
            .unwrap_or_else(|| panic!("{rrule} is read"));
        assert_eq!(
            rule.describe(&friday10(), &english()).unwrap(),
            description,
            "{rrule}"
        );
    }
}

#[test]
fn rules_it_cant_show_are_left_alone() {
    let rows = [
        "RRULE:FREQ=MONTHLY;BYSETPOS=-1;BYDAY=MO,TU,WE,TH,FR",
        "RRULE:FREQ=MONTHLY;BYMONTHDAY=15",
        "RRULE:FREQ=HOURLY",
        "RRULE:FREQ=MONTHLY;BYDAY=2MO",
    ];
    for rrule in rows {
        assert_eq!(
            RecurrenceRule::parse(rrule, &friday10()),
            Ok(None),
            "{rrule}"
        );
    }
}

#[test]
fn built_rules_match_what_google_writes() {
    let rule = |frequency| RecurrenceRule {
        frequency,
        ..RecurrenceRule::default()
    };
    assert_eq!(
        rule(RepeatFrequency::Weekly).to_rrule(&friday10()).unwrap(),
        "RRULE:FREQ=WEEKLY;BYDAY=FR"
    );
    assert_eq!(
        RecurrenceRule {
            interval: 2,
            days: vec![Weekday::Wednesday, Weekday::Monday],
            ..rule(RepeatFrequency::Weekly)
        }
        .to_rrule(&friday10())
        .unwrap(),
        "RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE"
    );
    assert_eq!(
        RecurrenceRule {
            week_of_month: Some(WeekOfMonth::Last),
            ..rule(RepeatFrequency::Monthly)
        }
        .to_rrule(&friday10())
        .unwrap(),
        "RRULE:FREQ=MONTHLY;BYDAY=-1FR"
    );
    assert_eq!(
        RecurrenceRule {
            count: Some(5),
            ..rule(RepeatFrequency::Daily)
        }
        .to_rrule(&friday10())
        .unwrap(),
        "RRULE:FREQ=DAILY;COUNT=5"
    );
}

#[test]
fn until_is_the_end_of_that_day_in_utc_for_timed_events_and_a_date_for_all_day_ones() {
    let rule = RecurrenceRule {
        frequency: RepeatFrequency::Weekly,
        until: Some(date(2026, 12, 18)),
        ..RecurrenceRule::default()
    };

    assert_eq!(
        rule.to_rrule(&friday10()).unwrap(),
        "RRULE:FREQ=WEEKLY;BYDAY=FR;UNTIL=20261218T225959Z"
    );
    assert_eq!(
        rule.to_rrule(&EventTime::all_day(date(2026, 11, 6)))
            .unwrap(),
        "RRULE:FREQ=WEEKLY;BYDAY=FR;UNTIL=20261218"
    );
}

#[test]
fn a_built_rule_reads_back_the_same() {
    let rule = RecurrenceRule {
        frequency: RepeatFrequency::Monthly,
        interval: 3,
        week_of_month: Some(WeekOfMonth::First),
        until: Some(date(2027, 6, 30)),
        ..RecurrenceRule::default()
    };

    assert_eq!(
        RecurrenceRule::parse(&rule.to_rrule(&friday10()).unwrap(), &friday10()),
        Ok(Some(rule))
    );
}
