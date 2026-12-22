// Draws the recorded values over time with uPlot: actual as a solid line, commanded
// as a dashed one, a deviation as the filled space between them. Every value has its
// own panel on the same time axis, and the cursor moves through all of them at once.

const SVG_NS = "http://www.w3.org/2000/svg";
const CHART_HEIGHT = 200;
// A deviation comes from the core in percent; Intl takes a share of one.
const PERCENT = 100;
// The key that makes the charts large, and the one that puts them back.
const SIZE_KEYS = { expand: "F", collapse: "Esc" };
// A step of the cursor with Shift held, in seconds of the recording.
const LONG_STEP_S = 1;
// The mark at the end of the actual line: a circle of this radius.
const END_MARK_RADIUS = 3.5;
const SYNC_KEY = "sonda-traces";
const LABEL_ROOM = 76;
// The least room between the names of two lines that end close together.
const LABEL_GAP = 14;
// Charts on screen, so they can be redrawn in the other theme and let go afterwards.
let liveCharts = [];

function svg(tag, attributes, text) {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [name, value] of Object.entries(attributes || {})) node.setAttribute(name, value);
  if (text !== undefined) node.textContent = text;
  return node;
}

// The design system's colours as the page has them now. A canvas cannot use CSS
// variables, so they are read again whenever the theme changes.
function chartColors() {
  const style = getComputedStyle(document.documentElement);
  const read = (name) => style.getPropertyValue(name).trim();
  return {
    actual: read("--trace-actual"), setpoint: read("--trace-setpoint"), line: read("--line"),
    muted: read("--ink-muted"), ink: read("--ink"), danger: read("--danger"),
    tint: read("--danger-tint"), surface: read("--surface"), font: read("--font-sans"),
  };
}

function percentText(percent, locale) {
  return formatPercent(percent / PERCENT, locale, true);
}

// Two extra series that exist only inside a deviation: the higher and the lower of
// actual and commanded. The fill between them is the deviation.
function gapEdges(trace) {
  const inGap = (time) => trace.gaps.some((gap) => time >= gap.from && time <= gap.to);
  const edge = (pick) => trace.t.map((time, index) => {
    const [actual, commanded] = [trace.actual[index], trace.setpoint[index]];
    if (actual === null || commanded === null || !inGap(time)) return null;
    return pick(actual, commanded);
  });
  return [edge(Math.max), edge(Math.min)];
}

function chartData(trace) {
  const data = [trace.t, trace.actual];
  if (trace.setpoint) data.push(trace.setpoint, ...gapEdges(trace));
  return data;
}

function lastValue(values) {
  for (let index = values.length - 1; index >= 0; index -= 1) {
    if (values[index] !== null) return values[index];
  }
  return null;
}

// Where the names of the two lines stand: at the ends of the lines, moved apart when
// the ends are closer than `room`. `null` for a line that is not there.
function labelPlaces(actual, commanded, room) {
  if (actual === null || commanded === null || Math.abs(actual - commanded) >= room) {
    return [actual, commanded];
  }
  const middle = (actual + commanded) / 2;
  const up = actual <= commanded ? -1 : 1;
  return [middle + (up * room) / 2, middle - (up * room) / 2];
}

// Where the actual line ends, across the chart.
function lastX(plot, trace) {
  let index = trace.actual.length - 1;
  while (index > 0 && trace.actual[index] === null) index -= 1;
  return plot.valToPos(trace.t[index], "x", true);
}

// Names the lines where they end, in place of a legend. Close ends are moved apart.
function drawLabels(plot, t, trace, colors, locale) {
  const ratio = window.devicePixelRatio || 1;
  const ctx = plot.ctx;
  const x = plot.bbox.left + plot.bbox.width + 8 * ratio;
  const at = (values) => {
    const value = values ? lastValue(values) : null;
    return value === null ? null : plot.valToPos(value, "y", true);
  };
  const room = LABEL_GAP * ratio;
  const [actual, commanded] = labelPlaces(at(trace.actual), at(trace.setpoint), room);
  ctx.save();
  // the mark of the first series, a circle, where the actual line ends
  const end = at(trace.actual);
  if (end !== null) {
    ctx.fillStyle = colors.ink;
    ctx.beginPath();
    ctx.arc(lastX(plot, trace), end, END_MARK_RADIUS * ratio, 0, 2 * Math.PI);
    ctx.fill();
  }
  ctx.textAlign = "left";
  ctx.textBaseline = "middle";
  // a live line is named by its newest figure, a recorded one by what it is
  const newest = `${formatNumber(lastValue(trace.actual), locale)} ${trace.unit}`;
  for (const [y, text, weight, color] of [
    [commanded, t.setpoint, 400, colors.muted],
    [actual, trace.live ? newest : t.actual, 600, colors.ink],
  ]) {
    if (y === null) continue;
    ctx.font = `${weight} ${12 * ratio}px ${colors.font}`;
    ctx.fillStyle = color;
    ctx.fillText(text, x, y);
  }
  ctx.restore();
}

