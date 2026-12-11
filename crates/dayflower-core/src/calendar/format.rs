// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.
//
// Parts of this file follow dotnet/runtime v10.0.14 (src/libraries/System.Private.CoreLib/src/System/Globalization/
// DateTimeFormat.cs, DateTimeFormatInfo.cs and HebrewNumber.cs), Copyright (c) .NET Foundation and Contributors,
// licensed under the MIT License; see THIRD-PARTY-NOTICES.md at the root of the repository.

//! Dates written with .NET's custom format letters, as the C# app's `date.ToString(pattern, culture)` writes them.

use jiff::civil::Date;

use super::{CalendarDate, CalendarSystem, DateNames, DateOutsideCalendar, hebrew};

impl DateNames {
    /// `date` written with .NET's custom format `pattern` in these names and their calendar, as
    /// `DateOnly.ToString(pattern, culture)` writes it. Runs of `d`, `M` and `y` are .NET's day, month and year
    /// letters; every other character is copied as it is. That is all the app's own patterns hold: .NET's quotes,
    /// escapes and time letters aren't read, so a user's own pattern can't be passed here. An error where .NET throws:
    /// a date outside the calendar, a Japanese year no era covers (its day and month are written), or a weekday
    /// outside the Japanese or Taiwan calendar's range.
    pub(crate) fn format(&self, date: Date, pattern: &str) -> Result<String, DateOutsideCalendar> {
        let pattern: Vec<char> = pattern.chars().collect();
        // .NET reads a pattern of one letter as a standard format ("d" is the short date), which this doesn't.
        debug_assert!(
            pattern.len() > 1,
            "{pattern:?} is a standard format in .NET"
        );
        let mut text = String::new();
        let mut index = 0;
        while index < pattern.len() {
            let letter = pattern[index];
            let length = pattern[index..]
                .iter()
                .take_while(|c| **c == letter)
                .count();
            if !matches!(letter, 'd' | 'M' | 'y') {
                debug_assert!(
                    !"hHmsfFtgzK:/'\"%\\".contains(letter),
                    "{letter:?} isn't read as .NET reads it"
                );
                text.push_str(&pattern[index..index + length].iter().collect::<String>());
                index += length;
                continue;
            }
            if letter == 'd' && length >= 3 {
                self.calendar.check_weekday(date)?;
                let names = if length == 3 {
                    &self.abbreviated_day_names
                } else {
                    &self.day_names
                };
                text.push_str(
                    &names[usize::from(date.weekday().to_sunday_zero_offset().unsigned_abs())],
                );
                index += length;
                continue;
            }

            let hebrew = self.calendar == CalendarSystem::Hebrew;
            // .NET asks the calendar for the day, the month and the year apart: in the Japanese calendar only the
            // year needs an era, and a Hebrew month name needs the year too.
            let parts = || self.calendar.date(date);
            let month_and_day = || self.calendar.month_and_day(date);
            match letter {
                'd' if hebrew => text.push_str(&hebrew_number(i32::from(parts()?.day))),
                'd' => text.push_str(&digits(i32::from(month_and_day()?.1), length)),
                'M' if length <= 2 && hebrew => {
                    text.push_str(&hebrew_number(i32::from(parts()?.month)));
                }
                'M' if length <= 2 => text.push_str(&digits(i32::from(month_and_day()?.0), length)),
                'M' if hebrew => text.push_str(self.hebrew_month(parts()?, length == 3)),
                'M' => {
                    let names = match (genitive(&pattern, index, length), length == 3) {
                        (true, true) => &self.abbreviated_month_genitive_names,
                        (true, false) => &self.month_genitive_names,
                        (false, true) => &self.abbreviated_month_names,
                        (false, false) => &self.month_names,
                    };
                    text.push_str(&names[month_index(month_and_day()?.0)]);
                }
                // .NET's `HasForceTwoDigitYears`: at least two digits, never the year's last two alone.
                _ if matches!(
                    self.calendar,
                    CalendarSystem::Japanese { .. } | CalendarSystem::Taiwan
                ) =>
                {
                    text.push_str(&digits(parts()?.year, length.min(2)));
                }
                _ if hebrew => text.push_str(&hebrew_number(parts()?.year)),
                _ if length <= 2 => text.push_str(&digits(parts()?.year % 100, length)),
                _ => text.push_str(&digits(parts()?.year, length)),
            }
            index += length;
        }
        Ok(text)
    }

