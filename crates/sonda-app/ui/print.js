// The page that is printed: what was read, laid out for paper as the design system's
// `sd-print` sets out. Always light, and state is said by shape and word, never by
// colour alone. The first part has no DOM in it, so it can be tested alone.

// Charts of the most marked deviations on the page, at most.
// What the core puts for each hidden character of a VIN (`VIN_HIDDEN` in `uds.rs`).
const VIN_HIDDEN = "\u2022";
const PRINT_CHARTS = 3;
// The drawing of a printed chart, in the units of its viewBox: the whole of it, and
// the room kept around the lines for the figures and the names of the lines.
const PRINT_CHART = { width: 640, height: 170, left: 46, right: 96, top: 12, bottom: 22 };
// Lines across a printed chart, the lowest and the highest value among them.
const PRINT_GRID_LINES = 3;
// The pattern a deviation is filled with on paper; `sd-print` refers to it by name.
const HATCH = { id: "sd-hatch", size: 6, width: 1.2, turn: 45 };
const PRINT_CLASS = "print-sheet";

// The deviation of a trace that is furthest from what was asked.
function worstGap(trace) {
  return trace.gaps.reduce((worst, gap) => {
    return !worst || Math.abs(gap.percent) > Math.abs(worst.percent) ? gap : worst;
  }, null);
}

// The traces that are charted on paper: those with a deviation, the largest first.
function printedTraces(traces, limit) {
  const size = (trace) => Math.abs(worstGap(trace).percent);
  const marked = traces.filter((trace) => trace.gaps.length);
  return marked.sort((a, b) => size(b) - size(a)).slice(0, limit);
}

// Which parts the page has: only what was read is printed.
function printParts(results) {
  const { faults, versions, analysis } = results;
  return {
    faults: Boolean(faults && faults.report),
    versions: Boolean(versions && versions.report),
    analysis: Boolean(analysis && Array.isArray(analysis.traces)),
  };
}

// The points of one line as SVG path data. A missing value breaks the line.
function pathData(xs, ys) {
  let [data, pen] = ["", "M"];
  xs.forEach((x, index) => {
    if (ys[index] === null) {
      pen = "M";
      return;
    }
    data += `${pen}${x.toFixed(1)} ${ys[index].toFixed(1)} `;
    pen = "L";
  });
  return data.trim();
}

// Places the values of a trace in the drawing: time across, value up.
function printScale(trace) {
  const box = PRINT_CHART;
  const values = [...trace.actual, ...(trace.setpoint || [])].filter((value) => value !== null);
  const [low, high] = [Math.min(...values), Math.max(...values)];
  const [from, to] = [trace.t[0], trace.t[trace.t.length - 1]];
  const [wide, tall] = [box.width - box.left - box.right, box.height - box.top - box.bottom];
  const share = (value, start, end) => (end === start ? 0 : (value - start) / (end - start));
  return {
    low, high, from, to,
    x: (time) => box.left + share(time, from, to) * wide,
    y: (value) => box.height - box.bottom - share(value, low, high) * tall,
  };
}

// The time a part was read, as the newest of the times the reads were saved at.
function readTime(results) {
  const times = [results.faults, results.versions]
    .map((reply) => (reply && reply.savedAt ? new Date(reply.savedAt).getTime() : NaN))
    .filter((time) => !Number.isNaN(time));
  return times.length ? new Date(Math.max(...times)) : null;
}

// ---- drawing ----

function printSection(title, ...parts) {
  const section = el("section");
  section.append(el("h2", "", title), ...parts.filter(Boolean));
  return section;
}

// A table for paper. A cell is text or a node; `mono` lists the columns of codes.
function printTable(headers, rows, mono) {
  const table = el("table");
  const head = el("tr");
  head.append(...headers.map((text) => el("th", "", text)));
  const top = el("thead");
  top.append(head);
  const body = el("tbody");
  for (const cells of rows) {
    const row = el("tr");
    cells.forEach((cell, index) => {
      const node = el("td", mono.includes(index) ? "c" : "");
      node.append(cell);
      row.append(node);
    });
    body.append(row);
  }
  table.append(top, body);
  return table;
}

function hatchDefs() {
  const holder = svg("svg", { width: 0, height: 0, class: "print-defs", "aria-hidden": "true" });
  const pattern = svg("pattern", {
    id: HATCH.id, width: HATCH.size, height: HATCH.size, patternUnits: "userSpaceOnUse",
    patternTransform: `rotate(${HATCH.turn})`,
  });
  pattern.append(svg("line", {
    x1: 0, y1: 0, x2: 0, y2: HATCH.size, stroke: "currentColor", "stroke-width": HATCH.width,
  }));
  const defs = svg("defs");
  defs.append(pattern);
  holder.append(defs);
  return holder;
}

