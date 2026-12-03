// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Places clashing events of one day side by side.

// shortcut: a simple stand-in for the C# LaneLayout and TimeGridLayout; step 2 ports those with their golden files
// and this module goes.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub lane: i32,
    pub lanes: i32,
}

/// Lanes for one day's events, given as (start, end) minutes, returned in the same order. Events that overlap,
/// directly or through others, share the width of the day; each takes the first lane free when it starts.
pub fn place(spans: &[(i32, i32)]) -> Vec<Placement> {
    let mut order: Vec<usize> = (0..spans.len()).collect();
    order.sort_by_key(|&i| (spans[i].0, -spans[i].1));

    let mut placements = vec![Placement { lane: 0, lanes: 1 }; spans.len()];
    let mut group: Vec<usize> = Vec::new();
    let mut lane_ends: Vec<i32> = Vec::new();
    let mut group_end = i32::MIN;

    for i in order {
        let (start, end) = spans[i];
        if start >= group_end {
            close_group(&mut placements, &group, lane_ends.len());
            group.clear();
            lane_ends.clear();
        }
        let lane = match lane_ends.iter().position(|&lane_end| lane_end <= start) {
            Some(free) => {
                lane_ends[free] = end;
                free
            }
            None => {
                lane_ends.push(end);
                lane_ends.len() - 1
            }
        };
        placements[i].lane = i32::try_from(lane).unwrap_or(i32::MAX);
        group.push(i);
        group_end = group_end.max(end);
    }
    close_group(&mut placements, &group, lane_ends.len());
    placements
}

fn close_group(placements: &mut [Placement], group: &[usize], lanes: usize) {
    let lanes = i32::try_from(lanes).unwrap_or(i32::MAX);
    for &i in group {
        placements[i].lanes = lanes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lanes(spans: &[(i32, i32)]) -> Vec<(i32, i32)> {
        place(spans).iter().map(|p| (p.lane, p.lanes)).collect()
    }

    #[test]
    fn separate_events_take_the_whole_width() {
        assert_eq!(lanes(&[(60, 120), (120, 180)]), [(0, 1), (0, 1)]);
    }

    #[test]
    fn clashing_events_sit_side_by_side() {
        assert_eq!(lanes(&[(780, 840), (810, 855)]), [(0, 2), (1, 2)]);
    }

    #[test]
    fn a_later_event_reuses_a_free_lane_and_keeps_the_group_width() {
        // A long event, one beside it, then one that fits under the second.
        assert_eq!(
            lanes(&[(600, 720), (600, 630), (640, 700)]),
            [(0, 2), (1, 2), (1, 2)]
        );
    }

    #[test]
    fn order_of_the_input_is_kept() {
        assert_eq!(lanes(&[(810, 855), (780, 840)]), [(1, 2), (0, 2)]);
    }
}
