//! Finding the pulls of a recording: the stretches driven at full throttle.
//!
//! The limits are Sonda's own, not BMW's. They are in one place so that they can be
//! tuned against real recordings.

/// The pedal counts as fully pressed from this share of the highest reading in the
/// recording. A floored pedal does not read 100 percent on every car: the one car
/// tried reads 91.
pub const PULL_PEDAL_SHARE: f64 = 0.9;
/// A recording whose highest pedal reading is under this, in percent, was never at
/// full throttle and has no pulls.
pub const PULL_PEDAL_FLOOR_PCT: f64 = 70.0;
/// A pull lasts at least this long, in seconds.
pub const PULL_MIN_S: f64 = 2.0;
/// The pedal let go for less than this, as in a gear change, does not end a pull.
pub const PULL_BREAK_S: f64 = 0.5;
/// The pedal is asked less often than engine speed; a reading holds this long. Pedal
/// rows further apart than this are not one pull: nothing is known between them.
pub(crate) const PEDAL_HOLD_S: f64 = 2.0;

/// A stretch at full throttle: the seconds of its first and its last row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pull {
    pub from: f64,
    pub to: f64,
}

// A run of full throttle that may still go on.
struct Run {
    from: f64,
    /// The last row at full throttle.
    to: f64,
    /// The first row under the limit since then, if the pedal is let go now.
    lifted: Option<f64>,
    /// The last row of any kind.
    seen: f64,
}

impl Run {
    // Whether the row at `at` comes too late to belong to this run: after a hole
    // in the rows, or after the pedal was let go for longer than a gear change.
    fn over_by(&self, at: f64) -> bool {
        at - self.seen > PEDAL_HOLD_S
            || self
                .lifted
                .is_some_and(|lifted| at - lifted >= PULL_BREAK_S)
    }

    // The run as a pull, when the pedal was held long enough: until the first row
    // under the limit, or until the last row there is.
    fn pull(&self) -> Option<Pull> {
        let held = self.lifted.unwrap_or(self.to) - self.from;
        (held >= PULL_MIN_S).then_some(Pull {
            from: self.from,
            to: self.to,
        })
    }
}

