// The Recording screen: what a recording that runs says about itself, as the design
// system's ScreenSnimanje sets out. Three figures, then the values as tiles.

// A value is stale once it is this much later than it usually comes (design system:
// later than 2 s). Slow values are read only on some rows, so each has its own pace.
const STALE_AFTER_MS = 2000;
// The read rate is the mean of this many seconds, and says nothing before the first.
const RATE_WINDOW_S = 10;
const RATE_NEEDS_S = 1;
// A step between two rows longer than this is an outage, not a slow car: the core
// tries the connection again every 2 seconds. It is left out of the rate.
const OUTAGE_S = 2;
// The car is slower than asked when it gives clearly fewer rows than the setting,
// over most of a window of rows without an outage.
const SLOW_SHARE = 0.8;
const SLOW_NEEDS_S = 8;
// Under this many rows a second the analysis does not estimate power.
const POWER_NEEDS_HZ = 3.5;
// A tile draws the last half minute of its value.
const SPARK_SPAN_S = 30;
// The drawing box of that line, as the design system's Readout has it: 200 wide,
// the line between 4 and 24 down, and a dot of 2.5 where it ends.
const SPARK = { width: 200, top: 4, bottom: 24, dot: 2.5, box: "0 -2 204 30" };

// What a recording has taken in from its rows: when they came, and each tile's
// newest figures and its line.
function newRows() {
  // `steps` and `span` are of the whole recording, outages left out
  return { first: null, times: [], latest: {}, lines: {}, steps: 0, span: 0 };
}

// Takes one row in. `now` is the clock of this computer in milliseconds; the row's
// own seconds count from the start of the recording.
function rowTaken(rows, tiles, row, now) {
  if (rows.first === null) rows.first = now - row.t * MS_PER_SECOND;
  const step = rows.times.length ? row.t - rows.times[rows.times.length - 1] : null;
  if (step !== null && step <= OUTAGE_S) {
    rows.steps += 1;
    rows.span += step;
  }
  rows.times = [...rows.times, row.t].filter((time) => time > row.t - RATE_WINDOW_S);
  for (const tile of tiles) {
    const actual = row.values[tile.actual];
    const asked = tile.setpoint === null ? null : row.values[tile.setpoint];
    const latest = rows.latest[tile.id] || { actual: null, setpoint: null, at: null, every: 0 };
    // a value that was not read for this row keeps its last figure, and how old it is
    if (Number.isFinite(actual)) {
      latest.every = latest.at === null ? 0 : now - latest.at;
      latest.at = now;
      latest.actual = actual;
    }
    if (Number.isFinite(asked)) latest.setpoint = asked;
    rows.latest[tile.id] = latest;
    const line = rows.lines[tile.id] || [];
    if (Number.isFinite(actual)) line.push([row.t, actual]);
    rows.lines[tile.id] = line.filter(([time]) => time >= row.t - SPARK_SPAN_S);
  }
}

// The steps between the rows of the last seconds, outages left out.
function rowSteps(rows) {
  const steps = rows.times.slice(1).map((time, index) => time - rows.times[index]);
  return steps.filter((step) => step <= OUTAGE_S);
}

// Rows a second over the last seconds, or null while there is too little to say.
function readRate(rows) {
  const steps = rowSteps(rows);
  const span = steps.reduce((sum, step) => sum + step, 0);
  return span < RATE_NEEDS_S ? null : steps.length / span;
}

// Whether the car gives clearly fewer rows than asked, once most of a window says so.
function slowerThanAsked(rows, hz) {
  const rate = readRate(rows);
  const span = rowSteps(rows).reduce((sum, step) => sum + step, 0);
  return rate !== null && span >= SLOW_NEEDS_S && rate < hz * SLOW_SHARE;
}

// Whether a rate, in rows a second, is too low for the power estimate. A rate that
// is not known yet is not.
function tooSlowForPower(rate) {
  return rate !== null && rate < POWER_NEEDS_HZ;
}

// Rows a second over the whole recording, outages left out as in the rate of the
// last seconds, or null while there is too little to say.
function meanRate(rows) {
  return rows.span < RATE_NEEDS_S ? null : rows.steps / rows.span;
}

// The newest recording that is kept and not being written, or null.
function lastRecording(list, live) {
  const kept = list.filter((recording) => recording.name !== live && recording.start);
  return kept.reduce((last, next) => (last && last.start >= next.start ? last : next), null);
}

// What the bar of a narrow window says while a recording runs, or null: the state
// and the clock, and that the car is made up when it is.
function recBarText(t, rec, now) {
  const state = barState(t, rec, now);
  if (!state) return null;
  return rec.sim ? `${state[1]}${DOT}${t.simulated}` : state[1];
}

// How late a tile's value is, in milliseconds past its usual pace, or 0.
function tileAge(latest, now) {
  return latest.at === null ? 0 : Math.max(0, now - latest.at - latest.every);
}

