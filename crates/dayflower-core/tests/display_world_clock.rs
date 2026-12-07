// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `WorldClockTests` from the C# tests (in `SearchAndClockTests.cs`), one to one, except
//! `Cities_are_found_by_the_start_of_their_name_or_country`, which moves to the Search step with `Cities.Find`.

mod common;

use common::{at, date};
use dayflower_core::display::cities;
use dayflower_core::display::world_clock::{format_day, format_difference, read};
use jiff::SignedDuration;
use jiff::tz::TimeZone;

fn zone(name: &str) -> TimeZone {
    TimeZone::get(name).unwrap()
}

#[test]
fn reads_the_time_difference_and_day() {
    let now = at("2026-11-06T03:30:00+01:00").timestamp();
    let (warsaw, new_york, tokyo) = (
        zone("Europe/Warsaw"),
        zone("America/New_York"),
        zone("Asia/Tokyo"),
    );

    let ny = read(now, &new_york, &warsaw);
    assert_eq!(ny.time, date(2026, 11, 5).at(21, 30, 0, 0));
    assert_eq!(ny.difference, SignedDuration::from_hours(-6));
    assert_eq!(ny.day_offset, -1);

    let tokyo = read(now, &tokyo, &warsaw);
    assert_eq!(tokyo.difference, SignedDuration::from_hours(8));
    assert_eq!(tokyo.day_offset, 0);
}

#[test]
fn daylight_saving_changes_the_difference() {
    let (warsaw, new_york) = (zone("Europe/Warsaw"), zone("America/New_York"));

    // The US moves its clocks a few weeks before Europe in spring.
    assert_eq!(
        read(
            at("2026-03-20T12:00:00+01:00").timestamp(),
            &new_york,
            &warsaw
        )
        .difference,
        SignedDuration::from_hours(-5)
    );
    assert_eq!(
        read(
            at("2026-04-20T12:00:00+02:00").timestamp(),
            &new_york,
            &warsaw
        )
        .difference,
        SignedDuration::from_hours(-6)
    );
}

#[test]
fn differences_are_written_compactly() {
    let kolkata = read(
        at("2026-11-06T12:00:00+01:00").timestamp(),
        &zone("Asia/Kolkata"),
        &zone("Europe/Warsaw"),
    );

    assert_eq!(
        format_difference(SignedDuration::from_hours(-6)),
        "\u{2212}6h"
    );
    assert_eq!(format_difference(SignedDuration::from_hours(8)), "+8h");
    assert_eq!(format_difference(kolkata.difference), "+4:30");
    assert_eq!(format_difference(SignedDuration::ZERO), "Same time");
    assert_eq!(format_day(1), Some("tomorrow"));
    assert_eq!(format_day(0), None);
}

/// `Every_city_has_a_time_zone_windows_knows`: the Rust app takes zones from jiff's bundled IANA data.
#[test]
fn every_citys_time_zone_is_known_to_jiff() {
    for city in cities::ALL {
        assert!(
            TimeZone::get(city.zone_id).is_ok(),
            "{}: {}",
            city.name,
            city.zone_id
        );
    }
}