// The charted samples inside a deviation that have both values. A long recording is
// thinned for drawing, so a short deviation can be left with one sample or none.
function gapSamples(trace, gap) {
  const inside = [];
  trace.t.forEach((time, index) => {
    const both = trace.actual[index] !== null && trace.setpoint[index] !== null;
    if (both && time >= gap.from && time <= gap.to) inside.push(index);
  });
  return inside;
}

// Marks each deviation and writes how far off it is. The fill between the lines needs
// two samples; with fewer, a strip over the stretch keeps the deviation visible.
function drawGaps(plot, trace, colors, locale) {
  const ratio = window.devicePixelRatio || 1;
  const ctx = plot.ctx;
  ctx.save();
  ctx.font = `600 ${12 * ratio}px ${colors.font}`;
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  for (const gap of trace.gaps) {
    const samples = gapSamples(trace, gap);
    const middle = (gap.from + gap.to) / 2;
    let y = plot.bbox.top + plot.bbox.height / 2;
    if (samples.length < 2) {
      const from = plot.valToPos(gap.from, "x", true);
      const width = Math.max(plot.valToPos(gap.to, "x", true) - from, 2 * ratio);
      ctx.fillStyle = colors.tint;
      ctx.fillRect(from, plot.bbox.top, width, plot.bbox.height);
    } else {
      const off = (index) => Math.abs(trace.t[index] - middle);
      const index = samples.reduce((best, next) => (off(next) < off(best) ? next : best));
      y = plot.valToPos((trace.actual[index] + trace.setpoint[index]) / 2, "y", true);
    }
    ctx.fillStyle = colors.danger;
    ctx.fillText(percentText(gap.percent, locale), plot.valToPos(middle, "x", true), y);
  }
  ctx.restore();
}

function chartSeries(trace, colors) {
  const quiet = { stroke: "transparent", width: 0, points: { show: false } };
  const series = [{}, { stroke: colors.actual, width: 2, points: { show: false } }];
  if (!trace.setpoint) return series;
  const dashed = { stroke: colors.setpoint, width: 1.5, dash: [6, 4], points: { show: false } };
  return [...series, dashed, quiet, quiet];
}

// `nowLabel` names the right edge of a chart whose time is counted back from now.
function chartAxes(colors, locale, nowLabel) {
  const font = `12px ${colors.font}`;
  const number = (value) => formatNumber(Math.round(value * 100) / 100, locale);
  const moment = (value) => (nowLabel && value === 0 ? nowLabel : `${number(value)} s`);
  const base = { stroke: colors.muted, font, ticks: { show: false } };
  return [
    {
      ...base, grid: { show: false },
      values: (plot, splits) => splits.map(moment),
    },
    {
      ...base, size: 56, space: 56,
      grid: { stroke: colors.line, width: 1 },
      values: (plot, splits) => splits.map(number),
    },
  ];
}

// `view` holds the language, the chart width and the time span all panels share.
// `onIndex` gets the sample under the cursor, or null when the cursor leaves.
function chartOptions(t, trace, view, onIndex) {
  const { locale, width, span } = view;
  const colors = chartColors();
  const hooks = {
    setCursor: [(plot) => onIndex(Number.isInteger(plot.cursor.idx) ? plot.cursor.idx : null)],
    draw: [(plot) => {
      if (trace.setpoint) drawGaps(plot, trace, colors, locale);
      drawLabels(plot, t, trace, colors, locale);
    }],
  };
  return {
    width, height: CHART_HEIGHT, padding: [8, LABEL_ROOM, 0, 0],
    legend: { show: false },
    scales: { x: { time: false, range: span } },
    cursor: {
      y: false, drag: { x: false, y: false }, sync: { key: SYNC_KEY },
      points: {
        // only the actual line gets a point under the cursor
        size: (plot, index) => (index === 1 ? 8 : 0),
        width: (plot, index) => (index === 1 ? 2 : 0),
        fill: colors.surface, stroke: colors.ink,
      },
    },
    bands: trace.setpoint ? [{ series: [3, 4], fill: colors.tint }] : [],
    series: chartSeries(trace, colors),
    axes: chartAxes(colors, locale, view.nowLabel),
    hooks,
  };
}