// How long the recording runs, in seconds, counted from its first row. It goes on
// through an outage. Null before the first row.
function recordedSeconds(rows, now) {
  return rows.first === null ? null : Math.max(0, (now - rows.first) / MS_PER_SECOND);
}

// The line of a tile: where its samples stand in the drawing box, the newest at the
// right edge. A value that does not change is a line through the middle.
function sparkPlaces(line) {
  if (!line.length) return [];
  const end = line[line.length - 1][0];
  const values = line.map(([, value]) => value);
  const [low, high] = [Math.min(...values), Math.max(...values)];
  const middle = (SPARK.top + SPARK.bottom) / 2;
  return line.map(([time, value]) => {
    const x = SPARK.width * (1 - (end - time) / SPARK_SPAN_S);
    const share = high > low ? (value - low) / (high - low) : null;
    const y = share === null ? middle : SPARK.bottom - share * (SPARK.bottom - SPARK.top);
    return [Math.round(x * 10) / 10, Math.round(y * 10) / 10];
  });
}

function sparkline(line) {
  const places = sparkPlaces(line);
  const drawing = svg("svg", {
    class: "sd-spark", viewBox: SPARK.box, preserveAspectRatio: "none", "aria-hidden": "true",
  });
  if (!places.length) return drawing;
  const [x, y] = places[places.length - 1];
  drawing.append(
    svg("polyline", { points: places.map((place) => place.join(",")).join(" ") }),
    svg("circle", { cx: x, cy: y, r: SPARK.dot }),
  );
  return drawing;
}

// One figure of the pane: its name over its value, with a unit and a line under it
// when it has them. `under` is what stands beneath the value, as a list.
// The name over a figure of a recording, with what it means where that is not plain.
function recLabel(text, tip) {
  const label = el("span", "sd-readout__label", text);
  return tip ? tipped(label, tip) : label;
}

function recFigure(label, value, unit, under, large) {
  const node = el("div");
  const figure = el("span", "sd-readout__value", value);
  if (large) figure.classList.add("sd-readout__value--xl");
  const line = el("span");
  line.append(figure);
  if (unit) line.append(el("span", "sd-readout__unit", unit));
  node.append(label, line, ...under);
  return node;
}

// A word and the figure it is about, the figure in the ink of text.
function refLine(word, figure, more) {
  const node = el("span", "sd-readout__ref", `${word} `);
  node.append(el("b", "", figure));
  if (more) node.append(more);
  return node;
}

// The mark and the line that say a rate is too low for the power estimate.
function slowForPower(t, locale) {
  const why = t.tooSlowWhy(formatNumber(POWER_NEEDS_HZ, locale));
  return [status("caution", t.tooSlow), el("span", "sd-readout__ref", why)];
}

// The pane of the three figures read from the wheel, and the file under them.
function recPane(t, rec, about) {
  const { locale, hz, now } = about;
  const seconds = recordedSeconds(rec.taken, now);
  const rate = readRate(rec.taken);
  const slow = slowerThanAsked(rec.taken, hz) ? `${DOT}${t.cantFaster}` : "";
  const under = [refLine(t.requested, formatNumber(hz, locale), slow)];
  if (tooSlowForPower(rate)) under.push(...slowForPower(t, locale));
  // through an adapter the slow read has a plain reason
  if (tooSlowForPower(rate) && about.viaAdapter) {
    under.push(el("span", "sd-readout__ref", about.viaAdapter));
  }
  const rateName = recLabel(t.readRate, t.readRateTip);
  const figures = el("div", "sd-rec");
  figures.append(
    recFigure(recLabel(t.duration), seconds === null ? DASH : clockText(seconds), "", [], true),
    recFigure(recLabel(t.rows), formatNumber(rec.rows, locale), "", [], false),
    recFigure(rateName, formatNumber(rate, locale), t.rowsPerSecond, under, false),
  );
  const pane = el("section", "sd-pane");
  pane.append(figures);
  if (rec.path) {
    const file = el("div", "sd-rec__file");
    const show = smallButton("ghost", about.showInFolder, about.show, "folder", "rec-show");
    file.append(code(recordedName(rec.path), true), show);
    pane.append(file);
  }
  return pane;
}

// One value as a tile: its figure, what was commanded when the car says, and its
// last half minute. Where it comes from and how old it is shows only once it is late.
function recTile(t, tile, rec, about) {
  const latest = rec.taken.latest[tile.id] || { actual: null, setpoint: null, at: null };
  const stale = tileAge(latest, about.now) > STALE_AFTER_MS;
  const age = latest.at === null ? 0 : about.now - latest.at;
  const node = el("div", stale ? "sd-readout sd-readout--stale" : "sd-readout");
  const figure = el("span");
  figure.append(
    el("span", "sd-readout__value", formatNumber(latest.actual, about.locale)),
    el("span", "sd-readout__unit", tile.unit),
  );
  node.append(el("span", "sd-readout__label", tile.label), figure);
  if (latest.setpoint !== null) {
    node.append(refLine(t.setpoint, formatNumber(latest.setpoint, about.locale)));
  }
  if (stale) {
    const seconds = formatNumber(Math.round(age / MS_PER_SECOND), about.locale);
    node.append(el("span", "sd-readout__ref", t.stale(seconds)));
  }
  node.append(sparkline(rec.taken.lines[tile.id] || []));
  return node;
}

