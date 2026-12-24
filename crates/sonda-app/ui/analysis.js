// Runs the Analysis view: which recording is open, what is chosen in the list, and
// the moves to the Deleted folder and back. Drawing is in shelf.js, the rules of the
// list in library.js. Loaded before app.js, which holds the state it works on.

const shelfNodes = {
  split: null, pane: null, head: null, side: null, sideKey: null,
  // What the large charts on the page were drawn from, so they are not drawn twice.
  largeKey: null,
};

function newShelf() {
  return {
    tab: "kept", selecting: false, selected: new Set(), anchor: null, query: "",
    sort: "newest", focus: null, notice: null, dialog: null,
    // Which of the two steps a narrow window shows.
    step: "list",
    // The analysis being worked out: the file, whether it has taken long, how it failed.
    loading: null, slow: false, error: null,
    // Bumped to drop the answer of an analysis nobody waits for any more.
    token: 0,
    // Bumped when the charts to show have changed.
    version: 0,
    // The panels turned off for one recording: its name and their ids.
    dismissed: null,
    // Whether the charts of the open recording fill the content area.
    large: false,
    // The two recordings being compared in place of the open one, or null.
    pair: null,
  };
}

function moveKeys() {
  return IS_MAC ? "\u2318\u232b" : "Delete";
}

function shelfList() {
  return state.shelf.tab === "removed" ? state.library.removed : state.library.recordings;
}

function recordingNamed(name) {
  return state.library.recordings.find((recording) => recording.name === name) || null;
}

function timeOfName(name) {
  const start = startOf(name);
  return start ? timeText(start, strings().locale, true) : name;
}

// Everything the pane draws from, worked out from the state.
function shelfModel() {
  const t = strings();
  const shelf = state.shelf;
  const removed = shelf.tab === "removed";
  const all = shelfList();
  const view = removed ? { query: "", sort: "newest" } : shelf;
  const now = new Date();
  const shown = shownRecordings(t.shelf, all, view, now, t.locale);
  const names = shown.map((recording) => recording.name);
  if (!names.includes(shelf.focus)) {
    shelf.focus = names.includes(state.recording) && !removed ? state.recording : names[0];
  }
  return {
    locale: t.locale, now, removed, shown, shownAll: all, total: all.length,
    removedCount: state.library.removed.length, selecting: shelf.selecting && !removed,
    selected: shelf.selected, query: view.query, sort: view.sort, focus: shelf.focus || null,
    live: state.library.live, current: state.recording, notice: shelf.notice,
    folder: state.library.removedFolder, moveTitle: t.shortcut(t.shelf.move, moveKeys()),
  };
}

function shownNames() {
  return shelfModel().shown.map((recording) => recording.name);
}

function focusRow() {
  const pane = shelfNodes.pane;
  if (!pane) return;
  const rows = [...pane.querySelectorAll(".sd-item")];
  const row = rows.find((node) => node.dataset.name === state.shelf.focus);
  const target = row || byId("shelf-empty-open") || byId("shelf-clear");
  if (target) target.focus();
}

// Draws the pane from the state. Focus and the list's scroll position stay where
// they were. With `keepHead` the head is left alone, so typing in it is not cut off.
function drawShelf(keepHead) {
  const nodes = shelfNodes;
  if (!nodes.pane) return;
  const t = strings().shelf;
  const model = shelfModel();
  const active = document.activeElement;
  const held = nodes.pane.contains(active) ? active : null;
  const body = nodes.pane.querySelector(".sd-pane__body");
  const scrolled = body ? body.scrollTop : 0;
  if (!keepHead) nodes.head.replaceChildren(...shelfHead(t, model, SHELF_ON));
  while (nodes.pane.lastChild !== nodes.head) nodes.pane.lastChild.remove();
  nodes.pane.append(...shelfRest(t, model, SHELF_ON));
  nodes.pane.querySelector(".sd-pane__body").scrollTop = scrolled;
  nodes.split.dataset.step = state.shelf.step;
  if (held && !held.isConnected) {
    const again = held.id ? byId(held.id) : null;
    if (again) again.focus();
    else focusRow();
  }
  drawSide();
}

function sideParts(t, recording) {
  const shelf = state.shelf;
  const data = state.results.analysis;
  const parts = [backButton(t.shelf, SHELF_ON)];
  if (!recording) return parts;
  // known once the recording is read, and only of one that says it
  const read = data && data.name === recording.name;
  const via = read ? viaText(t.adapter, { via: data.via }) : null;
  parts.push(recordingHead(t.shelf, recording, t.locale, SHELF_ON, via));
  if (shelf.error && shelf.error.name === recording.name) {
    const problem = { danger: true, parts: ["", `${t.failed}.`, ` ${shelf.error.text}`] };
    const node = renderNotice(t.shelf, problem, { dismiss: dropAnalysisError });
    node.classList.add("shelf-flat");
    parts.push(node);
  } else if (data && data.name === recording.name) {
    parts.push(...renderAnalysis(t.analysis, data, t, chartControls(t, recording, false)));
  } else if (shelf.slow) {
    parts.push(skeleton());
  }
  return parts;
}

