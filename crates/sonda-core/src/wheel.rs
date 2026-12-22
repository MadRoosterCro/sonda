//! Estimates the power at the wheels from a recording: how hard the car accelerated,
//! against its mass and the usual resistances. A rough figure, not a dyno run. The
//! slope of the road is not known, and neither is the wind.
//!
//! Road speed comes in whole km/h, too coarse to take an acceleration from. Engine
//! speed is fine-grained, and inside one gear the two keep the same ratio, so speed is
//! taken from engine speed and that ratio.

use serde_json::{json, Value};

use crate::analysis::Table;
use crate::pids::round2;

/// What the user says about the car.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Car {
    /// With driver and load, in kg.
    pub mass_kg: f64,
    /// The engine's factory power in kW, if known.
    pub rated_kw: Option<f64>,
}

impl Car {
    /// Nothing when the mass is missing or either figure is outside what a road car
    /// can be. A power figure that makes no sense is dropped and the mass kept.
    pub fn new(mass_kg: Option<f64>, rated_kw: Option<f64>) -> Option<Car> {
        let mass_kg = mass_kg.filter(|kg| (MASS_KG.0..=MASS_KG.1).contains(kg))?;
        let rated_kw = rated_kw.filter(|kw| (RATED_KW.0..=RATED_KW.1).contains(kw));
        Some(Car { mass_kg, rated_kw })
    }
}

/// The lowest and highest mass and engine power taken from the user.
pub const MASS_KG: (f64, f64) = (500.0, 5000.0);
pub const RATED_KW: (f64, f64) = (20.0, 1000.0);

/// Rotating parts make the car behave as if it were heavier, and more so in a low
/// gear: by this share, plus `INERTIA_GEARED` times the square of how many times the
/// engine turns for one turn of the wheels. A textbook rule of thumb.
const INERTIA_BASE: f64 = 0.04;
const INERTIA_GEARED: f64 = 0.0025;
/// A typical tyre's rolling circumference in metres, to get from km/h to wheel turns.
const TYRE_M: f64 = 2.0;
const AIR_DENSITY: f64 = 1.2;
/// Drag coefficient times frontal area in m2, typical of a mid-size saloon.
const DRAG_AREA: f64 = 0.56;
const ROLLING: f64 = 0.011;
const GRAVITY: f64 = 9.81;
/// The share of engine power that reaches the wheels, as a rough rule.
const WHEEL_SHARE: f64 = 0.86;
/// Acceleration is the slope of speed over this many seconds.
const WINDOW_S: f64 = 1.2;
/// Below this the whole km/h steps blur the gear ratio too much.
const MIN_SPEED_KMH: f64 = 30.0;
/// Speed over engine speed may differ this much between two rows of one gear.
const GEAR_TOLERANCE: f64 = 0.04;
/// Rows further apart than this are not one stretch.
const HOLE_S: f64 = 1.0;
/// A stretch's figure is its highest average held this long.
const BEST_S: f64 = 2.0;
/// The headline is the middle one of this many strongest stretches, so that one pull
/// down a slope does not set it.
const STRONGEST: usize = 3;
const PEDAL: &str = "pedal_d_pct";
/// A pull counts when the pedal is at least this share of the furthest it went in the
/// recording: cars report a floored pedal as anything from about 75 to 100 percent.
const FULL_SHARE: f64 = 0.9;
/// And at least this many percent, so a gentle drive has no full pedal at all.
const FULL_FLOOR: f64 = 60.0;
/// Without a pedal, a pull counts when the car gains at least this many m/s2.
const MIN_GAIN: f64 = 0.5;
/// In a gear the ratio at its start and at its end may differ this much. More means
/// the engine was not driving the wheels: coasting out of gear, or a slipping clutch.
const DRIFT: f64 = 0.015;
/// The pedal is asked less often than engine speed; a reading holds this long.
const PEDAL_HOLD_S: f64 = 2.0;

