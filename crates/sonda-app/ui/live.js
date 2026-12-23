// Live values as a chart: what the engine gives, read again and again and drawn as it
// comes. Nothing of it is saved. The first part has no DOM in it, so it can be tested
// alone.

// Values charted at once at most, and how many are charted to begin with.
const LIVE_MAX = 4;
const LIVE_FIRST = 2;
// The chart is drawn again this often at most: five times a second.
const LIVE_DRAW_MS = 200;
// How far after the last sample a break in the data is put, in seconds.
const LIVE_BREAK_S = 0.001;

// What is known of a run of live reading: the values the car gives, which of them are
// charted, their samples, and the moment the newest row was read at.
function newLive() {
  return {
    active: false, values: [], picks: [], series: new Map(), now: 0,
    frozen: false, frozenAt: 0, nowClock: null, frozenClock: null, offline: false, error: null,
    // The wait for the next drawing, and what is on the page to draw into.
    timer: null, nodes: null,
    // Set while the reading is being asked to end.
    ended: null, resolve: null,
  };
}

// The charted values after one was clicked: taken out, or added while there is room.
function togglePick(picks, id, max) {
  if (picks.includes(id)) return picks.filter((one) => one !== id);
  return picks.length >= max ? picks : [...picks, id];
}

function liveSeries(live, id) {
  if (!live.series.has(id)) live.series.set(id, { t: [], actual: [], setpoint: [] });
  return live.series.get(id);
}

// Takes one row into the samples. A value the row does not have adds nothing, and
// samples older than `keep` seconds are let go.
function pushRow(live, row, keep) {
  live.now = row.t;
  // the time on the clock when this row came, for a picture of the frozen chart
  live.nowClock = new Date();
  for (const value of live.values) {
    const actual = row.values[value.actual];
    if (actual === null || actual === undefined) continue;
    const one = liveSeries(live, value.id);
    const asked = value.setpoint === null ? null : row.values[value.setpoint];
    one.t.push(row.t);
    one.actual.push(actual);
    one.setpoint.push(asked === undefined ? null : asked);
    // a frozen chart keeps what it shows: nothing older than its own moment goes
    const from = (live.frozen ? live.frozenAt : row.t) - keep;
    while (one.t[0] < from) for (const list of Object.values(one)) list.shift();
  }
}

// The data stopped coming: the lines break here, they are not drawn flat across.
function pushBreak(live) {
  for (const one of live.series.values()) {
    const last = one.t.length - 1;
    if (last < 0 || one.actual[last] === null) continue;
    one.t.push(one.t[last] + LIVE_BREAK_S);
    one.actual.push(null);
    one.setpoint.push(null);
  }
}

// The samples of the last `span` seconds, with time counted back from `now`.
function windowed(one, now, span) {
  const first = one.t.findIndex((time) => time >= now - span);
  const from = first < 0 ? one.t.length : first;
  // a frozen chart has an earlier `now`: what was read after it is not shown
  const after = one.t.findIndex((time) => time > now);
  const to = after < 0 ? one.t.length : after;
  return {
    t: one.t.slice(from, to).map((time) => time - now),
    actual: one.actual.slice(from, to),
    setpoint: one.setpoint.slice(from, to),
  };
}

// The newest value that is a number, or null.
function liveLatest(live, id) {
  const one = live.series.get(id);
  return one ? lastValue(one.actual) : null;
}

// ---- drawing ----

function liveId(kind, name) {
  return `live-${kind}-${name}`;
}

// The switch between the table of values and their chart.
function liveToolbar(t, chosen, choose) {
  const bar = el("div", "sd-toolbar");
  const seg = el("div", "sd-seg");
  seg.setAttribute("role", "group");
  seg.setAttribute("aria-label", t.view);
  for (const view of LIVE_VIEWS) {
    const id = liveId("view", view);
    const pick = () => redrawKeeping(id, () => choose(view));
    seg.append(segment(id, t.views[view], view === chosen, pick));
  }
  bar.append(seg);
  return bar;
}

function pickValue(live, value, locale) {
  const latest = liveLatest(live, value.id);
  const node = el("span", "sd-pick__v", latest === null ? DASH : formatNumber(latest, locale));
  node.append(el("span", "", value.unit));
  return node;
}

