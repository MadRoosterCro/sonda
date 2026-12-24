//! How long the car took to gain speed, from a recording: the best time through
//! each of a few usual ranges, such as 80 to 120 km/h.
//!
//! The car gives road speed in whole km/h a few times a second, so the moment a
//! speed was passed is placed between two rows in proportion, and a time is good to
//! a few tenths of a second. Nothing says the pedal was down: it is the best the
//! recording holds, not what the car can do.

use serde_json::{json, Value};

use crate::drops::Series;

/// The ranges that are timed, in km/h: from standstill, in-gear and at speed.
const RANGES: [(f64, f64); 3] = [(0.0, 100.0), (80.0, 120.0), (100.0, 200.0)];
/// Rows further apart than this, in seconds, are a gap the car was not seen in.
const MAX_GAP_S: f64 = 1.0;
/// A car that is gaining speed loses no more than this, in km/h, in a gear change,
/// and is back at its highest speed within this many seconds.
const DIP_KMH: f64 = 2.0;
const STALL_S: f64 = 3.0;

/// One timed run: the range, the seconds it took and when in the recording it began.
#[derive(Debug, PartialEq)]
pub struct Timed {
    pub from: f64,
    pub to: f64,
    pub seconds: f64,
    pub at: f64,
    /// The first row past the start. From standstill the clock starts a row
    /// before it, when nothing had been asked of the car yet.
    pub moving: f64,
}

/// When `level` was passed between two rows, in proportion to their speeds.
fn passed(before: (f64, f64), after: (f64, f64), level: f64) -> f64 {
    let share = (level - before.1) / (after.1 - before.1);
    before.0 + share * (after.0 - before.0)
}

/// A run that has left its start and not reached its end yet.
struct Open {
    at: f64,
    moving: f64,
    peak: (f64, f64),
}

impl Open {
    /// Whether the car is still gaining speed at this row: it has not fallen back
    /// from its highest speed by more than a gear change costs, nor stayed under
    /// that speed for longer than one takes.
    fn goes_on(&mut self, row: (f64, f64)) -> bool {
        if row.1 > self.peak.1 {
            self.peak = row;
        }
        self.peak.1 - row.1 <= DIP_KMH && row.0 - self.peak.0 <= STALL_S
    }
}

/// Every whole run through one range that the recording holds. A run begins when
/// the speed leaves `from` upwards for the last time before `to` is reached. A gap
/// in the rows ends it, and so does the car no longer gaining speed.
fn runs(speed: &Series, from: f64, to: f64) -> Vec<Timed> {
    let mut open: Option<Open> = None;
    let mut found = Vec::new();
    for pair in speed.windows(2) {
        let (before, after) = (pair[0], pair[1]);
        let step = after.0 - before.0;
        // time that stands still or runs back is a break in the recording too
        if step <= 0.0 || step > MAX_GAP_S {
            open = None;
            continue;
        }
        if before.1 <= from && after.1 > from {
            let at = passed(before, after, from);
            let (moving, peak) = (after.0, after);
            open = Some(Open { at, moving, peak });
        }
        open = open.and_then(|mut run| run.goes_on(after).then_some(run));
        // the first row at the end of the range closes the run that was open
        let closed = if after.1 >= to { open.take() } else { None };
        if let Some(Open { at, moving, .. }) = closed {
            let seconds = passed(before, after, to) - at;
            found.push(Timed {
                from,
                to,
                seconds,
                at,
                moving,
            });
        }
    }
    found
}

/// The best time through each usual range the recording holds. A run that
/// `counts`, such as one with the pedal down throughout, goes before any that does
/// not, however quick; among equals the quicker one is kept. With each run comes
/// whether it counts.
pub fn find(speed: &Series, counts: impl Fn(&Timed) -> bool) -> Vec<(Timed, bool)> {
    let best = |(from, to): &(f64, f64)| {
        let ranked = runs(speed, *from, *to)
            .into_iter()
            .map(|run| (counts(&run), run));
        let better = |a: &(bool, Timed), b: &(bool, Timed)| {
            b.0.cmp(&a.0).then(a.1.seconds.total_cmp(&b.1.seconds))
        };
        ranked.min_by(better).map(|(counted, run)| (run, counted))
    };
    RANGES.iter().filter_map(best).collect()
}