struct Sample {
    t: f64,
    rpm: f64,
    kmh: f64,
    /// The pedal in percent, if the recording has it and it was read lately.
    pedal: Option<f64>,
}

/// One estimated moment: time, kW, and whether it is part of a pull: the pedal fully
/// down, or on a car without a pedal, speed being gained.
struct Moment {
    t: f64,
    kw: f64,
    pull: bool,
}

/// What counts as a pull in this recording.
#[derive(Clone, Copy)]
enum Pull {
    /// The pedal at or above this many percent.
    Pedal(f64),
    /// No pedal in the recording: gaining speed.
    Gain,
}

impl Pull {
    fn of(table: &Table) -> Pull {
        let Some(column) = table.column(PEDAL) else {
            return Pull::Gain;
        };
        let seen = table
            .rows
            .iter()
            .filter_map(|row| Table::number(row, column));
        let furthest = seen.fold(0.0, f64::max);
        Pull::Pedal((furthest * FULL_SHARE).max(FULL_FLOOR))
    }

    fn holds(self, sample: &Sample, gain: f64) -> bool {
        match self {
            Pull::Pedal(bar) => sample.pedal.is_some_and(|percent| percent >= bar),
            Pull::Gain => gain >= MIN_GAIN,
        }
    }
}

/// Why a recording gives no figure.
enum Missing {
    /// No engine speed or road speed, or never long enough in one gear.
    Stretch,
    /// Rows too far apart to take an acceleration from.
    Slow,
    /// Long enough stretches, but none of them a pull.
    Gentle,
}

impl Missing {
    fn name(&self) -> &'static str {
        match self {
            Missing::Stretch => "stretch",
            Missing::Slow => "slow",
            Missing::Gentle => "gentle",
        }
    }
}

/// The pedal as last read, which may be a few rows back: it is asked less often.
struct Pedal {
    column: Option<usize>,
    seen: Option<(f64, f64)>,
}

impl Pedal {
    fn at(&mut self, row: &[&str], t: f64) -> Option<f64> {
        if let Some(percent) = Table::number(row, self.column?) {
            self.seen = Some((t, percent));
        }
        let fresh = |&(at, _): &(f64, f64)| t - at <= PEDAL_HOLD_S;
        self.seen.filter(fresh).map(|seen| seen.1)
    }
}

fn samples(table: &Table) -> Option<Vec<Sample>> {
    let (rpm, kmh) = (table.column("rpm")?, table.column("speed_kmh")?);
    let mut pedal = Pedal {
        column: table.column(PEDAL),
        seen: None,
    };
    let mut sample = |row: &Vec<&str>| {
        let t = Table::number(row, table.time)?;
        let pedal = pedal.at(row, t);
        let (rpm, kmh) = (Table::number(row, rpm)?, Table::number(row, kmh)?);
        let moving = rpm > 0.0 && kmh >= MIN_SPEED_KMH;
        moving.then_some(Sample { t, rpm, kmh, pedal })
    };
    Some(table.rows.iter().filter_map(&mut sample).collect())
}

/// Whether `next` carries on the gear that began at `first`. Compared with the first
/// row and not the one before, so a slow slide of the ratio cannot pass as one gear.
fn same_gear(first: &Sample, last: &Sample, next: &Sample) -> bool {
    let (x, y) = (first.kmh / first.rpm, next.kmh / next.rpm);
    let step = next.t - last.t;
    step > 0.0 && step < HOLE_S && (x - y).abs() <= GEAR_TOLERANCE * x.max(y)
}

fn gears(samples: &[Sample]) -> Vec<&[Sample]> {
    let mut found = Vec::new();
    let mut start = 0;
    for next in 1..samples.len() {
        if !same_gear(&samples[start], &samples[next - 1], &samples[next]) {
            found.push(&samples[start..next]);
            start = next;
        }
    }
    if start < samples.len() {
        found.push(&samples[start..]);
    }
    found
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied()
}

