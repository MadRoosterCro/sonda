// Two recordings side by side in the Analysis view (design system,
// components/ScreenUsporedba): their figures in a table, and one pull of each on
// the same charts, counted from where full throttle began. Nothing here says which
// drive is the better one.

// How many recordings a comparison takes.
const PAIR_SIZE = 2;
const PAIR_LETTERS = ["A", "B"];
const PAIR_IDS = { open: "shelf-compare", swap: "pair-swap" };
const PAIR_STEP_ID = (letter, name) => `pair-${letter}-${name}`;
// A difference says its sign, and its minus is the true one.
const MINUS = "\u2212";
const NO_FIGURE = "\u2013";

// The older of two recordings is A. Their names hold the moment they began; a
// name that does not say it goes by its letters.
function pairNames(names) {
  const began = (name) => (startOf(name) ? startOf(name).getTime() : null);
  const known = (a, b) => began(a) !== null && began(b) !== null;
  return [...names].sort((a, b) => (known(a, b) ? began(a) - began(b) : a.localeCompare(b)));
}

// The figures of one recording that the table compares. `drops` is null when no
// pull could be checked, `deviating` when the car gave no commanded value to
// compare with, `power` when none was worked out.
function pairFigures(data) {
  const pulls = data.pulls || [];
  const gaps = allGaps(data.traces);
  const compared = data.traces.some((trace) => Array.isArray(trace.setpoint));
  const power = data.car_known && data.power ? data.power.best_kw : null;
  return {
    pulls: pulls.length,
    // no pull could be checked for a drop: nothing is known of them
    drops: dropCounts(pulls).checked ? pulls.filter(hasDrop).length : null,
    deviating: compared ? pulls.filter((pull) => gapsIn(gaps, pull).length).length : null,
    power: power === undefined ? null : power,
    runs: data.timers || [],
  };
}

// B less A with its sign, to `digits` decimals; a zero has none.
function signedText(value, digits, locale) {
  const shape = { minimumFractionDigits: digits, maximumFractionDigits: digits };
  const size = new Intl.NumberFormat(locale, shape).format(Math.abs(value));
  const zero = Number(Math.abs(value).toFixed(digits)) === 0;
  if (zero) return size;
  return `${value < 0 ? MINUS : "+"}${size}`;
}

// One row of the table: both values as text, and the difference, which is a dash
// when it is not worked out and `muted` when it says no change.
function pairRow(label, sides, unit, digits, locale) {
  const [a, b] = sides;
  const text = (value) => {
    if (value === null) return NO_FIGURE;
    const shape = { minimumFractionDigits: digits, maximumFractionDigits: digits };
    return `${new Intl.NumberFormat(locale, shape).format(value)}${unit}`;
  };
  const known = a !== null && b !== null;
  const diff = known ? `${signedText(b - a, digits, locale)}${unit}` : NO_FIGURE;
  const muted = !known || Number((b - a).toFixed(digits)) === 0;
  return { label, a: text(a), b: text(b), diff, muted, notes: [null, null] };
}

// The row of one speed range: the times are compared only when both were driven
// at full throttle; any other state is written small under its time.
function runPairRow(t, runs, locale) {
  const [a, b] = runs;
  const seconds = (run) => (run.seconds === null ? null : run.seconds);
  const row = pairRow(rangeText(a), [seconds(a), seconds(b)], "\u00a0s", 1, locale);
  const states = runs.map(runState);
  row.notes = states.map((state) => (
    state === "part" || state === "unknown" ? t.accel.states[state] : null
  ));
  const both = states.every((state) => state !== "none");
  if (both && !states.every((state) => state === "full")) {
    Object.assign(row, { diff: t.compare.notComparable, muted: true });
  }
  return row;
}

// The rows of the table. The count of pulls has no difference: two drives are not
// of one length.
// `ways` are the words for what a recording was made through.
function pairRows(t, pair, locale, ways) {
  const [a, b] = pair.map(pairFigures);
  const whole = (label, sides, unit = "") => pairRow(label, sides, unit, 0, locale);
  const pulls = { ...whole(t.compare.pulls, [a.pulls, b.pulls]), diff: NO_FIGURE, muted: true };
  const power = whole(t.compare.power, [a.power, b.power], "\u00a0kW");
  const about = (text) => (text === NO_FIGURE ? text : t.compare.about(text));
  Object.assign(power, { a: about(power.a), b: about(power.b) });
  const ranges = a.runs.map((run, index) => [run, b.runs[index]]).filter((runs) => runs[1]);
  return [
    ...pairVia(ways, pair),
    pulls,
    whole(capital(t.drop.withDrop), [a.drops, b.drops]),
    whole(capital(t.drop.withDeviation), [a.deviating, b.deviating]),
    power,
    ...ranges.map((runs) => runPairRow(t, runs, locale)),
  ];
}

