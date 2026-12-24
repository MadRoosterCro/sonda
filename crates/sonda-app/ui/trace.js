// Draws the recorded values over time with uPlot: actual as a solid line, commanded
// as a dashed one, a deviation as the filled space between them. Every value has its
// own panel on the same time axis, and the cursor moves through all of them at once.

const SVG_NS = "http://www.w3.org/2000/svg";
// The height a panel has for its lines alone, as the design system gives it.
const PANEL_HEIGHT = 150;
// A deviation comes from the core in percent; Intl takes a share of one.
const PERCENT = 100;
// The key that makes the charts large, and the one that puts them back.
const SIZE_KEYS = { expand: "F", collapse: "Esc" };
// A step of the cursor with Shift held, in seconds of the recording.
const LONG_STEP_S = 1;
// The mark at the end of the actual line: a circle of this radius.
const END_MARK_RADIUS = 3.5;
// The measures of a chart, in the design's pixels: the two lines, the dashes of the
// commanded one, the figures on the axes and the room they take, the room above the
// lines, and the point under the cursor.
const LINE_WIDTH = 2;
const SETPOINT_WIDTH = 1.5;
const DASH_SHAPE = [6, 4];
const AXIS_FONT_PX = 12;
const AXIS_ROOM = 56;
// The value axis has from three to five figures, in round steps: these times a power
// of ten. Each step is at most two and a half times the one before, so a range that
// takes six figures or more at one step takes three or more at the next.
const VALUE_STEPS = [1, 2, 2.5, 5];
const VALUE_FIGURES_MOST = 5;
// The least room between two figures on the time axis, which is also uPlot's own.
const TIME_STEP_ROOM = 50;
// The height of the time axis, drawn once under the last panel, and the room between
// an axis and its figures.
const TIME_AXIS_ROOM = 28;
const AXIS_GAP = 5;
// The room above the lines, and under them where no time axis follows, so that the
// figures at the ends of the value axis are whole.
const CHART_TOP_ROOM = 8;
const CURSOR_POINT_RADIUS = 4;
const CURSOR_POINT_WIDTH = 2;
const SYNC_KEY = "sonda-traces";
// The width of the surface-coloured edge around the percent of a deviation.
const PERCENT_HALO = 4;
const LABEL_ROOM = 76;
// A reading stands for the rows around it for this long, in seconds: the core holds
// a value asked less often than the others as long.
const READ_HOLD_S = 2;
// A sample that no line reaches is a dot of this radius (design system,
// components/ScreenGrafDetalji).
const LONE_RADIUS = 2.5;
// The mark before a row of figures under the cursor, and the room it takes with the
// space after it.
const READ_MARK_RADIUS = 3;
const READ_MARK_ROOM = 12;
// From the end of a line to its name.
const LABEL_LEAD = 8;
// The decimal the widest reading is measured with, and the room left after it.
const WIDEST_DECIMAL = 0.9;
const READ_SPARE = 6;
// The plate with the cursor's moment on the time axis: its height and side padding.
const PLATE_HEIGHT = 18;
const PLATE_PAD = 5;
// The room beside a panel of several values, whose lines are named in full.
const NAME_ROOM = 128;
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

// The design system's colours as `node` has them now: the page, or a part of it with
// a theme of its own. A canvas cannot use CSS variables, so they are read again
// whenever the theme changes.
function chartColors(node = document.documentElement) {
  const style = getComputedStyle(node);
  const read = (name) => style.getPropertyValue(name).trim();
  return {
    actual: read("--trace-actual"), setpoint: read("--trace-setpoint"), line: read("--line"),
    muted: read("--ink-muted"), ink: read("--ink"), danger: read("--danger"),
    tint: read("--danger-tint"), surface: read("--surface"), font: read("--font-sans"),
    raised: read("--surface-raised"),
    // the second and the third value of a panel that draws several
    b: read("--trace-b"), c: read("--trace-c"),
    strong: read("--line-strong"), mono: read("--font-mono"),
  };
}

// A deviation with its sign. English gets a true minus too, as Croatian has it:
// a hyphen reads as a dash beside a range of seconds.
function percentText(percent, locale) {
  return formatPercent(percent / PERCENT, locale, true).replace("-", "\u2212");
}

// No value: `null` where the value was asked for and not given, which breaks a line,
// and `undefined` where only another value of the panel was read, which does not.
function isMissing(value) {
  return value === null || value === undefined;
}

// The samples of a line that stand alone: a break or nothing on both sides, so no
// line is drawn to them. Moments only another line was read at are passed over.
function loneSamples(values) {
  const own = [];
  values.forEach((value, index) => {
    if (value !== undefined) own.push(index);
  });
  const there = (at) => at >= 0 && at < own.length && values[own[at]] !== null;
  return own.filter((index, at) => there(at) && !there(at - 1) && !there(at + 1));
}

// Two extra series that exist only inside a deviation: the higher and the lower of
// actual and commanded. The fill between them is the deviation.
function gapEdges(trace) {
  const inGap = (time) => trace.gaps.some((gap) => time >= gap.from && time <= gap.to);
  const edge = (pick) => trace.t.map((time, index) => {
    const [actual, commanded] = [trace.actual[index], trace.setpoint[index]];
    // a moment only another value was read at is passed through, inside a deviation too
    if (actual === undefined && inGap(time)) return undefined;
    if (isMissing(actual) || isMissing(commanded) || !inGap(time)) return null;
    return pick(actual, commanded);
  });
  return [edge(Math.max), edge(Math.min)];
}

