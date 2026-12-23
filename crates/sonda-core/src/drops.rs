//! A drop at full throttle: the engine gives less part way through a pull although
//! the pedal stays down and the engine speed does not fall.
//!
//! A deviation compares what the engine gave with what it was asked for. A drop
//! needs no asked value: it compares a value with itself a moment earlier, so it
//! also shows where the engine computer itself asks for less.
//!
//! The limits are Sonda's own, not BMW's. They come from two recordings of one car,
//! where a value at full throttle wanders by up to about a tenth by itself.

use crate::pulls::Pull;

/// A value has dropped when it is lower by at least this share.
pub const DROP_SHARE: f64 = 0.10;
/// What is compared: the median of this many seconds before a moment with the
/// median of as many after it. A fall shorter than this is not a drop.
pub const DROP_WINDOW_S: f64 = 2.0;
/// A median of fewer readings than this says too little to compare.
const WINDOW_READINGS: usize = 3;
/// A drop is at least this many of the watched values falling at the same moment.
pub const DROP_TOGETHER: usize = 2;
/// Engine speed lower by more than this share after the moment is a gear change,
/// where the values fall for a reason of their own.
const SPEED_FALL_SHARE: f64 = 0.05;
/// Falls whose depths differ by less than this are one fall seen from two moments.
const DEPTH_SAME: f64 = 1e-9;

/// Readings of one value through a recording: seconds and the value.
pub type Series = [(f64, f64)];

/// One value across a drop: its median before the moment and after it.
#[derive(Clone, Debug, PartialEq)]
pub struct Fall {
    pub id: &'static str,
    pub before: f64,
    pub after: f64,
}

impl Fall {
    /// How much lower the value is after the moment, as a share of what it was.
    pub fn share(&self) -> f64 {
        1.0 - self.after / self.before
    }
}

/// What the check says of one pull.
#[derive(Clone, Debug, PartialEq)]
pub enum Checked {
    /// The second of the drop, the values that fell together at it, and the watched
    /// values that `held` there: compared too, and not lower by the limit.
    Drop {
        at: f64,
        falls: Vec<Fall>,
        held: Vec<Fall>,
    },
    /// Nothing fell.
    Steady,
    /// Nothing could be compared, and why.
    Unchecked(Why),
}

/// Why a pull was not checked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// The pull is shorter than the two windows.
    Short,
    /// The recording lacks engine speed or has fewer than `DROP_TOGETHER` of the
    /// watched values.
    Missing,
    /// The values are there, but read too seldom to fill a window anywhere.
    Sparse,
}

impl Why {
    pub fn id(self) -> &'static str {
        match self {
            Why::Short => "short",
            Why::Missing => "missing",
            Why::Sparse => "sparse",
        }
    }
}

/// The median of the readings from `from` up to `to`, if there are enough of them.
fn median(series: &Series, from: f64, to: f64) -> Option<f64> {
    let within = |(t, _): &&(f64, f64)| *t >= from && *t < to;
    let mut values: Vec<f64> = series.iter().filter(within).map(|(_, v)| *v).collect();
    if values.len() < WINDOW_READINGS {
        return None;
    }
    values.sort_by(f64::total_cmp);
    Some(values[values.len() / 2])
}

/// The medians of a value before and after the second `at`.
fn across(series: &Series, at: f64) -> Option<(f64, f64)> {
    let before = median(series, at - DROP_WINDOW_S, at)?;
    let after = median(series, at, at + DROP_WINDOW_S)?;
    Some((before, after))
}

/// The value's fall at `at`, if it is a drop.
fn fall(id: &'static str, series: &Series, at: f64) -> Option<Fall> {
    let (before, after) = across(series, at)?;
    let fall = Fall { id, before, after };
    // said of the values themselves, so that a fall of just the limit counts
    (before > 0.0 && after <= before * (1.0 - DROP_SHARE)).then_some(fall)
}

/// Whether the engine speed between two readings next to each other falls as it
/// does in a gear change, anywhere in the two windows around `at`. Medians alone
/// miss a change in a gear where the speed climbs fast.
fn shifts(speed: &Series, at: f64) -> bool {
    let around = |(t, _): &&(f64, f64)| *t >= at - DROP_WINDOW_S && *t < at + DROP_WINDOW_S;
    let near: Vec<f64> = speed.iter().filter(around).map(|(_, v)| *v).collect();
    near.windows(2)
        .any(|pair| pair[1] < pair[0] * (1.0 - SPEED_FALL_SHARE))
}

/// Whether the engine speed is known around `at` and does not fall there.
fn speed_holds(speed: &Series, at: f64) -> bool {
    let steady = |(before, after): (f64, f64)| after >= before * (1.0 - SPEED_FALL_SHARE);
    across(speed, at).is_some_and(steady) && !shifts(speed, at)
}