/// Every usual range as the analysis gives it, in their order: with its run, where
/// `pull` says whether it counts, or with nothing but its ends when the recording
/// holds no run through it.
pub fn json(timed: &[(Timed, bool)]) -> Value {
    let round = |value: f64| (value * 100.0).round() / 100.0;
    let one = |(from, to): &(f64, f64)| {
        let ran = timed
            .iter()
            .find(|(run, _)| (run.from, run.to) == (*from, *to));
        let seconds = ran.map(|(run, _)| round(run.seconds));
        let (at, pull) = (
            ran.map(|(run, _)| round(run.at)),
            ran.map(|(_, counted)| *counted),
        );
        json!({ "from": from, "to": to, "seconds": seconds, "at": at, "pull": pull })
    };
    RANGES.iter().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The best runs when every run counts.
    fn all(speed: &Series) -> Vec<Timed> {
        let found = find(speed, |_| true);
        found.into_iter().map(|(run, _)| run).collect()
    }

    /// Rows every quarter second: the speed at each one.
    fn rows(speeds: &[f64]) -> Vec<(f64, f64)> {
        let row = |(i, speed): (usize, &f64)| (i as f64 * 0.25, *speed);
        speeds.iter().enumerate().map(row).collect()
    }

    #[test]
    fn a_range_is_timed_between_the_moments_its_ends_were_passed() {
        // 78 -> 82 passes 80 halfway between rows 1 and 2; 118 -> 122 passes 120 likewise
        let speed = rows(&[70.0, 78.0, 82.0, 100.0, 118.0, 122.0, 130.0]);
        let timed = all(&speed);
        assert_eq!(timed.len(), 1);
        assert_eq!((timed[0].from, timed[0].to), (80.0, 120.0));
        assert!((timed[0].at - 0.375).abs() < 1e-9);
        assert!((timed[0].seconds - 0.75).abs() < 1e-9);
        let said = json(&find(&speed, |_| false));
        let run = json!({
            "from": 80.0, "to": 120.0, "seconds": 0.75, "at": 0.38, "pull": false,
        });
        let none = |from: f64, to: f64| {
            let gone = Value::Null;
            json!({ "from": from, "to": to, "seconds": gone, "at": gone, "pull": gone })
        };
        // every range is told, in its order, the ones without a run too
        assert_eq!(said, json!([none(0.0, 100.0), run, none(100.0, 200.0)]));
    }

    #[test]
    fn from_standstill_the_clock_starts_at_the_last_row_standing() {
        let speed = rows(&[0.0, 0.0, 10.0, 60.0, 100.0]);
        let timed = all(&speed);
        let (from, to, seconds, at, moving) = (0.0, 100.0, 0.75, 0.25, 0.5);
        assert_eq!(
            timed[0],
            Timed {
                from,
                to,
                seconds,
                at,
                moving
            }
        );
    }

    #[test]
    fn the_best_of_several_runs_is_kept_and_a_run_begins_where_it_last_left_its_start() {
        // slow run, back under 80, then a quick one that dips to 80 once more first
        let slow = [70.0, 85.0, 90.0, 95.0, 100.0, 110.0, 125.0];
        let quick = [70.0, 90.0, 80.0, 100.0, 125.0];
        let speed = rows(&[&slow[..], &quick[..]].concat());
        let timed = all(&speed);
        assert_eq!(timed.len(), 1);
        // the quick run counts from the row at 80, not from its first pass
        assert!((timed[0].at - 2.25).abs() < 1e-9, "{:?}", timed[0]);
        assert!((timed[0].seconds - 0.45).abs() < 1e-9, "{:?}", timed[0]);
        // a run that counts goes before a quicker one that does not
        let early = |run: &Timed| run.at < 1.0;
        let chosen = find(&speed, early);
        assert_eq!(chosen.len(), 1);
        assert!(chosen[0].1 && chosen[0].0.at < 1.0, "{chosen:?}");
        // when none counts the quickest is given, and said not to count
        let none = find(&speed, |_| false);
        assert!(!none[0].1 && (none[0].0.at - 2.25).abs() < 1e-9, "{none:?}");
    }

    #[test]
    fn a_car_that_stops_gaining_speed_is_not_on_a_run_any_more() {
        // through 80, then back by more than a gear change costs, then on to 120
        assert_eq!(all(&rows(&[70.0, 90.0, 87.0, 100.0, 125.0])), Vec::new());
        assert_eq!(all(&rows(&[70.0, 90.0, 88.0, 100.0, 125.0])).len(), 1);
        // or it holds its speed for longer than a gear change takes
        let cruise = |rows_held: usize| {
            let held = vec![90.0; rows_held];
            all(&rows(&[&[70.0][..], &held[..], &[125.0][..]].concat())).len()
        };
        // the last row held is three seconds after the first, then a quarter more
        assert_eq!((cruise(13), cruise(14)), (1, 0));
    }

    #[test]
    fn time_that_runs_back_or_stands_still_breaks_a_run_like_a_gap_does() {
        let mut joined = rows(&[70.0, 90.0, 100.0, 125.0]);
        joined[2].0 = joined[1].0;
        assert_eq!(all(&joined), Vec::new());
        joined[2].0 = 0.1;
        joined[3].0 = 0.2;
        assert_eq!(all(&joined), Vec::new());
    }

    #[test]
    fn a_run_with_a_gap_in_its_rows_or_without_its_end_is_not_timed() {
        let mut speed = rows(&[70.0, 90.0, 100.0, 125.0]);
        speed[2].0 += 2.0;
        speed[3].0 += 2.0;
        assert_eq!(all(&speed), Vec::new());
        assert_eq!(all(&rows(&[70.0, 90.0, 110.0, 119.0])), Vec::new());
        assert_eq!(all(&rows(&[90.0, 100.0, 125.0])), Vec::new());
        assert_eq!(all(&[]), Vec::new());
    }
}