// The lines of a panel that draws several values on one list of times: every value
// where it was read, and `undefined` where only another one was, which the chart
// draws a line through. A `null` of the value itself stays a break in its line.
function alignTraces(traces) {
  if (traces.length === 1) return traces;
  const times = allTimes(traces);
  const place = new Map(times.map((time, index) => [time, index]));
  const spread = (trace, values) => {
    if (!values) return null;
    const out = new Array(times.length).fill(undefined);
    trace.t.forEach((time, index) => {
      out[place.get(time)] = values[index];
    });
    return out;
  };
  return traces.map((trace) => ({
    ...trace,
    t: times,
    actual: spread(trace, trace.actual),
    setpoint: spread(trace, trace.setpoint),
  }));
}

// Where the series of each line stand in the chart's data: the actual value, and for
// a line with a commanded value that one and the two edges of its deviations.
function lineSlots(lines) {
  let next = 1;
  return lines.map((line) => {
    const slot = { actual: next, setpoint: line.setpoint ? next + 1 : null };
    next += line.setpoint ? 4 : 1;
    return slot;
  });
}

function chartData(lines) {
  const series = lines.flatMap((line) => (
    line.setpoint ? [line.actual, line.setpoint, ...gapEdges(line)] : [line.actual]
  ));
  return [lines[0].t, ...series];
}