// The day of the read the page reports, or today when nothing printed was read.
function readDay(t, results) {
  const when = readTime(results) || new Date();
  return dateText(when, t.locale, { day: "numeric", month: "numeric", year: "numeric" });
}

function printHead(t, results, about) {
  const head = el("header", "sd-print__head");
  const brand = el("div", "print-brand");
  const mark = document.querySelector(".sd-nav__brand .mark");
  if (mark) brand.append(mark.cloneNode(true));
  brand.append(el("span", "", "Sonda"));
  const when = readTime(results) || new Date();
  const stamp = `${readDay(t, results)} ${t.shelf.at} ${timeText(when, t.locale, false)}`;
  const side = el("div", "print-title");
  const app = about.version ? `Sonda ${about.version}` : null;
  side.append(el("h1", "", t.print.title), el("div", "", [stamp, app].filter(Boolean).join(DOT)));
  head.append(brand, side);
  return head;
}

// What is known of the car. A field that was not read is left out, not printed empty.
function printVehicle(t, conn, faults) {
  const report = faults ? faults.report : null;
  const online = report ? report.modules.filter((module) => !module.note).length : null;
  // the car the printed faults were read from, before the car that is connected now
  const vin = report ? report.vin : conn.vin;
  const link = report ? report.link : conn.link;
  // the way is known of the connection that stands, not of an earlier read
  const via = link === conn.link ? viaText(t.adapter, conn) : null;
  const fields = [
    [t.print.vin, vin],
    [t.adapter.via, via],
    [t.print.protocol, link],
    [t.print.modules, online === null ? null : formatNumber(online, t.locale)],
  ];
  const list = el("dl");
  for (const [name, value] of fields.filter((field) => field[1])) {
    const item = el("div");
    item.append(el("dt", "", name), el("dd", "", value));
    list.append(item);
  }
  if (!list.children.length) return null;
  const hidden = Boolean(vin) && vin.includes(VIN_HIDDEN);
  return printSection(t.print.vehicle, list, hidden ? el("p", "", t.print.vinHidden) : null);
}

function printFaultRow(t, module, fault) {
  const { short } = moduleParts(module.name);
  const address = "0x" + module.address.toString(16).toUpperCase().padStart(2, "0");
  const stored = storedText(t.faults, fault, t.locale);
  const meaning = meaningText(t.faults, fault);
  const possible = possibleText(t.faults, fault);
  const said = [meaning, possible, fault.status_text.join("; "), stored].filter(Boolean);
  const state = status(KIND_STATUS[fault.kind] || "", t.faults.kinds[fault.kind] || fault.kind);
  return [fault.code, el("span", "print-keep", `${short} ${address}`), said.join(". "), state];
}

// Every fault that was read, whatever filter the screen has.
function printFaults(t, reply) {
  const modules = reply.report.modules;
  const sorted = faultGroups(modules, FAULT_FILTERS[0]);
  const counts = kindCounts(modules.flatMap((module) => module.faults));
  const clean = sorted.clean.length;
  const title = [
    t.print.faults,
    kindTexts(t.faults, counts, t.locale).join(", "),
    clean ? counted(t.faults.cleanWords, clean, t.locale) : null,
  ].filter(Boolean).join(" \u00b7 ");
  const rows = sorted.groups.flatMap((group) => {
    return group.faults.map((fault) => printFaultRow(t, group.module, fault));
  });
  const p = t.print;
  const silent = sorted.silent.map((module) => module.name).join(", ");
  const note = reply.report.incomplete;
  const engine = reply.engineSilent === true;
  // as on the screen: the engine's silence under its own words, the rest under theirs
  const partial = note && !engine ? [note.dropped ? t.faults.dropped : t.faults.partial] : [];
  const told = [...partial, ...partialRows(t.faults, note, t.locale, engine)];
  if (partial.length) told.push(t.faults.partialFollows);
  return printSection(
    title,
    engine ? el("div", "", `${t.incomplete}. ${t.engineSilent}`) : null,
    ...told.map((row) => el("div", "", row)),
    rows.length ? printTable([p.code, p.module, p.description, p.state], rows, [0]) : null,
    silent ? el("div", "", `${t.faults.silent}: ${silent}`) : null,
  );
}

