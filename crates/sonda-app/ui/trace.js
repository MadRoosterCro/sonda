// Draws one recorded value over time as SVG: actual as a solid line, commanded as a
// dashed one, deviations as shaded stretches. Styles come from .sd-trace.

const SVG_NS = "http://www.w3.org/2000/svg";
const PLOT = { width: 720, height: 220, left: 56, right: 12, top: 12, bottom: 26 };

function svg(tag, attributes, text) {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [name, value] of Object.entries(attributes || {})) node.setAttribute(name, value);
  if (text !== undefined) node.textContent = text;
  return node;
}

// Round axis values (steps of 1, 2 or 5 times a power of ten) that cover low to high.
function niceTicks(low, high) {
  const span = high - low || Math.abs(high) || 1;
  const rough = span / 4;
  const power = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 5, 10].map((m) => m * power).find((s) => s >= rough);
  const first = Math.floor(low / step) * step;
  const ticks = [];
  for (let value = first; value < high + step; value += step) {
    ticks.push(Number((Math.round(value / step) * step).toPrecision(12)));
  }
  // a flat line still needs two values to span an axis
  if (ticks.length < 2) ticks.push(Number((ticks[0] + step).toPrecision(12)));
  return ticks;
}

// Maps time and value to drawing coordinates. The value axis ends on round numbers.
function traceScale(trace) {
  const values = [...trace.actual, ...(trace.setpoint || [])].filter((v) => v !== null);
  const ticks = niceTicks(Math.min(...values), Math.max(...values));
  const [min, max] = [ticks[0], ticks[ticks.length - 1]];
  const [start, end] = [trace.t[0], trace.t[trace.t.length - 1]];
  const span = end - start || 1;
  const innerWidth = PLOT.width - PLOT.left - PLOT.right;
  const innerHeight = PLOT.height - PLOT.top - PLOT.bottom;
  return {
    ticks, start, end,
    x: (t) => PLOT.left + ((t - start) / span) * innerWidth,
    y: (v) => PLOT.top + (1 - (v - min) / (max - min)) * innerHeight,
    time: (x) => start + ((x - PLOT.left) / innerWidth) * span,
  };
}

// A line that breaks where a value is missing.
function tracePath(times, values, scale) {
  let path = "";
  let pen = "M";
  values.forEach((value, index) => {
    if (value === null) {
      pen = "M";
      return;
    }
    path += `${pen}${scale.x(times[index]).toFixed(1)} ${scale.y(value).toFixed(1)}`;
    pen = "L";
  });
  return path;
}

function traceGrid(scale, decimal) {
  const nodes = [];
  for (const value of scale.ticks) {
    const y = scale.y(value).toFixed(1);
    const line = { class: "grid", x1: PLOT.left, x2: PLOT.width - PLOT.right, y1: y, y2: y };
    nodes.push(svg("line", line));
    const label = { class: "axis", x: PLOT.left - 8, y, "text-anchor": "end", dy: "0.32em" };
    nodes.push(svg("text", label, formatNumber(Math.round(value * 100) / 100, decimal)));
  }
  for (const [time, anchor] of [[scale.start, "start"], [scale.end, "end"]]) {
    const label = { class: "axis", x: scale.x(time), y: PLOT.height - 6, "text-anchor": anchor };
    nodes.push(svg("text", label, `${formatNumber(Math.round(time * 10) / 10, decimal)} s`));
  }
  return nodes;
}

function traceGaps(trace, scale) {
  const nodes = [];
  for (const gap of trace.gaps) {
    const x = scale.x(gap.from);
    const width = Math.max(scale.x(gap.to) - x, 2);
    const height = PLOT.height - PLOT.top - PLOT.bottom;
    nodes.push(svg("rect", { class: "gap", x, y: PLOT.top, width, height }));
    const label = { class: "gap-label", x: x + 4, y: PLOT.top + 14 };
    nodes.push(svg("text", label, percentText(gap.percent)));
  }
  return nodes;
}

function percentText(percent) {
  return `${percent < 0 ? "\u2212" : "+"}${Math.abs(percent)} %`;
}