function lastValue(values) {
  for (let index = values.length - 1; index >= 0; index -= 1) {
    if (!isMissing(values[index])) return values[index];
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
  while (index > 0 && isMissing(trace.actual[index])) index -= 1;
  return plot.valToPos(trace.t[index], "x", true);
}

// What the one line of a panel is called where it ends. A value that is worked out
// and not read always says so.
function lineName(t, trace) {
  return trace.estimate ? t.powerEstimate : t.actual;
}

// The row of a chart the cursor is at, or null without a cursor.
function cursorIndex(plot) {
  return Number.isInteger(plot.cursor.idx) ? plot.cursor.idx : null;
}

// The moment the cursor's line stands at, or null without a cursor. Rows can be
// seconds apart, so it is the nearest row's moment only within a pixel of it; that
// also gives back exactly the moment the keys or a list put the cursor on.
function cursorTime(plot, times) {
  const index = cursorIndex(plot);
  if (index === null) return null;
  const at = plot.posToVal(plot.cursor.left, "x");
  const pixel = Math.abs(plot.posToVal(plot.cursor.left + 1, "x") - at);
  return Math.abs(times[index] - at) <= pixel ? times[index] : at;
}

// The first row at or after a moment, in times that only grow.
function rowFrom(times, time) {
  let [low, high] = [0, times.length];
  while (low < high) {
    const middle = Math.floor((low + high) / 2);
    if (times[middle] < time) low = middle + 1;
    else high = middle;
  }
  return low;
}

// The row of a line's figure at the moment `time`, or null: the nearest one it has,
// while that is no further away than a reading holds. Lines are read at different
// rows, and a value read less often has no figure at most of them. Between two
// samples that a break parts there is no figure: the line is not drawn there either.
function rowNear(times, values, time) {
  if (time === null || !values) return null;
  const off = (at) => Math.abs(times[at] - time);
  // the first sample that way, null when none is near, and false at a break
  const reach = (from, step) => {
    let at = from;
    while (at >= 0 && at < times.length && off(at) <= READ_HOLD_S) {
      if (values[at] === null) return false;
      if (values[at] !== undefined) return at;
      at += step;
    }
    return null;
  };
  const first = rowFrom(times, time);
  const [before, after] = [reach(first - 1, -1), reach(first, 1)];
  if (after !== null && after !== false && times[after] === time) return after;
  if (before === false || after === false) return null;
  const found = [before, after].filter((at) => at !== null);
  if (!found.length) return null;
  return found.reduce((best, at) => (off(at) < off(best) ? at : best));
}

function valueNear(times, values, time) {
  const row = rowNear(times, values, time);
  return row === null ? null : values[row];
}

// What a line says where it ends: its name, and with a figure under the cursor
// that figure too.
function readText(name, value, locale, unit) {
  if (value === null) return name;
  return [name, formatNumber(value, locale), unit].filter(Boolean).join(" ");
}

// The longest that `readText` can get for these values: the furthest figures with a
// decimal.
function widestRead(name, values, locale, unit) {
  const known = (values || []).filter((value) => !isMissing(value));
  if (!known.length) return name;
  const long = (value) => Math.trunc(value) + (value < 0 ? -WIDEST_DECIMAL : WIDEST_DECIMAL);
  // a long recording has more values than a call takes as arguments
  const least = known.reduce((a, b) => Math.min(a, b));
  const most = known.reduce((a, b) => Math.max(a, b));
  const texts = [least, most].map((value) => readText(name, long(value), locale, unit));
  return texts[0].length > texts[1].length ? texts[0] : texts[1];
}

// How far off the actual value of row `row` is from the commanded one of the same
// row, in hundredths, or null outside a marked deviation and where either is missing,
// as both are when there is no row.
function offAt(line, row) {
  const [time, actual, asked] = [line.t[row], line.actual[row], line.setpoint[row]];
  const marked = line.gaps.some((gap) => time >= gap.from && time <= gap.to);
  if (!marked || isMissing(actual) || !asked) return null;
  return ((actual - asked) / Math.abs(asked)) * PERCENT;
}

// What a panel says under the cursor: a row for each line in the order of the
// series, so the rows keep their places as the cursor moves. A commanded value has
// its own row under its actual one, and a marked deviation a row with how far off.
function readRows(t, lines, time, locale) {
  const several = lines.length > 1;
  return lines.flatMap((line, index) => {
    const row = rowNear(line.t, line.actual, time);
    const actual = row === null ? null : line.actual[row];
    const name = several ? line.label : lineName(t, line);
    const rows = [{ kind: "actual", mark: index, text: readText(name, actual, locale, line.unit) }];
    if (!line.setpoint) return rows;
    const asked = valueNear(line.t, line.setpoint, time);
    const word = several ? t.setpointOf(line.label) : t.setpoint;
    rows.push({ kind: "setpoint", text: readText(word, asked, locale, "") });
    const off = offAt(line, row);
    if (off !== null) rows.push({ kind: "off", text: percentText(off, locale) });
    return rows;
  });
}

// The rows of `readRows` down the room at the right of a panel, from its top. The
// mark of a line is drawn in the line's colour, the words in the colours of text.
function drawReads(plot, rows, marks, colors) {
  const ratio = colors.ratio;
  const ctx = plot.ctx;
  const left = plot.bbox.left + plot.bbox.width + LABEL_LEAD * ratio;
  const radius = READ_MARK_RADIUS * ratio;
  const inks = { actual: colors.ink, setpoint: colors.muted, off: colors.danger };
  ctx.save();
  ctx.textAlign = "left";
  ctx.textBaseline = "middle";
  rows.forEach((row, index) => {
    const y = plot.bbox.top + (index + 0.5) * LABEL_GAP * ratio;
    if (row.kind === "actual") {
      ctx.fillStyle = marks[row.mark];
      ctx.beginPath();
      END_MARKS[row.mark](ctx, left + radius, y, radius);
      ctx.fill();
    }
    ctx.font = `${row.kind === "setpoint" ? 400 : 600} ${12 * ratio}px ${colors.font}`;
    ctx.fillStyle = inks[row.kind];
    ctx.fillText(row.text, left + READ_MARK_ROOM * ratio, y);
  });
  ctx.restore();
}

// The moment under the cursor, on a small plate over the time axis.
function drawMoment(plot, time, colors, locale) {
  const { ctx, bbox } = plot;
  const ratio = colors.ratio;
  const text = `${formatNumber(time, locale)} s`;
  ctx.save();
  ctx.font = `600 ${AXIS_FONT_PX * ratio}px ${colors.font}`;
  const [pad, tall] = [PLATE_PAD * ratio, PLATE_HEIGHT * ratio];
  const wide = ctx.measureText(text).width + 2 * pad;
  const middle = plot.valToPos(time, "x", true);
  const left = Math.min(Math.max(middle - wide / 2, bbox.left), bbox.left + bbox.width - wide);
  const top = bbox.top + bbox.height + AXIS_GAP * ratio;
  ctx.fillStyle = colors.ink;
  ctx.fillRect(left, top, wide, tall);
  ctx.fillStyle = colors.surface;
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText(text, left + wide / 2, top + tall / 2);
  ctx.restore();
}

// Names the lines where they end, in place of a legend. Close ends are moved apart.
// Under the cursor the names carry the figures there.
function drawLabels(plot, t, trace, colors, locale) {
  const time = cursorTime(plot, trace.t);
  const ratio = colors.ratio;
  const ctx = plot.ctx;
  const x = plot.bbox.left + plot.bbox.width + LABEL_LEAD * ratio;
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
  ctx.restore();
  // under the cursor the figures stand in rows that keep their places
  if (time !== null && !trace.live) {
    drawReads(plot, readRows(t, [trace], time, locale), [colors.ink], colors);
    return;
  }
  ctx.save();
  ctx.textAlign = "left";
  ctx.textBaseline = "middle";
  // a live line is named by its newest figure, a recorded one by what it is
  const newest = `${formatNumber(lastValue(trace.actual), locale)} ${trace.unit}`;
  const name = trace.live ? "" : lineName(t, trace);
  const figure = (values) => valueNear(trace.t, values, time);
  const read = readText(name, figure(trace.actual), locale, trace.unit);
  for (const [y, text, weight, color] of [
    [commanded, readText(t.setpoint, figure(trace.setpoint), locale, ""), 400, colors.muted],
    [actual, read || newest, 600, colors.ink],
  ]) {
    if (y === null) continue;
    ctx.font = `${weight} ${12 * ratio}px ${colors.font}`;
    ctx.fillStyle = color;
    ctx.fillText(text, x, y);
  }
  ctx.restore();
}

// The mark where a line ends: a circle for the first value of a panel, a square for
// the second, a triangle for the third, so the lines are told apart without colour.
const END_MARKS = [
  (ctx, x, y, r) => ctx.arc(x, y, r, 0, 2 * Math.PI),
  (ctx, x, y, r) => ctx.rect(x - r, y - r, 2 * r, 2 * r),
  (ctx, x, y, r) => {
    ctx.moveTo(x, y - r);
    ctx.lineTo(x + r, y + r);
    ctx.lineTo(x - r, y + r);
    ctx.closePath();
  },
];

// Places down a chart with at least `room` between them, in the order given back.
// `null` stays `null`.
function spreadPlaces(places, room) {
  const order = places.map((y, index) => ({ y, index })).filter((one) => one.y !== null);
  order.sort((a, b) => a.y - b.y);
  const out = places.map(() => null);
  let last = -Infinity;
  for (const one of order) {
    last = Math.max(one.y, last + room);
    out[one.index] = last;
  }
  return out;
}

// Names each line of a panel of several values where it ends, in its own colour and
// with its own mark, and with its figure under the cursor.
function drawNames(plot, t, lines, colors, locale) {
  const at = cursorTime(plot, lines[0].t);
  const ratio = colors.ratio;
  const ctx = plot.ctx;
  const strokes = lineStrokes(colors);
  const ends = lines.map((line) => {
    const value = lastValue(line.actual);
    return value === null ? null : plot.valToPos(value, "y", true);
  });
  const places = spreadPlaces(ends, LABEL_GAP * ratio);
  ctx.save();
  ctx.textAlign = "left";
  ctx.textBaseline = "middle";
  ctx.font = `600 ${12 * ratio}px ${colors.font}`;
  lines.forEach((line, index) => {
    if (ends[index] === null) return;
    ctx.fillStyle = strokes[index];
    ctx.beginPath();
    END_MARKS[index](ctx, lastX(plot, line), ends[index], END_MARK_RADIUS * ratio);
    ctx.fill();
    if (at !== null) return;
    ctx.fillText(line.label, plot.bbox.left + plot.bbox.width + LABEL_LEAD * ratio, places[index]);
  });
  ctx.restore();
  if (at !== null) drawReads(plot, readRows(t, lines, at, locale), strokes, colors);
}

// The charted samples inside a deviation that have both values. A long recording is
// thinned for drawing, so a short deviation can be left with one sample or none.
function gapSamples(trace, gap) {
  const inside = [];
  trace.t.forEach((time, index) => {
    const both = !isMissing(trace.actual[index]) && !isMissing(trace.setpoint[index]);
    if (both && time >= gap.from && time <= gap.to) inside.push(index);
  });
  return inside;
}

// Marks each deviation and writes how far off it is. The fill between the lines needs
// two samples; with fewer, a strip over the stretch keeps the deviation visible.
function drawGaps(plot, trace, colors, locale) {
  const ratio = colors.ratio;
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
      ctx.fillStyle = colors.fill;
      ctx.fillRect(from, plot.bbox.top, width, plot.bbox.height);
    } else {
      const off = (index) => Math.abs(trace.t[index] - middle);
      const index = samples.reduce((best, next) => (off(next) < off(best) ? next : best));
      y = plot.valToPos((trace.actual[index] + trace.setpoint[index]) / 2, "y", true);
    }
    // the figure stands on the surface's colour, so the hatch does not run through it
    const [text, x] = [percentText(gap.percent, locale), plot.valToPos(middle, "x", true)];
    ctx.lineJoin = "round";
    ctx.lineWidth = PERCENT_HALO * ratio;
    ctx.strokeStyle = colors.surface;
    ctx.strokeText(text, x, y);
    ctx.fillStyle = colors.danger;
    ctx.fillText(text, x, y);
  }
  ctx.restore();
}