/// Whether rows come too far apart for the window to hold enough of them.
fn too_slow(samples: &[Sample]) -> bool {
    let steps = samples.windows(2).map(|pair| pair[1].t - pair[0].t);
    median(steps.collect()).is_some_and(|step| step > WINDOW_S / 4.0)
}

fn ratio_of(rows: &[Sample]) -> f64 {
    median(rows.iter().map(|s| s.kmh / s.rpm).collect()).unwrap_or(0.0)
}

/// Whether the engine drove the wheels through the whole stretch: the ratio at its
/// start is the ratio at its end. Whole km/h hide this in a very short stretch.
fn coupled(gear: &[Sample]) -> bool {
    let third = gear.len() / 3;
    if third < 2 {
        return true;
    }
    let (start, end) = (
        ratio_of(&gear[..third]),
        ratio_of(&gear[gear.len() - third..]),
    );
    (start - end).abs() <= DRIFT * start.max(end)
}

/// How much heavier the car behaves in the gear with this km/h per rpm.
fn mass_factor(ratio: f64) -> f64 {
    let wheel_turns_per_kmh = 1000.0 / 60.0 / TYRE_M;
    let turns = 1.0 / (ratio * wheel_turns_per_kmh);
    1.0 + INERTIA_BASE + INERTIA_GEARED * turns * turns
}

/// Speed in m/s at each row of one gear, taken from engine speed.
fn speeds(gear: &[Sample], ratio: f64) -> Vec<(f64, f64)> {
    gear.iter().map(|s| (s.t, s.rpm * ratio / 3.6)).collect()
}

/// Least-squares slope of the points around time `t`, or nothing when they do not
/// reach far enough to both sides. That leaves out the edges of a gear, where engine
/// speed flares during the change.
fn slope(points: &[(f64, f64)], t: f64) -> Option<f64> {
    let reach = WINDOW_S / 4.0;
    if points.len() < 3 || t - points.first()?.0 < reach || points.last()?.0 - t < reach {
        return None;
    }
    let count = points.len() as f64;
    let mean_t = points.iter().map(|p| p.0).sum::<f64>() / count;
    let mean_v = points.iter().map(|p| p.1).sum::<f64>() / count;
    let over: f64 = points.iter().map(|p| (p.0 - mean_t) * (p.1 - mean_v)).sum();
    let under: f64 = points.iter().map(|p| (p.0 - mean_t).powi(2)).sum();
    (under > 0.0).then(|| over / under)
}

/// Power in kW that moves `mass_kg` at `speed` m/s while it gains `gain` m/s2, with
/// the rotating parts counted in through `factor`.
fn wheel_kw(mass_kg: f64, factor: f64, speed: f64, gain: f64) -> f64 {
    let push = mass_kg * factor * gain;
    let air = 0.5 * AIR_DENSITY * DRAG_AREA * speed * speed;
    let roll = ROLLING * mass_kg * GRAVITY;
    (push + air + roll) * speed / 1000.0
}

/// A moment for each row of one gear that has enough rows around it. The window
/// slides along with the rows, so a long stretch costs no more per row than a short one.
fn gear_power(mass_kg: f64, pull: Pull, gear: &[Sample]) -> Vec<Moment> {
    if !coupled(gear) {
        return Vec::new();
    }
    let ratio = ratio_of(gear);
    let factor = mass_factor(ratio);
    let speeds = speeds(gear, ratio);
    let half = WINDOW_S / 2.0;
    let (mut from, mut to) = (0, 0);
    let mut found = Vec::new();
    for (index, &(t, speed)) in speeds.iter().enumerate() {
        while speeds[from].0 < t - half {
            from += 1;
        }
        while to < speeds.len() && speeds[to].0 <= t + half {
            to += 1;
        }
        let Some(gain) = slope(&speeds[from..to], t) else {
            continue;
        };
        // slowing down is the brakes' or the engine's drag, not power: it counts as none
        let kw = wheel_kw(mass_kg, factor, speed, gain).max(0.0);
        let pull = pull.holds(&gear[index], gain);
        found.push(Moment { t, kw, pull });
    }
    found
}