function nearestIndex(times, time) {
  let best = 0;
  times.forEach((t, index) => {
    if (Math.abs(t - time) < Math.abs(times[best] - time)) best = index;
  });
  return best;
}

// What the pointer is over, in words: time, actual and commanded.
function readingText(t, trace, index, decimal) {
  const value = (v) => `${formatNumber(v, decimal)} ${trace.unit}`;
  const time = `${formatNumber(trace.t[index], decimal)} s`;
  const parts = [time, `${t.actual} ${value(trace.actual[index])}`];
  const commanded = trace.setpoint ? trace.setpoint[index] : null;
  if (commanded !== null) parts.push(`${t.setpoint} ${value(commanded)}`);
  return parts.join(" \u00b7 ");
}

function bindHover(chart, trace, scale, onIndex) {
  const cursor = svg("line", { class: "grid cursor", y1: PLOT.top, y2: PLOT.height - PLOT.bottom });
  cursor.setAttribute("visibility", "hidden");
  chart.append(cursor);
  chart.addEventListener("pointermove", (event) => {
    const box = chart.getBoundingClientRect();
    const x = ((event.clientX - box.left) / box.width) * PLOT.width;
    const index = nearestIndex(trace.t, scale.time(x));
    const at = scale.x(trace.t[index]).toFixed(1);
    cursor.setAttribute("x1", at);
    cursor.setAttribute("x2", at);
    cursor.setAttribute("visibility", "visible");
    onIndex(index);
  });
  chart.addEventListener("pointerleave", () => {
    cursor.setAttribute("visibility", "hidden");
    onIndex(null);
  });
}

function traceLegend(t, trace) {
  const legend = el("div", "sd-legend");
  const entry = (className, text) => {
    const item = el("span");
    item.append(el("i", className), text);
    return item;
  };
  legend.append(entry("", t.actual));
  if (trace.setpoint) legend.append(entry("ref", t.setpoint));
  return legend;
}

// The deviations again as text, so the finding does not depend on seeing the chart.
function gapList(t, trace, decimal) {
  const seconds = (v) => formatNumber(Math.round(v * 10) / 10, decimal);
  return trace.gaps.map((gap) => {
    return el("p", "note", t.gap(percentText(gap.percent), seconds(gap.from), seconds(gap.to)));
  });
}

function traceFigure(t, trace, decimal) {
  const scale = traceScale(trace);
  const figure = el("figure", "sd-trace");
  const title = `${trace.label} (${trace.unit})`;
  const chart = svg("svg", { viewBox: `0 0 ${PLOT.width} ${PLOT.height}`, role: "img" });
  chart.setAttribute("aria-label", t.chartLabel(trace.label, trace.gaps.length));
  chart.append(...traceGaps(trace, scale), ...traceGrid(scale, decimal));
  if (trace.setpoint) {
    chart.append(svg("path", { class: "setpoint", d: tracePath(trace.t, trace.setpoint, scale) }));
  }
  chart.append(svg("path", { class: "actual", d: tracePath(trace.t, trace.actual, scale) }));
  const reading = el("p", "caption reading", t.hover);
  bindHover(chart, trace, scale, (index) => {
    reading.textContent = index === null ? t.hover : readingText(t, trace, index, decimal);
  });
  const head = panelHead(title, trace.gaps.length ? status("danger", t.deviates) : null);
  figure.append(head, chart, traceLegend(t, trace), reading, ...gapList(t, trace, decimal));
  return figure;
}

function renderAnalysis(t, data, common) {
  const seconds = formatNumber(Math.round(data.duration_s), common.decimal);
  const flagged = data.traces.filter((trace) => trace.gaps.length).length;
  const summary = panel(
    el("h3", "", flagged ? t.found(flagged) : t.clean),
    el("p", "note", t.summary(formatNumber(data.rows, common.decimal), seconds)),
    code(data.name, true),
    el("p", "note", t.rule),
  );
  if (!data.traces.length) return [summary, panel(el("h3", "", t.noTraces))];
  return [summary, ...data.traces.map((trace) => traceFigure(t, trace, common.decimal))];
}