// Everything that is recorded, by name, folded away, and what the car does not give.
function recList(t, rec, about) {
  const list = el("details", "sd-details");
  list.id = "rec-list";
  list.open = about.listOpen;
  list.addEventListener("toggle", () => about.onList(list.open));
  const names = el("div", "", `${rec.given.join(", ")}.`);
  if (rec.absent.length) {
    names.append(el("br"), t.absent(rec.absent.join(", ")));
  }
  const head = el("summary", "", t.listHead(rec.given.length));
  head.id = "rec-list-head";
  list.append(head, names);
  const pane = el("section", "sd-pane");
  pane.append(list);
  return pane;
}

function recordMessage(t, rec) {
  if (rec.last === "finished") return t.finished(rec.rows);
  if (rec.last === "nothing") return t.nothing;
  if (rec.last === "failed") return rec.message;
  if (rec.offline) return t.noConnection;
  return rec.link ? t.connected(rec.link) : t.starting;
}

// The state beside the screen's title, as the kind of mark and its word: what is
// going on, never the rate asked for.
function recordState(t, rec) {
  if (rec.last === "finished") return ["ok", t.stDone];
  if (rec.last === "failed") return ["danger", t.stFailed];
  if (rec.last === "nothing") return ["", t.stNothing];
  if (!rec.active) return ["", t.stIdle];
  if (rec.stopping) return ["live", t.stStopping];
  if (rec.offline) return ["danger", t.stOffline];
  return ["live", rec.link ? t.stLive : t.stConnecting];
}

// What the connection bar says on every screen while a recording runs, or null.
function barState(t, rec, now) {
  if (!rec.active) return null;
  if (rec.offline) return ["danger", t.barOffline];
  const seconds = recordedSeconds(rec.taken, now);
  return ["live", seconds === null ? t.stLive : t.barLive(clockText(seconds))];
}

function recordChip(t, rec, now) {
  const state = barState(t, rec, now);
  return state && status(...state);
}

// The file name of a recording, without its folder.
function recordedName(path) {
  return String(path || "").split(/[\\/]/).pop();
}

// A recording that ended well: that it is kept, how long and how many rows it is,
// the way to its charts, and that it was too slow for the power estimate when so.
function recSaved(t, rec, about) {
  const proof = [
    [t.duration, clockText(rec.seconds || 0)],
    [t.rows, formatNumber(rec.rows, about.locale)],
  ];
  const detail = el("div");
  detail.append(code(recordedName(rec.path), false));
  if (tooSlowForPower(meanRate(rec.taken))) {
    const warning = el("div");
    warning.append(...slowForPower(t, about.locale));
    detail.append(warning);
  }
  return confirmBlock(true, t.saved, detail, about.analyse, proof);
}

// The row of the newest recording that is kept: what there is to say of it, and the
// way to its charts. `last` holds what is `said` and `open`.
function recLast(t, last) {
  const row = el("div", "sd-last");
  row.append(
    el("span", "sd-last__k", t.lastRecording), el("span", "sd-last__v", last.said),
    smallButton("secondary", t.openInAnalysis, last.open, null, "rec-last"),
  );
  return row;
}

// When the newest kept recording was, how long it is and, once counted, its pulls.
function lastSaid(t, last, locale) {
  const pulls = last.pulls === null ? null : counted(t.pullCountWords, last.pulls, locale);
  const facts = [shortTitleText(t, last.start, locale), durationText(last.durationS), pulls];
  return facts.filter(Boolean).join(DOT);
}

// `about` carries what the screen needs beside the recording: the language, the rate
// asked for, the clock, and what its buttons do.
function renderRecord(t, rec, about) {
  if (rec.last === "finished" && about.analyse) return [recSaved(t, rec, about)];
  if (!rec.active) {
    // before anything was recorded the button says enough
    const ended = rec.last ? [panel(panelHead(recordMessage(t, rec), null))] : [];
    return about.last ? [...ended, recLast(t, about.last)] : ended;
  }
  const nodes = [recPane(t, rec, about)];
  if (rec.offline || !rec.link) nodes.push(el("p", "note", recordMessage(t, rec)));
  if (rec.tiles.length) {
    const tiles = el("div", "sd-tiles");
    tiles.append(...rec.tiles.map((tile) => recTile(t, tile, rec, about)));
    nodes.push(tiles);
  }
  if (rec.given.length) nodes.push(recList(t, rec, about));
  if (rec.awake !== null) {
    nodes.push(el("p", "caption muted", rec.awake ? t.awakeOn : t.awakeOff));
  }
  return nodes;
}