// The colour of each line of a panel, in the design system's order. Orange, blue,
// purple and red are never lines: they mean the brand and states.
function lineStrokes(colors) {
  return [colors.actual, colors.b, colors.c];
}

// A dashed line means the commanded value, and where two recordings are compared,
// which draws no commanded value, the second of them. `scale` makes every
// measure larger by that much, for a chart drawn denser than the screen.
function chartSeries(lines, colors, scale = 1) {
  const quiet = { stroke: "transparent", width: 0, points: { show: false } };
  const strokes = lineStrokes(colors);
  // no points but the samples that stand alone, which would otherwise not be seen,
  // and every sample of a line that says it is `dotted`
  const marked = (line) => (plot, at) => {
    const values = plot.data[at];
    const every = values.map((value, index) => index).filter((index) => !isMissing(values[index]));
    const shown = line.dotted ? every : loneSamples(values);
    return shown.length ? shown : null;
  };
  // a commanded line is never dotted
  const drawn = (stroke, line = {}) => ({
    stroke,
    points: {
      show: false, filter: marked(line), size: 2 * LONE_RADIUS * scale, width: 0, fill: stroke,
    },
  });
  const series = [{}];
  const dash = DASH_SHAPE.map((part) => part * scale);
  lines.forEach((line, index) => {
    const own = line.dashed ? { dash } : {};
    series.push({ ...drawn(strokes[index], line), width: LINE_WIDTH * scale, ...own });
    if (!line.setpoint) return;
    const asked = index ? strokes[index] : colors.setpoint;
    const dashed = { ...drawn(asked), width: SETPOINT_WIDTH * scale, dash };
    series.push(dashed, quiet, quiet);
  });
  return series;
}

// `nowLabel` names the right edge of a chart whose time is counted back from now.
// The figures of a value axis from `min` to `max`: the finest round step that puts
// no more than five of them there.
function valueFigures(min, max) {
  if (!(max > min)) return [min];
  let power = 10 ** (Math.floor(Math.log10(max - min)) - 2);
  for (;;) {
    for (const round of VALUE_STEPS) {
      const step = round * power;
      const first = Math.ceil(min / step - 1e-9);
      const last = Math.floor(max / step + 1e-9);
      if (last - first < VALUE_FIGURES_MOST) {
        const digits = Math.max(0, 2 - Math.floor(Math.log10(step)));
        const at = (index) => Number(((first + index) * step).toFixed(digits));
        return Array.from({ length: last - first + 1 }, (unused, index) => at(index));
      }
    }
    power *= 10;
  }
}

function chartAxes(colors, locale, view, scale = 1) {
  const nowLabel = view.nowLabel;
  const font = `${AXIS_FONT_PX * scale}px ${colors.font}`;
  const number = (value) => formatNumber(Math.round(value * 100) / 100, locale);
  const moment = (value) => (nowLabel && value === 0 ? nowLabel : `${number(value)} s`);
  const base = { stroke: colors.muted, font, ticks: { show: false } };
  return [
    {
      ...base, show: timedPanel(view), grid: { show: false }, space: TIME_STEP_ROOM * scale,
      size: TIME_AXIS_ROOM * scale, gap: AXIS_GAP * scale,
      values: (plot, splits) => splits.map(moment),
    },
    {
      ...base, size: AXIS_ROOM * scale, gap: AXIS_GAP * scale,
      splits: (plot, index, min, max) => valueFigures(min, max),
      grid: { stroke: colors.line, width: scale },
      values: (plot, splits) => splits.map((value) => formatAxis(value, locale)),
    },
  ];
}

// What a chart is drawn with: the colours, how a deviation is filled, and how many
// canvas pixels one of the design's pixels takes. `view.still` is a chart drawn once
// for a picture: in its own colours and fill, denser than the screen by `view.scale`.
function chartPen(view) {
  const still = view.still || {};
  const colors = still.colors || chartColors();
  const ratio = (window.devicePixelRatio || 1) * (view.scale || 1);
  return { ...colors, fill: still.fill || colors.tint, ratio };
}