    /// .NET's `FormatHebrewMonthName`. A leap year takes the leap-year names, whole even where the pattern asks for
    /// the abbreviated one; a common year skips the 7th name (Adar II), so its 7th month (Nisan) is the 8th name.
    fn hebrew_month(&self, parts: CalendarDate, abbreviated: bool) -> &str {
        let index = month_index(parts.month);
        if hebrew::is_leap_year(i64::from(parts.year)) {
            &self.leap_year_month_names[index]
        } else {
            let index = if index >= 6 { index + 1 } else { index };
            if abbreviated {
                &self.abbreviated_month_names[index]
            } else {
                &self.month_names[index]
            }
        }
    }
}

fn month_index(month: i8) -> usize {
    usize::from(month.unsigned_abs()) - 1
}

/// `value` with at least `length` digits.
fn digits(value: i32, length: usize) -> String {
    format!("{value:0length$}")
}

/// .NET's `IsUseGenitiveForm`: whether the month name at `index` (`length` letters) takes its genitive form, because
/// the nearest run of `d` before it, or failing that after it, is a day number (one or two letters).
fn genitive(pattern: &[char], index: usize, length: usize) -> bool {
    let day_number = |run: usize| run <= 2;
    if let Some(end) = pattern[..index].iter().rposition(|c| *c == 'd') {
        let run = pattern[..=end]
            .iter()
            .rev()
            .take_while(|c| **c == 'd')
            .count();
        if day_number(run) {
            return true;
        }
    }
    let after = &pattern[index + length..];
    after
        .iter()
        .position(|c| *c == 'd')
        .is_some_and(|start| day_number(after[start..].iter().take_while(|c| **c == 'd').count()))
}

/// .NET's `HebrewNumber.Append`: `number` in Hebrew letters, with 5000 taken off a year, and a gershayim (") before
/// the last letter, or a geresh (') after a single one.
fn hebrew_number(number: i32) -> String {
    const TENS: [&str; 10] = ["", "י", "כ", "ל", "מ", "נ", "ס", "ע", "פ", "צ"];
    const UNITS: [&str; 10] = ["", "א", "ב", "ג", "ד", "ה", "ו", "ז", "ח", "ט"];
    let number = if number > 5000 { number - 5000 } else { number };
    let hundreds = number / 100;
    let mut letters: Vec<&str> = vec!["ת"; usize::try_from(hundreds / 4).unwrap_or(0)];
    letters.extend(match hundreds % 4 {
        1 => Some("ק"),
        2 => Some("ר"),
        3 => Some("ש"),
        _ => None,
    });
    let index = |n: i32| usize::try_from(n).unwrap_or(0);
    let (tens, units) = match (number % 100 / 10, number % 10) {
        // 15 and 16 are written 9 + 6 and 9 + 7.
        (1, 5) => ("ט", "ו"),
        (1, 6) => ("ט", "ז"),
        (tens, units) => (TENS[index(tens)], UNITS[index(units)]),
    };
    letters.extend([tens, units].into_iter().filter(|l| !l.is_empty()));
    match letters.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{}\"{last}", rest.concat()),
        _ => format!("{}'", letters.concat()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_genitive_rule_is_dotnets() {
        let check = |pattern: &str, month_at: usize, length: usize| {
            genitive(&pattern.chars().collect::<Vec<_>>(), month_at, length)
        };
        // The app's patterns.
        assert!(check("dddd, d MMMM yyyy", 8, 4));
        assert!(check("dddd, MMMM d, yyyy", 6, 4));
        assert!(check("dddd, d MMMM", 8, 4));
        assert!(check("dddd, MMMM d", 6, 4));
        assert!(check("d MMMM", 2, 4));
        assert!(check("d MMM", 2, 3));
        assert!(check("d MMM yyyy", 2, 3));
        assert!(check("MMM d", 0, 3));
        assert!(!check("MMMM yyyy", 0, 4));
        assert!(!check("MMM yyyy", 0, 3));
        assert!(!check("MMM", 0, 3));
        // Only the nearest run on each side counts: a day number past a weekday before the month doesn't.
        assert!(!check("d dddd MMMM", 7, 4));
        assert!(check("dd MMMM", 3, 4));
        assert!(!check("ddd MMMM", 4, 4));
        assert!(check("ddd MMMM d", 4, 4));
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "is a standard format in .NET")]
    fn a_single_letter_is_refused_as_dotnet_reads_it_differently() {
        let names = crate::calendar::DateNames {
            calendar: CalendarSystem::Gregorian,
            day_names: Default::default(),
            abbreviated_day_names: Default::default(),
            month_names: Default::default(),
            month_genitive_names: Default::default(),
            abbreviated_month_names: Default::default(),
            abbreviated_month_genitive_names: Default::default(),
            leap_year_month_names: Default::default(),
        };
        let _ = names.format(jiff::civil::date(2026, 11, 6), "d");
    }

    #[test]
    fn hebrew_numbers_are_written_as_dotnet_writes_them() {
        for (number, text) in [
            (1, "א'"),
            (10, "י'"),
            (15, "ט\"ו"),
            (16, "ט\"ז"),
            (26, "כ\"ו"),
            (30, "ל'"),
            (5343, "שמ\"ג"),
            (5400, "ת'"),
            (5787, "תשפ\"ז"),
            (5999, "תתקצ\"ט"),
        ] {
            assert_eq!(hebrew_number(number), text, "{number}");
        }
    }
}

