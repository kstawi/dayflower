// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `WorldClockTests.Cities_are_found_by_the_start_of_their_name_or_country` from the C# tests
//! (`SearchAndClockTests.cs`), with the order the app starts with: C# sorts with the culture the tests run in, which
//! none of these checks turns on.

use dayflower_core::display::cities::{self, City, DEFAULT_LIMIT, invariant_order};

fn find(query: &str) -> Vec<City> {
    cities::find(query, DEFAULT_LIMIT, invariant_order).unwrap()
}

fn names(query: &str) -> Vec<&'static str> {
    find(query).iter().map(|c| c.name).collect()
}

#[test]
fn cities_are_found_by_the_start_of_their_name_or_country() {
    assert_eq!(find("new y")[0].name, "New York");
    assert!(names("san").contains(&"San Francisco"));
    assert!(names("krakow").contains(&"Kraków"));
    assert!(names("japan").contains(&"Tokyo"));
    assert!(!names("york").contains(&"Tokyo"));
}
