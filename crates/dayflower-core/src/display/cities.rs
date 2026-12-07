// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Cities people look up most, for the world clock's search. Ported from `City` and `Cities`; [`find`] folds text the
//! way search does.

use std::cmp::Ordering;

use crate::search::{InvalidUnicode, fold_valid, words};

/// A city to pick for the world clock, with its IANA time zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct City {
    pub name: &'static str,
    pub country: &'static str,
    pub zone_id: &'static str,
}

const fn city(name: &'static str, country: &'static str, zone_id: &'static str) -> City {
    City {
        name,
        country,
        zone_id,
    }
}

/// The cities, in the C# app's order.
pub const ALL: &[City] = &[
    city("New York", "United States", "America/New_York"),
    city("Boston", "United States", "America/New_York"),
    city("Washington", "United States", "America/New_York"),
    city("Miami", "United States", "America/New_York"),
    city("Atlanta", "United States", "America/New_York"),
    city("Detroit", "United States", "America/Detroit"),
    city("Chicago", "United States", "America/Chicago"),
    city("Dallas", "United States", "America/Chicago"),
    city("Houston", "United States", "America/Chicago"),
    city("Austin", "United States", "America/Chicago"),
    city("Minneapolis", "United States", "America/Chicago"),
    city("Denver", "United States", "America/Denver"),
    city("Salt Lake City", "United States", "America/Denver"),
    city("Phoenix", "United States", "America/Phoenix"),
    city("Los Angeles", "United States", "America/Los_Angeles"),
    city("San Francisco", "United States", "America/Los_Angeles"),
    city("San Diego", "United States", "America/Los_Angeles"),
    city("Seattle", "United States", "America/Los_Angeles"),
    city("Portland", "United States", "America/Los_Angeles"),
    city("Las Vegas", "United States", "America/Los_Angeles"),
    city("Anchorage", "United States", "America/Anchorage"),
    city("Honolulu", "United States", "Pacific/Honolulu"),
    city("Toronto", "Canada", "America/Toronto"),
    city("Montreal", "Canada", "America/Toronto"),
    city("Ottawa", "Canada", "America/Toronto"),
    city("Vancouver", "Canada", "America/Vancouver"),
    city("Calgary", "Canada", "America/Edmonton"),
    city("Halifax", "Canada", "America/Halifax"),
    city("Mexico City", "Mexico", "America/Mexico_City"),
    city("Bogotá", "Colombia", "America/Bogota"),
    city("Lima", "Peru", "America/Lima"),
    city("Santiago", "Chile", "America/Santiago"),
    city(
        "Buenos Aires",
        "Argentina",
        "America/Argentina/Buenos_Aires",
    ),
    city("São Paulo", "Brazil", "America/Sao_Paulo"),
    city("Rio de Janeiro", "Brazil", "America/Sao_Paulo"),
    city("Caracas", "Venezuela", "America/Caracas"),
    city("London", "United Kingdom", "Europe/London"),
    city("Manchester", "United Kingdom", "Europe/London"),
    city("Edinburgh", "United Kingdom", "Europe/London"),
    city("Dublin", "Ireland", "Europe/Dublin"),
    city("Lisbon", "Portugal", "Europe/Lisbon"),
    city("Reykjavík", "Iceland", "Atlantic/Reykjavik"),
    city("Paris", "France", "Europe/Paris"),
    city("Berlin", "Germany", "Europe/Berlin"),
    city("Munich", "Germany", "Europe/Berlin"),
    city("Frankfurt", "Germany", "Europe/Berlin"),
    city("Hamburg", "Germany", "Europe/Berlin"),
    city("Amsterdam", "Netherlands", "Europe/Amsterdam"),
    city("Brussels", "Belgium", "Europe/Brussels"),
    city("Luxembourg", "Luxembourg", "Europe/Luxembourg"),
    city("Zurich", "Switzerland", "Europe/Zurich"),
    city("Geneva", "Switzerland", "Europe/Zurich"),
    city("Vienna", "Austria", "Europe/Vienna"),
    city("Madrid", "Spain", "Europe/Madrid"),
    city("Barcelona", "Spain", "Europe/Madrid"),
    city("Rome", "Italy", "Europe/Rome"),
    city("Milan", "Italy", "Europe/Rome"),
    city("Copenhagen", "Denmark", "Europe/Copenhagen"),
    city("Oslo", "Norway", "Europe/Oslo"),
    city("Stockholm", "Sweden", "Europe/Stockholm"),
    city("Helsinki", "Finland", "Europe/Helsinki"),
    city("Tallinn", "Estonia", "Europe/Tallinn"),
    city("Riga", "Latvia", "Europe/Riga"),
    city("Vilnius", "Lithuania", "Europe/Vilnius"),
    city("Warsaw", "Poland", "Europe/Warsaw"),
    city("Kraków", "Poland", "Europe/Warsaw"),
    city("Wrocław", "Poland", "Europe/Warsaw"),
    city("Gdańsk", "Poland", "Europe/Warsaw"),
    city("Poznań", "Poland", "Europe/Warsaw"),
    city("Łódź", "Poland", "Europe/Warsaw"),
    city("Prague", "Czechia", "Europe/Prague"),
    city("Bratislava", "Slovakia", "Europe/Bratislava"),
    city("Budapest", "Hungary", "Europe/Budapest"),
    city("Ljubljana", "Slovenia", "Europe/Ljubljana"),
    city("Zagreb", "Croatia", "Europe/Zagreb"),
    city("Belgrade", "Serbia", "Europe/Belgrade"),
    city("Bucharest", "Romania", "Europe/Bucharest"),
    city("Sofia", "Bulgaria", "Europe/Sofia"),
    city("Athens", "Greece", "Europe/Athens"),
    city("Istanbul", "Türkiye", "Europe/Istanbul"),
    city("Kyiv", "Ukraine", "Europe/Kyiv"),
    city("Lviv", "Ukraine", "Europe/Kyiv"),
    city("Minsk", "Belarus", "Europe/Minsk"),
    city("Moscow", "Russia", "Europe/Moscow"),
    city("Tel Aviv", "Israel", "Asia/Jerusalem"),
    city("Cairo", "Egypt", "Africa/Cairo"),
    city("Lagos", "Nigeria", "Africa/Lagos"),
    city("Nairobi", "Kenya", "Africa/Nairobi"),
    city("Johannesburg", "South Africa", "Africa/Johannesburg"),
    city("Cape Town", "South Africa", "Africa/Johannesburg"),
    city("Casablanca", "Morocco", "Africa/Casablanca"),
    city("Dubai", "United Arab Emirates", "Asia/Dubai"),
    city("Abu Dhabi", "United Arab Emirates", "Asia/Dubai"),
    city("Riyadh", "Saudi Arabia", "Asia/Riyadh"),
    city("Doha", "Qatar", "Asia/Qatar"),
    city("Tehran", "Iran", "Asia/Tehran"),
    city("Karachi", "Pakistan", "Asia/Karachi"),
    city("Mumbai", "India", "Asia/Kolkata"),
    city("Delhi", "India", "Asia/Kolkata"),
    city("Bengaluru", "India", "Asia/Kolkata"),
    city("Hyderabad", "India", "Asia/Kolkata"),
    city("Chennai", "India", "Asia/Kolkata"),
    city("Kolkata", "India", "Asia/Kolkata"),
    city("Colombo", "Sri Lanka", "Asia/Colombo"),
    city("Kathmandu", "Nepal", "Asia/Kathmandu"),
    city("Dhaka", "Bangladesh", "Asia/Dhaka"),
    city("Bangkok", "Thailand", "Asia/Bangkok"),
    city("Ho Chi Minh City", "Vietnam", "Asia/Ho_Chi_Minh"),
    city("Hanoi", "Vietnam", "Asia/Ho_Chi_Minh"),
    city("Jakarta", "Indonesia", "Asia/Jakarta"),
    city("Singapore", "Singapore", "Asia/Singapore"),
    city("Kuala Lumpur", "Malaysia", "Asia/Kuala_Lumpur"),
    city("Manila", "Philippines", "Asia/Manila"),
    city("Hong Kong", "China", "Asia/Hong_Kong"),
    city("Shanghai", "China", "Asia/Shanghai"),
    city("Beijing", "China", "Asia/Shanghai"),
    city("Shenzhen", "China", "Asia/Shanghai"),
    city("Taipei", "Taiwan", "Asia/Taipei"),
    city("Seoul", "South Korea", "Asia/Seoul"),
    city("Tokyo", "Japan", "Asia/Tokyo"),
    city("Osaka", "Japan", "Asia/Tokyo"),
    city("Perth", "Australia", "Australia/Perth"),
    city("Adelaide", "Australia", "Australia/Adelaide"),
    city("Darwin", "Australia", "Australia/Darwin"),
    city("Brisbane", "Australia", "Australia/Brisbane"),
    city("Sydney", "Australia", "Australia/Sydney"),
    city("Melbourne", "Australia", "Australia/Melbourne"),
    city("Hobart", "Australia", "Australia/Hobart"),
    city("Auckland", "New Zealand", "Pacific/Auckland"),
    city("Wellington", "New Zealand", "Pacific/Auckland"),
    city("UTC", "Coordinated Universal Time", "Etc/UTC"),
];