/// tests/corpus/date-formats.json, recorded from .NET by `dayflower-dev record-corpus`: patterns the app doesn't write
/// yet (`dd`, `M` and `MM`, `y`, `yy`, `yyy`, `yyyyy`, other orders) in the names and calendars of date-names.json, at
/// each calendar's edges. Here because `format` is the crate's own; the names are read as `tests/common` reads them.
#[cfg(test)]
mod golden {
    use std::collections::HashMap;

    use serde_json::Value;

    use crate::calendar::{CalendarSystem, DateNames};

    fn corpus(name: &str) -> Vec<Value> {
        let path = format!(
            "{}/../../tests/corpus/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let corpus: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        corpus["cases"].as_array().unwrap().clone()
    }

    fn list<const N: usize>(case: &Value, field: &str) -> [String; N] {
        let names: Vec<String> = case[field]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_str().unwrap().to_owned())
            .collect();
        names.try_into().unwrap()
    }

    fn date_names() -> HashMap<String, DateNames> {
        corpus("date-names")
            .iter()
            .map(|c| {
                let calendar = match c["calendar"].as_str().unwrap() {
                    "GregorianCalendar" => CalendarSystem::Gregorian,
                    "ThaiBuddhistCalendar" => CalendarSystem::ThaiBuddhist,
                    "UmAlQuraCalendar" => CalendarSystem::UmAlQura,
                    "PersianCalendar" => CalendarSystem::Persian,
                    "JapaneseCalendar" => CalendarSystem::Japanese {
                        era_starts: c["era_starts"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|d| d.as_str().unwrap().parse().unwrap())
                            .collect(),
                    },
                    "TaiwanCalendar" => CalendarSystem::Taiwan,
                    "KoreanCalendar" => CalendarSystem::Korean,
                    "HijriCalendar" => CalendarSystem::Hijri {
                        adjustment: i8::try_from(c["hijri_adjustment"].as_i64().unwrap()).unwrap(),
                    },
                    "HebrewCalendar" => CalendarSystem::Hebrew,
                    name => panic!("{name:?} is a calendar the port knows"),
                };
                let names = DateNames {
                    calendar,
                    day_names: list(c, "day_names"),
                    abbreviated_day_names: list(c, "abbreviated_day_names"),
                    month_names: list(c, "month_names"),
                    month_genitive_names: list(c, "month_genitive_names"),
                    abbreviated_month_names: list(c, "abbreviated_month_names"),
                    abbreviated_month_genitive_names: list(c, "abbreviated_month_genitive_names"),
                    leap_year_month_names: list(c, "leap_year_month_names"),
                };
                (c["culture"].as_str().unwrap().to_owned(), names)
            })
            .collect()
    }

    #[test]
    fn every_recorded_pattern_reads_as_in_dotnet() {
        let names = date_names();
        let cases = corpus("date-formats");
        assert!(cases.len() >= 1170, "only {} cases", cases.len());
        let mut differences = Vec::new();
        for case in &cases {
            let text = |field: &str| case[field].as_str().unwrap().to_owned();
            let rust = names[&text("names")]
                .format(text("day").parse().unwrap(), &text("pattern"))
                .ok();
            let dotnet = case["text"].as_str().map(str::to_owned);
            if rust != dotnet {
                differences.push(format!("{case}\n  .NET: {dotnet:?}\n  Rust: {rust:?}"));
            }
        }
        eprintln!(
            "date-formats: {} cases compared, {} different",
            cases.len(),
            differences.len()
        );
        assert!(differences.is_empty(), "{}", differences.join("\n"));
    }
}