// The open recording beside the list. Drawn again only when what it shows has
// changed, so the charts are not rebuilt each time the list is.
function drawSide() {
  const nodes = shelfNodes;
  const shelf = state.shelf;
  const t = strings();
  // charts cannot be drawn off the page: the side is drawn when the view is shown
  if (!nodes.split || !nodes.split.isConnected) return;
  const recording = recordingNamed(state.recording);
  const data = state.results.analysis;
  const ready = Boolean(recording && data && data.name === recording.name);
  const { names, swapped, pulls, slow, error } = shelf.pair || {};
  const narrow = Boolean(narrowQuery && narrowQuery.matches);
  const compared = shelf.pair ? [names, swapped, pulls, slow, error, shelf.version, narrow] : null;
  const key = JSON.stringify([
    t.locale, recording, shelf.slow, shelf.error, ready ? shelf.version : null, panelsKey(),
    compared,
  ]);
  if (key === nodes.sideKey) return;
  nodes.sideKey = key;
  nodes.side.replaceChildren(...(shelf.pair ? pairParts(t) : sideParts(t, recording)));
  sweepCharts();
}

function dropAnalysisError() {
  state.shelf.error = null;
  drawSide();
}

function buildShelf() {
  const nodes = shelfNodes;
  nodes.split = el("div", "sd-split shelf");
  nodes.pane = el("section", "sd-pane");
  nodes.head = el("div", "sd-pane__head");
  nodes.side = el("section", "shelf-side");
  nodes.pane.append(nodes.head);
  nodes.split.append(nodes.pane, nodes.side);
}

// Puts the list and the open recording on the page and starts the analysis that
// is still owed.
// The charts of the open recording over the whole content area, or back beside the
// list. Nothing is covered or switched off: the navigation works as before.
function setLarge(large) {
  state.shelf.large = large;
  panelMenu.open = false;
  mountShelf();
  const target = state.shelf.large ? ".trace-panels" : ".chart-size";
  const focus = byId("result").querySelector(target);
  if (focus) focus.focus();
}

function chosenPanels() {
  return panelsOf(state.settings.panels);
}

// The panels the user turned off for the open recording. Another recording starts
// from the stored choice again.
function dismissedPanels() {
  const kept = state.shelf.dismissed;
  return kept && kept.name === state.recording ? kept.ids : [];
}

// Everything the picture of the open recording's charts says and shows: all the
// shown panels over the whole recording, as the large view draws them. `pinned` is
// the moment the cursor was left at, or null. A recording holds no VIN.
// How long the shown stretch is: in seconds while it is under a minute.
function lengthText(span) {
  const seconds = Math.round(span[1] - span[0]);
  return seconds < SECONDS_PER_MINUTE ? `${seconds} s` : durationText(seconds);
}

// Under a picture: the drops of the whole recording, or the drop of the one pull.
function wholeOrPullLine(t, pulls, at) {
  const drop = t.analysis.drop;
  if (at === null) return dropsLine(drop, pulls, t.locale);
  return dropLine(drop, t.analysis.panelNames, pulls[at], t.locale);
}

function analysisPicture(t, recording, pinned) {
  const whole = state.results.analysis;
  const at = shownPull(recording.name);
  const run = shownRunOf(recording.name);
  const seen = chartView(whole, { pull: at, run: shownRun(recording.name) }, t.locale);
  const all = recordingPanels(t.analysis, seen.data);
  const shown = shownPicks(
    recordingPanels(t.analysis, timedData(recording.name)), chosenPanels(), dismissedPanels(),
  );
  const panels = drawnPanels(all, shown, PANEL_MAX);
  const start = recording.start;
  const clock = (second) => {
    const moment = new Date(start.getTime() + (second + seen.start) * MS_PER_SECOND);
    return timeText(moment, t.locale, true);
  };
  // of a pull the full throttle itself is timed, not the seconds shown around it
  const entire = at === null && !run;
  const stretch = run ? { from: 0, to: run.seconds } : seen.full[0];
  const timed = entire ? seen.span : [stretch.from, stretch.to];
  const range = start ? [`${clock(timed[0])}\u2013${clock(timed[1])}`, lengthText(timed)] : [];
  const day = titleText(t.shelf, start, t.locale);
  const pulls = whole.pulls || [];
  const part = run ? runLabel(run, t.locale) : capital(t.analysis.pullOf(at + 1, pulls.length));
  return {
    title: entire ? day : part,
    sub: (entire ? range : [day, ...range]).join(DOT),
    sim: recording.sim ? t.conn.sim : null,
    // only what the recording itself says: the car now connected may be another
    vin: whole.vin ? `${t.conn.vin} ${whole.vin}` : null,
    panels, span: seen.span, pinned, locale: t.locale,
    // the band of full throttle goes with a pull, which is drawn with a second around it
    full: at === null ? null : seen.full,
    run: seen.run || null,
    // the drop of an open pull, or the drops of the whole recording, are told before
    // the largest deviation
    said: [
      run ? null : wholeOrPullLine(t, pulls, at),
      deviationLine(t.picture, panels, t.locale, allGaps(shownTraces(seen.data)).length),
    ].filter(Boolean),
    drops: run ? [] : drawnDrops(t.analysis.drop, pulls, at, t.locale),
    footLeft: [recording.name, sampleText(recording, t.locale)].filter(Boolean).join(DOT),
    footRight: pictureStamp(t),
  };
}

// Changes whenever the panels to draw may have.
function panelsKey() {
  const shown = [shownPull(state.recording), shownRun(state.recording)];
  return JSON.stringify([chosenPanels(), dismissedPanels(), shown]);
}

// What the head of the charts of `recording` needs: the title, the size, the chosen
// panels and what its controls do.
// The pull of this recording that is shown by itself, or null for all of it.
// How many pulls the analysis at hand found in a recording.
function pullCount(name) {
  const data = state.results.analysis;
  return data && data.name === name && data.pulls ? data.pulls.length : 0;
}