// The first row when the two recordings were made in different ways, which says
// why one of them has fewer rows a second. No row when either does not say.
function pairVia(t, pair) {
  const [a, b] = pair.map((data) => viaText(t, { via: data.via }));
  if (!a || !b || a === b) return [];
  return [{ label: t.via, a, b, diff: NO_FIGURE, muted: true, notes: [null, null] }];
}

// The pull a recording first shows in the comparison: the one with the deepest
// drop, or else the longest. Null when it has none.
function firstPairPull(pulls) {
  if (!pulls.length) return null;
  const deepest = deepestDrop(pulls);
  if (deepest) return deepest.pull;
  const length = (pull) => pull.to - pull.from;
  const longer = (best, pull, index) => (length(pull) > length(pulls[best]) ? index : best);
  return pulls.reduce(longer, 0);
}

// What stands above the table when it applies: that the cars differ, that one
// recording is of the simulated car. Chassis numbers are compared as the core
// gives them, so with their ends hidden two cars of one model look the same.
function pairWarnings(t, pair, recordings) {
  const [a, b] = pair.map((data) => data.vin);
  const said = [];
  if (a && b && a !== b) said.push(t.differentCars);
  if (recordings.filter((recording) => recording.sim).length === 1) said.push(t.oneSimulated);
  return said;
}

// The panels of the comparison: one value in each, A's line and B's cut to their
// pulls and counted from the start of full throttle. A panel is drawn only when
// both recordings have a value of it, the same one; B's line is the dashed one.
function pairPanels(t, pair, pulls) {
  const shown = (data, index) => pullData(data, data.pulls[pulls[index]]);
  const [first, second] = pair.map((data, index) => recordingPanels(t, shown(data, index)));
  return first.map((panel) => {
    const other = second.find((one) => one.id === panel.id) || { traces: [] };
    const same = (trace) => other.traces.find((one) => one.id === trace.id);
    // the first value of the panel that both pulls have
    const mine = panel.traces.find(same);
    const lines = mine ? [mine, same(mine)] : [];
    const both = lines.length > 0;
    const traces = both ? lines.map((line, index) => ({
      ...line, setpoint: null, gaps: [], label: PAIR_LETTERS[index], dashed: index === 1,
    })) : [];
    return { ...panel, traces, deviates: false, falls: false, timed: false, marked: false };
  });
}

// The seconds the charts span: from the lead before full throttle to the end of
// the longer pull.
function pairSpan(pair, pulls) {
  const spans = pair.map((data, index) => pullSpan(data.pulls[pulls[index]]));
  return [Math.min(...spans.map((span) => span[0])), Math.max(...spans.map((span) => span[1]))];
}

// What names each recording in a picture and on paper: its day and its pull,
// "Utorak, 22. 12. 2026. u 18:30 · vuča 5 od 14". One without pulls has its day.
function pairLegend(t, shelf, shown, locale) {
  return shown.names.map((name, index) => {
    const count = (shown.both[index].pulls || []).length;
    const day = titleText(shelf, startOf(name), locale);
    return count ? `${day}${DOT}${t.pullOf(shown.pulls[index] + 1, count)}` : day;
  });
}

// The panels of the comparison that are drawn: those chosen, as on screen.
function pairDrawn(t, shown) {
  const all = pairPanels(t, shown.both, shown.pulls);
  return drawnPanels(all, shownPicks(all, shown.picks, []), PANEL_MAX);
}

// Every text and measure of the comparison's picture. `shown` holds the two
// recordings in order: their names, data, pulls and whether one is simulated.
// No VIN, as on the picture of one recording.
function pairPicture(t, shown, pinned) {
  const a = t.analysis;
  return {
    title: a.compare.title, sub: a.compare.aligned,
    legend: pairLegend(a, t.shelf, shown, t.locale),
    sim: shown.sim ? t.conn.sim : null, vin: null,
    panels: pairDrawn(a, shown), span: pairSpan(shown.both, shown.pulls),
    pinned, locale: t.locale, full: null, run: null, said: [], drops: [],
    footLeft: shown.names.join(DOT), footRight: pictureStamp(t),
  };
}

// ---- drawing ----

function pairLetter(index) {
  return el("span", index ? "sd-ab sd-ab--b" : "sd-ab", PAIR_LETTERS[index]);
}

function pairCell(kind, text, side, note) {
  const cell = el("td", kind, text);
  cell.dataset.k = side;
  if (note) cell.append(el("small", "", note));
  return cell;
}