// The moving cursor of a chart on screen. A picture has none.
function chartCursor(view, drawn, colors) {
  if (view.still) return { show: false };
  return {
    y: false, drag: { x: false, y: false }, sync: { key: SYNC_KEY },
    points: {
      // only the actual lines get a point under the cursor
      size: (plot, index) => (drawn.includes(index) ? 2 * CURSOR_POINT_RADIUS : 0),
      width: (plot, index) => (drawn.includes(index) ? CURSOR_POINT_WIDTH : 0),
      fill: colors.surface, stroke: colors.ink,
    },
  };
}

// The cursor of a picture: a line at the moment it was left at on screen, and a
// point on each actual line there.
function drawPinned(plot, lines, time, colors) {
  const ctx = plot.ctx;
  const x = plot.valToPos(time, "x", true);
  const index = nearestIndex(lines[0].t, time);
  ctx.save();
  ctx.strokeStyle = colors.muted;
  ctx.lineWidth = colors.ratio;
  ctx.beginPath();
  ctx.moveTo(x, plot.bbox.top);
  ctx.lineTo(x, plot.bbox.top + plot.bbox.height);
  ctx.stroke();
  ctx.fillStyle = colors.surface;
  ctx.strokeStyle = colors.ink;
  ctx.lineWidth = CURSOR_POINT_WIDTH * colors.ratio;
  for (const line of lines.filter((one) => !isMissing(one.actual[index]))) {
    ctx.beginPath();
    const y = plot.valToPos(line.actual[index], "y", true);
    ctx.arc(x, y, CURSOR_POINT_RADIUS * colors.ratio, 0, 2 * Math.PI);
    ctx.fill();
    ctx.stroke();
  }
  ctx.restore();
}

// `view` holds the language, the chart width and the time span all panels share.
// `onMoment` gets the moment under the cursor, or null when the cursor leaves.
// Whether the panel has the time axis under it: only the last of a stack does, and
// the ones above share it.
function timedPanel(view) {
  return view.timed !== false;
}

// The height of a panel in the design's pixels: its lines, the room above them, and
// the time axis or the room that stands in for it.
function panelHeight(view) {
  return PANEL_HEIGHT + CHART_TOP_ROOM + (timedPanel(view) ? TIME_AXIS_ROOM : CHART_TOP_ROOM);
}

