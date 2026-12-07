// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Stacks day-spanning items (the all-day area, a week row of the month view) into lanes. Ported from `LaneLayout`.

/// An item covering days `first_day` to `last_day` (inclusive) of a row of days; `index` is the caller's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DaySpan {
    pub index: usize,
    pub first_day: i32,
    pub last_day: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LanePlacement {
    pub index: usize,
    pub lane: usize,
}

/// Each item goes into the first lane where it fits, in the order given, so callers decide what gets the top lanes.
pub fn arrange(spans: &[DaySpan]) -> Vec<LanePlacement> {
    let mut lanes: Vec<Vec<(i32, i32)>> = Vec::new();
    let mut placements = Vec::with_capacity(spans.len());
    for span in spans {
        let free = lanes.iter().position(|taken| {
            taken
                .iter()
                .all(|&(first, last)| span.last_day < first || span.first_day > last)
        });
        let lane = match free {
            Some(lane) => lane,
            None => {
                lanes.push(Vec::new());
                lanes.len() - 1
            }
        };
        lanes[lane].push((span.first_day, span.last_day));
        placements.push(LanePlacement {
            index: span.index,
            lane,
        });
    }
    placements
}
