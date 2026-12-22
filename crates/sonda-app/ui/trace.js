// Draws the recorded values over time with uPlot: actual as a solid line, commanded
// as a dashed one, a deviation as the filled space between them. Every value has its
// own panel on the same time axis, and the cursor moves through all of them at once.

const SVG_NS = "http://www.w3.org/2000/svg";
const CHART_HEIGHT = 200;
// A deviation comes from the core in percent; Intl takes a share of one.
const PERCENT = 100;
// On the chart that fills the free part of the window.
const LARGE_CLASS = "is-large";
const SYNC_KEY = "sonda-traces";
const LABEL_ROOM = 76;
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

// Names the lines where they end, in place of a legend. Close ends are moved apart.
function drawLabels(plot, t, trace, colors) {
  const ratio = window.devicePixelRatio || 1;
  const ctx = plot.ctx;
  const x = plot.bbox.left + plot.bbox.width + 8 * ratio;
  const at = (values) => {
    const value = values ? lastValue(values) : null;
    return value === null ? null : plot.valToPos(value, "y", true);
  };
  let [actual, commanded] = [at(trace.actual), at(trace.setpoint)];
  const room = 14 * ratio;
  if (actual !== null && commanded !== null && Math.abs(actual - commanded) < room) {
    const middle = (actual + commanded) / 2;
    const up = actual <= commanded ? -1 : 1;
    [actual, commanded] = [middle + (up * room) / 2, middle - (up * room) / 2];
  }
  ctx.save();
  ctx.textAlign = "left";
  ctx.textBaseline = "middle";
  for (const [y, text, weight, color] of [
    [commanded, t.setpoint, 400, colors.muted], [actual, t.actual, 600, colors.ink],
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

function chartAxes(colors, locale) {
  const font = `12px ${colors.font}`;
  const number = (value) => formatNumber(Math.round(value * 100) / 100, locale);
  const base = { stroke: colors.muted, font, ticks: { show: false } };
  return [
    {
      ...base, grid: { show: false },
      values: (plot, splits) => splits.map((value) => `${number(value)} s`),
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
  const { locale, width, height, span } = view;
  const colors = chartColors();
  const hooks = {
    setCursor: [(plot) => onIndex(Number.isInteger(plot.cursor.idx) ? plot.cursor.idx : null)],
    draw: [(plot) => {
      if (trace.setpoint) drawGaps(plot, trace, colors, locale);
      drawLabels(plot, t, trace, colors);
    }],
  };
  return {
    width, height, padding: [8, LABEL_ROOM, 0, 0],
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
    axes: chartAxes(colors, locale),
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

// The height a chart is drawn at: its usual one, or all its box has when it is the
// large one. Never less than the usual, so a low window still shows a readable chart.
function chartHeight(large, boxHeight) {
  return large ? Math.max(CHART_HEIGHT, Math.floor(boxHeight)) : CHART_HEIGHT;
}

// Builds the chart once its box has a width, and again when its size changes.
function mountChart(holder, build) {
  const chart = { plot: null, width: 0, height: 0, build, holder };
  chart.draw = () => {
    if (chart.plot) chart.plot.destroy();
    chart.plot = chart.width ? chart.build(chart.width, chart.height) : null;
  };
  chart.measure = () => {
    const width = Math.floor(holder.clientWidth);
    const large = holder.parentElement.classList.contains(LARGE_CLASS);
    const height = chartHeight(large, holder.clientHeight);
    if (width === chart.width && height === chart.height) return;
    Object.assign(chart, { width, height });
    chart.draw();
  };
  chart.watch = new ResizeObserver(chart.measure);
  chart.watch.observe(holder);
  liveCharts.push(chart);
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

// Makes one chart fill the free part of the window, or puts it back. Only one
// chart is large at a time.
function setLargeChart(figure, large) {
  for (const other of document.querySelectorAll(`.sd-trace.${LARGE_CLASS}`)) {
    if (other !== figure || !large) drawLargeState(other, false);
  }
  if (figure && large) drawLargeState(figure, true);
}

// Everything in the main area beside the chart and the boxes it sits in.
function besideChart(figure) {
  const beside = [];
  const top = document.querySelector("main");
  for (let node = figure; node !== top && node.parentElement; node = node.parentElement) {
    beside.push(...[...node.parentElement.children].filter((other) => other !== node));
  }
  return beside;
}

function drawLargeState(figure, large) {
  figure.classList.toggle(LARGE_CLASS, large);
  // what the large chart covers takes no keys and no focus
  for (const node of besideChart(figure)) node.inert = large;
  const toggle = figure.querySelector(".chart-size");
  toggle.textContent = large ? toggle.dataset.shrink : toggle.dataset.enlarge;
  toggle.setAttribute("aria-pressed", String(large));
  if (large) toggle.focus();
  // the box may keep its size when the chart goes back, so it is measured here too
  liveCharts.filter((chart) => figure.contains(chart.holder)).forEach((chart) => chart.measure());
}

// Puts the large chart back among the others. Answers whether there was one.
function shrinkLargeChart() {
  const large = document.querySelector(`.sd-trace.${LARGE_CLASS}`);
  if (large) setLargeChart(large, false);
  return Boolean(large);
}

function sizeToggle(t, figure) {
  const toggle = el("button", "sd-btn sd-btn--ghost sd-btn--sm chart-size", t.enlarge);
  toggle.type = "button";
  toggle.dataset.enlarge = t.enlarge;
  toggle.dataset.shrink = t.shrink;
  toggle.setAttribute("aria-pressed", "false");
  toggle.addEventListener("click", () => {
    setLargeChart(figure, !figure.classList.contains(LARGE_CLASS));
  });
  return toggle;
}

function traceFigure(t, trace, locale, span) {
  const figure = el("figure", "sd-trace");
  const reading = el("span", "sd-code sd-code--muted reading", t.hover);
  const head = el("div", "panel-head");
  const title = el("div", "label muted", `${trace.label} \u00b7 ${trace.unit}`);
  const flag = trace.gaps.length ? status("danger", t.deviates) : null;
  head.append(...[title, flag, reading, sizeToggle(t, figure)].filter(Boolean));
  const holder = el("div", "chart");
  holder.setAttribute("role", "img");
  holder.setAttribute("aria-label", t.chartLabel(trace.label, trace.gaps.length));
  mountChart(holder, (width, height) => {
    const onIndex = (index) => {
      reading.textContent = index === null ? t.hover : readingText(t, trace, index, locale);
    };
    const options = chartOptions(t, trace, { locale, width, height, span }, onIndex);
    return new uPlot(options, chartData(trace), holder);
  });
  figure.append(head, holder, ...gapList(t, trace, locale));
  return figure;
}

// Only a value the car gave a commanded figure for can be said to deviate or not.
function verdict(t, traces, flagged) {
  const compared = traces.filter((trace) => Array.isArray(trace.setpoint)).length;
  if (flagged) return t.found(flagged);
  if (!compared) return t.noSetpoint;
  return compared === traces.length ? t.clean : t.cleanSome(compared, traces.length);
}

function renderAnalysis(t, data, common) {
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
  const drawn = data.power && data.power.trace;
  const traces = drawn ? [data.power.trace, ...data.traces] : data.traces;
  // one time span for every panel, so the same moment sits at the same place in all
  const times = traces.flatMap((trace) => [trace.t[0], trace.t[trace.t.length - 1]]);
  const span = [Math.min(...times), Math.max(...times)];
  const figures = traces.map((trace) => traceFigure(t, trace, common.locale, span));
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
