// The acceleration card on the Analysis screen and its view of the charts: the best
// time through each usual range of road speed (design system,
// components/ScreenUbrzanje). The core times the runs; nothing here reads the car.

// A run is shown with this many seconds before and after it (`RUN_LEAD_S` in the
// core's `analysis.rs`, which cuts the run's own readings as wide).
const RUN_LEAD_S = 2;
// The panel that shows itself with a run: the value the run is timed by.
const RUN_PANEL = "speed";
// Focus finds the switch again after the charts are drawn anew.
const RUN_TAB_ID = "pull-runs";
// The dots of the lines at a run's ends, the room between its label and the right
// line, and the label's size and halo, in CSS pixels.
const RUN_MARK = { dots: [2, 3], beside: 6, font: 12, halo: 3, top: 4 };
// What a picture of each range is named by, after "_a" (`RUN_NAMES` in `picture.rs`).
const RUN_NAME = (run) => `${run.from}-${run.to}`;

// The ranges of a recording that hold a run, in their order.
function measuredRuns(data) {
  return (data.timers || []).filter((run) => run.seconds !== null);
}

// Which of the four states a range is in: `full`, `part`, `unknown` or `none`.
function runState(run) {
  if (run.seconds === null) return "none";
  if (run.pull === null) return "unknown";
  return run.pull ? "full" : "part";
}

function rangeText(run) {
  return `${run.from}\u2013${run.to}\u00a0km/h`;
}

// A time to one decimal: a tenth is what the recording is good for.
function runSeconds(run, locale) {
  const one = { minimumFractionDigits: 1, maximumFractionDigits: 1 };
  return `${new Intl.NumberFormat(locale, one).format(run.seconds)}\u00a0s`;
}

function runLabel(run, locale) {
  return `${rangeText(run)}${DOT}${runSeconds(run, locale)}`;
}

// What each row of the card says. `index` counts the rows that hold a run, for the
// view of the charts; it is null for a range the recording does not hold.
function runRows(t, timers, locale) {
  let measured = 0;
  return timers.map((run) => {
    const state = runState(run);
    const none = state === "none";
    return {
      state, range: rangeText(run), word: t.states[state], tip: none ? null : t.tips[state],
      time: none ? "\u2013" : runSeconds(run, locale),
      at: none ? null : t.from(formatNumber(Math.round(run.at), locale)),
      index: none ? null : measured++,
    };
  });
}

// The shape before a state's word: a full dot, a ring, a dash, or nothing.
function runMark(state) {
  if (state === "full") return el("i", "sd-mark--full");
  if (state === "part") return el("i", "sd-mark sd-mark--none");
  if (state !== "unknown") return null;
  const dash = el("span", "", "\u2013");
  dash.setAttribute("aria-hidden", "true");
  return dash;
}

function runRow(t, row, go) {
  const node = el(row.index === null ? "div" : "button", "sd-accel__row");
  node.dataset.state = row.state;
  const state = el("span", "sd-accel__state");
  state.append(...[runMark(row.state), row.word].filter(Boolean));
  node.append(el("span", "sd-accel__range", row.range), el("span", "sd-accel__t", row.time), state);
  if (row.index === null) return node;
  node.type = "button";
  node.id = `accel-run-${row.index}`;
  setTip(state, row.tip);
  setTip(node, t.show);
  node.append(el("span", "sd-accel__at", row.at));
  node.addEventListener("click", () => go(row.index));
  return node;
}

// The card: always the three ranges, or one sentence when none holds a run.
function accelCard(t, data, locale, go) {
  const card = el("section", "sd-accel");
  const head = el("div", "sd-accel__head", t.title);
  const timers = data.timers || [];
  if (!measuredRuns(data).length) {
    card.append(head, el("div", "sd-accel__foot", t.none));
    return card;
  }
  head.append(" ", el("span", "", t.best));
  const rows = runRows(t, timers, locale).map((row) => runRow(t, row, go));
  card.append(head, ...rows, el("div", "sd-accel__foot", t.foot));
  return card;
}

// A run as the charts take a pull: its seconds, its own readings, and no drop.
function runPull(run) {
  const to = Math.round((run.at + run.seconds) * 100) / 100;
  return { from: run.at, to, traces: run.traces, drop: { state: "unchecked" } };
}

// The run over one panel: a band between two dotted lines, and on the top panel
// what was timed, beside the right line.
function drawRun(plot, view, colors) {
  const run = view.run;
  if (!run) return;
  const { ctx, bbox } = plot;
  const ratio = colors.ratio;
  const [left, right] = [0, run.seconds].map((at) => plot.valToPos(at, "x", true));
  ctx.save();
  ctx.globalCompositeOperation = "destination-over";
  ctx.fillStyle = colors.raised;
  ctx.fillRect(left, bbox.top, right - left, bbox.height);
  ctx.restore();
  ctx.save();
  ctx.strokeStyle = colors.muted;
  ctx.lineWidth = ratio;
  ctx.setLineDash(RUN_MARK.dots.map((dot) => dot * ratio));
  ctx.beginPath();
  for (const x of [left, right]) {
    ctx.moveTo(x, bbox.top);
    ctx.lineTo(x, bbox.top + bbox.height);
  }
  ctx.stroke();
  ctx.setLineDash([]);
  if (view.first) {
    ctx.font = `600 ${RUN_MARK.font * ratio}px ${colors.font}`;
    ctx.textAlign = "right";
    ctx.textBaseline = "top";
    ctx.lineJoin = "round";
    ctx.lineWidth = RUN_MARK.halo * ratio;
    ctx.strokeStyle = colors.surface;
    const [x, y] = [right - RUN_MARK.beside * ratio, bbox.top + RUN_MARK.top * ratio];
    ctx.strokeText(run.label, x, y);
    ctx.fillStyle = colors.ink;
    ctx.fillText(run.label, x, y);
  }
  ctx.restore();
}

// The rows of the printed table: the range, the time, the state and the moment.
function printedRuns(t, timers, locale) {
  return runRows(t, timers, locale).map((row) => [row.range, row.time, row.word, row.at || ""]);
}
