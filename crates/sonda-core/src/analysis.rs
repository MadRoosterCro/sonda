//! Reads a recording back and prepares it for charts: actual against commanded.

use serde_json::{json, Value};

use crate::drops::{self, Checked};
use crate::error::{Error, Result};
use crate::i18n::tr;
use crate::pids::round2;
use crate::pulls;
use crate::record::{noted_via, noted_vin, table_of};
use crate::timers;

/// Actual is flagged when it is this far from commanded, relative to commanded.
const GAP_RATIO: f64 = 0.15;
/// Shorter deviations are normal while a value catches up, so they are not flagged.
const GAP_MIN_S: f64 = 1.0;
/// A hole this many sample periods long (a lost connection, unanswered reads) ends a
/// deviation, so two short ones on either side of it are not joined into a long one.
/// It breaks the drawn line too (design system, components/ScreenGrafDetalji).
const HOLE_PERIODS: f64 = 3.0;
/// More points than a chart can show are thinned out.
const MAX_POINTS: usize = 800;
/// A chart is parted at no more holes than this, each of which costs it a few points.
const MAX_STRETCHES: usize = 200;

struct Trace {
    id: &'static str,
    en: &'static str,
    hr: &'static str,
    unit: &'static str,
    actual: &'static str,
    setpoint: Option<&'static str>,
    /// Differences smaller than this, in the trace's unit, are never a deviation.
    /// Without it a commanded value near zero would make any difference look large.
    floor: f64,
}

const fn pair(
    id: &'static str,
    en: &'static str,
    hr: &'static str,
    unit: &'static str,
    actual: &'static str,
    setpoint: &'static str,
    floor: f64,
) -> Trace {
    Trace {
        id,
        en,
        hr,
        unit,
        actual,
        setpoint: Some(setpoint),
        floor,
    }
}

const fn single(
    id: &'static str,
    en: &'static str,
    hr: &'static str,
    unit: &'static str,
    actual: &'static str,
) -> Trace {
    Trace {
        id,
        en,
        hr,
        unit,
        actual,
        setpoint: None,
        floor: 0.0,
    }
}

/// The column of the accelerator pedal, which the pulls are found in.
pub(crate) const PEDAL_COLUMN: &str = "pedal_d_pct";

const TRACES: &[Trace] = &[
    pair(
        "boost",
        "Boost pressure",
        "Tlak punjenja",
        "kPa",
        "boost_a_actual_kpa",
        "boost_a_cmd_kpa",
        10.0,
    ),
    pair(
        "rail",
        "Rail pressure",
        "Tlak u railu",
        "bar",
        "rail_actual_bar",
        "rail_cmd_bar",
        50.0,
    ),
    pair(
        "torque",
        "Torque",
        "Moment",
        "%",
        "torque_actual_pct",
        "torque_demand_pct",
        5.0,
    ),
    pair(
        "egr",
        "EGR",
        "EGR",
        "%",
        "egr_a_actual_pct",
        "egr_a_cmd_pct",
        5.0,
    ),
    pair(
        "vgt",
        "Turbo vanes",
        "Lopatice turba",
        "%",
        "vgt_a_actual_pct",
        "vgt_a_cmd_pct",
        5.0,
    ),
    single(
        "rpm",
        "Engine speed",
        "Okretaji",
        "min\u{207b}\u{b9}",
        "rpm",
    ),
    single("speed", "Speed", "Brzina", "km/h", "speed_kmh"),
    single(
        "pedal",
        "Accelerator pedal",
        "Papučica gasa",
        "%",
        PEDAL_COLUMN,
    ),
    single("map", "Intake pressure", "Tlak u usisu", "kPa", "map_kpa"),
    single("maf", "Air flow", "Protok zraka", "g/s", "maf_gs"),
];

/// Values that are shown while recording and not charted.
const WATCHED: &[Trace] = &[
    single("coolant", "Coolant", "Rashladna", "\u{b0}C", "coolant_c"),
    single(
        "intake",
        "Intake temperature",
        "Temperatura usisa",
        "\u{b0}C",
        "intake_c",
    ),
    single("voltage", "Voltage", "Napon", "V", "voltage_v"),
    single(
        "egt",
        "Exhaust temperature 1",
        "Temperatura ispuha 1",
        "\u{b0}C",
        "egt_1_c",
    ),
    single(
        "dpf",
        "DPF pressure difference",
        "Razlika tlaka na DPF-u",
        "kPa",
        "dpf_delta_kpa",
    ),
];

/// The tiles of the Recording screen, in the order they are looked at while driving.
/// Those after the first `TILES_SHOWN` take the place of a value the car does not
/// give (design system, components/ScreenSnimanje).
const TILES: [&str; 12] = [
    "rpm", "speed", "pedal", "boost", "rail", "maf", "egr", "coolant", "intake", "voltage", "egt",
    "dpf",
];
const TILES_SHOWN: usize = 8;

/// The panels a recording is charted in, in the order they are offered, and the
/// traces of each. Traces share a panel only when they share a unit.
const PANELS: &[(&str, &[&str])] = &[
    ("power", &[POWER.id]),
    ("boost", &["boost", "map"]),
    ("torque", &["torque"]),
    ("rpm", &["rpm"]),
    ("rail", &["rail"]),
    ("positions", &["pedal", "egr", "vgt"]),
    ("air", &["maf"]),
    ("speed", &["speed"]),
];