// The table of figures. `titles` are the moments the two recordings began.
function pairTable(t, rows, titles, narrow) {
  const table = el("table", narrow ? "sd-cmp sd-cmp--stack pair-table" : "sd-cmp pair-table");
  const top = el("tr");
  top.append(el("th"), ...titles.map((title, index) => {
    const cell = el("th", "num");
    cell.append(pairLetter(index), title);
    return cell;
  }), el("th", "num", t.difference));
  const head = el("thead");
  head.append(top);
  const body = el("tbody");
  for (const row of rows) {
    const line = el("tr");
    line.append(
      el("td", "", row.label),
      pairCell("num", row.a, PAIR_LETTERS[0], row.notes[0]),
      pairCell("num", row.b, PAIR_LETTERS[1], row.notes[1]),
      pairCell(row.muted ? "diff muted" : "diff", row.diff, t.differenceShort),
    );
    body.append(line);
  }
  table.append(head, body);
  return table;
}

// The arrows through the pulls of one of the two recordings: "A 5 / 14".
function pairStepper(t, index, count, shown, go) {
  const letter = PAIR_LETTERS[index];
  const stepper = el("span", "sd-stepper");
  const step = (forward, label, name) => {
    const next = pullStep(count, shown, forward);
    const said = `${label}${DOT}${letter}`;
    const node = setTip(iconButton(said, said, name, () => go(index, next)), said);
    node.id = PAIR_STEP_ID(letter, name);
    node.disabled = next === shown;
    return node;
  };
  const place = el("span", "sd-stepper__n", `${shown + 1} / ${count}`);
  place.setAttribute("aria-label", `${letter}${DOT}${t.pullOf(shown + 1, count)}`);
  stepper.append(
    pairLetter(index), step(false, t.prevPull, "prev"), place, step(true, t.nextPull, "next"),
  );
  return stepper;
}

// The charts of one pull from each recording, with the choice of pulls and panels
// above them.
function pairFigure(t, pair, common, chart) {
  const all = pairPanels(t, pair, chart.pulls);
  const shown = drawnPanels(all, chart.shown, PANEL_MAX);
  const figure = el("figure", "sd-trace");
  const head = el("div", "sd-trace__head");
  const nav = el("div", "sd-toolbar");
  nav.append(el("span", "note", t.compare.pull));
  pair.forEach((data, index) => {
    nav.append(pairStepper(t, index, data.pulls.length, chart.pulls[index], chart.setPull));
  });
  nav.append(el("span", "note", t.compare.aligned));
  const tools = el("div", "sd-trace__tools");
  tools.append(panelPicker(t, all, chart, common.locale));
  head.append(nav, tools);
  if (!shown.length) {
    figure.append(head, emptyPanels(t));
    return figure;
  }
  tools.append(pictureButton(common.picture, false, chart.savePicture, false));
  const view = { locale: common.locale, span: pairSpan(pair, chart.pulls), drops: [] };
  view.room = readRoom(t, shown, common.locale);
  const body = el("div", "trace-wide");
  body.append(stackedPanels(t, shown, view, () => {}).panels);
  figure.append(head, body);
  framePicture(figure, common, chart.picture, chart.pictureActions);
  return figure;
}

// The whole comparison: its title with the swap, the warnings, the table, the
// note, and the charts or why there are none.
function renderPair(t, pair, common, chart) {
  const c = t.compare;
  const title = el("div", "sd-toolbar");
  const swap = smallButton("ghost", c.swap, chart.swap, null, PAIR_IDS.swap);
  title.append(el("h3", "sd-toolbar__title", c.title), swap);
  const warnings = pairWarnings(c, pair, chart.recordings).map((text) => {
    const node = el("div", "sd-notice sd-notice--caution sd-notice--block");
    node.setAttribute("role", "status");
    node.append(shelfIcon("warning"), el("div", "", text));
    return node;
  });
  const pane = el("section", "sd-pane");
  const rows = pairRows(t, pair, common.locale, common.adapter);
  pane.append(pairTable(c, rows, chart.titles, chart.narrow));
  const parts = [title, ...warnings];
  // a stacked table has no head, so the two recordings are named above it
  if (chart.narrow) {
    const named = el("p", "note");
    chart.titles.forEach((text, index) => named.append(pairLetter(index), `${text} `));
    parts.push(named);
  }
  parts.push(pane, el("p", "sd-note", c.note));
  const without = pair.findIndex((data) => !(data.pulls || []).length);
  if (without >= 0) parts.push(empty(t.noPulls, c.noPulls(PAIR_LETTERS[without]), null, true));
  else parts.push(pairFigure(t, pair, common, chart));
  return parts;
}

// ---- on paper ----