// What the cursor is over, in words: time, actual and commanded.
function readingText(t, trace, index, locale) {
  const value = (v) => `${formatNumber(v, locale)} ${trace.unit}`;
  const parts = [`${formatNumber(trace.t[index], locale)} s`];
  if (trace.actual[index] !== null) parts.push(`${t.actual} ${value(trace.actual[index])}`);
  const commanded = trace.setpoint ? trace.setpoint[index] : null;
  if (commanded !== null) parts.push(`${t.setpoint} ${value(commanded)}`);
  return parts.join(" \u00b7 ");
}

// Builds the chart once its box has a width, and again when the width changes.
function mountChart(holder, build) {
  const chart = { plot: null, width: 0, build, holder };
  chart.draw = () => {
    if (chart.plot) chart.plot.destroy();
    chart.plot = chart.width ? chart.build(chart.width) : null;
  };
  chart.watch = new ResizeObserver(() => {
    const width = Math.floor(holder.clientWidth);
    if (width === chart.width) return;
    chart.width = width;
    chart.draw();
  });
  chart.watch.observe(holder);
  liveCharts.push(chart);
  return chart;
}

// Lets go of the charts that are no longer on the page.
function sweepCharts() {
  for (const chart of liveCharts.filter((entry) => !entry.holder.isConnected)) {
    chart.watch.disconnect();
    if (chart.plot) chart.plot.destroy();
  }
  liveCharts = liveCharts.filter((entry) => entry.holder.isConnected);
}

// The deviations again as text, so the finding does not depend on seeing the chart.
function gapList(t, trace, locale) {
  const seconds = (v) => formatNumber(Math.round(v * 10) / 10, locale);
  return trace.gaps.map((gap) => {
    const off = percentText(gap.percent, locale);
    return el("p", "note", t.gap(off, seconds(gap.from), seconds(gap.to)));
  });
}

// A small button with only an icon: it makes the charts large, or small again.
function sizeButton(t, kind, run) {
  const label = kind === "expand" ? t.enlarge : t.shrink;
  const node = iconButton(label, `${label} (${SIZE_KEYS[kind]})`, kind, run);
  node.classList.add("chart-size");
  return node;
}

// The box a chart is drawn in, and the chart. `onIndex` hears of the cursor.
function chartHolder(t, trace, view, onIndex) {
  const holder = el("div", "chart");
  holder.setAttribute("role", "img");
  holder.setAttribute("aria-label", t.chartLabel(trace.label, trace.gaps.length));
  const chart = mountChart(holder, (width) => {
    const options = chartOptions(t, trace, { ...view, width }, onIndex);
    return new uPlot(options, chartData(trace), holder);
  });
  return { holder, chart };
}

// `expand` makes the charts large; a double click on the chart does the same.
function traceFigure(t, trace, view, expand) {
  const figure = el("figure", "sd-trace");
  const reading = el("div", "sd-code sd-code--muted reading", t.hover);
  const head = el("div", "sd-trace__head");
  const title = el("span", "sd-trace__title", `${trace.label} \u00b7 ${trace.unit}`);
  const flag = trace.gaps.length ? status("danger", t.deviates) : null;
  head.append(...[title, flag, sizeButton(t, "expand", expand)].filter(Boolean));
  const onIndex = (index) => {
    reading.textContent = index === null ? t.hover : readingText(t, trace, index, view.locale);
  };
  const { holder } = chartHolder(t, trace, view, onIndex);
  holder.addEventListener("dblclick", expand);
  figure.append(head, reading, holder, ...gapList(t, trace, view.locale));
  return figure;
}

// What the cursor is over, one chip for each line of each panel, after the time.
function readChips(t, traces, time, locale) {
  const chip = (name, text) => {
    const node = el("span", "sd-chip");
    node.append(el("b", "", name), text);
    return node;
  };
  const chips = [chip("T", time === null ? DASH : `${formatNumber(time, locale)} s`)];
  for (const trace of traces) {
    const index = time === null ? -1 : sampleAt(trace.t, time);
    const value = (values) => {
      const found = index < 0 || !values ? null : values[index];
      return found === null ? DASH : `${formatNumber(found, locale)} ${trace.unit}`;
    };
    chips.push(chip(trace.label, value(trace.actual)));
    const asked = `${trace.label} \u00b7 ${t.setpoint}`;
    if (trace.setpoint) chips.push(chip(asked, value(trace.setpoint)));
  }
  return chips;
}