// `before` says which earlier read the software is compared with, newest first.
function printVersions(t, reply, before) {
  const v = t.versions;
  const held = (reply.compared || [])[before];
  const compared = held ? printedCompare(v.compare, reply, before, t.locale) : [];
  // one code on a line, so a long list cannot push the table off the page
  const list = (items) => {
    const cell = el("div");
    cell.append(...(items && items.length ? items : [DASH]).map((item) => el("div", "", item)));
    return cell;
  };
  const rows = reply.report.modules.map((module) => {
    if (module.note) return [module.name, module.note, DASH, DASH];
    const date = programmedText(v, module, t.locale);
    const when = module.layout_confirmed ? date : `${date}. ${v.unreliable}`;
    return [module.name, when, list(module.calid), list(module.cvn)];
  });
  const verdict = reply.verdict;
  return printSection(
    t.print.software,
    reply.engineSilent ? el("div", "", `${t.incomplete}. ${t.engineSilent}`) : null,
    printTable([t.print.module, v.programmed, t.print.calid, t.print.cvn], rows, [2, 3]),
    el("div", "", v.verdict[verdict.kind](verdictDates(verdict, t.locale))),
    ...compared,
  );
}

function printChartLines(t, trace, scale) {
  const xs = trace.t.map(scale.x);
  const line = (values, name) => {
    const ys = values.map((value) => (value === null ? null : scale.y(value)));
    return svg("path", { class: name, d: pathData(xs, ys) });
  };
  const end = (values) => {
    const value = values ? lastValue(values) : null;
    return value === null ? null : scale.y(value);
  };
  // a sample that no line reaches is a dot, as on screen
  const dots = (values, name) => loneSamples(values).map((index) => (
    svg("circle", { class: name, cx: xs[index], cy: scale.y(values[index]), r: LONE_RADIUS })
  ));
  const [actual, commanded] = labelPlaces(end(trace.actual), end(trace.setpoint), LABEL_GAP);
  const x = PRINT_CHART.width - PRINT_CHART.right + 8;
  const name = (y, text, kind) => svg("text", { class: kind, x, y: y + 4 }, text);
  return [
    trace.setpoint ? line(trace.setpoint, "setpoint") : null,
    line(trace.actual, "actual"),
    ...dots(trace.setpoint || [], "dot dot--ref"),
    ...dots(trace.actual, "dot"),
    commanded === null ? null : name(commanded, t.setpoint, "lbl lbl--ref"),
    actual === null ? null : name(actual, t.actual, "lbl"),
  ].filter(Boolean);
}

// One trace drawn for paper: a deviation is a hatched band, never a colour, and a
// drop a line down the chart at the second `drop`.
// An empty chart for paper: its lines across with their figures, and the seconds
// at both ends. `label` names it for a screen reader.
function printGrid(label, scale, locale) {
  const box = PRINT_CHART;
  const chart = svg("svg", { viewBox: `0 0 ${box.width} ${box.height}`, role: "img" });
  chart.setAttribute("aria-label", label);
  const right = box.width - box.right;
  const figure = (x, y, anchor, text) => {
    return svg("text", { class: "axis", x, y, "text-anchor": anchor }, text);
  };
  for (let step = 0; step < PRINT_GRID_LINES; step += 1) {
    const value = scale.low + ((scale.high - scale.low) * step) / (PRINT_GRID_LINES - 1);
    const y = scale.y(value);
    chart.append(
      svg("line", { class: "grid", x1: box.left, x2: right, y1: y, y2: y }),
      figure(box.left - 6, y + 4, "end", formatNumber(value, locale)),
    );
  }
  const seconds = (value) => `${formatNumber(Math.round(value), locale)} s`;
  chart.append(
    figure(box.left, box.height - 4, "start", seconds(scale.from)),
    figure(right, box.height - 4, "end", seconds(scale.to)),
  );
  return chart;
}

function printChart(t, trace, locale, drop) {
  const box = PRINT_CHART;
  const scale = printScale(trace);
  const chart = printGrid(t.chartLabel(trace.label, trace.gaps.length), scale, locale);
  const floor = box.height - box.bottom;
  for (const gap of trace.gaps) {
    const [from, to] = [scale.x(gap.from), scale.x(gap.to)];
    const band = { class: "gap", x: from, y: box.top, width: to - from, height: floor - box.top };
    chart.append(svg("rect", band));
  }
  if (drop !== undefined) {
    const x = scale.x(drop);
    chart.append(svg("line", { class: "drop", x1: x, x2: x, y1: box.top, y2: floor }));
  }
  chart.append(...printChartLines(t, trace, scale));
  return chart;
}