/// The moments from `start` that fit into `BEST_S`, when they fill most of it.
fn window(moments: &[Moment], start: usize) -> Option<&[Moment]> {
    let from = moments[start].t;
    let within = |m: &&Moment| m.t - from <= BEST_S;
    let count = moments[start..].iter().take_while(within).count();
    let run = &moments[start..start + count];
    (run.last()?.t - from >= BEST_S * 0.8).then_some(run)
}

/// The highest average over `BEST_S` that is a pull throughout, inside one gear:
/// `(kW, start time)`.
fn best_of(moments: &[Moment]) -> Option<(f64, f64)> {
    let held = |start: usize| {
        let run = window(moments, start).filter(|run| run.iter().all(|m| m.pull))?;
        Some((
            run.iter().map(|m| m.kw).sum::<f64>() / run.len() as f64,
            run[0].t,
        ))
    };
    let found = (0..moments.len()).filter_map(held);
    found.max_by(|a, b| a.0.total_cmp(&b.0))
}

/// Why there is no headline: no stretch long enough, or none that is a pull.
fn why_none(gears: &[Vec<Moment>]) -> Missing {
    let long = |gear: &Vec<Moment>| (0..gear.len()).any(|at| window(gear, at).is_some());
    if gears.iter().any(long) {
        Missing::Gentle
    } else {
        Missing::Stretch
    }
}

/// The chart, with a break wherever one gear's stretch ends and the next begins, so
/// that no line is drawn across time nothing was estimated for.
fn chart(gears: &[Vec<Moment>]) -> Value {
    let all: Vec<(f64, f64)> = gears.iter().flatten().map(|m| (m.t, m.kw)).collect();
    let mut trace = crate::analysis::power_trace(&all);
    let mut starts = gears.iter().skip(1).map(|gear| gear[0].t).peekable();
    let (mut times, mut values) = (Vec::new(), Vec::new());
    let shown = trace["t"].as_array().into_iter().flatten();
    for (t, value) in shown.zip(trace["actual"].as_array().into_iter().flatten()) {
        let at = t.as_f64().unwrap_or(0.0);
        let mut broken = false;
        while starts.next_if(|start| *start <= at).is_some() {
            broken = true;
        }
        if let (true, Some(before)) = (broken, times.last().and_then(Value::as_f64)) {
            times.push(json!((before + at) / 2.0));
            values.push(Value::Null);
        }
        times.push(t.clone());
        values.push(value.clone());
    }
    trace["t"] = json!(times);
    trace["actual"] = json!(values);
    trace
}

/// The middle one of the strongest stretches and how many were taken.
fn headline(gears: &[Vec<Moment>]) -> (Option<(f64, f64)>, usize) {
    let mut strongest: Vec<(f64, f64)> = gears.iter().filter_map(|g| best_of(g)).collect();
    strongest.sort_by(|a, b| b.0.total_cmp(&a.0));
    strongest.truncate(STRONGEST);
    (strongest.get(strongest.len() / 2).copied(), strongest.len())
}

fn moments(csv: &str, mass_kg: f64) -> Result<Vec<Vec<Moment>>, Missing> {
    let table = Table::parse(csv).map_err(|_| Missing::Stretch)?;
    let samples = samples(&table).ok_or(Missing::Stretch)?;
    if too_slow(&samples) {
        return Err(Missing::Slow);
    }
    let pull = Pull::of(&table);
    let gears = gears(&samples).into_iter();
    let found: Vec<Vec<Moment>> = gears
        .map(|gear| gear_power(mass_kg, pull, gear))
        .filter(|moments| !moments.is_empty())
        .collect();
    if found.is_empty() {
        return Err(Missing::Stretch);
    }
    Ok(found)
}