// The run that is shown, itself, or null.
function shownRunOf(name) {
  const index = shownRun(name);
  return index === null ? null : measuredRuns(state.results.analysis)[index];
}

// The analysis at hand, saying whether a run of it is shown: the panel a run is
// timed by then shows itself.
function timedData(name) {
  return timedBy(state.results.analysis, { run: shownRun(name) });
}

function shownPull(name) {
  const { pull } = state.shelf;
  return pull && pull.name === name && !pull.whole ? lastPull(name) : null;
}

// The pull the switch opens: the one last looked at in this recording, or the first.
function lastPull(name) {
  const { pull } = state.shelf;
  // an analysis made again may have found fewer pulls
  return pull && pull.name === name && pull.index < pullCount(name) ? pull.index : 0;
}

// The timed run of this recording that is shown by itself, counted among the
// ranges that hold one, or null.
function shownRun(name) {
  const { run } = state.shelf;
  const data = state.results.analysis;
  const count = data && data.name === name ? measuredRuns(data).length : 0;
  return run && run.name === name && run.index < count ? run.index : null;
}

// Draws the charts anew after `change` chose what they show, and puts focus back
// where the step came from. `pressed` is the switch that now stands pressed.
function reshow(change, pressed) {
  const active = document.activeElement;
  const from = active ? active.id : "";
  const panels = active && active.matches(".trace-panels");
  const inside = active && Boolean(active.closest("figure.sd-trace"));
  change();
  mountShelf();
  const usable = (id) => {
    const node = id ? byId(id) : null;
    return node && !node.disabled ? node : null;
  };
  // at the last step its button is switched off, and the whole has no arrows
  const button = [from, PULL_IDS.prev, PULL_IDS.next, pressed].map(usable).find(Boolean);
  const focus = panels ? byId("result").querySelector(".trace-panels") : button;
  // a row of the acceleration card is drawn anew too, and is found by its id
  const row = active && active.matches(".sd-accel__row") ? usable(from) : null;
  if (row) row.focus();
  else if (focus && inside) focus.focus();
}

// Shows one pull of the recording, or all of it for null.
function showPull(name, index) {
  if (index === shownPull(name) && shownRun(name) === null) return;
  reshow(() => {
    // the whole recording keeps the pull it was left at, for the way back
    state.shelf.pull = index === null
      ? { name, index: lastPull(name), whole: true }
      : { name, index };
    state.shelf.run = null;
  }, index === null ? PULL_IDS.whole : PULL_IDS.pulls);
}

// Shows one timed run of the recording, by its place among the ranges that hold one.
function showRun(name, index) {
  if (index === shownRun(name)) return;
  reshow(() => {
    state.shelf.pull = { name, index: lastPull(name), whole: true };
    state.shelf.run = { name, index };
  }, RUN_TAB_ID);
}

// The keys that step through the pulls of the open recording. Answers whether the
// key made a step. In the list and wherever else the keys scroll, they are left be.
function pullKey(event) {
  const { key, target } = event;
  // two recordings have a pull each, and each its own arrows
  if (state.shelf.pair) return false;
  const step = pullKeyOf(key);
  if (!step) return false;
  // the spare keys also scroll: they step only from the charts
  const charts = target instanceof Element && target.closest("figure.sd-trace");
  const spare = PULL_KEYS[step][0] !== key;
  if (spare && !charts && target !== document.body) return false;
  const name = state.recording;
  const run = shownRun(name);
  const count = run === null ? pullCount(name) : measuredRuns(state.results.analysis).length;
  if (!count || !sizeControl()) return false;
  const shown = run === null ? shownPull(name) : run;
  const next = step === "whole" ? null : pullStep(count, shown, step === "next");
  // among the runs the keys step as among the pulls, and the whole is one key away
  if (next !== shown && run !== null && next !== null) showRun(name, next);
  else if (next !== shown) showPull(name, next);
  // at either end a spare key is still taken, or it would scroll the page
  return next !== shown || Boolean(spare && charts);
}

function chartControls(t, recording, large) {
  const job = {
    key: ["analysis", recording.name, panelsKey()].join("|"), view: "analysis",
    recording: recording.name, t: t.analysis, pinned: null,
    // the number of the one pull that is shown, for the name of its picture
    pull: shownPull(recording.name) === null ? null : shownPull(recording.name) + 1,
    // the range of the one run that is shown, likewise
    run: shownRunOf(recording.name) ? RUN_NAME(shownRunOf(recording.name)) : null,
  };
  // the charts stay as they are, with their cursor: only what is said around them changes
  job.redraw = () => {
    const figure = byId("result").querySelector("figure.sd-trace");
    if (figure) framePicture(figure, t, pictureOf(job.key), pictureActions(t.picture, job));
  };
  job.about = () => analysisPicture(t, recording, job.pinned);
  return {
    title: [titleText, shortTitleText].map(
      (say) => say(t.shelf, startOf(recording.name), t.locale),
    ),
    large,
    picks: chosenPanels(),
    dismissed: dismissedPanels(),
    shown: shownPicks(
      recordingPanels(t.analysis, timedData(recording.name)), chosenPanels(), dismissedPanels(),
    ),
    resize: () => setLarge(!large),
    run: shownRun(recording.name),
    setRun: (index) => showRun(recording.name, index),
    pull: shownPull(recording.name),
    lastPull: lastPull(recording.name),
    setPull: (index) => showPull(recording.name, index),
    picture: pictureOf(job.key),
    pictureActions: pictureActions(t.picture, job),
    savePicture: (pinned) => {
      job.pinned = pinned;
      savePicture(job, "save_picture");
    },
    choose: (choice, focusId) => {
      state.settings.panels = choice.picks;
      state.shelf.dismissed = { name: recording.name, ids: choice.dismissed };
      saveSettings();
      mountShelf();
      const focus = byId(focusId) || byId("panels-open");
      if (focus) focus.focus();
    },
  };
}