/// Whether there is enough around `at` to compare: engine speed and enough of the
/// watched values on both sides.
fn comparable(watched: &[(&'static str, &Series)], speed: &Series, at: f64) -> bool {
    let read = |(_, series): &&(&'static str, &Series)| across(series, at).is_some();
    across(speed, at).is_some() && watched.iter().filter(read).count() >= DROP_TOGETHER
}

/// The values that drop together at `at`, if enough of them do.
fn falls_at(watched: &[(&'static str, &Series)], speed: &Series, at: f64) -> Option<Vec<Fall>> {
    if !speed_holds(speed, at) {
        return None;
    }
    let falls: Vec<Fall> = watched
        .iter()
        .filter_map(|(id, series)| fall(id, series, at))
        .collect();
    (falls.len() >= DROP_TOGETHER).then_some(falls)
}

/// Looks for a drop within `pull`. `watched` holds the values that tell of the
/// engine's output, each with its name, and `speed` the engine speed. Of several
/// moments the one with the deepest fall is reported. A fall reads equally deep
/// from the moments around it, so of equals the middle one is taken.
pub fn check(pull: &Pull, watched: &[(&'static str, &Series)], speed: &Series) -> Checked {
    let (first, last) = (pull.from + DROP_WINDOW_S, pull.to - DROP_WINDOW_S);
    if last < first {
        return Checked::Unchecked(Why::Short);
    }
    let known = watched.iter().filter(|(_, series)| !series.is_empty());
    if speed.is_empty() || known.count() < DROP_TOGETHER {
        return Checked::Unchecked(Why::Missing);
    }
    let within = |t: &f64| *t >= first && *t <= last;
    let moments: Vec<f64> = speed.iter().map(|(t, _)| *t).filter(within).collect();
    if !moments.iter().any(|at| comparable(watched, speed, *at)) {
        return Checked::Unchecked(Why::Sparse);
    }
    let depth = |falls: &[Fall]| falls.iter().map(Fall::share).sum::<f64>();
    let mut found: Vec<(f64, Vec<Fall>)> = moments
        .iter()
        .filter_map(|at| Some((*at, falls_at(watched, speed, *at)?)))
        .collect();
    let deepest = found
        .iter()
        .map(|(_, falls)| depth(falls))
        .fold(0.0, f64::max);
    found.retain(|(_, falls)| depth(falls) >= deepest - DEPTH_SAME);
    if found.is_empty() {
        return Checked::Steady;
    }
    let (at, falls) = found.swap_remove(found.len() / 2);
    let fell = |id: &str| falls.iter().any(|fall| fall.id == id);
    let level = |(id, series): &(&'static str, &Series)| {
        let (before, after) = across(series, at)?;
        Some(Fall { id, before, after })
    };
    let held = watched
        .iter()
        .filter(|(id, _)| !fell(id))
        .filter_map(level)
        .collect();
    Checked::Drop { at, falls, held }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reading every quarter of a second from 0 to 12 s: `high` until `falls_at`,
    /// `low` from then on.
    fn step(high: f64, low: f64, falls_at: f64) -> Vec<(f64, f64)> {
        (0..=48)
            .map(|i| f64::from(i) * 0.25)
            .map(|t| (t, if t < falls_at { high } else { low }))
            .collect()
    }

    const PULL: Pull = Pull {
        from: 1.0,
        to: 11.0,
    };

    fn checked(rail: &Series, boost: &Series, speed: &Series) -> Checked {
        check(&PULL, &[("rail", rail), ("boost", boost)], speed)
    }

    #[test]
    fn two_values_falling_together_at_a_steady_engine_speed_are_a_drop() {
        let (rail, boost) = (step(2460.0, 1940.0, 4.0), step(265.0, 225.0, 4.0));
        let speed = step(3500.0, 3500.0, 0.0);
        let Checked::Drop { at, falls, held } = checked(&rail, &boost, &speed) else {
            panic!("no drop");
        };
        assert!(held.is_empty());
        // a third value that stays where it was is told as held
        let air = step(166.0, 160.0, 4.0);
        let three: [(&'static str, &Series); 3] =
            [("rail", &rail), ("boost", &boost), ("maf", &air)];
        let Checked::Drop { held, .. } = check(&PULL, &three, &speed) else {
            panic!("no drop");
        };
        assert_eq!(
            held,
            [Fall {
                id: "maf",
                before: 166.0,
                after: 160.0
            }]
        );
        // readings are a quarter of a second apart
        assert!((at - 4.0).abs() <= 0.25);
        assert_eq!(falls[0].id, "rail");
        assert!((falls[0].share() - (1.0 - 1940.0 / 2460.0)).abs() < 1e-9);
        assert_eq!(
            falls[1],
            Fall {
                id: "boost",
                before: 265.0,
                after: 225.0
            }
        );
    }

    #[test]
    fn a_fall_under_a_tenth_or_of_one_value_alone_is_not_a_drop() {
        let speed = step(3500.0, 3500.0, 0.0);
        let steady = step(265.0, 265.0, 0.0);
        let rail = step(2460.0, 1940.0, 4.0);
        assert_eq!(checked(&rail, &steady, &speed), Checked::Steady);
        // 9 percent is under the limit, 10 is at it
        let (under, at) = (step(100.0, 91.0, 4.0), step(100.0, 90.0, 4.0));
        assert_eq!(checked(&rail, &under, &speed), Checked::Steady);
        assert!(matches!(checked(&rail, &at, &speed), Checked::Drop { .. }));
        // a rise is no drop
        let rise = step(1940.0, 2460.0, 4.0);
        assert_eq!(checked(&rise, &rise, &speed), Checked::Steady);
    }

    #[test]
    fn a_fall_at_a_gear_change_or_a_short_dip_is_not_a_drop() {
        let (rail, boost) = (step(2460.0, 1940.0, 4.0), step(265.0, 225.0, 4.0));
        let shift = step(4100.0, 3000.0, 4.0);
        assert_eq!(checked(&rail, &boost, &shift), Checked::Steady);
        // engine speed lower by 4 percent is not a gear change, by 6 it is
        let (slight, more) = (step(4000.0, 3840.0, 4.0), step(4000.0, 3760.0, 4.0));
        assert!(matches!(
            checked(&rail, &boost, &slight),
            Checked::Drop { .. }
        ));
        assert_eq!(checked(&rail, &boost, &more), Checked::Steady);
        // in a gear where the speed climbs fast the medians hide the change
        let climbing: Vec<(f64, f64)> = (0..=48)
            .map(|i| f64::from(i) * 0.25)
            .map(|t| (t, 3000.0 + 400.0 * t - if t < 4.0 { 0.0 } else { 1000.0 }))
            .collect();
        assert_eq!(checked(&rail, &boost, &climbing), Checked::Steady);
        // half a second low and back up again
        let speed = step(3500.0, 3500.0, 0.0);
        let dip = |high: f64, low: f64| -> Vec<(f64, f64)> {
            let low_at = |t: f64| (4.0..4.5).contains(&t);
            let reading = |t: f64| (t, if low_at(t) { low } else { high });
            (0..=48).map(|i| reading(f64::from(i) * 0.25)).collect()
        };
        assert_eq!(
            checked(&dip(2460.0, 1940.0), &dip(265.0, 225.0), &speed),
            Checked::Steady
        );
    }

    #[test]
    fn a_pull_that_cannot_be_judged_says_so() {
        let (rail, boost) = (step(2460.0, 1940.0, 4.0), step(265.0, 225.0, 4.0));
        let speed = step(3500.0, 3500.0, 0.0);
        let short = Pull { from: 2.0, to: 5.9 };
        let both: [(&'static str, &Series); 2] = [("rail", &rail), ("boost", &boost)];
        assert_eq!(check(&short, &both, &speed), Checked::Unchecked(Why::Short));
        // the report names each reason by a word of its own
        let ids = [Why::Short, Why::Missing, Why::Sparse].map(Why::id);
        assert_eq!(ids, ["short", "missing", "sparse"]);
        // four seconds is just long enough
        let enough = Pull { from: 2.0, to: 6.0 };
        assert!(matches!(
            check(&enough, &both, &speed),
            Checked::Drop { .. }
        ));
        assert_eq!(check(&PULL, &both, &[]), Checked::Unchecked(Why::Missing));
        // read once a second a value has two readings in a window: too few to tell
        let sparse = |series: &Series| -> Vec<(f64, f64)> {
            let whole = |(t, _): &&(f64, f64)| t.fract() == 0.0;
            series.iter().filter(whole).copied().collect()
        };
        let (thin_rail, thin_boost) = (sparse(&rail), sparse(&boost));
        assert_eq!(
            checked(&thin_rail, &thin_boost, &speed),
            Checked::Unchecked(Why::Sparse)
        );
        // one value read often enough is still one too few
        assert_eq!(
            checked(&rail, &thin_boost, &speed),
            Checked::Unchecked(Why::Sparse)
        );
        let one: [(&'static str, &Series); 2] = [("rail", &rail), ("boost", &[])];
        assert_eq!(check(&PULL, &one, &speed), Checked::Unchecked(Why::Missing));
    }

    #[test]
    fn of_several_moments_the_deepest_is_told_and_of_equals_the_middle_one() {
        let speed = step(3500.0, 3500.0, 0.0);
        // a first fall of a tenth and a deeper one later
        let twice = |high: f64, mid: f64, low: f64| -> Vec<(f64, f64)> {
            let value = |t: f64| {
                if t < 3.5 {
                    high
                } else if t < 7.5 {
                    mid
                } else {
                    low
                }
            };
            (0..=48)
                .map(|i| f64::from(i) * 0.25)
                .map(|t| (t, value(t)))
                .collect()
        };
        let found = checked(
            &twice(2400.0, 2100.0, 1500.0),
            &twice(260.0, 230.0, 170.0),
            &speed,
        );
        let Checked::Drop { at, falls, .. } = found else {
            panic!("no drop");
        };
        assert!((at - 7.5).abs() <= 0.25);
        assert!((falls[0].after - 1500.0).abs() < f64::EPSILON);
    }
}