/// How many cities [`find`] gives at most, as C#'s default.
pub const DEFAULT_LIMIT: usize = 12;

/// Cities whose name or country starts with the query's words (accents ignored), at most `limit` of them: those whose
/// name starts with the first word first, then the others, each in the order `compare_names` gives their names. C#
/// sorts with the user's culture; Rust takes the order from the caller (decided 2026-12-07), and
/// [`invariant_order`] is the one the app starts with. An error for a query holding U+FFFE, as C# throws.
pub fn find(
    query: &str,
    limit: usize,
    mut compare_names: impl FnMut(&str, &str) -> Ordering,
) -> Result<Vec<City>, InvalidUnicode> {
    let words = words(query)?;
    let Some(first) = words.first() else {
        return Ok(Vec::new());
    };

    let mut found: Vec<(bool, City)> = ALL
        .iter()
        .filter_map(|city| {
            let (name, country) = (fold_valid(city.name), fold_valid(city.country));
            words
                .iter()
                .all(|w| starts_a_word(&name, w) || starts_a_word(&country, w))
                .then(|| (!name.starts_with(first.as_str()), *city))
        })
        .collect();
    // Stable, as LINQ's OrderBy is; `false` first, so names that start with the first word lead.
    found.sort_by(|(a_later, a), (b_later, b)| {
        a_later
            .cmp(b_later)
            .then_with(|| compare_names(a.name, b.name))
    });
    Ok(found
        .into_iter()
        .take(limit)
        .map(|(_, city)| city)
        .collect())
}

/// The order .NET's invariant culture gives the cities' names: by their folded names, then as written. Checked against
/// .NET on every name in [`ALL`] (`tests/corpus/search-cities.json`); it is no general collation.
pub fn invariant_order(a: &str, b: &str) -> Ordering {
    fold_valid(a).cmp(&fold_valid(b)).then_with(|| a.cmp(b))
}

fn starts_a_word(text: &str, word: &str) -> bool {
    text.starts_with(word) || text.contains(&format!(" {word}"))
}