// The open recording, when its charts are the ones that were worked out.
function chartedRecording() {
  const data = state.results.analysis;
  const open = recordingNamed(state.recording);
  return data && open && data.name === open.name ? open : null;
}

// The button that makes the charts large, when it is on screen: in a narrow window
// the list hides the charts of the recording beside it.
function sizeControl() {
  const control = byId("result").querySelector(".chart-size");
  return control && control.offsetParent !== null ? control : null;
}

function mountLarge(open) {
  const t = strings();
  const key = [open.name, state.shelf.version, state.settings.lang, panelsKey()].join("|");
  const shown = byId("result").querySelector(".sd-trace--expanded");
  // drawn already: the cursor and the place in the list of deviations are kept
  if (shown && key === shelfNodes.largeKey) return;
  shelfNodes.largeKey = key;
  const chart = chartControls(t, open, true);
  const figure = panelFigure(t.analysis, state.results.analysis, t, chart);
  shelfNodes.sideKey = null;
  showResult([figure]);
}

function mountShelf() {
  const open = chartedRecording();
  // large charts go with the recording they were worked out for, and with no other
  state.shelf.large = state.shelf.large && Boolean(open);
  document.querySelector(".page").classList.toggle("page--wide", state.shelf.large);
  if (state.shelf.large) return mountLarge(open);
  shelfNodes.largeKey = null;
  if (!shelfNodes.split) buildShelf();
  const result = byId("result");
  const mounted = result.childNodes.length === 1 && result.firstChild === shelfNodes.split;
  if (!mounted) {
    // charts are taken down when the view is left, so the side is drawn anew
    shelfNodes.sideKey = null;
    showResult([shelfNodes.split]);
  }
  drawShelf(false);
  ensureAnalysis();
  ensurePair();
}

// Charts of one recording are not left under the name of another.
function pickRecording(name) {
  state.recording = name;
  state.shelf.error = null;
  const shown = state.results.analysis;
  if (shown && shown.name !== name) delete state.results.analysis;
}

// After the list was read again: nothing stays chosen that is no longer there, and
// the file being written is never the open one. `justRecorded` becomes the open
// recording, unless the user is looking at the analysis of another right now.
function settleShelf(justRecorded) {
  const shelf = state.shelf;
  const { recordings, removed, live } = state.library;
  const names = recordings.map((recording) => recording.name).filter((name) => name !== live);
  if (shelf.tab === "removed" && !removed.length) shelf.tab = "kept";
  shelf.selected = new Set(names.filter((name) => shelf.selected.has(name)));
  if (justRecorded && state.view !== "analysis" && names.includes(justRecorded)) {
    pickRecording(justRecorded);
  }
  if (!names.includes(state.recording)) pickRecording(names[0] || "");
  // a comparison does not outlive one of its recordings
  if (shelf.pair && !shelf.pair.names.every((name) => names.includes(name))) shelf.pair = null;
}

async function loadRecordings(justRecorded) {
  let reply = null;
  try {
    reply = await invoke("list_recordings", {});
  } catch {
    reply = null;
  }
  state.library = cleanLibrary(reply);
  state.recordings = state.library.recordings.map((recording) => recording.name);
  settleShelf(justRecorded);
  drawTabs();
  drawActions();
  if (state.view === "analysis") mountShelf();
  // the way to the analysis appears once the new file is in the list
  if (state.view === "record") drawRecording();
}

function ensureAnalysis() {
  const shelf = state.shelf;
  const name = state.recording;
  if (state.view !== "analysis" || !name || shelf.loading === name) return;
  const data = state.results.analysis;
  const failed = shelf.error && shelf.error.name === name;
  // the names of the values come with the analysis, in the language it was asked in
  const fresh = data && data.name === name && shelf.lang === state.settings.lang;
  if (!failed && !fresh) analyse(name);
}

// Reads a file, not the car, so it runs beside a recording or a read.
async function analyse(name) {
  const shelf = state.shelf;
  shelf.token += 1;
  const [token, generation] = [shelf.token, state.generation];
  Object.assign(shelf, { loading: name, slow: false, error: null });
  const timer = setTimeout(() => {
    if (token !== shelf.token) return;
    shelf.slow = true;
    drawSide();
  }, LOADER_DELAY_MS);
  const { massKg, ratedKw, lang } = state.settings;
  let [data, error] = [null, null];
  try {
    data = await invoke("analyse_recording", { request: request(), name, massKg, ratedKw });
    if (!data || data.name !== name) error = strings().failed;
  } catch (problem) {
    error = String(problem);
  }
  clearTimeout(timer);
  // moved away or replaced by another while it was read: nobody waits for it
  if (token !== shelf.token) return;
  Object.assign(shelf, { loading: null, slow: false });
  // a setting, the car's figures or the open recording changed meanwhile: read it again
  const sameCar = massKg === state.settings.massKg && ratedKw === state.settings.ratedKw;
  const same = sameCar && lang === state.settings.lang;
  if (generation !== state.generation || name !== state.recording || !same) {
    return ensureAnalysis();
  }
  if (error) shelf.error = { name, text: error };
  else state.results.analysis = data;
  // the core notes the same for the next start
  const listed = recordingNamed(name);
  const drops = data && data.pulls ? dropsListed(data.pulls) : null;
  const news = (pulls) => listed.pulls !== pulls.length || listed.drops !== drops;
  if (listed && data && data.pulls && news(data.pulls)) {
    [listed.pulls, listed.drops] = [data.pulls.length, drops];
    drawShelf(true);
  }
  shelf.lang = lang;
  shelf.version += 1;
  drawSide();
}

