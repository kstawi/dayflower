// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Lays out clashing events side by side, as calendar apps do: events that overlap (directly or through a chain of
//! overlaps) form a group, each gets the leftmost free column, and the group shares the day's width equally. Ported
//! from `TimeGridLayout`.

use std::cmp::Ordering;

/// The shortest an event is drawn by default, so a 5-minute event still has room for its title.
pub const DEFAULT_MINIMUM_MINUTES: f64 = 20.0;

/// An event in one day of the hour grid, in minutes from midnight; `index` is the caller's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeSlot {
    pub index: usize,
    pub start_minutes: f64,
    pub end_minutes: f64,
}

/// Where a slot goes: which of the `columns` side-by-side columns it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SlotPlacement {
    pub index: usize,
    pub column: usize,
    pub columns: usize,
}

/// Places `slots`, earliest first (the longest first among those starting together). Events are drawn at least
/// `minimum_minutes` long, and overlap is judged on the drawn size.
pub fn arrange(slots: &[TimeSlot], minimum_minutes: f64) -> Vec<SlotPlacement> {
    let mut ordered: Vec<&TimeSlot> = slots.iter().collect();
    ordered.sort_by(|a, b| {
        dotnet_compare(a.start_minutes, b.start_minutes).then_with(|| {
            dotnet_compare(
                b.end_minutes - b.start_minutes,
                a.end_minutes - a.start_minutes,
            )
        })
    });

    let mut placements = Vec::with_capacity(slots.len());
    let mut group: Vec<(usize, usize)> = Vec::new();
    let mut column_ends: Vec<f64> = Vec::new();
    let mut group_end = f64::MIN;
    for slot in ordered {
        let end = dotnet_max(slot.end_minutes, slot.start_minutes + minimum_minutes);
        if !group.is_empty() && slot.start_minutes >= group_end {
            flush(&mut placements, &mut group, &mut column_ends);
            group_end = f64::MIN;
        }

        let column = match column_ends.iter().position(|&e| e <= slot.start_minutes) {
            Some(column) => {
                column_ends[column] = end;
                column
            }
            None => {
                column_ends.push(end);
                column_ends.len() - 1
            }
        };
        group.push((slot.index, column));
        group_end = dotnet_max(group_end, end);
    }

    flush(&mut placements, &mut group, &mut column_ends);
    placements
}

fn flush(
    placements: &mut Vec<SlotPlacement>,
    group: &mut Vec<(usize, usize)>,
    column_ends: &mut Vec<f64>,
) {
    let columns = column_ends.len();
    placements.extend(group.drain(..).map(|(index, column)| SlotPlacement {
        index,
        column,
        columns,
    }));
    column_ends.clear();
}

/// .NET's `double.CompareTo`: NaN before everything, and -0 equal to 0.
fn dotnet_compare(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b)
        .unwrap_or_else(|| b.is_nan().cmp(&a.is_nan()))
}

/// .NET's `Math.Max`: NaN if either is.
fn dotnet_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}