// The chart of the deepest drop: the value that fell furthest, over its pull, with
// a line at the second of the drop. Null when no pull has a drop.
function printedDrop(a, data, locale) {
  const found = deepestDrop(data.pulls || []);
  const pull = found && data.pulls[found.pull];
  const trace = pull && pullData(data, pull).traces.find((one) => one.id === found.fall.id);
  if (!trace) return null;
  const figure = el("figure", "sd-trace");
  const head = el("div", "sd-trace__head");
  const number = formatNumber(found.pull + 1, locale);
  const fell = a.drop.tipDrop(fallText(found.fall.percent, locale));
  const title = [trace.label, trace.unit, a.drop.inPull(number), fell].join(DOT);
  head.append(el("span", "sd-trace__title", title));
  figure.append(head, printChart(a, trace, locale, pull.drop.at - pull.from));
  return figure;
}

// The acceleration card as printed: its title and the table of the three ranges,
// or the one sentence when no range holds a run.
function printedAccel(t, data, locale) {
  const title = el("b", "", `${t.title}${DOT}${t.best}`);
  if (!measuredRuns(data).length) return [el("p", "", t.none)];
  const rows = printedRuns(t, data.timers, locale);
  return [title, printTable(t.printed, rows, []), el("p", "note", t.foot)];
}

function printAnalysis(t, data) {
  const a = t.analysis;
  const told = summaryOf(a, data, t.locale);
  const said = el("div");
  const pulls = data.pulls || [];
  // a recording with pulls is told by them, as on screen
  const words = told.facts ? formOf(a.pullWords, pulls.length, t.locale) : told.said;
  // "3 deviations across 2 values", but "No deviations" without its nought
  const counted = told.count ? `${formatNumber(told.count, t.locale)} ${words}` : words;
  const detail = told.detail ? capital(told.detail) : "";
  const closed = detail && !detail.endsWith(".") ? `${detail}.` : detail;
  // the two rows stand between the count and what they mean
  const facts = told.facts ? [summaryList(told.facts)] : [];
  said.append(el("b", "", told.plain || counted), ...facts, closed ? ` ${closed}` : "");
  const start = startOf(data.name);
  const rows = printedDrops(a.panelNames, pulls, start, t.locale);
  const table = rows.length ? printTable(a.drop.printed, rows, []) : null;
  const figures = printedTraces(data.traces, PRINT_CHARTS).map((trace) => {
    const figure = el("figure", "sd-trace");
    const head = el("div", "sd-trace__head");
    const worst = percentText(worstGap(trace).percent, t.locale);
    const title = `${trace.label} \u00b7 ${trace.unit} \u00b7 ${t.print.deviation(worst)}`;
    head.append(el("span", "sd-trace__title", title));
    figure.append(head, printChart(a, trace, t.locale));
    return figure;
  });
  const when = titleText(t.shelf, start, t.locale);
  const deepest = printedDrop(a, data, t.locale);
  const timed = printedAccel(a.accel, data, t.locale);
  const parts = [said, ...timed, table, deepest, ...figures];
  return printSection(`${t.print.analysis} \u00b7 ${when}`, ...parts);
}

// The whole page. `results` is what the screens read. `about` holds what is known of
// the connection, the app's own version when it is known, and whether the car that
// was read is the simulated one.
function printSheet(t, results, about) {
  const parts = printParts(results);
  const sheet = el("div", `sd-print ${PRINT_CLASS}`);
  sheet.dataset.theme = "light";
  const foot = el("footer", "sd-print__foot");
  foot.append(el("span", "", t.print.readOnly), el("span", "", readDay(t, results)));
  sheet.append(...[
    hatchDefs(),
    printHead(t, results, about),
    about.sim ? el("div", "", t.simNote) : null,
    printVehicle(t, about.conn, parts.faults ? results.faults : null),
    parts.faults ? printFaults(t, results.faults) : null,
    parts.versions ? printVersions(t, results.versions, about.before) : null,
    // an open comparison is what Analysis shows, so it is what is printed of it
    about.pair ? printPair(t, about.pair) : null,
    parts.analysis && !about.pair ? printAnalysis(t, results.analysis) : null,
    foot,
  ].filter(Boolean));
  return sheet;
}