// ---- two recordings compared ----

function pairOrder(pair) {
  return pair.swapped ? [...pair.names].reverse() : pair.names;
}

// Opens the comparison of the two selected recordings in place of the open one.
function openPair() {
  const shelf = state.shelf;
  const names = pairNames(shownNames().filter((name) => shelf.selected.has(name)));
  if (names.length !== PAIR_SIZE) return;
  const pair = { names, swapped: false, data: {}, pulls: {}, error: null, slow: false };
  Object.assign(shelf, {
    pair, step: "detail", large: false, selecting: false, selected: new Set(), anchor: null,
  });
  mountShelf();
}

// What the analyses of a comparison were asked with: a change of it asks again.
function pairAsked() {
  const { massKg, ratedKw, lang } = state.settings;
  return JSON.stringify([massKg, ratedKw, lang]);
}

// Reads both files, not the car, and keeps each recording's pull where it was.
async function ensurePair() {
  const pair = state.shelf.pair;
  if (state.view !== "analysis" || !pair || pair.loading) return;
  const asked = pairAsked();
  if (pair.asked === asked) return;
  Object.assign(pair, { loading: true, error: null });
  const timer = setTimeout(() => {
    if (state.shelf.pair !== pair || !pair.loading) return;
    pair.slow = true;
    drawSide();
  }, LOADER_DELAY_MS);
  const { massKg, ratedKw } = state.settings;
  const read = (name) => invoke("analyse_recording", { request: request(), name, massKg, ratedKw });
  let [data, error] = [{}, null];
  try {
    const both = await Promise.all(pair.names.map(read));
    pair.names.forEach((name, index) => {
      data[name] = both[index];
    });
    const named = (name) => data[name] && data[name].name === name;
    if (!pair.names.every(named)) [data, error] = [{}, strings().failed];
  } catch (problem) {
    [data, error] = [{}, String(problem)];
  }
  clearTimeout(timer);
  if (state.shelf.pair !== pair) return;
  Object.assign(pair, { loading: false, slow: false, error, data, asked });
  for (const name of pair.names.filter((one) => data[one])) {
    const pulls = data[name].pulls || [];
    if (!pulls[pair.pulls[name]]) pair.pulls[name] = firstPairPull(pulls);
  }
  state.shelf.version += 1;
  drawSide();
  // a setting changed while the files were read: read them again
  ensurePair();
}

function closePair() {
  state.shelf.pair = null;
  drawSide();
}

// The comparison that is open, as its picture and the printed page need it: the
// two recordings in order with their data, pulls and names. Null while there is
// none, or one of the two is not read yet.
function shownPair(t) {
  const pair = state.shelf.pair;
  if (!pair) return null;
  const names = pairOrder(pair);
  const both = names.map((name) => pair.data[name]);
  if (!both.every(Boolean)) return null;
  const recordings = names.map(recordingNamed);
  return {
    names, both, recordings, picks: chosenPanels(),
    pulls: names.map((name) => pair.pulls[name]),
    titles: names.map((name) => shortTitleText(t.shelf, startOf(name), t.locale)),
    sim: recordings.some((recording) => recording && recording.sim),
    allSim: recordings.every((recording) => recording && recording.sim),
  };
}

// Changes whenever the comparison's picture would be another one.
function pairKey(shown) {
  return ["pair", ...shown.names, ...shown.pulls, JSON.stringify(shown.picks)].join("|");
}

// What saves the comparison's charts as a picture, named after both recordings
// and their pulls.
function pairJob(t, shown) {
  const job = {
    key: pairKey(shown), view: "analysis", t: t.analysis, pinned: null,
    recording: shown.names[0], pull: shown.pulls[0] + 1,
    other: shown.names[1], otherPull: shown.pulls[1] + 1,
  };
  job.redraw = () => {
    // another pull or order by now is another picture: this one is not said of it
    const now = shownPair(t);
    if (!now || pairKey(now) !== job.key) return;
    const figure = byId("result").querySelector("figure.sd-trace");
    if (figure) framePicture(figure, t, pictureOf(job.key), pictureActions(t.picture, job));
  };
  job.about = () => pairPicture(t, shown, job.pinned);
  return job;
}

