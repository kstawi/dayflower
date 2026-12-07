// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `TimeGridLayoutTests` from the C# tests, one to one.

use std::collections::HashMap;

use dayflower_core::display::time_grid_layout::{self, DEFAULT_MINIMUM_MINUTES, TimeSlot};

/// Each slot's (column, columns), by its index.
fn arrange(slots: &[(f64, f64)]) -> HashMap<usize, (usize, usize)> {
    let slots: Vec<TimeSlot> = slots
        .iter()
        .enumerate()
        .map(|(index, &(start_minutes, end_minutes))| TimeSlot {
            index,
            start_minutes,
            end_minutes,
        })
        .collect();
    time_grid_layout::arrange(&slots, DEFAULT_MINIMUM_MINUTES)
        .into_iter()
        .map(|p| (p.index, (p.column, p.columns)))
        .collect()
}

#[test]
fn separate_events_take_the_full_width() {
    let result = arrange(&[(540.0, 600.0), (600.0, 660.0)]);

    assert_eq!(result[&0], (0, 1));
    assert_eq!(result[&1], (0, 1));
}

#[test]
fn clashing_events_share_the_width() {
    let result = arrange(&[(540.0, 600.0), (570.0, 630.0), (600.0, 660.0)]);

    assert_eq!(result[&0], (0, 2));
    assert_eq!(result[&1], (1, 2));
    assert_eq!(result[&2], (0, 2)); // reuses the first column once the first event ends
}

#[test]
fn chain_of_overlaps_forms_one_group() {
    let result = arrange(&[
        (540.0, 660.0),
        (560.0, 580.0),
        (600.0, 620.0),
        (610.0, 640.0),
    ]);

    assert_eq!(result.len(), 4);
    assert!(result.values().all(|&(_, columns)| columns == 3));
    assert_eq!(result[&0].0, 0);
    assert_eq!(result[&1].0, 1);
    assert_eq!(result[&2].0, 1);
    assert_eq!(result[&3].0, 2);
}

#[test]
fn very_short_events_count_with_their_drawn_size() {
    // A 5-minute event is drawn 20 minutes tall, so the one starting 10 minutes later can't share its column.
    let result = arrange(&[(540.0, 545.0), (550.0, 600.0)]);

    assert_eq!(result[&0].1, 2);
}