// A piece of a recording's line, as it is drawn in the chart.
function pairSwatch(index) {
  const g = PICTURE_LEGEND;
  const node = svg("svg", { viewBox: `0 0 ${g.swatch} ${g.badge}`, "aria-hidden": "true" });
  Object.assign(node.style, { width: `${g.swatch}px`, height: `${g.badge}px` });
  const line = { x1: 0, x2: g.swatch, y1: g.badge / 2, y2: g.badge / 2, "stroke-width": g.line };
  line.stroke = index ? "var(--trace-b)" : "var(--trace-actual)";
  if (index) line["stroke-dasharray"] = DASH_SHAPE.join(" ");
  node.append(svg("line", line));
  return node;
}

// The two rows that name the recordings and are the legend of the chart. `vins`
// has a chassis number for each row, or none.
function printedLegend(texts, vins) {
  const rows = el("div", "pair-legend");
  texts.forEach((text, index) => {
    const row = el("div", "pair-legend__row");
    const vin = vins[index] ? `${DOT}${vins[index]}` : "";
    row.append(pairSwatch(index), pairLetter(index), `${text}${vin}`);
    rows.append(row);
  });
  return rows;
}

// The chassis numbers beside the rows: each recording's own when the cars differ,
// and otherwise the one of both under the rows.
function pairVins(t, both) {
  const vins = both.map((data) => data.vin || null);
  const said = (vin) => (vin ? `${t.conn.vin} ${vin}` : null);
  if (vins[0] === vins[1]) return { rows: [null, null], under: said(vins[0]) };
  return { rows: vins.map(said), under: null };
}

// One value of both recordings drawn for paper: A solid, B dashed, each with its
// letter at the end of its line.
function printedPairChart(t, panel, span, locale) {
  const values = panel.traces.flatMap((trace) => trace.actual);
  const scale = printScale({ actual: values, setpoint: null, t: span });
  const chart = printGrid(panel.traces.map((trace) => trace.label).join(" "), scale, locale);
  const ends = panel.traces.map((trace) => {
    const last = lastValue(trace.actual);
    return last === null ? null : scale.y(last);
  });
  const places = labelPlaces(ends[0], ends[1], LABEL_GAP);
  const x = PRINT_CHART.width - PRINT_CHART.right + 8;
  panel.traces.forEach((trace, index) => {
    const ys = trace.actual.map((value) => (value === null ? null : scale.y(value)));
    // B is the same line, dashed and in its own colour
    const line = { class: index ? "actual sB" : "actual", d: pathData(trace.t.map(scale.x), ys) };
    chart.append(svg("path", line));
    if (places[index] === null) return;
    const name = index ? "lbl s2" : "lbl";
    chart.append(svg("text", { class: name, x, y: places[index] + 4 }, PAIR_LETTERS[index]));
  });
  return chart;
}

// The comparison as one part of the printed page: the two recordings, what to
// know before reading the numbers, the table, the note, and the charts under
// their legend.
function printPair(t, shown) {
  const a = t.analysis;
  const c = a.compare;
  const texts = pairLegend(a, t.shelf, shown, t.locale);
  const vins = pairVins(t, shown.both);
  const warnings = pairWarnings(c, shown.both, shown.recordings).map((text) => el("p", "", text));
  const titles = texts.map((text, index) => `${PAIR_LETTERS[index]}${DOT}${shown.titles[index]}`);
  const cell = (text, note) => (note ? `${text} (${note})` : text);
  const rows = pairRows(a, shown.both, t.locale, t.adapter).map((row) => (
    [row.label, cell(row.a, row.notes[0]), cell(row.b, row.notes[1]), row.diff]
  ));
  // as on screen, a recording without pulls leaves nothing to chart, and says so
  const without = shown.both.findIndex((data) => !(data.pulls || []).length);
  const panels = without < 0 ? pairDrawn(a, shown) : [];
  const span = panels.length ? pairSpan(shown.both, shown.pulls) : null;
  const figures = panels.map((panel) => {
    const figure = el("figure", "sd-trace");
    const head = el("div", "sd-trace__head");
    head.append(el("span", "sd-trace__title", panelTitle(a, panel)));
    figure.append(head, printedPairChart(a, panel, span, t.locale));
    return figure;
  });
  const section = printSection(
    c.title,
    printedLegend(texts, vins.rows), vins.under ? el("p", "note", vins.under) : null,
    ...warnings,
    printTable(["", ...titles, c.difference], rows, []), el("p", "note", c.note),
    without < 0 ? null : el("p", "", c.noPulls(PAIR_LETTERS[without])),
    figures.length ? printedLegend(texts, [null, null]) : null,
    figures.length ? el("p", "note", c.aligned) : null,
    ...figures,
  );
  // longer than what is left of a page: it breaks between its charts, not before it
  section.classList.add("print-flow");
  return section;
}