// How the comparison is shown and what its controls do. Focus goes back to the
// control that was used, which is drawn anew.
function pairControls(t, pair) {
  const names = pairOrder(pair);
  const both = names.map((name) => pair.data[name]);
  const pulls = names.map((name) => pair.pulls[name]);
  const charted = both.every((data) => (data.pulls || []).length);
  const all = charted ? pairPanels(t.analysis, both, pulls) : [];
  const job = charted ? pairJob(t, shownPair(t)) : null;
  const redraw = (focusId) => {
    state.shelf.version += 1;
    drawSide();
    const focus = byId(focusId);
    if (focus) focus.focus();
  };
  return {
    recordings: names.map(recordingNamed),
    titles: names.map((name) => shortTitleText(t.shelf, startOf(name), t.locale)),
    narrow: Boolean(narrowQuery && narrowQuery.matches),
    pulls, picks: chosenPanels(), dismissed: [],
    shown: shownPicks(all, chosenPanels(), []),
    picture: job ? pictureOf(job.key) : null,
    pictureActions: job ? pictureActions(t.picture, job) : null,
    savePicture: () => savePicture(job, "save_picture"),
    swap: () => {
      pair.swapped = !pair.swapped;
      redraw(PAIR_IDS.swap);
    },
    setPull: (index, next) => {
      const used = document.activeElement.id;
      pair.pulls[names[index]] = next;
      redraw(used);
      // at the first or last pull the arrow that was used is off: the other one is not
      const steps = ["prev", "next"].map((name) => byId(PAIR_STEP_ID(PAIR_LETTERS[index], name)));
      const usable = steps.find((node) => node && !node.disabled);
      if (byId(used) && byId(used).disabled && usable) usable.focus();
    },
    choose: (choice, focusId) => {
      state.settings.panels = choice.picks;
      saveSettings();
      redraw(focusId || "panels-open");
    },
  };
}

// The comparison beside the list, where the open recording otherwise is.
function pairParts(t) {
  const pair = state.shelf.pair;
  const parts = [backButton(t.shelf, SHELF_ON)];
  const both = pairOrder(pair).map((name) => pair.data[name]);
  if (pair.error) {
    const problem = { danger: true, parts: ["", `${t.failed}.`, ` ${pair.error}`] };
    const node = renderNotice(t.shelf, problem, { dismiss: closePair });
    node.classList.add("shelf-flat");
    parts.push(node);
  } else if (both.every(Boolean)) {
    parts.push(...renderPair(t.analysis, both, t, pairControls(t, pair)));
  } else if (pair.slow) {
    parts.push(skeleton());
  }
  return parts;
}

// The comparison's table stacks in a narrow window, so it is drawn for the width.
if (narrowQuery) narrowQuery.addEventListener("change", () => drawSide());

function openRecording(name) {
  const shelf = state.shelf;
  if (name === state.library.live || !recordingNamed(name)) return;
  shelf.pair = null;
  shelf.focus = name;
  shelf.step = "detail";
  pickRecording(name);
  drawShelf(false);
  ensureAnalysis();
}

function setSelecting(on) {
  const shelf = state.shelf;
  shelf.selecting = on;
  if (!on) {
    shelf.selected = new Set();
    shelf.anchor = null;
  }
  drawShelf(false);
}

function toggleSelected(name) {
  const shelf = state.shelf;
  if (name === state.library.live) return;
  if (!shelf.selected.delete(name)) shelf.selected.add(name);
  shelf.selecting = true;
  shelf.anchor = name;
  shelf.focus = name;
  drawShelf(false);
}

// Chooses every row from the last chosen one to `name`.
function selectTo(name) {
  const shelf = state.shelf;
  const from = shelf.anchor || shelf.focus || name;
  const range = rangeOf(shownNames(), from, name);
  shelf.selected = new Set(range.filter((one) => one !== state.library.live));
  shelf.selecting = true;
  shelf.anchor = from;
  shelf.focus = name;
  drawShelf(false);
}

function onRowClick(name, event) {
  const shelf = state.shelf;
  const held = IS_MAC ? event.metaKey : event.ctrlKey;
  if (shelf.tab === "removed") {
    shelf.focus = name;
    return;
  }
  if (event.shiftKey) return selectTo(name);
  if (held || shelf.selecting) return toggleSelected(name);
  openRecording(name);
}

// Enter on a deleted recording brings it back: the action that can be undone.
function restoreFocused() {
  const kept = state.library.removed.find((recording) => recording.name === state.shelf.focus);
  if (kept) restoreRecording(kept);
}

function removeFocused() {
  const shelf = state.shelf;
  if (shelf.tab === "removed") {
    const kept = state.library.removed.find((recording) => recording.name === shelf.focus);
    if (kept) askPurge(kept);
    return;
  }
  if (shelf.selecting && shelf.selected.size) return moveSelected();
  if (shelf.focus) askMove([shelf.focus]);
}

function stepFocus(event) {
  const shelf = state.shelf;
  const next = steppedName(shownNames(), shelf.focus, event.key);
  if (next === null) return;
  if (event.shiftKey && shelf.tab === "kept") return selectTo(next);
  shelf.focus = next;
  drawShelf(true);
  focusRow();
}