// The sample of a sorted list of times that is closest to `time`.
function nearestIndex(times, time) {
  let best = 0;
  times.forEach((at, index) => {
    if (Math.abs(at - time) < Math.abs(times[best] - time)) best = index;
  });
  return best;
}

// The sample a reading at `time` may be taken from, or -1: each trace has its own
// times, and a sample further away than its neighbours are is not a reading of it.
function sampleAt(times, time) {
  if (!times.length) return -1;
  const index = nearestIndex(times, time);
  const apart = (a, b) => (a < 0 || b >= times.length ? 0 : times[b] - times[a]);
  const reach = Math.max(apart(index - 1, index), apart(index, index + 1));
  return Math.abs(times[index] - time) <= reach ? index : -1;
}

// Every moment any panel has a sample for, in order: what the arrow keys step along.
function allTimes(traces) {
  return [...new Set(traces.flatMap((trace) => trace.t))].sort((a, b) => a - b);
}

// Every marked stretch of every panel, in the order they happened.
function allGaps(traces) {
  const found = traces.flatMap((trace) => trace.gaps.map((gap) => ({ trace, gap })));
  return found.sort((a, b) => a.gap.from - b.gap.from);
}

// The time the cursor goes to for a key: a sample on, or a second with Shift.
function steppedTime(times, time, forward, long) {
  const sign = forward ? 1 : -1;
  const [first, last] = [times[0], times[times.length - 1]];
  if (time === null) return forward ? first : last;
  if (long) return Math.min(last, Math.max(first, time + sign * LONG_STEP_S));
  const index = nearestIndex(times, time) + sign;
  return times[Math.min(times.length - 1, Math.max(0, index))];
}

// The list of marked stretches beside the large charts. A click goes to one.
function gapPane(t, gaps, locale, goTo) {
  const pane = el("section", "sd-pane shelf-flat");
  const head = el("div", "sd-pane__head");
  const row = el("div", "sd-pane__row");
  const count = formatNumber(gaps.length, locale);
  row.append(el("span", "sd-pane__title", `${t.deviations} \u00b7 ${count}`));
  head.append(row);
  const list = el("ul", "sd-devlist");
  list.setAttribute("aria-label", t.deviations);
  const seconds = (value) => `${formatNumber(Math.round(value * 10) / 10, locale)} s`;
  gaps.forEach(({ trace, gap }, index) => {
    const item = el("li");
    item.tabIndex = 0;
    const where = `${trace.label} \u00b7 ${seconds(gap.from)} \u00b7 ${seconds(gap.to - gap.from)}`;
    item.append(
      el("span", "sd-devlist__n", String(index + 1)),
      el("span", "", where),
      el("span", "sd-devlist__v", percentText(gap.percent, locale)),
    );
    const go = () => {
      for (const other of list.children) other.removeAttribute("aria-current");
      item.setAttribute("aria-current", "true");
      goTo((gap.from + gap.to) / 2);
    };
    item.addEventListener("click", go);
    item.addEventListener("keydown", (event) => {
      if (event.key === "Enter") go();
    });
    list.append(item);
  });
  const body = el("div", "sd-pane__body");
  body.append(list);
  pane.append(head, body);
  return pane;
}

// The charts of several traces one under another on one time axis. `onTime` hears
// the moment under the cursor, or null when the cursor leaves.
function stackedPanels(t, traces, view, onTime) {
  const panels = el("div", "trace-panels");
  const charts = traces.map((trace) => {
    const onIndex = (index) => onTime(index === null ? null : trace.t[index]);
    const { holder, chart } = chartHolder(t, trace, view, onIndex);
    panels.append(el("div", "label muted", `${trace.label} \u00b7 ${trace.unit}`), holder);
    return chart;
  });
  return { panels, charts };
}

