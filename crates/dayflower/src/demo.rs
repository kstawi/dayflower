// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The made-up week the homepage screenshots show, so the Slint trial can be compared with the C# app side by side.

// shortcut: fixed demo data, a fixed "now" and a Monday-first week of 16-22 November 2026 instead of real dates and
// regional settings; the event model and date library arrive with the Core port in step 2.

pub const PERIOD_TITLE: &str = "November 2026";
pub const MONTH: &str = "November";
pub const SHORT_MONTH: &str = "Nov";
pub const DAY_NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
pub const LONG_DAY_NAMES: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
pub const FIRST_DAY_NUMBER: i32 = 16;

/// Tuesday, at 16:07: as in the screenshots, the Design review's Join button shows.
pub const TODAY: i32 = 1;
pub const NOW_MINUTES: i32 = 16 * 60 + 7;

/// Events shorter than this show on one line ("Stand-up, 09:30"), as in the C# grid.
pub const SHORT_EVENT_MINUTES: i32 = 40;
/// Join shows on a meeting from this many minutes before it starts until it ends (the C# default).
pub const JOIN_LEAD_MINUTES: i32 = 10;

// Google Calendar's event colours.
const TURQUOISE: u32 = 0x46d6db;
const BOLD_BLUE: u32 = 0x5484ed;
const BLUE: u32 = 0xa4bdfc;
const PURPLE: u32 = 0xdbadff;
const GREEN: u32 = 0x7ae7bf;
const BOLD_GREEN: u32 = 0x51b749;
const ORANGE: u32 = 0xffb878;
const YELLOW: u32 = 0xfbd75b;
const GREY: u32 = 0xe1e1e1;
const RED: u32 = 0xff887c;

/// One timed event of the demo week. Times are minutes since midnight; `day` counts from Monday.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub id: i32,
    pub title: String,
    pub day: i32,
    pub start: i32,
    pub end: i32,
    pub color: u32,
    pub meeting: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllDayEvent {
    pub id: i32,
    pub title: &'static str,
    pub first_day: i32,
    pub last_day: i32,
    pub color: u32,
}

const fn at(hour: i32, minute: i32) -> i32 {
    hour * 60 + minute
}

/// The screenshots' events, plus 26 more on weekdays with `busy`, for judging drag on a full week.
pub fn timed_events(busy: bool) -> Vec<Event> {
    let stand_ups = (0..5).map(|day| ("Stand-up", day, at(9, 30), at(9, 45), TURQUOISE, true));
    let rest = [
        ("Roadmap review", 0, at(11, 0), at(12, 0), BOLD_BLUE, true),
        ("Lunch with Sam", 0, at(13, 0), at(14, 0), GREEN, false),
        ("Climbing", 0, at(18, 30), at(20, 0), ORANGE, false),
        (
            "Interview: frontend developer",
            1,
            at(10, 30),
            at(11, 30),
            PURPLE,
            true,
        ),
        ("Design review", 1, at(16, 15), at(17, 0), BOLD_BLUE, true),
        ("Dinner at Marta's", 1, at(19, 0), at(21, 0), RED, false),
        (
            "Quarterly planning",
            2,
            at(10, 0),
            at(11, 30),
            BOLD_BLUE,
            true,
        ),
        ("Dentist", 2, at(15, 0), at(15, 30), GREY, false),
        ("Run club", 2, at(17, 30), at(18, 30), GREEN, false),
        ("Product demo", 3, at(13, 0), at(14, 0), ORANGE, true),
        ("Call with Priya", 3, at(13, 30), at(14, 15), YELLOW, true),
        ("Team lunch", 4, at(12, 0), at(13, 0), BOLD_GREEN, false),
        ("Retro", 4, at(16, 0), at(17, 0), PURPLE, true),
    ];
    let extra = busy.then(|| {
        (0..5).flat_map(|day| {
            [
                ("1:1", at(10, 0), at(10, 30), BLUE),
                ("Focus time", at(14, 0), at(16, 0), GREY),
                ("Code review", at(11, 30), at(12, 15), PURPLE),
                ("Customer call", at(15, 30), at(16, 30), YELLOW),
                ("Planning sync", at(8, 30), at(9, 15), TURQUOISE),
            ]
            .into_iter()
            .map(move |(title, start, end, color)| (title, day, start, end, color, true))
        })
    });

    stand_ups
        .chain(rest)
        .chain(extra.into_iter().flatten())
        .chain(busy.then_some(("Late deploy", 3, at(18, 0), at(19, 30), RED, false)))
        .zip(1..)
        .map(|((title, day, start, end, color, meeting), id)| Event {
            id,
            title: title.to_owned(),
            day,
            start,
            end,
            color,
            meeting,
        })
        .collect()
}

/// The side pane's account and its calendars with their Google colours. Every demo event is on the first.
pub const ACCOUNT: &str = "jordan.lee@example.com";
pub const CALENDARS: [(&str, u32); 2] = [(ACCOUNT, 0x9fe1e7), ("Holidays in Poland", 0x16a765)];
pub const SYNC_STATUS: &str = "Synced at 16:07";

pub const MINI_WEEKDAYS: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];

/// One day of the mini month: its number, its month and whether that is November.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MiniDay {
    pub number: u32,
    pub month: &'static str,
    pub in_month: bool,
}

/// The mini month's six weeks, Monday first: 26 October to 6 December 2026.
pub fn mini_month() -> Vec<MiniDay> {
    let october = (26..=31).map(|number| MiniDay {
        number,
        month: "October",
        in_month: false,
    });
    let november = (1..=30).map(|number| MiniDay {
        number,
        month: MONTH,
        in_month: true,
    });
    let december = (1..=6).map(|number| MiniDay {
        number,
        month: "December",
        in_month: false,
    });
    october.chain(november).chain(december).collect()
}

/// Where today, 17 November, sits in the mini month.
pub const MINI_TODAY: usize = 6 + 16;

// Segoe Fluent Icons glyphs of the details popup, as the C# flyout uses them.
const CLOCK: &str = "\u{E823}";
const PLACE: &str = "\u{E707}";
const VIDEO: &str = "\u{E714}";
const CALENDAR: &str = "\u{E787}";
const ANSWER: &str = "\u{E8FA}";
const PEOPLE: &str = "\u{E716}";

/// The popup's lines for an event, `when` first. Only the Design review has a place, guests and an answer, as in
/// the homepage screenshot; every meeting gets the same made-up Meet address, which Join never opens.
pub fn detail_lines(title: &str, when: String, meeting: bool) -> Vec<(&'static str, String)> {
    let design_review = title == "Design review";
    let mut lines = vec![(CLOCK, when)];
    if design_review {
        lines.push((PLACE, "Studio, 2nd floor".to_owned()));
    }
    if meeting {
        lines.push((
            VIDEO,
            "Google Meet · meet.google.com/abc-defg-hij".to_owned(),
        ));
    }
    lines.push((CALENDAR, ACCOUNT.to_owned()));
    if design_review {
        lines.push((ANSWER, "Your answer: going".to_owned()));
        lines.push((
            PEOPLE,
            "4 guests · 2 yes, 1 maybe, 1 awaiting\n✓ Jordan Lee (organizer)\n· Alex Chen\n✓ Priya Nair\n? Sam Ortiz"
                .to_owned(),
        ));
    }
    lines
}

pub fn all_day_events() -> Vec<AllDayEvent> {
    vec![AllDayEvent {
        id: 1000,
        title: "Hiking trip",
        first_day: 5,
        last_day: 6,
        color: BOLD_GREEN,
    }]
}