/// The pulls in `pedal`, the rows that have a pedal value as (seconds, percent) in
/// the order of the recording. A pull at the end of the recording ends with it.
pub fn find(pedal: &[(f64, f64)]) -> Vec<Pull> {
    let mut found = Vec::new();
    let most = pedal.iter().map(|row| row.1).fold(f64::MIN, f64::max);
    if most < PULL_PEDAL_FLOOR_PCT {
        return found;
    }
    let limit = most * PULL_PEDAL_SHARE;
    let mut open: Option<Run> = None;
    for &(at, pct) in pedal {
        if open.as_ref().is_some_and(|run| run.over_by(at)) {
            found.extend(open.take().and_then(|run| run.pull()));
        }
        let full = pct >= limit;
        match open.as_mut() {
            Some(run) if full => (run.to, run.lifted, run.seen) = (at, None, at),
            Some(run) => (run.lifted, run.seen) = (run.lifted.or(Some(at)), at),
            None if full => {
                open = Some(Run {
                    from: at,
                    to: at,
                    lifted: None,
                    seen: at,
                })
            }
            None => {}
        }
    }
    found.extend(open.and_then(|run| run.pull()));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    // Rows every 0.2 s from zero, the pedal as `at` gives it.
    fn rows(seconds: f64, at: impl Fn(f64) -> f64) -> Vec<(f64, f64)> {
        let count = (seconds / 0.2).round() as u32;
        (0..=count)
            .map(|i| f64::from(i) * 0.2)
            .map(|t| (t, at(t)))
            .collect()
    }

    fn spans(pedal: &[(f64, f64)]) -> Vec<(f64, f64)> {
        let tenth = |v: f64| (v * 10.0).round() / 10.0;
        find(pedal)
            .iter()
            .map(|p| (tenth(p.from), tenth(p.to)))
            .collect()
    }

    #[test]
    fn a_recording_without_a_pull_has_none() {
        assert_eq!(find(&[]), []);
        // never pressed fully, and pressed fully for too short a time
        assert_eq!(spans(&rows(20.0, |_| 40.0)), []);
        // full on the rows from 5.0 to 6.6 and let go on the one at 6.8: 1.8 s
        let brief = |t: f64| if (4.9..6.7).contains(&t) { 95.0 } else { 20.0 };
        assert_eq!(spans(&rows(20.0, brief)), []);
    }

    #[test]
    fn full_throttle_is_measured_against_the_furthest_the_pedal_went() {
        // a car whose floored pedal reads 78: 72 is over nine tenths of it, 69 is not
        let floored = |pct: f64| {
            rows(
                10.0,
                move |t| if (2.0..6.0).contains(&t) { pct } else { 78.0 },
            )
        };
        let held = |t: f64| if (2.0..6.0).contains(&t) { 78.0 } else { 20.0 };
        assert_eq!(spans(&rows(10.0, held)), [(2.0, 5.8)]);
        assert_eq!(spans(&floored(72.0)), [(0.0, 10.0)]);
        assert_eq!(spans(&floored(69.0)), [(0.0, 1.8), (6.0, 10.0)]);
        // a pedal that never passes 40 percent was not at full throttle at all
        assert!(find(&rows(30.0, |t| if t > 5.0 { 40.0 } else { 10.0 })).is_empty());
        assert!(find(&rows(30.0, |_| 69.9)).is_empty());
        assert_eq!(spans(&rows(30.0, |_| 70.0)).len(), 1);
    }

    #[test]
    fn one_pull_runs_from_its_first_full_row_to_its_last() {
        let pedal = |t: f64| if (5.0..=9.0).contains(&t) { 91.0 } else { 20.0 };
        assert_eq!(spans(&rows(20.0, pedal)), [(5.0, 9.0)]);
        // exactly at the limit is full, just under it is not
        // (nine tenths of the highest reading, 100)
        let top = |t: f64, low: f64| if t > 19.0 { 100.0 } else { low };
        let edge = |t: f64| {
            if (5.0..=9.0).contains(&t) {
                90.0
            } else {
                top(t, 89.9)
            }
        };
        assert_eq!(spans(&rows(20.0, edge)), [(5.0, 9.0)]);
        // held from the row at 5.0 until the one at 7.0 is under the limit: 2 s
        let short = |t: f64| if (4.9..6.9).contains(&t) { 95.0 } else { 0.0 };
        assert_eq!(spans(&rows(20.0, short)), [(5.0, 6.8)]);
    }

    #[test]
    fn a_gear_change_does_not_part_a_pull_and_a_longer_lift_does() {
        // let go on the rows at 8.0 and 8.2, full again at 8.4: 0.4 s
        let shift = |t: f64| if (7.9..8.3).contains(&t) { 30.0 } else { 95.0 };
        let pressed = |at: &dyn Fn(f64) -> f64, t: f64| {
            if (5.0..=12.0).contains(&t) {
                at(t)
            } else {
                10.0
            }
        };
        assert_eq!(spans(&rows(20.0, |t| pressed(&shift, t))), [(5.0, 12.0)]);
        // let go from 8.0 and full again at 8.6: 0.6 s, so two pulls
        let lift = |t: f64| if (7.9..8.5).contains(&t) { 30.0 } else { 95.0 };
        assert_eq!(
            spans(&rows(20.0, |t| pressed(&lift, t))),
            [(5.0, 7.8), (8.6, 12.0)]
        );
        // rows that do not fall on a grid: the lift is measured, not the rows around it
        let tail = [(8.02, 30.0), (8.38, 95.0), (8.6, 95.0), (9.0, 95.0)];
        let uneven: Vec<(f64, f64)> = rows(2.8, |_| 95.0)
            .into_iter()
            .map(|(t, pct)| (t + 5.0, pct))
            .chain(tail)
            .collect();
        assert_eq!(spans(&uneven), [(5.0, 9.0)]);
    }

    #[test]
    fn rows_far_apart_are_one_pull_while_none_between_them_is_under_the_limit() {
        let slow: Vec<(f64, f64)> = (0..10).map(|i| (f64::from(i) * 0.8, 95.0)).collect();
        assert_eq!(spans(&slow), [(0.0, 7.2)]);
        let mut parted = slow.clone();
        parted[4].1 = 20.0;
        assert_eq!(spans(&parted), [(0.0, 2.4), (4.0, 7.2)]);
    }

    #[test]
    fn a_pedal_read_only_now_and_then_still_gives_its_pull() {
        // the pedal cell is filled every two seconds, floored for ten
        let sparse: Vec<(f64, f64)> = (0..10)
            .map(|i| f64::from(i) * 2.0)
            .map(|t| {
                (
                    t,
                    if (4.0..=14.0).contains(&t) {
                        95.0
                    } else {
                        20.0
                    },
                )
            })
            .collect();
        assert_eq!(spans(&sparse), [(4.0, 14.0)]);
    }

    #[test]
    fn a_hole_in_the_rows_ends_a_pull() {
        // full before the connection is lost and full again when it is back
        let mut pedal = rows(6.0, |_| 95.0);
        pedal.extend(
            rows(4.0, |_| 95.0)
                .into_iter()
                .map(|(t, pct)| (t + 30.0, pct)),
        );
        assert_eq!(spans(&pedal), [(0.0, 6.0), (30.0, 34.0)]);
    }

    #[test]
    fn a_pull_at_the_very_end_of_the_recording_ends_with_it() {
        let pedal = |t: f64| if t >= 16.0 { 95.0 } else { 20.0 };
        assert_eq!(spans(&rows(20.0, pedal)), [(16.0, 20.0)]);
    }
}