// The panels of a recording, large: over the whole content area, with what the
// cursor is over, every panel on one time axis, and the list of marked stretches.
// `title` names the recording and `collapse` puts the screen back.
function renderLarge(t, data, common, title, collapse) {
  const traces = shownTraces(data);
  const view = { locale: common.locale, span: sharedSpan(traces) };
  const figure = el("figure", "sd-trace sd-trace--expanded");
  const head = el("div", "sd-trace__head");
  head.append(el("span", "sd-trace__title", title), sizeButton(t, "collapse", collapse));
  const readrow = el("div", "sd-readrow");
  const times = allTimes(traces);
  let time = null;
  // where the keys or the list put the cursor: it stays read when the mouse is away
  let pinned = null;
  const show = (at) => {
    time = at;
    readrow.replaceChildren(...readChips(t, traces, time, common.locale));
  };
  const onTime = (at) => show(at === null ? pinned : at);
  const { panels, charts } = stackedPanels(t, traces, view, onTime);
  panels.tabIndex = 0;
  panels.setAttribute("role", "group");
  panels.setAttribute("aria-label", t.panelsLabel);
  const goTo = (at) => {
    for (const chart of charts.filter((one) => one.plot)) {
      const left = chart.plot.valToPos(at, "x");
      chart.plot.setCursor({ left, top: chart.plot.over.clientHeight / 2 }, true, false);
    }
    pinned = at;
    show(at);
  };
  panels.addEventListener("keydown", (event) => {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    goTo(steppedTime(times, time, event.key === "ArrowRight", event.shiftKey));
  });
  show(null);
  const body = el("div", "trace-wide");
  const gaps = allGaps(traces);
  body.append(panels);
  if (gaps.length) body.append(gapPane(t, gaps, common.locale, goTo));
  figure.append(head, readrow, body);
  return figure;
}

// The panels an analysis draws: the power estimate first when there is one.
function shownTraces(data) {
  const drawn = data.power && data.power.trace;
  return drawn ? [data.power.trace, ...data.traces] : data.traces;
}

// One time span for every panel, so the same moment sits at the same place in all.
function sharedSpan(traces) {
  const times = traces.flatMap((trace) => [trace.t[0], trace.t[trace.t.length - 1]]);
  return [Math.min(...times), Math.max(...times)];
}

// Only a value the car gave a commanded figure for can be said to deviate or not.
function verdict(t, traces, flagged) {
  const compared = traces.filter((trace) => Array.isArray(trace.setpoint)).length;
  if (flagged) return t.found(flagged);
  if (!compared) return t.noSetpoint;
  return compared === traces.length ? t.clean : t.cleanSome(compared, traces.length);
}

// `expand` makes the charts large.
function renderAnalysis(t, data, common, expand) {
  const seconds = formatNumber(Math.round(data.duration_s), common.locale);
  const flagged = data.traces.filter((trace) => trace.gaps.length).length;
  // the figure is what the analysis counted: marked deviations, never a diagnosis
  const marked = data.traces.reduce((sum, trace) => sum + trace.gaps.length, 0);
  const said = verdict(t, data.traces, flagged);
  const read = t.summary(formatNumber(data.rows, common.locale), seconds);
  const compared = data.traces.some((trace) => Array.isArray(trace.setpoint));
  // a count of deviations means something only where there was something to compare
  let summary = panel(el("h3", "", said), el("p", "note", read));
  if (compared) {
    summary = el("div", "sd-summary");
    summary.append(
      el("span", "sd-summary__n", formatNumber(marked, common.locale)),
      el("span", "sd-summary__t", said),
      el("span", "sd-summary__d", read),
    );
  }
  const rule = el("p", "note", t.rule);
  const power = powerPanel(t, data, common.locale);
  if (!data.traces.length) return [summary, rule, power, panel(el("h3", "", t.noTraces))];
  const traces = shownTraces(data);
  const view = { locale: common.locale, span: sharedSpan(traces) };
  const figures = traces.map((trace) => traceFigure(t, trace, view, expand));
  return [summary, rule, power, ...figures];
}

// What the estimate says, or why there is none: a title, the share of the expected
// power when the engine's figure is known, and a note.
function powerLines(t, data, locale) {
  const whole = (value) => formatNumber(Math.round(value), locale);
  const power = data.power;
  if (!data.car_known) return { note: t.powerNoCar };
  if (power.best_kw === null) {
    const known = Object.hasOwn(t.powerMissing, power.missing);
    return { note: known ? t.powerMissing[power.missing] : t.powerNone };
  }
  const share = formatPercent(power.share || 0, locale, false);
  const against = [share, whole(power.expected_kw), whole(power.rated_kw)];
  return {
    title: t.power(whole(power.best_kw)),
    share: power.share === null ? null : t.powerShare(...against),
    note: t.powerHow(whole(power.best_over_s), power.stretches, whole(power.mass_kg)),
  };
}

function powerPanel(t, data, locale) {
  const lines = powerLines(t, data, locale);
  return panel(
    lines.title ? el("h3", "", lines.title) : null,
    lines.share ? el("p", "", lines.share) : null,
    el("p", "note", lines.note),
  );
}

// A new theme means new colours, and a canvas keeps the old ones until redrawn.
new MutationObserver(() => liveCharts.forEach((chart) => chart.draw()))
  .observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