function chartOptions(t, lines, view, onMoment) {
  const { locale, width, span } = view;
  const scale = view.scale || 1;
  const colors = chartPen(view);
  const slots = lineSlots(lines);
  const drawn = slots.map((slot) => slot.actual);
  const pinned = view.still ? view.still.pinned : null;
  const read = { time: null };
  const hooks = {
    // the names by the lines read the row under the cursor, so they are drawn again
    setCursor: [(plot) => {
      const time = cursorTime(plot, lines[0].t);
      if (time !== read.time) plot.redraw(false);
      read.time = time;
      onMoment(time);
    }],
    draw: [(plot) => {
      for (const line of lines.filter((one) => one.setpoint)) {
        drawGaps(plot, line, colors, locale);
      }
      drawDrops(plot, lines, view, colors);
      drawRun(plot, view, colors);
      if (lines.length > 1) drawNames(plot, t, lines, colors, locale);
      else drawLabels(plot, t, lines[0], colors, locale);
      const time = cursorTime(plot, lines[0].t);
      if (time !== null && timedPanel(view)) drawMoment(plot, time, colors, locale);
      if (Number.isFinite(pinned)) drawPinned(plot, lines, pinned, colors);
    }],
  };
  const bands = slots
    .filter((slot) => slot.setpoint !== null)
    .map((slot) => ({ series: [slot.setpoint + 1, slot.setpoint + 2], fill: colors.fill }));
  const room = (view.room || LABEL_ROOM) * scale;
  return {
    width, height: panelHeight(view) * scale,
    padding: [CHART_TOP_ROOM * scale, room, timedPanel(view) ? 0 : CHART_TOP_ROOM * scale, 0],
    legend: { show: false },
    scales: { x: { time: false, range: span } },
    cursor: chartCursor(view, drawn, colors),
    bands,
    series: chartSeries(lines, colors, scale),
    axes: chartAxes(colors, locale, view, scale),
    hooks,
  };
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

// A small button with only an icon: it makes the charts large, or small again.
function sizeButton(t, kind, run) {
  const label = kind === "expand" ? t.enlarge : t.shrink;
  const node = setTip(iconButton(label, label, kind, run), label, SIZE_KEYS[kind]);
  node.classList.add("chart-size");
  return node;
}

// A trace as a panel of its own.
function soloPanel(trace) {
  return { label: trace.label, unit: trace.unit, traces: [trace] };
}

// The box the chart of a panel is drawn in, and the chart. `onTime` hears the moment
// under the cursor, or null when the cursor leaves.
function chartHolder(t, panel, view, onTime) {
  const lines = alignTraces(panel.traces);
  const marked = lines.reduce((sum, line) => sum + line.gaps.length, 0);
  const holder = el("div", "chart");
  holder.setAttribute("role", "img");
  holder.setAttribute("aria-label", t.chartLabel(panel.label, marked));
  const chart = mountChart(holder, (width) => {
    const options = chartOptions(t, lines, { ...view, width }, onTime);
    return new uPlot(options, chartData(lines), holder);
  });
  return { holder, chart };
}

// The sample of a sorted list of times that is closest to `time`.
function nearestIndex(times, time) {
  let best = 0;
  times.forEach((at, index) => {
    if (Math.abs(at - time) < Math.abs(times[best] - time)) best = index;
  });
  return best;
}

// Every moment of any panel, in order.
function allTimes(traces) {
  return [...new Set(traces.flatMap((trace) => trace.t))].sort((a, b) => a - b);
}

// Every moment any panel has a sample for, in order: what the arrow keys step along.
// The moment that breaks a line over a hole is not one.
function sampleTimes(traces) {
  return allTimes(traces.map((trace) => (
    { t: trace.t.filter((time, index) => !isMissing(trace.actual[index])) }
  )));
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

// A finding as the two parts of its row: the pull it is in, what kind it is and its
// seconds, counted from the pull's start when it is in one, and then the value. A
// drop is told by the value that fell furthest.
function findingPlace(t, entry, pulls, locale) {
  const tenth = (value) => formatNumber(Math.round(value * 10) / 10, locale);
  const pull = pulls[entry.pull];
  const from = pull ? pull.from : 0;
  const first = (kind, seconds) => (
    [pull ? t.pullNamed(entry.pull + 1) : null, kind, seconds].filter(Boolean).join(DOT)
  );
  if (entry.drop) {
    const label = t.panelNames[DROP_PANELS[worstFall(entry.drop).id]];
    return [first(t.drop.short, `${tenth(entry.at - from)}\u00a0s`), label];
  }
  const { trace, gap } = entry;
  const range = `${tenth(gap.from - from)}\u2013${tenth(gap.to - from)}\u00a0s`;
  return [first(t.drop.deviation, range), trace.label];
}

// How far off a finding is: a drop's deepest fall, a deviation's share.
function findingPercent(entry, locale) {
  if (entry.drop) return fallText(worstFall(entry.drop).percent, locale);
  return percentText(entry.gap.percent, locale);
}

// The middle of a row: the shape of its kind with where and when, and the name of
// the value, which goes to a line of its own when the row is narrow.
function findingWhere(entry, [first, name]) {
  const where = el("span", "sd-devlist__t");
  const lead = el("span");
  lead.append(shapeMark(entry.drop ? "drop" : "dev"), `\u00a0${first}`);
  where.append(lead, el("span", "sd-devlist__q", name));
  return where;
}

// The list of findings beside the charts: the deviations and the drops of the whole
// recording, each with the index of its pull, or -1. `goTo` takes the one that was
// clicked.
function findingPane(t, found, pulls, locale, goTo) {
  const pane = el("section", "sd-pane shelf-flat");
  const head = el("div", "sd-pane__head");
  const row = el("div", "sd-pane__row");
  const count = formatNumber(found.length, locale);
  row.append(el("span", "sd-pane__title", `${t.drop.findings} \u00b7 ${count}`));
  head.append(row);
  const list = el("ul", "sd-devlist");
  list.setAttribute("aria-label", t.drop.findings);
  found.forEach((entry, index) => {
    const item = el("li");
    if (goTo) item.tabIndex = 0;
    item.append(
      el("span", "sd-devlist__n", String(index + 1)),
      findingWhere(entry, findingPlace(t, entry, pulls, locale)),
      el("span", "sd-devlist__v", findingPercent(entry, locale)),
    );
    list.append(item);
    // without a chart there is nowhere to go: the row is only read
    if (!goTo) return;
    const go = () => {
      for (const other of list.children) other.removeAttribute("aria-current");
      item.setAttribute("aria-current", "true");
      goTo(entry);
    };
    item.addEventListener("click", go);
    item.addEventListener("keydown", (event) => {
      if (event.key === "Enter") go();
    });
  });
  const body = el("div", "sd-pane__body");
  body.append(list);
  pane.append(head, body);
  return pane;
}

// The same over a panel on screen, where the word "estimate" says how it was made.
function panelLabel(t, panel, drops) {
  const label = el("div", "label muted", [panel.label, panel.unit].filter(Boolean).join(DOT));
  if (panel.estimate) label.append(DOT, abbr(t.estimate, t.estimateTip));
  const fell = panelFall(panel, drops);
  if (fell) label.append(panelDropMark(t.drop, fell));
  return label;
}

// What stands over a panel: its name, its unit, and that it is an estimate.
function panelTitle(t, panel) {
  const title = [panel.label, panel.unit, panel.estimate ? t.estimate : null];
  return title.filter(Boolean).join(DOT);
}

// The room beside the panels for the names of their lines: one for all of them, so
// a moment stands at one place in every panel.
function nameRoom(shown) {
  const named = (panel) => panel.traces.length > 1 || panel.traces.some((one) => one.estimate);
  return shown.some(named) ? NAME_ROOM : LABEL_ROOM;
}

// The same room on screen, where the names also carry the figures under the cursor:
// wide enough for the longest of them, so the charts never change their width.
function readRoom(t, shown, locale) {
  const ctx = document.createElement("canvas").getContext("2d");
  ctx.font = `600 ${AXIS_FONT_PX}px ${chartColors().font}`;
  const texts = shown.flatMap((panel) => panel.traces.flatMap((trace) => {
    if (panel.traces.length > 1) {
      return [
        widestRead(trace.label, trace.actual, locale, trace.unit),
        widestRead(t.setpointOf(trace.label), trace.setpoint, locale, ""),
      ];
    }
    return [
      widestRead(lineName(t, trace), trace.actual, locale, trace.unit),
      widestRead(t.setpoint, trace.setpoint, locale, ""),
    ];
  }));
  const widest = Math.max(...texts.map((text) => ctx.measureText(text).width));
  return Math.max(nameRoom(shown), Math.ceil(widest) + LABEL_LEAD + READ_MARK_ROOM + READ_SPARE);
}

// The charts of several panels one under another on one time axis. `onTime` hears
// the moment under the cursor, or null when the cursor leaves.
function stackedPanels(t, shown, view, onTime) {
  const panels = el("div", "trace-panels");
  const roomy = { ...view, room: view.room || nameRoom(shown) };
  const charts = shown.map((panel, index) => {
    const [first, timed] = [index === 0, index === shown.length - 1];
    const { holder, chart } = chartHolder(t, panel, { ...roomy, first, timed }, onTime);
    panels.append(panelLabel(t, panel, view.drops), holder);
    return chart;
  });
  return { panels, charts };
}

// The keys that move the cursor through the large charts, and the list of marked
// stretches beside them. Returns the pane of that list, or null when there is none.
// Puts the cursor of every chart at a moment and keeps it there.
function cursorTo(cursor, at) {
  for (const chart of cursor.charts.filter((one) => one.plot)) {
    const left = chart.plot.valToPos(at, "x");
    chart.plot.setCursor({ left, top: chart.plot.over.clientHeight / 2 }, true, false);
  }
  cursor.pinned = at;
  cursor.time = at;
}

// The arrow keys step the cursor through the rows of the large charts.
function largeControls(t, traces, cursor) {
  const { panels } = cursor;
  const times = sampleTimes(traces);
  panels.tabIndex = 0;
  panels.setAttribute("role", "group");
  panels.setAttribute("aria-label", t.panelsLabel);
  panels.addEventListener("keydown", (event) => {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    const next = steppedTime(times, cursor.time, event.key === "ArrowRight", event.shiftKey);
    cursorTo(cursor, next);
  });
}

// The chosen panels of a recording on one time axis, under a head with the choice of
// panels and the button that changes the size. Small, on the screen, it draws the
// first of them; large, over the whole content area, all of them, with the keys that
// move the cursor and the list of marked stretches. `chart` holds the title, the
// size, the chosen panels and what the controls do.
// The head of the charts: the recording and what of it is shown, the steps through
// its pulls when it has any, and the panels.
// The head of the charts and the group its tools go in. Only the large view names the
// day: on the screen it already stands above the charts.
function chartHead(t, data, chart, locale) {
  const head = el("div", "sd-trace__head");
  if (chart.large) {
    const [full, short] = chart.title;
    const title = el("span", "sd-trace__title");
    title.append(el("span", "title-full", full), el("span", "title-short", short));
    head.append(title);
  }
  const pull = { shown: chart.pull, last: chart.lastPull };
  const tools = el("div", "sd-trace__tools");
  tools.append(panelPicker(t, recordingPanels(t, timedBy(data, chart)), chart, locale));
  const count = (data.pulls || []).length;
  const runs = { count: measuredRuns(data).length, shown: chart.run, go: chart.setRun };
  head.append(pullNav(t, [count, locale], pull, chart.setPull, runs), tools);
  return [head, tools];
}

// Every deviation of the recording, whichever panels and whichever pull are drawn.
function recordingGaps(data) {
  const pulls = data.pulls || [];
  return allGaps(shownTraces(data)).map((entry) => ({ ...entry, pull: pullOf(entry.gap, pulls) }));
}

// What is drawn: the whole recording, or the one pull that is shown, with the
// seconds it spans and the stretches of full throttle in them.
// The recording, saying whether a timed run of it is shown: the panel the run is
// timed by is then marked, as in the charts.
function timedBy(data, chart) {
  return { ...data, timed: Number.isInteger(chart.run) };
}

function chartView(data, chart, locale) {
  const pulls = data.pulls || [];
  const run = Number.isInteger(chart.run) ? measuredRuns(data)[chart.run] : null;
  if (run) {
    const timed = runPull(run);
    const band = { seconds: run.seconds, label: runLabel(run, locale) };
    const cut = { ...pullData(data, timed, RUN_LEAD_S), timed: true };
    return { data: cut, span: pullSpan(timed, RUN_LEAD_S), full: [], start: run.at, run: band };
  }
  const pull = chart.pull === null ? null : pulls[chart.pull];
  if (!pull) return { data, span: sharedSpan(shownTraces(data)), full: pulls, start: 0 };
  const full = [{ from: 0, to: pull.to - pull.from }];
  return { data: pullData(data, pull), span: pullSpan(pull), full, start: pull.from };
}

function panelFigure(t, data, common, chart) {
  const seen = chartView(data, chart, common.locale);
  const all = recordingPanels(t, seen.data);
  const shown = drawnPanels(all, chart.shown, chart.large ? PANEL_MAX : PANELS_SMALL);
  const pulls = data.pulls || [];
  // a run has its own seconds: the drops of the recording are not drawn over it
  const drops = seen.run ? [] : drawnDrops(t.drop, pulls, chart.pull, common.locale);
  const view = { locale: common.locale, span: seen.span, drops, run: seen.run };
  if (shown.length) view.room = readRoom(t, shown, common.locale);
  const figure = el("figure", chart.large ? "sd-trace sd-trace--expanded" : "sd-trace");
  const [head, tools] = chartHead(t, data, chart, common.locale);
  const size = sizeButton(t, chart.large ? "collapse" : "expand", chart.resize);
  const gaps = recordingGaps(data);
  const found = findingsOf(gaps, pulls);
  if (!shown.length) {
    tools.append(size);
    figure.append(head, emptyPanels(t));
    if (found.length) figure.append(findingPane(t, found, pulls, common.locale, null));
    return figure;
  }
  const cursor = { time: null, pinned: null };
  const save = () => chart.savePicture(cursor.pinned);
  tools.append(pictureButton(common.picture, chart.large, save, false), size);
  // the keys step on from where the cursor is, or from where they left it
  const onTime = (at) => {
    cursor.time = at === null ? cursor.pinned : at;
    // the mouse left: the cursor goes back to where the keys or the list put it
    if (at !== null || cursor.pinned === null || cursor.back) return;
    cursor.back = true;
    queueMicrotask(() => {
      cursor.back = false;
      cursorTo(cursor, cursor.pinned);
    });
  };
  Object.assign(cursor, stackedPanels(t, shown, view, onTime));
  if (pulls.length) {
    const strip = {
      open: chart.pull, go: chart.setPull, start: startOf(data.name), locale: common.locale,
      gaps,
    };
    const whole = sharedSpan(shownTraces(data));
    cursor.panels.prepend(pullStrip(t, pulls, whole, [AXIS_ROOM, view.room], strip));
  }
  const body = el("div", "trace-wide");
  body.append(cursor.panels);
  if (chart.large) largeControls(t, shownTraces(seen.data), cursor);
  else cursor.panels.addEventListener("dblclick", chart.resize);
  // a click on a finding opens its pull, or puts the cursor on it when it is shown
  const goTo = (entry) => {
    const pull = entry.pull < 0 ? null : entry.pull;
    // a run has its own seconds: a finding is shown by leaving it
    if (pull !== chart.pull || seen.run) return chart.setPull(pull);
    // of a deviation that runs past the shown seconds, the middle of what is shown
    const within = (at) => Math.min(Math.max(at - seen.start, seen.span[0]), seen.span[1]);
    const [from, to] = entry.drop ? [entry.at, entry.at] : [entry.gap.from, entry.gap.to];
    return cursorTo(cursor, (within(from) + within(to)) / 2);
  };
  if (found.length) body.append(findingPane(t, found, pulls, common.locale, goTo));
  const open = pulls[chart.pull];
  if (open && hasDrop(open)) {
    const told = { traces: shownTraces(data), names: t.panelNames, locale: common.locale };
    body.append(dropPane(t.drop, open, chart.pull, told));
  }
  figure.append(head, body);
  framePicture(figure, common, chart.picture, chart.pictureActions);
  return figure;
}

// Around a chart, what became of its picture: above it why it was not saved, under
// it that it was, as which file, and what to do with it.
function framePicture(figure, common, picture, actions) {
  for (const old of figure.querySelectorAll(":scope > .sd-notice, :scope > .sd-saved")) {
    old.remove();
  }
  if (!picture) return;
  const notice = saveNotice(common, picture, actions);
  if (notice) figure.prepend(notice);
  const row = savedRow(common, picture, actions);
  if (row) figure.append(row);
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

// What the analysis counted, never a diagnosis. A recording with pulls is told by
// them: in how many a drop is and in how many a deviation, as `facts`, and under
// them what that means. One without is told as a whole: how many deviations in how
// many values, and the largest. `plain` stands in where nothing could be compared.
function summaryOf(t, data, locale) {
  const told = deviationsSaid(t, data.traces, locale);
  const pulls = data.pulls || [];
  if (!pulls.length) {
    if (told.plain) return { plain: [t.noPulls, told.plain].join(DOT) };
    return { ...told, detail: [t.noPulls, told.detail].filter(Boolean).join(DOT) };
  }
  const gaps = allGaps(data.traces);
  // the car gave no setpoint: the deviation was not looked for
  const deviating = told.plain ? null : pulls.filter((pull) => gapsIn(gaps, pull).length).length;
  // a deviation outside every pull is one all the same; `both` are the pulls with a
  // drop that also have a deviation
  const both = pulls.filter((pull) => hasDrop(pull) && gapsIn(gaps, pull).length).length;
  const counts = { ...dropCounts(pulls), gaps: gaps.length, both };
  const said = summarySaid(t.drop, counts, deviating, missingValues(data.traces), locale);
  return {
    count: pulls.length,
    facts: summaryFacts(t.drop, counts, deviating, locale),
    detail: [...said, told.plain || told.detail].filter(Boolean).join(" "),
  };
}

function deviationsSaid(t, traces, locale) {
  const compared = traces.filter((trace) => Array.isArray(trace.setpoint)).length;
  if (!compared) return { plain: t.noSetpoint };
  const gaps = allGaps(traces);
  const partly = compared === traces.length ? "" : t.cleanSome(compared, traces.length);
  if (!gaps.length) return { count: 0, said: t.noDeviations, detail: partly };
  const values = traces.filter((trace) => trace.gaps.length).length;
  const worst = gaps.reduce((a, b) => (Math.abs(b.gap.percent) > Math.abs(a.gap.percent) ? b : a));
  const across = t.across(counted(t.valueWords, values, locale));
  return {
    count: gaps.length,
    said: `${formOf(t.deviationWords, gaps.length, locale)} ${across}`,
    detail: t.largest(
      midSentence(worst.trace.label, locale), percentText(worst.gap.percent, locale),
    ),
  };
}

// A deviating panel the user turned off offers to be shown again; the deviations
// themselves are in the list beside the charts.
function panelOffers(t, data, chart) {
  const off = (panel) => !chart.shown.includes(panel.id) && chart.dismissed.includes(panel.id);
  const all = recordingPanels(t, timedBy(data, chart));
  return all.filter((panel) => panel.marked && off(panel)).map((panel) => {
    const show = () => chart.choose(
      { picks: chart.picks, dismissed: chart.dismissed.filter((id) => id !== panel.id) },
      "panels-open",
    );
    const label = `${t.showOnChart}: ${panel.label}`;
    return smallButton("ghost", label, show, null, `panel-show-${panel.id}`);
  });
}

// `chart` is what `panelFigure` takes: the title, the chosen panels, the controls.
function renderAnalysis(t, data, common, chart) {
  const told = summaryOf(t, data, common.locale);
  let summary = panel(el("h3", "", told.plain));
  if (!told.plain) {
    summary = el("div", "sd-summary");
    summary.append(
      el("span", "sd-summary__n", formatNumber(told.count, common.locale)),
      told.facts ? summaryList(told.facts) : el("span", "sd-summary__t", told.said),
      el("span", "sd-summary__d", told.detail),
    );
  }
  const rules = howCounted(t.drop);
  const power = powerPanel(t, data, common.locale);
  const accel = accelCard(t.accel, data, common.locale, chart.setRun);
  const above = [summary, ...rules, power, accel];
  if (!data.traces.length) return [...above, panel(el("h3", "", t.noTraces))];
  const charts = panelFigure(t, data, common, chart);
  return [...above, charts, ...panelOffers(t, data, chart)].filter(Boolean);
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