// The values the car gives, each with a tick that charts it and its newest figure.
function pickList(t, live, locale, toggle) {
  const pane = el("section", "sd-pane");
  const head = el("div", "sd-pane__head");
  const row = el("div", "sd-pane__row");
  const full = live.picks.length >= LIVE_MAX;
  row.append(el("span", "sd-pane__title", t.plot(live.picks.length, LIVE_MAX)));
  if (full) row.append(el("span", "caption muted", t.atMost(LIVE_MAX)));
  head.append(row);
  const list = el("ul", "sd-pick");
  list.setAttribute("aria-label", t.pickLabel);
  const cells = new Map();
  for (const value of live.values) {
    const item = el("li");
    const box = el("input", "sd-check");
    box.type = "checkbox";
    box.id = liveId("pick", value.id);
    box.checked = live.picks.includes(value.id);
    box.disabled = full && !box.checked;
    box.setAttribute("aria-label", t.plotOne(value.label));
    box.addEventListener("change", () => redrawKeeping(box.id, () => toggle(value.id)));
    const figure = pickValue(live, value, locale);
    cells.set(value.id, figure);
    item.append(box, el("span", "sd-pick__l", value.label), figure);
    item.addEventListener("click", (event) => {
      if (event.target !== box && !box.disabled) box.click();
    });
    list.append(item);
  }
  const body = el("div", "sd-pane__body");
  body.append(list);
  pane.append(head, body);
  return { pane, cells };
}

// The head of the chart: what it is, how much time it shows, and the freeze.
function liveHead(t, live, view, on) {
  const head = el("div", "sd-trace__head");
  head.append(el("span", "sd-trace__title", t.live(view.hz)));
  if (live.frozen) head.append(status("", t.frozen));
  if (live.offline) head.append(status("live", t.connecting));
  const seg = el("div", "sd-seg sd-seg--sm");
  seg.setAttribute("role", "group");
  seg.setAttribute("aria-label", t.windowLabel);
  for (const span of LIVE_WINDOWS) {
    const id = liveId("window", span);
    const pick = () => redrawKeeping(id, () => on.window(span));
    seg.append(segment(id, t.windows[span], span === view.span, pick));
  }
  const id = liveId("freeze", "toggle");
  const freeze = smallButton("secondary", live.frozen ? t.resume : t.freeze, () => {
    redrawKeeping(id, on.freeze);
  }, null, id);
  const blocked = !live.frozen;
  head.append(seg, freeze, pictureButton(view.picture, false, on.savePicture, blocked));
  return head;
}

// The trace a charted value is drawn from. Its samples are put in by `drawLive`.
function liveTrace(value) {
  return {
    id: value.id, label: value.label, unit: value.unit, gaps: [], live: true,
    t: [], actual: [], setpoint: value.setpoint === null ? null : [],
  };
}

// The chart of the picked values beside the list they are picked from. `view` holds
// the rate, the time shown and the language; `on` the answers to the controls.
// Returns the nodes, and remembers in `live.nodes` what `drawLive` draws into.
function renderLive(t, live, view, on) {
  if (!live.values.length) return [el("p", "note", view.waiting)];
  const { pane, cells } = pickList(t, live, view.locale, on.toggle);
  const traces = live.values.filter((value) => live.picks.includes(value.id)).map(liveTrace);
  const figure = el("figure", "sd-trace");
  const readrow = el("div", "sd-readrow");
  const show = (time) => {
    readrow.replaceChildren(...readChips(view.chart, traces, time, view.locale));
  };
  const shown = { locale: view.locale, span: [-view.span, 0], nowLabel: t.now };
  const { panels, charts } = stackedPanels(view.chart, traces.map(soloPanel), shown, show);
  show(null);
  figure.append(liveHead(t, live, view, on), readrow, panels);
  framePicture(figure, view.common, view.saved, on.pictureActions);
  const side = el("div", "live-side");
  side.append(figure);
  const box = el("div", "sd-live");
  box.append(pane, side);
  live.nodes = { cells, traces, charts };
  return [box];
}

// Puts the newest figures in the list and the samples of the shown time in the charts.
function drawLive(live, span, locale) {
  if (!live.nodes) return;
  const now = live.frozen ? live.frozenAt : live.now;
  for (const value of live.values) {
    const fresh = pickValue(live, value, locale);
    live.nodes.cells.get(value.id).replaceWith(fresh);
    live.nodes.cells.set(value.id, fresh);
  }
  live.nodes.traces.forEach((trace, index) => {
    const seen = windowed(liveSeries(live, trace.id), now, span);
    Object.assign(trace, { t: seen.t, actual: seen.actual });
    if (trace.setpoint) trace.setpoint = seen.setpoint;
    const plot = live.nodes.charts[index].plot;
    if (plot) plot.setData(chartData([trace]));
  });
}