/// The estimate for a recording. Without a usable stretch `best_kw` is null and
/// `missing` says why: `stretch`, `slow` or `gentle`.
pub fn estimate(csv: &str, car: &Car) -> Value {
    let gears = match moments(csv, car.mass_kg) {
        Ok(gears) => gears,
        Err(missing) => return json!({ "best_kw": null, "missing": missing.name() }),
    };
    let (best, stretches) = headline(&gears);
    let expected = car.rated_kw.map(|kw| kw * WHEEL_SHARE);
    let share = best.zip(expected).map(|(b, e)| round2(b.0 / e));
    json!({
        "trace": chart(&gears),
        "best_kw": best.map(|b| round2(b.0)),
        "best_at_s": best.map(|b| round2(b.1)),
        "best_over_s": BEST_S,
        "missing": best.is_none().then(|| why_none(&gears).name()),
        "stretches": stretches,
        "expected_kw": expected.map(round2),
        "share": share,
        "mass_kg": car.mass_kg,
        "rated_kw": car.rated_kw,
        "drag_area_m2": DRAG_AREA,
        "rolling": ROLLING,
        "wheel_share": WHEEL_SHARE,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten rows a second in one gear, 0.04 km/h per rpm, gaining `gain` m/s2 from
    /// `start` m/s for `seconds`. Road speed is written in whole km/h, as cars give it.
    fn pull(from_t: f64, start: f64, gain: f64, seconds: f64, ratio: f64) -> String {
        let rows = (0..=(seconds * 10.0) as usize).map(|i| {
            let t = i as f64 / 10.0;
            let kmh = (start + gain * t) * 3.6;
            format!("{:.3},{:.1},{:.0}\n", from_t + t, kmh / ratio, kmh)
        });
        rows.collect()
    }

    fn recording(body: &str) -> String {
        format!("t_s,rpm,speed_kmh\n{body}")
    }

    const CAR: Car = Car {
        mass_kg: 1700.0,
        rated_kw: Some(140.0),
    };

    #[test]
    fn a_steady_pull_gives_the_power_the_physics_asks_for() {
        let csv = recording(&pull(0.0, 20.0, 2.0, 8.0, 0.04));
        let found = estimate(&csv, &CAR);
        let (t, kw) = (&found["trace"]["t"], &found["trace"]["actual"]);
        let at = t.as_array().unwrap().iter().position(|v| v == 4.0).unwrap();
        // at 0.04 km/h per rpm the engine turns 3 times per wheel turn: 1.04 + 0.0025 * 9
        // 28 m/s: (1700 * 1.0625 * 2 + 0.5 * 1.2 * 0.56 * 784 + 0.011 * 1700 * 9.81) * 28
        let expected = (3612.5 + 263.424 + 183.447) * 28.0 / 1000.0;
        let got = kw[at].as_f64().unwrap();
        assert!(
            (got - expected).abs() < expected * 0.02,
            "{got} against {expected}"
        );
    }

    #[test]
    fn the_best_figure_is_held_two_seconds_and_set_against_the_engine() {
        let csv = recording(&pull(0.0, 20.0, 2.0, 8.0, 0.04));
        let found = estimate(&csv, &CAR);
        let best = found["best_kw"].as_f64().unwrap();
        // the last two seconds the window can cover run from about 31 to 35 m/s
        assert!(best > 125.0 && best < 145.0, "{best}");
        assert_eq!(found["expected_kw"], 120.4);
        assert_eq!(found["share"], round2(best / 120.4));
        let unknown = Car {
            rated_kw: None,
            ..CAR
        };
        let plain = estimate(&csv, &unknown);
        assert!(plain["share"].is_null() && plain["expected_kw"].is_null());
        assert_eq!(plain["best_kw"], found["best_kw"]);
    }

    #[test]
    fn the_headline_is_the_middle_of_the_three_strongest_stretches() {
        // four pulls in different gears, gaining 1, 3, 2 and 0.5 m/s2
        let pulls = [
            (0.0, 1.0, 0.03),
            (10.0, 3.0, 0.04),
            (20.0, 2.0, 0.05),
            (30.0, 0.5, 0.06),
        ];
        let body: String = pulls
            .iter()
            .map(|p| pull(p.0, 20.0, p.1, 4.0, p.2))
            .collect();
        let found = estimate(&recording(&body), &CAR);
        assert_eq!(found["stretches"], 3);
        // the middle one of 3, 2 and 1 is the pull that gained 2
        assert!(
            (found["best_at_s"].as_f64().unwrap() - 21.5).abs() < 1.5,
            "{found}"
        );
        let two: String = pulls[..2]
            .iter()
            .map(|p| pull(p.0, 20.0, p.1, 4.0, p.2))
            .collect();
        let found = estimate(&recording(&two), &CAR);
        // of two the weaker one counts
        assert!(found["best_at_s"].as_f64().unwrap() < 5.0, "{found}");
    }

    #[test]
    fn a_car_needs_a_believable_mass_and_drops_an_unbelievable_power() {
        assert_eq!(Car::new(Some(1700.0), Some(140.0)), Some(CAR));
        assert_eq!(Car::new(None, Some(140.0)), None);
        assert_eq!(Car::new(Some(499.0), None), None);
        assert_eq!(Car::new(Some(5001.0), None), None);
        assert_eq!(Car::new(Some(f64::NAN), None), None);
        let unknown = Car::new(Some(1700.0), Some(19.0)).unwrap();
        assert_eq!(unknown.rated_kw, None);
        assert_eq!(Car::new(Some(1700.0), Some(1001.0)).unwrap().rated_kw, None);
    }

    #[test]
    fn slowing_down_counts_as_no_power_and_gear_edges_are_left_out() {
        let braking = recording(&pull(0.0, 30.0, -3.0, 4.0, 0.04));
        let found = estimate(&braking, &CAR);
        let kw = found["trace"]["actual"].as_array().unwrap();
        assert!(kw.iter().all(|v| v == 0.0), "{kw:?}");
        let t = found["trace"]["t"].as_array().unwrap();
        let (first, last) = (t[0].as_f64().unwrap(), t[t.len() - 1].as_f64().unwrap());
        // a quarter of the window, 0.3 s, is left out at each end
        assert!(
            (first - 0.3).abs() < 0.11 && (last - 3.7).abs() < 0.11,
            "{first} {last}"
        );
    }

    #[test]
    fn a_gear_change_is_not_read_as_acceleration() {
        // the same road speed carried on in a longer gear: engine speed drops at once
        let low = pull(0.0, 20.0, 0.0, 3.0, 0.04);
        let high = pull(3.1, 20.0, 0.0, 3.0, 0.05);
        let found = estimate(&recording(&(low + &high)), &CAR);
        let kw = found["trace"]["actual"].as_array().unwrap();
        // steady 20 m/s costs only air and rolling: about 6.4 kW, in both gears
        let drawn = kw.iter().filter_map(Value::as_f64);
        assert!(drawn.clone().all(|v| (v - 6.36).abs() < 1.0), "{kw:?}");
        // and the chart breaks between the gears instead of joining them
        assert_eq!(kw.iter().filter(|v| v.is_null()).count(), 1);
        assert_eq!(
            drawn.count() + 1,
            found["trace"]["t"].as_array().unwrap().len()
        );
    }

    #[test]
    fn a_ratio_that_slides_slowly_is_not_one_gear() {
        // steady 72 km/h while engine speed climbs 30 % over two seconds, as when a
        // converter slips: each row differs from the one before by well under 4 %
        let row = |i: u32| {
            let rpm = 1800.0 * (1.0 + 0.3 * f64::from(i) / 20.0);
            format!("{:.1},{rpm:.1},72\n", f64::from(i) / 10.0)
        };
        let rows: String = (0..=20).map(row).collect();
        let found = estimate(&recording(&rows), &CAR);
        let kw = found["trace"]["actual"].as_array().into_iter().flatten();
        // nothing here may look like a pull: steady 20 m/s costs about 6.4 kW
        assert!(kw.filter_map(Value::as_f64).all(|v| v < 20.0), "{found}");
    }

    #[test]
    fn rows_whose_time_runs_backwards_do_not_join_a_stretch() {
        // a pull, then the clock starts again on a steady stretch in the same gear
        let again = pull(0.0, 20.0, 2.0, 3.0, 0.04) + &pull(0.0, 26.0, 0.0, 3.0, 0.04);
        let found = estimate(&recording(&again), &CAR);
        let t = found["trace"]["t"].as_array().unwrap();
        let kw = found["trace"]["actual"].as_array().unwrap();
        let moments = t
            .iter()
            .zip(kw)
            .filter_map(|(t, kw)| t.as_f64().zip(kw.as_f64()));
        let steady = wheel_kw(CAR.mass_kg, 1.0625, 26.0, 0.0);
        // every moment belongs to one of the two, never to a mix of them
        for (at, got) in moments {
            let pulling = wheel_kw(CAR.mass_kg, 1.0625, 20.0 + 2.0 * at, 2.0);
            let near = |kw: f64| (got - kw).abs() < kw * 0.05;
            assert!(near(pulling) || near(steady), "{at}: {got}");
        }
    }

    #[test]
    fn only_pulls_with_the_pedal_down_set_the_headline() {
        // the pedal is read on every fifth row only
        let with_pedal = |body: String, percent: u32| -> String {
            let line = |(i, row): (usize, &str)| match i % 5 {
                0 => format!("{row},{percent}\n"),
                _ => format!("{row},\n"),
            };
            body.lines().enumerate().map(line).collect()
        };
        let head = "t_s,rpm,speed_kmh,pedal_d_pct\n";
        let gentle = with_pedal(pull(0.0, 20.0, 1.0, 5.0, 0.04), 40);
        let found = estimate(&format!("{head}{gentle}"), &CAR);
        assert!(found["best_kw"].is_null(), "{found}");
        assert_eq!(found["missing"], "gentle");
        assert!(!found["trace"]["t"].as_array().unwrap().is_empty());
        let floored = with_pedal(pull(10.0, 20.0, 2.0, 5.0, 0.05), 95);
        let found = estimate(&format!("{head}{gentle}{floored}"), &CAR);
        assert!(found["best_kw"].as_f64().unwrap() > 80.0, "{found}");
        assert!(found["best_at_s"].as_f64().unwrap() >= 10.0);
        assert!(found["missing"].is_null());
        assert_eq!(found["stretches"], 1);
    }

    #[test]
    fn full_pedal_is_judged_against_the_furthest_it_went() {
        let with_pedal = |body: String, percent: u32| -> String {
            body.lines()
                .map(|row| format!("{row},{percent}\n"))
                .collect()
        };
        let head = "t_s,rpm,speed_kmh,pedal_d_pct\n";
        // a car that reports a floored pedal as 80 %
        let floored = with_pedal(pull(0.0, 20.0, 2.0, 5.0, 0.04), 80);
        let found = estimate(&format!("{head}{floored}"), &CAR);
        assert!(found["best_kw"].as_f64().unwrap() > 80.0, "{found}");
        // half of that in the same recording is not a pull: only the first one counts
        let half = with_pedal(pull(10.0, 20.0, 2.0, 5.0, 0.05), 40);
        let found = estimate(&format!("{head}{floored}{half}"), &CAR);
        assert_eq!(found["stretches"], 1);
        // and a drive that never went past 55 % has no full pedal at all
        let mild = with_pedal(pull(0.0, 20.0, 2.0, 5.0, 0.04), 55);
        assert_eq!(
            estimate(&format!("{head}{mild}"), &CAR)["missing"],
            "gentle"
        );
    }

    #[test]
    fn without_a_pedal_only_gaining_speed_is_a_pull() {
        let cruise = estimate(&recording(&pull(0.0, 25.0, 0.0, 5.0, 0.05)), &CAR);
        assert_eq!(cruise["missing"], "gentle");
        let braking = estimate(&recording(&pull(0.0, 30.0, -3.0, 4.0, 0.04)), &CAR);
        assert_eq!(braking["missing"], "gentle");
        let pulling = estimate(&recording(&pull(0.0, 25.0, 1.0, 5.0, 0.05)), &CAR);
        assert!(pulling["best_kw"].as_f64().is_some(), "{pulling}");
    }

    #[test]
    fn stretches_too_short_for_a_figure_are_not_called_gentle() {
        // one second in each of two gears, pulling hard: a chart, but no two seconds
        let short = pull(0.0, 20.0, 2.0, 1.0, 0.04) + &pull(1.1, 22.0, 2.0, 1.0, 0.05);
        let found = estimate(&recording(&short), &CAR);
        assert!(found["best_kw"].is_null(), "{found}");
        assert_eq!(found["missing"], "stretch");
        assert!(!found["trace"]["t"].as_array().unwrap().is_empty());
    }

    #[test]
    fn coasting_with_the_engine_off_the_wheels_is_left_out() {
        // idle at 800 rpm while the car rolls from 100 km/h, losing 1 km/h a second:
        // each row is within the gear tolerance of the first for four seconds
        let row = |i: u32| {
            let t = f64::from(i) / 10.0;
            format!("{t:.1},800.0,{:.0}\n", 100.0 - t)
        };
        let rows: String = (0..=35).map(row).collect();
        let found = estimate(&recording(&rows), &CAR);
        assert_eq!(found["missing"], "stretch");
        assert!(found["trace"].is_null(), "{found}");
    }

    #[test]
    fn a_low_gear_counts_more_of_the_rotating_parts() {
        // 0.04 km/h per rpm is 3 engine turns per wheel turn, 0.012 is 10
        assert!((mass_factor(0.04) - 1.0625).abs() < 1e-9);
        assert!((mass_factor(0.012) - 1.29).abs() < 1e-9);
        let power = |ratio: f64| {
            let found = estimate(&recording(&pull(0.0, 10.0, 3.0, 4.0, ratio)), &CAR);
            found["best_kw"].as_f64().unwrap()
        };
        // the same gain of speed takes more power in the lower gear
        assert!(power(0.012) > power(0.04) * 1.1);
    }

    #[test]
    fn a_long_stretch_in_one_gear_is_worked_out_quickly() {
        // an hour at ten rows a second in one gear
        let csv = recording(&pull(0.0, 25.0, 0.0, 3600.0, 0.05));
        let started = std::time::Instant::now();
        let found = estimate(&csv, &CAR);
        // steady driving is no pull, so there is a chart and no figure
        assert_eq!(found["missing"], "gentle");
        assert!(!found["trace"]["t"].as_array().unwrap().is_empty());
        assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
    }

    #[test]
    fn a_recording_with_nothing_to_go_on_gives_no_estimate() {
        let why = |csv: &str| {
            let found = estimate(csv, &CAR);
            assert!(
                found["best_kw"].is_null() && found["trace"].is_null(),
                "{found}"
            );
            found["missing"].as_str().unwrap().to_string()
        };
        assert_eq!(why("t_s,rpm\n0.0,800\n"), "stretch");
        // standing still, and a stretch too short to take a slope from
        assert_eq!(why(&recording("0.0,800,0\n0.2,800,0\n")), "stretch");
        assert_eq!(why(&recording(&pull(0.0, 20.0, 2.0, 0.3, 0.04))), "stretch");
        assert_eq!(why("not a recording"), "stretch");
        // a pull that stays under 30 km/h, where whole km/h blur the gear ratio
        assert_eq!(why(&recording(&pull(0.0, 2.0, 1.0, 4.0, 0.01))), "stretch");
        // a strong pull recorded at one row a second
        let sparse = |i: u32| {
            format!(
                "{i}.0,{:.1},{:.0}\n",
                (72 + 7 * i) as f64 / 0.04,
                72 + 7 * i
            )
        };
        let rows: String = (0..=8).map(sparse).collect();
        assert_eq!(why(&recording(&rows)), "slow");
    }
}