/// The estimate of power at the wheels. It is worked out, not read: no column of a
/// recording holds it.
const POWER: Trace = single(
    "wheel_power",
    "Power at the wheels (estimate)",
    "Snaga na kotačima (procjena)",
    "kW",
    "",
);

fn trace_named(id: &str) -> Option<&'static Trace> {
    let all = TRACES.iter().chain(std::iter::once(&POWER));
    all.into_iter().find(|trace| trace.id == id)
}

// Every panel with its unit and its traces, whether a recording has them or not.
fn panels_json() -> Value {
    let panels = PANELS.iter().map(|(id, traces)| {
        let unit = traces
            .first()
            .and_then(|id| trace_named(id))
            .map(|t| t.unit);
        let estimate = traces.contains(&POWER.id);
        json!({ "id": id, "unit": unit, "traces": traces, "estimate": estimate })
    });
    Value::Array(panels.collect())
}

/// One row of a trace: time, actual, commanded.
type Point = (f64, f64, Option<f64>);

pub(crate) struct Table<'a> {
    header: Vec<&'a str>,
    pub(crate) rows: Vec<Vec<&'a str>>,
    pub(crate) time: usize,
}

impl<'a> Table<'a> {
    pub(crate) fn parse(text: &'a str) -> Result<Table<'a>> {
        // A recording still being written can end in a half-written row.
        let text = table_of(text);
        let complete = text.rfind('\n').map_or("", |end| &text[..=end]);
        let mut lines = complete.lines();
        let header: Vec<&str> = lines.next().unwrap_or_default().split(',').collect();
        let not_ours = || Error::Io(tr("not a Sonda recording", "nije Sondina snimka").into());
        let time = header
            .iter()
            .position(|c| *c == "t_s")
            .ok_or_else(not_ours)?;
        let rows = lines
            .filter(|l| !l.is_empty())
            .map(|l| l.split(',').collect())
            .collect();
        Ok(Table { header, rows, time })
    }

    pub(crate) fn column(&self, name: &str) -> Option<usize> {
        self.header.iter().position(|c| *c == name)
    }

    pub(crate) fn number(row: &[&str], index: usize) -> Option<f64> {
        row.get(index)?
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
    }

    /// Rows where the actual value is present. Slow values leave cells empty.
    fn points(&self, trace: &Trace) -> Option<Vec<Point>> {
        let actual = self.column(trace.actual)?;
        let setpoint = trace.setpoint.and_then(|name| self.column(name));
        let point = |row: &Vec<&str>| {
            let commanded = setpoint.and_then(|index| Self::number(row, index));
            Some((
                Self::number(row, self.time)?,
                Self::number(row, actual)?,
                commanded,
            ))
        };
        let points: Vec<Point> = self.rows.iter().filter_map(point).collect();
        (!points.is_empty()).then_some(points)
    }
}

/// How far actual is from commanded, as a signed share of commanded. `None` when
/// there is no commanded value to compare with.
fn deviation(point: &Point) -> Option<f64> {
    let commanded = point.2.filter(|c| c.abs() > f64::EPSILON)?;
    Some((point.1 - commanded) / commanded.abs())
}

fn median_step(points: &[Point]) -> f64 {
    let mut steps: Vec<f64> = points.windows(2).map(|w| w[1].0 - w[0].0).collect();
    steps.sort_by(f64::total_cmp);
    steps.get(steps.len() / 2).copied().unwrap_or(0.0)
}

/// The longest step between two samples that still counts as one stretch: a longer
/// one is a hole. Never under `GAP_MIN_S`, so a fast recording is not cut by a slow read.
fn hole_limit(points: &[Point]) -> f64 {
    (median_step(points) * HOLE_PERIODS).max(GAP_MIN_S)
}

/// A deviation that is still open: where it began, its last point, its worst share.
type Run = (f64, f64, f64);

fn extend(run: Option<Run>, t: f64, share: f64) -> Run {
    let (from, _, worst) = run.unwrap_or((t, t, share));
    let worst = if share.abs() > worst.abs() {
        share
    } else {
        worst
    };
    (from, t, worst)
}

/// Stretches of at least `GAP_MIN_S` where actual stays away from commanded.
fn gaps(points: &[Point], floor: f64) -> Vec<Value> {
    let hole = hole_limit(points);
    let mut found = Vec::new();
    let mut open: Option<Run> = None;
    let mut close = |run: Option<Run>| {
        if let Some((from, to, worst)) = run.filter(|(from, to, _)| to - from >= GAP_MIN_S) {
            found.push(json!({ "from": from, "to": to, "percent": (worst * 100.0).round() }));
        }
    };
    for point in points {
        if open.is_some_and(|(_, last, _)| point.0 - last > hole) {
            close(open.take());
        }
        // a row without a commanded value says nothing, so it neither opens nor ends one
        let (Some(share), Some(commanded)) = (deviation(point), point.2) else {
            continue;
        };
        if share.abs() > GAP_RATIO && (point.1 - commanded).abs() > floor {
            open = Some(extend(open, point.0, share));
        } else {
            close(open.take());
        }
    }
    close(open);
    found
}

/// The lowest and the highest point of a stretch, in time order.
fn extremes(chunk: &[Point]) -> Vec<&Point> {
    let by_value = |a: &&Point, b: &&Point| a.1.total_cmp(&b.1);
    let low = chunk.iter().min_by(by_value);
    let high = chunk.iter().max_by(by_value);
    let mut pair: Vec<&Point> = low.into_iter().chain(high).collect();
    pair.sort_by(|a, b| a.0.total_cmp(&b.0));
    pair.dedup_by(|a, b| a.0 == b.0);
    pair
}

/// The samples in stretches that no hole parts. A recording with more holes than
/// `MAX_STRETCHES` is parted only at its longest ones, so the chart stays small.
fn stretches(points: &[Point], hole: f64) -> Vec<&[Point]> {
    let mut holes: Vec<f64> = points
        .windows(2)
        .map(|pair| pair[1].0 - pair[0].0)
        .filter(|step| *step > hole)
        .collect();
    holes.sort_by(|a, b| b.total_cmp(a));
    let limit = holes
        .get(MAX_STRETCHES - 1)
        .map_or(hole, |least| least.max(hole));
    points.chunk_by(|a, b| b.0 - a.0 <= limit).collect()
}

/// What a chart draws at one moment: the time, the actual and the commanded value.
type Drawn = (f64, Option<f64>, Option<f64>);

/// The samples as a chart draws them, about `MAX_POINTS` of them: the lowest and the
/// highest of each run of samples, so a short dip or peak stays visible however long
/// the recording is. No run reaches over a hole, and in the middle of every hole
/// stands a moment without values. That moment breaks the line, so nothing is drawn
/// across the hole. The holes are those of the samples as read, not as thinned: a
/// step longer than `hole` is one.
fn drawn(points: &[Point], hole: f64) -> Vec<Drawn> {
    let size = (points.len() * 2).div_ceil(MAX_POINTS).max(1);
    let mut out: Vec<Drawn> = Vec::new();
    let mut last: Option<f64> = None;
    for stretch in stretches(points, hole) {
        let (Some(first), Some(end)) = (stretch.first(), stretch.last()) else {
            continue;
        };
        if let Some(before) = last {
            out.push(((before + first.0) / 2.0, None, None));
        }
        let kept: Vec<&Point> = if size <= 2 {
            stretch.iter().collect()
        } else {
            stretch.chunks(size).flat_map(extremes).collect()
        };
        out.extend(
            kept.iter()
                .map(|p| (p.0, Some(round2(p.1)), p.2.map(round2))),
        );
        last = Some(end.0);
    }
    out
}

/// The samples of a chart as its three rows: the times, the actual values and the
/// commanded ones, which are null when none was read. `hole` is the step that parts
/// a line.
fn rows_json(points: &[Point], hole: f64) -> Value {
    let shown = drawn(points, hole);
    let has_setpoint = points.iter().any(|p| p.2.is_some());
    let setpoint: Vec<Option<f64>> = shown.iter().map(|p| p.2).collect();
    json!({
        "t": shown.iter().map(|p| p.0).collect::<Vec<_>>(),
        "actual": shown.iter().map(|p| p.1).collect::<Vec<_>>(),
        "setpoint": has_setpoint.then_some(setpoint),
    })
}

fn trace_json(trace: &Trace, points: &[Point]) -> Value {
    let mut told = rows_json(points, hole_limit(points));
    told["id"] = json!(trace.id);
    told["label"] = json!(tr(trace.en, trace.hr));
    told["unit"] = json!(trace.unit);
    told["gaps"] = Value::Array(gaps(points, trace.floor));
    told
}

/// The seconds kept before and after a pull where its values are given as read. The
/// window shows a pull with as much around it (`PULL_LEAD_S` in `ui/pulls.js`).
const PULL_LEAD_S: f64 = 1.0;

/// The charted values round one pull as they were read, by the id of their trace.
/// The traces of the whole recording are thinned, which over a long drive leaves a
/// pull of a few seconds with a handful of points.
fn pull_traces(pull: &pulls::Pull, charted: &[(&Trace, Vec<Point>)]) -> Value {
    traces_round((pull.from - PULL_LEAD_S, pull.to + PULL_LEAD_S), charted)
}

/// A timed run is shown with this many seconds before and after it (`RUN_LEAD_S`
/// in `ui/accel.js`).
const RUN_LEAD_S: f64 = 2.0;

/// The charted values between two moments as they were read, by the id of their
/// trace.
fn traces_round((from, to): (f64, f64), charted: &[(&Trace, Vec<Point>)]) -> Value {
    let near = |p: &&Point| p.0 >= from && p.0 <= to;
    let mut told = serde_json::Map::new();
    for (trace, points) in charted {
        let within: Vec<Point> = points.iter().filter(near).copied().collect();
        if !within.is_empty() {
            // a hole is told by the steps of the whole recording, as on its chart
            told.insert(trace.id.to_string(), rows_json(&within, hole_limit(points)));
        }
    }
    Value::Object(told)
}

/// The charts a recording can give. Values the car did not provide are left out.
/// The chart of estimated power at the wheels, from `(time, kW)` points.
pub(crate) fn power_trace(points: &[(f64, f64)]) -> Value {
    let points: Vec<Point> = points.iter().map(|p| (p.0, p.1, None)).collect();
    trace_json(&POWER, &points)
}

/// One value as a live view needs it: its name, its unit and where its actual and
/// its commanded figure stand in a row of these columns. `None` when the car does
/// not give the value.
fn value_json(trace: &Trace, columns: &[&str]) -> Option<Value> {
    let at = |name: &str| columns.iter().position(|column| *column == name);
    Some(json!({
        "id": trace.id,
        "label": tr(trace.en, trace.hr),
        "unit": trace.unit,
        "actual": at(trace.actual)?,
        "setpoint": trace.setpoint.and_then(at),
    }))
}

/// The values a live view can chart out of the given columns.
pub fn live_values(columns: &[&str]) -> Value {
    let given = |trace| value_json(trace, columns);
    Value::Array(TRACES.iter().filter_map(given).collect())
}

/// The values the Recording screen shows as tiles out of the given columns: the
/// first `TILES_SHOWN` of `TILES` that the car gives, in that order.
pub fn tile_values(columns: &[&str]) -> Value {
    let known = |id: &&str| TRACES.iter().chain(WATCHED).find(|trace| trace.id == *id);
    let given = |trace| value_json(trace, columns);
    let tiles = TILES.iter().filter_map(known).filter_map(given);
    Value::Array(tiles.take(TILES_SHOWN).collect())
}

/// The values whose fall within a pull is a drop, by trace and column: what the
/// engine is given to burn and to breathe.
const DROP_WATCHED: [(&str, &str); 3] = [
    ("rail", "rail_actual_bar"),
    ("boost", "boost_a_actual_kpa"),
    ("maf", "maf_gs"),
];
const SPEED_COLUMN: &str = "rpm";
/// The car's speed on the road, which the timers are taken from.
const ROAD_SPEED_COLUMN: &str = "speed_kmh";

// The readings of one column, each with its second; none when the column is absent.
fn series(table: &Table, name: &str) -> Vec<(f64, f64)> {
    let Some(column) = table.column(name) else {
        return Vec::new();
    };
    let reading =
        |row: &Vec<&str>| Some((Table::number(row, table.time)?, Table::number(row, column)?));
    table.rows.iter().filter_map(reading).collect()
}

// What the drop check says of a pull: `state` is "drop", "steady" or "unchecked".
// A drop has its second and the medians of each value that fell and of each that
// `held`; a pull not checked says `why`: "short", "missing" or "sparse".
fn drop_json(checked: &Checked) -> Value {
    let (at, falls, held) = match checked {
        Checked::Drop { at, falls, held } => (at, falls, held),
        Checked::Steady => return json!({ "state": "steady" }),
        Checked::Unchecked(why) => return json!({ "state": "unchecked", "why": why.id() }),
    };
    let fall = |fall: &drops::Fall| {
        json!({
            "id": fall.id,
            "before": round2(fall.before),
            "after": round2(fall.after),
            "percent": round2(fall.share() * 100.0),
        })
    };
    let (falls, held): (Value, Value) = (
        falls.iter().map(fall).collect(),
        held.iter().map(fall).collect(),
    );
    json!({ "state": "drop", "at": round2(*at), "falls": falls, "held": held })
}

// The pulls of the recording, or null when it has no pedal to find them by. Each
// has its own `traces`: the `charted` values round it, as read.
fn pulls_json(table: &Table, charted: &[(&Trace, Vec<Point>)]) -> Value {
    if table.column(PEDAL_COLUMN).is_none() {
        return Value::Null;
    }
    let held: Vec<(&str, Vec<(f64, f64)>)> = DROP_WATCHED
        .iter()
        .map(|(id, column)| (*id, series(table, column)))
        .collect();
    let watched: Vec<(&str, &drops::Series)> = held
        .iter()
        .map(|(id, series)| (*id, series.as_slice()))
        .collect();
    let speed = series(table, SPEED_COLUMN);
    let pull = |pull: &pulls::Pull| {
        let drop = drop_json(&drops::check(pull, &watched, &speed));
        let traces = pull_traces(pull, charted);
        json!({ "from": round2(pull.from), "to": round2(pull.to), "drop": drop, "traces": traces })
    };
    pulls::find(&series(table, PEDAL_COLUMN))
        .iter()
        .map(pull)
        .collect()
}

/// The best time through each usual range of road speed. A run with the pedal down
/// for all of it goes first, and `pull` says whether the one given is such a run:
/// only then does the time mean something.
fn timers_json(table: &Table, charted: &[(&Trace, Vec<Point>)]) -> Value {
    let pulls = pulls::find(&series(table, PEDAL_COLUMN));
    let pulled = |run: &timers::Timed| {
        // down by the first row past the start: from standstill the clock starts earlier
        let ends = run.at + run.seconds;
        let within = |pull: &pulls::Pull| pull.from <= run.moving && ends <= pull.to;
        pulls.iter().any(within)
    };
    let mut timed = timers::json(&timers::find(&series(table, ROAD_SPEED_COLUMN), pulled));
    let pedal = table.column(PEDAL_COLUMN).is_some();
    for run in timed.as_array_mut().into_iter().flatten() {
        // a car that gives no pedal value does not say whether it was down
        if !pedal {
            run["pull"] = Value::Null;
        }
        // a run has its own readings, as a pull has
        if let (Some(at), Some(seconds)) = (run["at"].as_f64(), run["seconds"].as_f64()) {
            let span = (at - RUN_LEAD_S, at + seconds + RUN_LEAD_S);
            run["traces"] = traces_round(span, charted);
        }
    }
    timed
}

pub fn analyse(csv: &str) -> Result<Value> {
    let table = Table::parse(csv)?;
    let charted: Vec<(&Trace, Vec<Point>)> = TRACES
        .iter()
        .filter_map(|trace| Some((trace, table.points(trace)?)))
        .collect();
    let traces: Vec<Value> = charted
        .iter()
        .map(|(trace, points)| trace_json(trace, points))
        .collect();
    let last = table
        .rows
        .last()
        .and_then(|row| Table::number(row, table.time));
    Ok(json!({
        "rows": table.rows.len(),
        "duration_s": last.unwrap_or(0.0),
        "traces": traces,
        "panels": panels_json(),
        "pulls": pulls_json(&table, &charted),
        "timers": timers_json(&table, &charted),
        "vin": noted_vin(csv),
        "via": noted_via(csv),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_traces_of_a_panel_exist_and_share_one_unit() {
        for (panel, traces) in PANELS {
            let units: Vec<&str> = traces
                .iter()
                .map(|id| {
                    trace_named(id)
                        .unwrap_or_else(|| panic!("{panel}: {id}"))
                        .unit
                })
                .collect();
            assert!(units.windows(2).all(|pair| pair[0] == pair[1]), "{panel}");
        }
        let panels = panels_json();
        let power = json!({
            "id": "power", "unit": "kW", "traces": ["wheel_power"], "estimate": true,
        });
        assert_eq!(panels[0], power);
        assert_eq!(panels[1]["traces"], json!(["boost", "map"]));
        assert_eq!(panels[1]["estimate"], false);
        assert_eq!(panels[5]["traces"], json!(["pedal", "egr", "vgt"]));
        assert_eq!(panels.as_array().unwrap().len(), PANELS.len());
    }

    /// Ten rows a second: commanded 200, actual as given by `actual(t)`.
    fn recording(actual: impl Fn(f64) -> f64, seconds: u32) -> String {
        let mut csv = String::from("time,t_s,link,rpm,boost_a_cmd_kpa,boost_a_actual_kpa,raw_0C\n");
        for i in 0..seconds * 10 {
            let t = f64::from(i) / 10.0;
            csv += &format!("x,{t:.3},1,800,200,{},0c80\n", actual(t));
        }
        csv
    }

    /// Rows every quarter second: two seconds at 70 km/h, up through 80 and 120,
    /// two seconds at 126, with the pedal as given for each row.
    fn timed_run(pedal: impl Fn(usize) -> u32) -> Value {
        // engine speed passes the same figures in the other direction
        let mut csv = String::from("time,t_s,link,rpm,speed_kmh,pedal_d_pct\n");
        let climb = [72, 74, 76, 78, 82, 90, 100, 110, 118, 122];
        let speeds = [&[70; 8][..], &climb[..], &[126; 8][..]].concat();
        for (i, speed) in speeds.iter().enumerate() {
            let (t, rpm) = (i as f64 * 0.25, 3000 - speed * 20);
            csv += &format!("x,{t:.3},1,{rpm},{speed},{}\n", pedal(i));
        }
        analyse(&csv).unwrap()["timers"].clone()
    }

    /// The same without the run's own readings.
    fn timed_figures(pedal: impl Fn(usize) -> u32) -> Value {
        let mut run = timed_run(pedal)[1].clone();
        run.as_object_mut().unwrap().remove("traces");
        run
    }

    #[test]
    fn a_recording_is_timed_by_its_road_speed_and_says_if_the_pedal_was_down() {
        // 80 is passed between rows 11 and 12, and 120 between rows 16 and 17
        let run = |pull: bool| {
            let (seconds, at) = (1.25, 2.88);
            json!({ "from": 80.0, "to": 120.0, "seconds": seconds, "at": at, "pull": pull })
        };
        assert_eq!(timed_figures(|_| 100), run(true));
        assert_eq!(timed_figures(|_| 20), run(false));
        // the run has its own readings, from two seconds before it to two after
        let all = timed_run(|_| 100);
        let speed = &all[1]["traces"]["speed"];
        assert_eq!(speed["t"][0], 1.0);
        assert_eq!(speed["t"].as_array().unwrap().last(), Some(&json!(6.0)));
        // the ranges it did not go through are told too, with nothing in them
        assert_eq!(
            (&all[0]["seconds"], &all[2]["at"]),
            (&Value::Null, &Value::Null)
        );
        assert!(all[0].get("traces").is_none());
        // the pedal came down only after the run had begun, or was let go before its end
        assert_eq!(
            timed_figures(|row| if row < 13 { 20 } else { 100 }),
            run(false)
        );
        assert_eq!(
            timed_figures(|row| if row > 15 { 20 } else { 100 }),
            run(false)
        );
        // down in the very row the car first moves in still counts from standstill
        let mut launch = String::from("time,t_s,link,speed_kmh,pedal_d_pct\n");
        for (i, speed) in [0, 0, 30, 60, 90, 101, 110, 120, 130, 140, 150, 160]
            .iter()
            .enumerate()
        {
            let pedal = if i < 2 { 10 } else { 100 };
            launch += &format!("x,{:.3},1,{speed},{pedal}\n", i as f64 * 0.25);
        }
        assert_eq!(analyse(&launch).unwrap()["timers"][0]["pull"], json!(true));
        // a car that gives no pedal value leaves it open
        let bare = "time,t_s,link,speed_kmh\nx,0.0,1,70\nx,0.25,1,90\nx,0.5,1,125\n";
        let open = analyse(bare).unwrap()["timers"][1].clone();
        assert_eq!(
            (&open["seconds"], &open["pull"]),
            (&json!(0.34), &Value::Null)
        );
        // a recording without road speed has no times
        let untimed = analyse(&recording(|_| 200.0, 2)).unwrap()["timers"].clone();
        let runs = untimed.as_array().unwrap();
        assert_eq!(runs.len(), 3);
        assert!(runs.iter().all(|run| run["seconds"].is_null()));
    }

    #[test]
    fn a_live_view_is_offered_only_the_values_the_car_gives() {
        let columns = [
            "rpm",
            "boost_a_actual_kpa",
            "rail_cmd_bar",
            "boost_a_cmd_kpa",
        ];
        let values = live_values(&columns);
        let ids: Vec<&str> = values
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["id"].as_str().unwrap())
            .collect();
        // rail has only its commanded figure, so there is nothing to draw for it
        assert_eq!(ids, ["boost", "rpm"]);
        assert_eq!(values[0]["actual"], 1);
        assert_eq!(values[0]["setpoint"], 3);
        assert_eq!(values[1]["actual"], 0);
        assert!(values[1]["setpoint"].is_null());
    }

    #[test]
    fn the_tiles_keep_their_order_and_fill_the_place_of_what_the_car_lacks() {
        let ids = |columns: &[&str]| -> Vec<String> {
            let tiles = tile_values(columns);
            let id = |tile: &Value| tile["id"].as_str().unwrap().to_string();
            tiles.as_array().unwrap().iter().map(id).collect()
        };
        // every tile has a value in one of the tables, so none is dropped unseen
        let every: Vec<&str> = TRACES.iter().chain(WATCHED).map(|t| t.actual).collect();
        assert_eq!(ids(&every), TILES[..TILES_SHOWN]);
        // without speed and rail the next two of the list take the free places
        let fewer: Vec<&str> = every
            .iter()
            .copied()
            .filter(|column| !["speed_kmh", "rail_actual_bar"].contains(column))
            .collect();
        assert_eq!(
            ids(&fewer),
            ["rpm", "pedal", "boost", "maf", "egr", "coolant", "intake", "voltage"]
        );
        assert_eq!(ids(&["voltage_v", "rpm"]), ["rpm", "voltage"]);
        let tiles = tile_values(&["egr_a_cmd_pct", "coolant_c", "egr_a_actual_pct"]);
        assert_eq!(tiles[0]["actual"], 2);
        assert_eq!(tiles[0]["setpoint"], 0);
        assert_eq!(tiles[1]["unit"], "\u{b0}C");
        assert!(tiles[1]["setpoint"].is_null());
    }

    fn boost(report: &Value) -> &Value {
        report["traces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == "boost")
            .unwrap()
    }

    #[test]
    fn a_long_deviation_is_flagged_and_a_short_one_is_not() {
        // 2.0 to 4.9 s far below commanded, and a 0.5 s dip at 7.0 s
        let low = |t: f64| (2.0..5.0).contains(&t) || (7.0..7.5).contains(&t);
        let report = analyse(&recording(|t| if low(t) { 120.0 } else { 195.0 }, 10)).unwrap();
        let gaps = boost(&report)["gaps"].as_array().unwrap();
        assert_eq!(gaps.len(), 1, "{gaps:?}");
        assert_eq!(gaps[0], json!({ "from": 2.0, "to": 4.9, "percent": -40.0 }));
    }

    #[test]
    fn a_deviation_inside_the_tolerance_is_not_flagged() {
        let report = analyse(&recording(|_| 172.0, 10)).unwrap();
        assert!(boost(&report)["gaps"].as_array().unwrap().is_empty());
        let report = analyse(&recording(|_| 168.0, 10)).unwrap();
        assert_eq!(boost(&report)["gaps"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn only_recorded_values_become_charts_and_empty_cells_are_skipped() {
        let csv = "time,t_s,link,rpm,coolant_c,raw_0C\nx,0.0,1,800,88,0c80\nx,0.2,1,,,\n\
                   x,0.4,1,900,,0e10\n";
        let report = analyse(csv).unwrap();
        let traces = report["traces"].as_array().unwrap();
        assert_eq!(traces.len(), 1);
        assert_eq!(traces[0]["id"], "rpm");
        assert_eq!(traces[0]["t"], json!([0.0, 0.4]));
        assert_eq!(traces[0]["actual"], json!([800.0, 900.0]));
        assert!(traces[0]["setpoint"].is_null());
        assert_eq!(report["rows"], 3);
        assert_eq!(report["duration_s"], 0.4);
    }

    fn torque(rows: &[(f64, &str, &str)]) -> Value {
        let mut csv = String::from("time,t_s,link,torque_demand_pct,torque_actual_pct\n");
        for (t, demand, actual) in rows {
            csv += &format!("x,{t:.1},1,{demand},{actual}\n");
        }
        let report = analyse(&csv).unwrap();
        report["traces"][0]["gaps"].clone()
    }

    fn every_tenth(from: u32, to: u32, demand: &str, actual: &str) -> Vec<(f64, String)> {
        (from..to)
            .map(|i| (f64::from(i) / 10.0, format!("{demand},{actual}")))
            .collect()
    }

    fn gaps_of(rows: &[(f64, String)]) -> Value {
        let split: Vec<(f64, &str, &str)> = rows
            .iter()
            .map(|(t, cells)| {
                let (demand, actual) = cells.split_once(',').unwrap();
                (*t, demand, actual)
            })
            .collect();
        torque(&split)
    }

    #[test]
    fn a_small_difference_near_zero_is_not_a_deviation() {
        // 2 % asked, 6 % given: four percent apart, far in relative terms only
        assert_eq!(gaps_of(&every_tenth(0, 50, "2", "6")), json!([]));
        assert_eq!(
            gaps_of(&every_tenth(0, 50, "20", "26"))
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn a_hole_in_the_recording_does_not_join_two_short_deviations() {
        let mut rows = every_tenth(0, 20, "50", "50");
        rows.extend(every_tenth(20, 23, "50", "30"));
        rows.extend(every_tenth(400, 403, "50", "30"));
        rows.extend(every_tenth(403, 420, "50", "50"));
        assert_eq!(gaps_of(&rows), json!([]));
    }

    #[test]
    fn a_missing_commanded_value_does_not_end_a_deviation() {
        let mut rows = every_tenth(0, 8, "50", "30");
        rows.push((0.8, ",30".into()));
        rows.extend(every_tenth(9, 18, "50", "30"));
        let gaps = gaps_of(&rows);
        assert_eq!(gaps, json!([{ "from": 0.0, "to": 1.7, "percent": -40.0 }]));
    }

    #[test]
    fn a_pull_says_whether_the_engine_gave_less_part_way_through_it() {
        let recording = |rail_low: f64| {
            let mut csv = String::from("time,t_s,link,rpm,pedal_d_pct,rail_actual_bar,maf_gs\n");
            for i in 0..60 {
                let t = f64::from(i) * 0.25;
                let pedal = if (2.0..=12.0).contains(&t) { 91 } else { 20 };
                let (rail, air) = if t < 6.0 {
                    (2460.0, 166.0)
                } else {
                    (rail_low, 120.0)
                };
                csv += &format!("x,{t:.2},1,3500,{pedal},{rail},{air}\n");
            }
            analyse(&csv).unwrap()["pulls"][0]["drop"].clone()
        };
        let drop = recording(1940.0);
        assert_eq!(drop["state"], "drop");
        assert!((drop["at"].as_f64().unwrap() - 6.0).abs() <= 0.25);
        let rail = json!({ "id": "rail", "before": 2460.0, "after": 1940.0, "percent": 21.14 });
        assert_eq!(drop["falls"][0], rail);
        assert_eq!(drop["falls"][1]["id"], "maf");
        assert_eq!(drop["held"], json!([]));
        // the air alone falling is not a drop
        assert_eq!(recording(2460.0), json!({ "state": "steady" }));
    }

    #[test]
    fn a_pull_keeps_its_values_as_read_however_long_the_recording_is() {
        // a tenth of a second apart for an hour: the chart of the whole is thinned
        let mut csv = String::from("time,t_s,link,rpm,pedal_d_pct,boost_a_actual_kpa\n");
        for i in 0..36_000 {
            let pedal = if (20_000..=20_050).contains(&i) {
                91
            } else {
                20
            };
            // boost was read only at the start, far from the pull
            let boost = if i < 100 { "150" } else { "" };
            let (t, rpm) = (f64::from(i) * 0.1, 800 + i % 7);
            csv += &format!("x,{t:.1},1,{rpm},{pedal},{boost}\n");
        }
        let report = analyse(&csv).unwrap();
        let traces = report["traces"].as_array().unwrap();
        let rpm = traces.iter().find(|trace| trace["id"] == "rpm").unwrap();
        let whole = rpm["t"].as_array().unwrap().len();
        assert!(whole <= MAX_POINTS + 2, "{whole}");
        let pull = &report["pulls"][0];
        assert_eq!(
            (pull["from"].as_f64(), pull["to"].as_f64()),
            (Some(2000.0), Some(2005.0))
        );
        // every reading of the pull and of the second before and after it
        let near = &pull["traces"]["rpm"];
        let times = near["t"].as_array().unwrap();
        assert_eq!(times.len(), 71);
        assert_eq!(
            (times[0].as_f64(), times[70].as_f64()),
            (Some(1999.0), Some(2006.0))
        );
        assert_eq!(near["actual"].as_array().unwrap().len(), 71);
        assert!(near["setpoint"].is_null());
        // a step that is a hole in the whole recording breaks the pull's line too
        let slow = csv.lines().filter(|line| {
            let t: f64 = line
                .split(',')
                .nth(1)
                .and_then(|t| t.parse().ok())
                .unwrap_or(0.0);
            !(1990.0..2015.0).contains(&t) || (t * 10.0).round() % 15.0 == 0.0
        });
        let holed = analyse(&slow.collect::<Vec<_>>().join("\n")).unwrap();
        let actual = holed["pulls"][0]["traces"]["rpm"]["actual"].clone();
        assert!(actual.as_array().unwrap().iter().any(Value::is_null));
        // a value with no reading there is not among them
        assert!(traces.iter().any(|trace| trace["id"] == "boost"));
        assert!(pull["traces"].get("boost").is_none());
    }

    #[test]
    fn the_report_holds_the_pulls_or_says_that_it_cannot_know_them() {
        let mut csv = String::from("time,t_s,link,rpm,pedal_d_pct\n");
        for i in 0..100 {
            let t = f64::from(i) * 0.2;
            // a slow value leaves the cell empty on most rows; here every third has it
            let pedal = if (4.0..=10.0).contains(&t) {
                "91"
            } else {
                "20"
            };
            let cell = if i % 3 == 0 { pedal } else { "" };
            csv += &format!("x,{t:.1},1,800,{cell}\n");
        }
        let report = analyse(&csv).unwrap();
        // rows without the pedal say nothing about it and do not part the pull
        let drop = json!({ "state": "unchecked", "why": "missing" });
        let pulls = report["pulls"].as_array().unwrap();
        assert_eq!(pulls.len(), 1);
        assert_eq!(pulls[0]["from"], 4.2);
        assert_eq!(pulls[0]["to"], 9.6);
        assert_eq!(pulls[0]["drop"], drop);
        let none = analyse("time,t_s,link,rpm\nx,0.0,1,800\nx,0.2,1,900\n").unwrap();
        assert_eq!(none["pulls"], Value::Null);
    }

    #[test]
    fn a_half_written_last_row_is_ignored() {
        let csv = "time,t_s,link,rpm\nx,0.0,1,800\nx,0.2,1,900\nx,0.4,1,9";
        let report = analyse(csv).unwrap();
        assert_eq!(report["rows"], 2);
        assert_eq!(report["traces"][0]["actual"], json!([800.0, 900.0]));
    }

    #[test]
    fn a_file_that_is_not_a_recording_is_refused() {
        assert!(analyse("a,b,c\n1,2,3\n").is_err());
        assert!(analyse("").is_err());
    }

    #[test]
    fn long_recordings_are_thinned_for_the_chart_but_not_for_the_gaps() {
        let report = analyse(&recording(|t| if t < 3.0 { 100.0 } else { 200.0 }, 200)).unwrap();
        let trace = boost(&report);
        assert!(trace["t"].as_array().unwrap().len() <= MAX_POINTS);
        assert_eq!(trace["gaps"][0]["to"], 2.9);
    }

    #[test]
    fn a_line_is_broken_over_a_hole_and_never_drawn_across_it() {
        let at = |t: f64| (t, 100.0, Some(100.0));
        // ten samples a second, then nothing for 1.2 s, then one sample alone
        let mut points: Vec<Point> = (0..=20).map(|i| at(f64::from(i) / 10.0)).collect();
        points.push(at(3.2));
        let trace = trace_json(&TRACES[0], &points);
        let times = trace["t"].as_array().unwrap();
        assert_eq!(times.len(), 23);
        assert_eq!(times[21], 2.6);
        assert_eq!(trace["actual"][21], Value::Null);
        assert_eq!(trace["setpoint"][21], Value::Null);
        assert_eq!(trace["actual"][22], 100.0);
        // a step of exactly one second is not a hole
        let near: Vec<Point> = vec![at(0.0), at(0.1), at(0.2), at(1.2)];
        assert_eq!(
            trace_json(&TRACES[0], &near)["t"].as_array().unwrap().len(),
            4
        );
        // at one sample a second a hole is longer than three of them
        let slow: Vec<Point> = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 8.0, 11.5].map(at).to_vec();
        let slow = trace_json(&TRACES[0], &slow);
        assert_eq!(slow["t"].as_array().unwrap().len(), 9);
        assert_eq!(slow["t"][7], 9.75);
    }

    #[test]
    fn thinning_keeps_the_samples_on_both_sides_of_a_hole() {
        let at = |t: f64| (t, 100.0, None);
        let mut points: Vec<Point> = (0..4000).map(|i| at(f64::from(i) / 10.0)).collect();
        // one sample alone, far from the rest on both sides
        points.push(at(500.0));
        points.extend((0..4000).map(|i| at(600.0 + f64::from(i) / 10.0)));
        let trace = trace_json(&TRACES[0], &points);
        let times = trace["t"].as_array().unwrap();
        let place = times
            .iter()
            .position(|t| *t == 500.0)
            .expect("the lone sample is gone");
        assert_eq!(trace["actual"][place - 1], Value::Null);
        assert_eq!(trace["actual"][place + 1], Value::Null);
        assert_eq!(times[place - 2], 399.9);
        assert_eq!(times[place + 2], 600.0);
        // and the line is broken nowhere else, however far apart the kept samples are
        let actual = trace["actual"].as_array().unwrap();
        assert_eq!(actual.iter().filter(|value| value.is_null()).count(), 2);
        assert!(times.len() <= MAX_POINTS + 2 * 3);
    }

    #[test]
    fn a_recording_full_of_holes_is_parted_only_at_its_longest() {
        // a short pause after every ten samples, and longer ones now and then
        let mut points: Vec<Point> = Vec::new();
        let mut t = 0.0;
        for i in 0..50_000 {
            t += match i {
                i if i % 5000 == 0 => 30.0,
                i if i % 200 == 0 => 5.0,
                i if i % 10 == 0 => 1.5,
                _ => 0.1,
            };
            points.push((t, 100.0, None));
        }
        let trace = trace_json(&TRACES[0], &points);
        let actual = trace["actual"].as_array().unwrap();
        let nulls = actual.iter().filter(|value| value.is_null()).count();
        assert!(nulls < MAX_STRETCHES, "{nulls} breaks");
        assert!(
            actual.len() <= MAX_POINTS + 3 * MAX_STRETCHES,
            "{} points",
            actual.len()
        );
        // the longest holes are among those that part it
        let times = trace["t"].as_array().unwrap();
        let first = actual.iter().position(Value::is_null).unwrap();
        let step = times[first + 1].as_f64().unwrap() - times[first - 1].as_f64().unwrap();
        assert!(step >= 30.0, "parted at a hole of {step} s");
    }

    #[test]
    fn a_short_dip_survives_thinning() {
        // two rows at 60 inside 200 seconds at 195
        let dip = |t: f64| {
            if (100.15..100.35).contains(&t) {
                60.0
            } else {
                195.0
            }
        };
        let report = analyse(&recording(dip, 200)).unwrap();
        let actual = boost(&report)["actual"].as_array().unwrap();
        assert!(actual.len() <= MAX_POINTS);
        assert!(actual.contains(&json!(60.0)), "the dip was thinned away");
    }
}