// The keys of the list. A key pressed on a button inside a row is the button's own.
function onListKey(event) {
  if (!event.target.classList.contains("sd-item")) return;
  const shelf = state.shelf;
  const held = IS_MAC ? event.metaKey : event.ctrlKey;
  const moves = ["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key);
  const removes = event.key === "Delete" || (held && event.key === "Backspace");
  // a held key moves through the list, but acts on a recording only once
  if (event.repeat && !moves) return event.preventDefault();
  if (moves) stepFocus(event);
  else if (event.key === "Enter" && shelf.tab === "kept") openRecording(shelf.focus);
  else if (event.key === "Enter") restoreFocused();
  else if (event.key === " " && shelf.selecting) toggleSelected(shelf.focus);
  else if (removes) removeFocused();
  else return;
  event.preventDefault();
}

function listed(value) {
  return Array.isArray(value) ? value : [];
}

// A notice is shown in the list pane, so a narrow window goes back to the list.
function setNotice(notice) {
  state.shelf.notice = notice;
  if (notice) state.shelf.step = "list";
}

function dangerNotice(title, reason, action) {
  return { danger: true, parts: ["", title, reason ? ` ${reason}` : ""], action };
}

// What the pane says after a move: what went, and what did not and why.
function moveNotice(moved, failed) {
  const t = strings();
  const s = t.shelf;
  if (failed.length) {
    const names = failed.map((one) => one.name);
    const title = moved.length || failed.length > 1
      ? s.movedSome(moved.length, failed.length) : s.notMoved;
    const retry = { label: s.retry, run: () => moveRecordings(names) };
    // what did move can still be brought back with the undo key
    return { ...dangerNotice(title, failed[0].error, retry), undo: moved.length ? moved : null };
  }
  const parts = moved.length === 1
    ? s.movedOne(timeOfName(moved[0].name)) : s.movedMany(moved.length, t.locale);
  const undo = { label: s.undo, icon: "undo", run: undoMove, keys: `${MOD}Z` };
  return { danger: false, parts, action: undo, undo: moved };
}

// Moves recordings to the Deleted folder. Nothing is erased, and the notice
// offers the way back.
async function moveRecordings(names) {
  const shelf = state.shelf;
  const next = focusAfter(shownNames(), names);
  let reply;
  try {
    reply = await invoke("remove_recordings", { request: request(), names });
  } catch (error) {
    reply = { moved: [], failed: names.map((name) => ({ name, error: String(error) })) };
  }
  const known = (one) => one && typeof one.name === "string";
  const moved = listed(reply && reply.moved).filter(known);
  const failed = listed(reply && reply.failed).filter(known);
  if (moved.some((one) => one.name === state.recording)) {
    // an analysis still reading the moved file is dropped, and the next one opens
    shelf.token += 1;
    shelf.loading = null;
    pickRecording(next && next !== state.library.live ? next : "");
  }
  // a recording that stayed keeps the focus, so trying again is one key away
  const focus = failed.length ? failed[0].name : next;
  Object.assign(shelf, { selecting: false, selected: new Set(), anchor: null, focus });
  setNotice(moved.length || failed.length ? moveNotice(moved, failed) : null);
  await loadRecordings();
  focusRow();
}

function askMove(names) {
  const t = strings();
  const live = state.library.live;
  const chosen = names.filter((name) => name !== live && recordingNamed(name));
  if (chosen.length < 2) {
    if (chosen.length) moveRecordings(chosen);
    return;
  }
  openDialog({
    title: t.shelf.moveAsk(chosen.length, t.locale),
    fact: spanText(t.shelf, chosen.map(recordingNamed), t.locale),
    consequence: t.shelf.moveConsequence,
    confirm: t.shelf.moveMany(chosen.length, t.locale),
    solid: false,
    run: () => moveRecordings(chosen),
  });
}

function moveSelected() {
  askMove(shownNames().filter((name) => state.shelf.selected.has(name)));
}

function selectAll() {
  const shelf = state.shelf;
  const names = shownNames().filter((name) => name !== state.library.live);
  shelf.selected = new Set(names);
  drawShelf(false);
}

// Brings back what the last move took away, under the names the files had.
async function undoMove() {
  const shelf = state.shelf;
  const notice = shelf.notice;
  if (!notice || !notice.undo) return;
  shelf.notice = null;
  const back = [];
  let problem = null;
  for (const { name, kept } of notice.undo) {
    try {
      const reply = await invoke("restore_recording", { request: request(), kept, name });
      back.push(String(reply.name));
    } catch (error) {
      problem = String(error);
    }
  }
  if (problem) setNotice(dangerNotice(strings().shelf.notRestored, problem, null));
  Object.assign(shelf, { tab: "kept", focus: back[0] || shelf.focus });
  await loadRecordings();
  focusRow();
}

// Shows a restored recording in the list and opens it.
function showRestored(name) {
  const shelf = state.shelf;
  Object.assign(shelf, { tab: "kept", query: "", notice: null });
  openRecording(name);
  focusRow();
}

async function restoreRecording(recording) {
  const s = strings().shelf;
  const shelf = state.shelf;
  const kept = recording.name;
  const next = focusAfter(shownNames(), [kept]);
  // one at a time: a second key press would ask for a file that is already back
  if (shelf.restoring) return;
  shelf.restoring = true;
  try {
    const reply = await invoke("restore_recording", { request: request(), kept, name: kept });
    const name = String(reply.name);
    const show = { label: s.show, run: () => showRestored(name) };
    setNotice({ danger: false, parts: s.restored(timeOfName(name)), action: show });
    shelf.focus = next;
  } catch (error) {
    const retry = { label: s.retry, run: () => restoreRecording(recording) };
    setNotice(dangerNotice(s.notRestored, String(error), retry));
  }
  shelf.restoring = false;
  await loadRecordings();
  focusRow();
}

async function purgeRecording(recording) {
  const s = strings().shelf;
  const shelf = state.shelf;
  const next = focusAfter(shownNames(), [recording.name]);
  try {
    await invoke("purge_recording", { request: request(), kept: recording.name });
    shelf.focus = next;
    shelf.notice = null;
  } catch (error) {
    setNotice(dangerNotice(s.notPurged, String(error), null));
  }
  await loadRecordings();
  focusRow();
}

function askPurge(recording) {
  const t = strings();
  const start = recording.start;
  const date = { day: "numeric", month: "numeric", year: "numeric" };
  const when = start
    ? `${dateText(start, t.locale, date)} ${t.shelf.at} ${timeText(start, t.locale, true)}`
    : DASH;
  const fact = [when, durationText(recording.durationS), sizeText(recording.size, t.locale)];
  openDialog({
    title: t.shelf.purgeAsk, file: recording.name, fact: fact.join(" \u00b7 "),
    consequence: t.shelf.purgeConsequence, confirm: t.shelf.purge, solid: true,
    run: () => purgeRecording(recording),
  });
}

// While a dialog is open nothing behind it can be reached.
function setBehindDialog(inert) {
  for (const node of [byId("nav"), document.querySelector("main")]) node.inert = inert;
}

function openDialog(dialog) {
  const shelf = state.shelf;
  if (shelf.dialog) return;
  const on = {
    cancel: () => closeDialog(false), confirm: () => closeDialog(true), dialogKey: onDialogKey,
  };
  const node = renderDialog(strings().shelf, dialog, on);
  shelf.dialog = { ...dialog, node, opener: document.activeElement };
  setBehindDialog(true);
  document.body.append(node);
  byId("dialog-cancel").focus();
}

// Focus goes back to where the question was asked from, or to the list.
function closeDialog(confirmed) {
  const shelf = state.shelf;
  const dialog = shelf.dialog;
  if (!dialog) return;
  shelf.dialog = null;
  dialog.node.remove();
  setBehindDialog(false);
  if (dialog.opener && dialog.opener.isConnected) dialog.opener.focus();
  else focusRow();
  if (confirmed) dialog.run();
}

// Esc is the safe answer, and Tab stays between the dialog's two buttons.
function onDialogKey(event, buttons) {
  if (event.key === "Escape") {
    event.preventDefault();
    // this key is the dialog's alone: nothing behind it reacts to it
    event.stopPropagation();
    return closeDialog(false);
  }
  if (event.key !== "Tab") return;
  event.preventDefault();
  const at = buttons.indexOf(document.activeElement);
  buttons[(at + 1) % buttons.length].focus();
}

async function showInFolder(name, removed) {
  try {
    await invoke("show_recording", { request: request(), name, removed });
  } catch (error) {
    setNotice(dangerNotice(strings().shelf.notShown, String(error), null));
    drawShelf(false);
  }
}

// What the search hides is no longer chosen, so the bar counts what a move would take.
function setSearch(text) {
  const shelf = state.shelf;
  shelf.query = text;
  const shown = new Set(shownNames());
  shelf.selected = new Set([...shelf.selected].filter((name) => shown.has(name)));
  drawShelf(true);
}

function clearSearch() {
  state.shelf.query = "";
  drawShelf(false);
  focusRow();
}

function setTab(tab) {
  Object.assign(state.shelf, { tab, selecting: false, selected: new Set(), anchor: null });
  drawShelf(false);
}

function backToList() {
  state.shelf.pair = null;
  state.shelf.step = "list";
  drawShelf(false);
  focusRow();
}

// Leaving the view takes its question, its notice and its selection with it.
function leaveShelf() {
  closeDialog(false);
  state.shelf.large = false;
  document.querySelector(".page").classList.remove("page--wide");
  shelfNodes.largeKey = null;
  Object.assign(state.shelf, {
    notice: null, selecting: false, selected: new Set(), anchor: null, step: "list", pair: null,
  });
}

const SHELF_ON = {
  rowClick: onRowClick, listKey: onListKey, toggle: toggleSelected,
  move: askMove, moveSelected, selectAll, compare: openPair,
  restore: restoreRecording, purge: askPurge,
  tab: setTab, selecting: setSelecting, search: setSearch, clearSearch,
  sort: (sort) => {
    state.shelf.sort = SORTS.includes(sort) ? sort : SORTS[0];
    drawShelf(false);
  },
  dismiss: () => {
    state.shelf.notice = null;
    drawShelf(false);
  },
  openFolder: () => showInFolder(null, state.shelf.tab === "removed"),
  show: (name) => showInFolder(name, false),
  openRecord: () => selectView("record"),
  back: backToList,
};

function escapeShelf() {
  const shelf = state.shelf;
  // charts that fill the content area go back first
  if (shelf.large) {
    setLarge(false);
    return true;
  }
  const step = escapeStep(shelf);
  if (step === "select") setSelecting(false);
  else if (step === "search") clearSearch();
  return step !== null;
}

// The view's own shortcuts. Answers whether the key was taken.
function shelfKey(event) {
  const shelf = state.shelf;
  if (state.view !== "analysis") return false;
  // an open dialog handles its own keys, and no shortcut reaches past it
  if (shelf.dialog) return true;
  const held = IS_MAC ? event.metaKey : event.ctrlKey;
  const key = event.key.toLowerCase();
  const typing = event.target instanceof Element && event.target.matches("input, select");
  let taken = false;
  const plain = !held && !event.altKey && !typing;
  if (event.key === "Escape") taken = escapeShelf();
  else if (plain && !event.shiftKey && pullKey(event)) taken = true;
  else if (key === "f" && plain && !shelf.large && sizeControl()) {
    setLarge(true);
    taken = true;
  }
  else if (held && key === "z" && !typing && !shelf.large && shelf.notice && shelf.notice.undo) {
    undoMove();
    taken = true;
  } else if (held && key === "f" && byId("shelf-search")) {
    byId("shelf-search").focus();
    taken = true;
  }
  if (taken) event.preventDefault();
  return taken;
}
