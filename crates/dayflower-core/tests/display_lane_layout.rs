// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `LaneLayoutTests` from the C# tests, one to one.

use std::collections::HashMap;

use dayflower_core::display::lane_layout::{self, DaySpan};

#[test]
fn items_take_the_first_free_lane_in_the_order_given() {
    let span = |index, first_day, last_day| DaySpan {
        index,
        first_day,
        last_day,
    };
    let result: HashMap<usize, usize> =
        lane_layout::arrange(&[span(0, 0, 2), span(1, 1, 1), span(2, 3, 4), span(3, 2, 3)])
            .into_iter()
            .map(|p| (p.index, p.lane))
            .collect();

    assert_eq!(result[&0], 0);
    assert_eq!(result[&1], 1);
    assert_eq!(result[&2], 0);
    assert_eq!(result[&3], 1);
}
