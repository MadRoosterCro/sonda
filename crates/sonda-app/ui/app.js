// Window logic: settings, navigation, calling the core and showing what it returns.

const VIEWS = ["check", "faults", "versions", "pids", "record", "analysis"];
// Settings sit at the bottom of the navigation, apart from the views of the car.
const ALL_VIEWS = [...VIEWS, "prefs"];
// Views that read the car, so they have nothing to show without a connection.
const CAR_VIEWS = ["faults", "versions", "pids", "record"];
// Segmented controls: element id and the setting each one shows.
const SEGMENTS = [["set-lang", "lang"], ["set-theme", "theme"], ["set-rate", "hz"]];
const SETTINGS_KEY = "sonda.settings";
const RECORD_FIELDS = [
  "message", "link", "path", "columns", "rows", "tiles", "given", "absent",
];
const RECORD_ENDINGS = ["finished", "nothing", "failed"];
// What the core answers when the user stopped a read.
const STOPPED = "stopped";
// A loader shows only when a read takes longer than this, and then stays this long.
const LOADER_DELAY_MS = 200;
const LOADER_MIN_MS = 400;
const AGE_TICK_MS = 500;
// What the tick of a recording finds again: its mark in the connection bar, and the
// controls of the screen that keep the focus while it is drawn anew.
const REC_CHIP_ID = "rec-chip";
const REC_FOCUS_IDS = ["rec-show", "rec-list-head"];
const REC_BAR_STOP_ID = "rec-bar-stop";
const RATE_NOTE_ID = "rec-rate";
const IS_MAC = document.documentElement.classList.contains("is-mac");
const MOD = IS_MAC ? "\u2318" : "Ctrl+";

const state = {
  view: "check",
  // The Software screen: the read as it is ("now") or against an earlier one
  // ("diff"), and which of the earlier reads, newest first.
  compare: { view: "now", before: 0 },
  // The serial devices an OBD adapter could be behind, and whether the row for a
  // typed path is the chosen one.
  devices: [],
  typing: false,
  // Why the last check could not be made at all, when it could not.
  checkProblem: null,
  busy: false,
  busyAction: null,
  busyView: null,
  // True once a read has run long enough to show its loader.
  loading: false,
  settings: loadSettings(),
  rec: newRecording(),
  conn: newConnection(),
  // Bumped when a setting changes, so a reply to an older request is ignored.
  generation: 0,
  // The last data each view read, so leaving a view does not lose a slow read.
  results: {},
  // The live reading for the chart of values.
  live: newLive(),
  // The app's own version, for the printed page. Outside the app there is none.
  version: null,
  // The last picture saved of a chart, or the failure to, and the screen it shows;
  // and whether one is being drawn and saved now.
  picture: null,
  picturing: false,
  // The names of the recordings, newest first, and all the core says about them.
  recordings: [],
  library: cleanLibrary(null),
  // The recording open in the Analysis view, and how its list stands.
  recording: "",
  shelf: newShelf(),
  // Network adapters with a link-local address, as the core last saw them.
  adapters: [],
};
let actionsKey = null;
let menuLang = null;
const tabLinks = {};

function newRecording() {
  return {
    active: false, stopping: false, offline: false, last: null, message: null, link: null,
    path: null, awake: null, hz: null, columns: [], rows: 0,
    // whether the car it records is the simulated one, as set when it started
    sim: false,
    // the tiles of the screen, and the names of what is recorded and what is not
    tiles: [], given: [], absent: [], listOpen: false,
    // what the rows said so far, and how long the recording was once it ended
    taken: newRows(), seconds: null,
  };
}

function newConnection() {
  return { state: "idle", link: null, address: null, vin: null, via: null, kind: null };
}

// Whether the car is to be reached through an OBD adapter. The simulated car is
// reached through nothing.
function byAdapter() {
  return state.settings.via === "adapter" && !state.settings.sim;
}

function loadSettings() {
  try {
    return cleanSettings(JSON.parse(localStorage.getItem(SETTINGS_KEY) || "{}"));
  } catch {
    return cleanSettings(null);
  }
}

function saveSettings() {
  localStorage.setItem(SETTINGS_KEY, JSON.stringify(state.settings));
}

function strings() {
  return Object.hasOwn(STRINGS, state.settings.lang) ? STRINGS[state.settings.lang] : STRINGS.en;
}

function byId(id) {
  return document.getElementById(id);
}

function invoke(command, args) {
  const bridge = window.__TAURI__ && window.__TAURI__.core;
  if (!bridge) return Promise.reject(strings().noBridge);
  return bridge.invoke(command, args);
}

function request() {
  const { sim, hideVin, lang, ip, adapterDevice } = state.settings;
  // with the adapter chosen its device is always named, even when it is none
  return { sim, hideVin, lang, ip: ip || null, adapter: byAdapter() ? adapterDevice : null };
}

function connected() {
  return ["ok", "noEngine", "mismatch"].includes(state.conn.state);
}

function checkGood() {
  const check = state.results.check;
  return Boolean(check && check.engineAnswers && !check.vinMismatch);
}

// A view holds one main button: after a check the confirmation carries it.
const ACTIONS = {
  check: [{
    label: (t) => t.run,
    busyLabel: (t) => t.check.connecting,
    command: "check",
    args: () => ({}),
    kind: () => (checkGood() ? "secondary" : "primary"),
    // the adapter's list has the one button of its own
    hidden: () => !state.busy && !checkGood()
      && (state.results.check !== undefined || byAdapter()),
    keys: `${MOD}R`,
  }],
  faults: [{
    label: (t) => (state.results.faults ? t.again : t.run),
    command: "read_faults",
    args: () => ({}),
  }],
  versions: [
    { label: (t) => t.run, command: "read_versions", args: () => ({ all: false }) },
    {
      label: (t) => t.runAll,
      command: "read_versions",
      args: () => ({ all: true }),
      kind: () => "secondary",
    },
  ],
  pids: [{
    label: (t) => (state.results.pids ? t.again : t.run),
    command: "read_pids",
    args: () => ({}),
  }],
  record: [
    {
      label: (t) => t.start,
      run: startRecording,
      // while it records the one thing to do is to stop it
      hidden: () => state.rec.active,
      disabled: () => state.busy,
      dot: true,
    },
    {
      label: (t) => t.stop,
      run: stopRecording,
      // while it does not record there is nothing to stop
      hidden: () => !state.rec.active,
      disabled: () => state.rec.stopping,
      kind: () => "danger",
    },
  ],
};

ACTIONS.analysis = [];
ACTIONS.prefs = [];

const RENDERERS = {
  check: renderCheck,
  faults: renderFaults,
  versions: renderVersions,
  pids: renderPids,
};

function setStatus(text, isError) {
  const node = byId("status");
  node.textContent = text;
  node.className = isError ? "status caption error" : "status caption";
}

function showResult(nodes) {
  byId("result").replaceChildren(...nodes);
  sweepCharts();
}

function drawConnection() {
  const { sim, via } = state.settings;
  const parts = renderConnection(strings(), state.conn, sim, via);
  const chip = recordChip(strings().record, state.rec, Date.now());
  if (chip) {
    chip.id = REC_CHIP_ID;
    parts.splice(1, 0, chip);
  }
  // the narrow top bar repeats the state of the connection, the first part
  const t = strings();
  const said = viaState(t.adapter, t.conn[state.conn.state], state.conn);
  byId("topbar-conn").replaceChildren(status(CONN_STATUS[state.conn.state], said));
  byId("conn").replaceChildren(...parts);
  drawNarrowBar();
}

// The bar under the top bar of a narrow window: a recording that runs, with the way
// to stop it from any other screen, or else that the car is made up.
function drawNarrowBar() {
  const t = strings();
  const bar = byId("simbar");
  const said = recBarText(t.record, state.rec, Date.now());
  bar.classList.toggle("sd-simbar--rec", said !== null);
  bar.hidden = said === null && !state.settings.sim;
  if (said === null) {
    const [name, rest] = t.simBar;
    bar.replaceChildren(`${name} `, el("span", "", `${DOT.trim()} ${rest}`));
    return;
  }
  // the words are the first child: the tick writes the clock into them
  bar.replaceChildren(said);
  if (state.view === "record") return;
  const stop = smallButton("danger", t.record.stopShort, stopRecording, null, REC_BAR_STOP_ID);
  stop.disabled = state.rec.stopping;
  bar.append(stop);
}

// Opens or closes the navigation of a narrow window.
function setMenu(open) {
  document.body.classList.toggle("nav-open", open);
  byId("menu").setAttribute("aria-expanded", String(open));
}

function menuOpen() {
  return document.body.classList.contains("nav-open");
}

function bindMenu() {
  byId("menu").addEventListener("click", () => setMenu(!menuOpen()));
  // a click on the page behind the open navigation closes it
  document.querySelector("main").addEventListener("click", () => setMenu(false));
  // a window made wide again has its navigation back, so nothing is left open
  if (!narrowQuery) return;
  narrowQuery.addEventListener("change", () => {
    setMenu(false);
    // the values are a table when wide and a stacked list when narrow
    if (state.view === "pids") showView("pids");
  });
}

function setConnection(conn) {
  state.conn = conn;
  drawConnection();
}

// What the top bar says after a connection check.
function connectionFrom(data) {
  if (data.failed || data.adapterFailed) return { ...newConnection(), state: "failed" };
  const state_ = data.vinMismatch ? "mismatch" : data.engineAnswers ? "ok" : "noEngine";
  const vin = data.vinEngine || data.vinGateway;
  const via = state.settings.sim ? null : state.settings.via;
  const listed = state.devices.find((device) => device.path === data.address);
  const kind = via === "adapter" && listed ? listed.kind : null;
  return { state: state_, link: data.link, address: data.address, vin, via, kind };
}

function setBusy(action, view) {
  state.busy = action !== null;
  state.busyAction = action;
  state.busyView = view;
  byId("progress").hidden = true;
  byId("progress-stop").disabled = false;
  drawActions();
}

function drawProgress(label, name, hint) {
  byId("progress-label").textContent = label;
  byId("progress-name").textContent = name ? `\u00b7 ${name}` : "";
  byId("progress-hint").textContent = hint;
}

// A step of a slow read: the module scan first, then one step before and after each
// module. Shown only once the loader is, so a quick read does not flash a bar.
function onProgress(step) {
  const count = (value) => (Number.isInteger(value) && value >= 0 ? value : 0);
  if (!state.loading || !step || (step.phase !== "scan" && step.phase !== "read")) return;
  const t = strings();
  const [done, total] = [count(step.done), count(step.total)];
  const reading = step.phase === "read";
  const stopping = byId("progress-stop").disabled;
  if (reading) {
    const name = typeof step.name === "string" ? step.name : "";
    drawProgress(t.readStep(count(step.module), total), name, stopping ? t.stopping : "");
  } else {
    drawProgress(t.scanStep(count(step.found)), "", stopping ? t.stopping : "");
  }
  const share = total ? Math.min(done / total, 1) : 0;
  byId("progress-bar").style.setProperty("--p", `${Math.round(share * 100)}%`);
  byId("progress-track").setAttribute("aria-valuenow", String(done));
  byId("progress-track").setAttribute("aria-valuemax", String(total));
  byId("progress").hidden = false;
}

// The core notices a stop before the next module, so show at once that it was heard.
function stopRead() {
  byId("progress-stop").disabled = true;
  byId("progress-hint").textContent = strings().stopping;
  invoke("stop_read", {}).catch(() => {});
}

// Shows how long a read has been running, so a slow car never looks like a hang.
function startClock(t, view) {
  const started = Date.now();
  const show = (text) => {
    if (state.view === view) setStatus(text, false);
  };
  show(t.working);
  return setInterval(() => {
    show(`${t.working} ${t.seconds(Math.round((Date.now() - started) / 1000))}`);
  }, 1000);
}

// A read that answers quickly shows no loader at all; a slower one shows it after a
// short wait and then keeps it long enough to be seen.
function startLoader(view, action) {
  const loader = { shownAt: null, clock: null };
  loader.timer = setTimeout(() => {
    loader.shownAt = Date.now();
    state.loading = true;
    if (action.command === "check") setConnection({ ...newConnection(), state: "checking" });
    loader.clock = startClock(strings(), view);
    drawActions();
    if (state.view === view) showView(view);
  }, LOADER_DELAY_MS);
  return loader;
}

async function endLoader(loader) {
  clearTimeout(loader.timer);
  if (loader.shownAt !== null) {
    const left = LOADER_MIN_MS - (Date.now() - loader.shownAt);
    if (left > 0) await new Promise((resolve) => setTimeout(resolve, left));
  }
  clearInterval(loader.clock);
  state.loading = false;
}

function openView(label, view) {
  return { label, run: () => selectView(view) };
}

// The connection view always shows its steps, also before and during a check.
function showConnection() {
  const t = strings();
  const checking = state.loading && state.busyView === "check";
  const actions = {
    next: openView(t.faults.run, "faults"),
    retry: { label: t.check.retry, run: () => run("check", ACTIONS.check[0]) },
  };
  const view = {
    adapters: state.adapters, sim: state.settings.sim, busy: checking,
    check: checking ? undefined : state.results.check,
  };
  if (state.settings.sim) return showResult(renderConnectionView(t.check, view, actions));
  const chosen = el("div", "sd-toolbar");
  chosen.append(viaSwitch(t.adapter, state.settings.via, chooseVia, state.busy));
  if (!byAdapter()) return showResult([chosen, ...renderConnectionView(t.check, view, actions)]);
  const [model, on] = adapterControls(checking);
  const reached = model.reached;
  // once the car is reached the outcome stands first, as with the cable
  const outcome = reached && !model.check.failed ? renderCheck(t.check, model.check, actions) : [];
  const failed = reached && model.check.failed
    ? [confirmBlock(false, t.check.readFailedTitle, model.check.failed, actions.retry)] : [];
  return showResult([chosen, ...outcome, ...failed, ...adapterView(t, model, on)]);
}

function faultsEmpty() {
  const report = state.results.faults && state.results.faults.report;
  if (!report || !Array.isArray(report.modules)) return false;
  // a read the engine did not answer is not a clean one: it has to be offered again
  if (state.results.faults.engineSilent === true) return false;
  return !report.modules.length || (!report.total_faults && !report.modules.some((m) => m.note));
}

// Why a view has nothing but an empty state to show: "off" without a connection,
// "result" when the empty result is the answer.
function emptyKind(view) {
  if (state.busy && state.busyView === view) return null;
  if (view === "faults" && faultsEmpty()) return "result";
  const idle = view !== "record" || (!state.rec.active && !state.rec.last);
  const unread = state.results[view] === undefined;
  return CAR_VIEWS.includes(view) && unread && idle && !connected() ? "off" : null;
}

// Every view is in one of three states: nothing to read from, reading, or a result.
function showView(view) {
  const t = strings();
  if (view === "check") return showConnection();
  if (view === "analysis") return mountShelf();
  // Live values say what they are under any state of the screen
  const lead = view === "pids" ? [liveIntro(liveText(t))] : [];
  if (state.loading && state.busyView === view) {
    // looking for modules through an adapter takes long: the wait says so
    const long = byAdapter() && ["faults", "versions"].includes(view);
    const note = long ? [el("p", "sd-note", t.adapter.longer)] : [];
    return showResult([...lead, skeleton(), ...note]);
  }
  const kind = emptyKind(view);
  if (kind === "off") {
    const off = empty(t.off.title, t.off[view], openView(t.off.open, "check"), false);
    // a kept recording opens without a car
    const last = view === "record" ? lastAction(t) : null;
    return showResult([...lead, off, ...(last ? [recLast(t.record, last)] : [])]);
  }
  if (view === "record") return drawRecording();
  if (view === "pids" && showLiveChart(t)) return;
  const bar = view === "pids" ? [liveSwitch(t), ...lead] : [];
  const data = state.results[view];
  if (data === undefined) return showResult(bar);
  const actions = {
    again: { label: t.faults.again, run: () => run("faults", ACTIONS.faults[0]) },
    show: (name) => showSaved(view, name),
    view: faultView(data),
    filter: (filter) => {
      state.settings.faultFilter = filter;
      saveSettings();
      showView(view);
    },
    redraw: () => showView(view),
    compare: compareActions(view),
    retry: () => saveAgain(view, "save_again"),
    saveAs: () => saveAgain(view, "save_elsewhere"),
    print: PRINTED_VIEWS.includes(view) ? printReport : null,
  };
  showResult([...bar, ...RENDERERS[view](t[view], data, t, actions)]);
}

// Which of the two views of a software read is shown and which earlier read it is
// compared with, and how to change either. Focus goes back to what was used.
function compareActions(view) {
  const shown = state.compare;
  const set = (change, focusId) => {
    state.compare = { ...shown, ...change };
    showView(view);
    const focus = byId(focusId);
    if (focus) focus.focus();
  };
  return {
    view: shown.view, before: shown.before,
    narrow: Boolean(narrowQuery && narrowQuery.matches),
    show: (which) => set({ view: which }, COMPARE_IDS[which]),
    choose: (before) => set({ before }, COMPARE_IDS.before),
  };
}

// The comparison is laid out for the width of the window, so it is drawn anew
// when the window turns narrow or wide.
if (narrowQuery) {
  narrowQuery.addEventListener("change", () => {
    if (state.view === "versions" && state.compare.view === "diff") showView("versions");
  });
}

// What is open and closed in the fault list, kept with the read it belongs to, and
// the filter, which is a setting.
function faultView(data) {
  if (!data.listView) data.listView = { closed: new Set(), cleanOpen: false, opened: new Set() };
  data.listView.filter = state.settings.faultFilter;
  return data.listView;
}

// Opens the folder with a saved file marked. A failure is said above the result.
async function showSaved(view, name) {
  const data = state.results[view];
  let problem = null;
  try {
    await invoke("show_saved", { request: request(), name });
  } catch (error) {
    problem = String(error);
  }
  if (state.results[view] !== data || data.showError === problem) return;
  data.showError = problem;
  if (state.view === view) showView(view);
}

// Saves again what the last read of this view could not. The car is not read.
// `command` is another try in Sonda's folder, or one in a folder the user picks.
async function saveAgain(view, command) {
  const data = state.results[view];
  // one try at a time: a second one would find nothing left and call that a failure
  if (data.saving) return;
  data.saving = true;
  let answer = null;
  try {
    answer = await invoke(command, { request: request(), kind: view });
  } catch (error) {
    answer = { saveError: String(error) };
  }
  data.saving = false;
  // no answer: the dialog for another folder was closed without a choice
  if (state.results[view] !== data || answer === null) return;
  // files saved by an earlier try stay named
  const saved = [...(data.saved || []), ...(answer.saved || [])];
  Object.assign(data, { elsewhere: false }, answer, { saved });
  if (state.view === view) showView(view);
}

// Asks the core which adapters could carry the cable, and redraws the steps in place.
async function loadAdapters() {
  const generation = state.generation;
  let list = [];
  try {
    list = await invoke("adapters", { request: request() });
  } catch {
    list = [];
  }
  if (generation !== state.generation) return;
  const known = (a) => a && typeof a.name === "string" && typeof a.ip === "string";
  const adapters = Array.isArray(list) ? list.filter(known) : [];
  const same = JSON.stringify(adapters) === JSON.stringify(state.adapters);
  state.adapters = adapters;
  // an unchanged list is not redrawn, so focus and announcements are left alone
  if (!same && state.view === "check") showConnection();
}

// Asks the core which serial devices an OBD adapter could be behind, and draws the
// list anew. Nothing is opened by looking.
async function loadDevices() {
  const generation = state.generation;
  let list = [];
  try {
    list = await invoke("serial_devices", { request: request() });
  } catch {
    list = [];
  }
  if (generation !== state.generation) return;
  const known = (d) => d && typeof d.path === "string" && typeof d.name === "string";
  state.devices = Array.isArray(list) ? list.filter(known) : [];
  if (state.view !== "check" || !byAdapter()) return;
  const focused = document.activeElement ? document.activeElement.id : "";
  showConnection();
  if (focused && byId(focused)) byId(focused).focus();
}

// The way to the car was changed: what was known of the connection is of the
// other way, so it is dropped.
function chooseVia(via) {
  Object.assign(state.settings, { via: viaOf(via) });
  saveSettings();
  delete state.results.check;
  setConnection(newConnection());
  drawActions();
  showConnection();
  byId(ADAPTER_IDS[state.settings.via]).focus();
  if (byAdapter()) loadDevices();
}

// What the adapter's list shows and what its rows and buttons do.
function adapterControls(checking) {
  const path = state.settings.adapterDevice;
  const chosen = chosenDevice(state.devices, path, state.typing);
  // another device is another connection: what was known of the last one is
  // dropped. Answers whether it was.
  const name = (device, typing) => {
    const other = devicePathOf(device) !== path && state.results.check !== undefined;
    state.typing = typing;
    state.settings.adapterDevice = devicePathOf(device);
    saveSettings();
    if (!other) return false;
    delete state.results.check;
    setConnection(newConnection());
    drawActions();
    return true;
  };
  // nothing was remembered: the first device found is the one that is tried
  if (chosen !== TYPED_DEVICE && chosen !== path) name(chosen, false);
  const redraw = (focusId) => {
    showConnection();
    if (byId(focusId)) byId(focusId).focus();
  };
  const model = {
    devices: state.devices, chosen, path,
    device: state.settings.adapterDevice, locale: strings().locale, busy: state.busy,
    check: checking ? undefined : state.results.check,
  };
  model.reached = Boolean(model.check && !model.check.adapterFailed);
  model.problem = model.check === null ? state.checkProblem : null;
  const on = {
    refresh: loadDevices,
    pick: (device) => {
      const used = document.activeElement;
      const at = [...document.querySelectorAll(".sd-devices .sd-radio")].indexOf(used);
      state.typing = false;
      if (!name(device, false) && !byId(ADAPTER_IDS.path)) return;
      showConnection();
      const again = document.querySelectorAll(".sd-devices .sd-radio")[at];
      if (again) again.focus();
    },
    typing: () => {
      state.typing = true;
      redraw(ADAPTER_IDS.path);
    },
    type: (text) => {
      // the field is typed into as it stands, and drawn anew only with the rest
      if (name(text, true)) return redraw(ADAPTER_IDS.path);
      const [connect, hint] = [byId(ADAPTER_IDS.connect), byId(ADAPTER_IDS.hint)];
      if (connect) connect.disabled = state.busy || !state.settings.adapterDevice;
      if (hint) hint.hidden = Boolean(state.settings.adapterDevice);
      return undefined;
    },
    connect: () => run("check", ACTIONS.check[0]),
    other: () => {
      delete state.results.check;
      setConnection(newConnection());
      redraw(ADAPTER_IDS.refresh);
    },
  };
  return [model, on];
}

// While the Connection view waits for the cable, look for the adapter again by itself.
function watchAdapters() {
  const waiting = state.view === "check" && !state.settings.sim && !state.adapters.length;
  if (waiting && !state.busy) loadAdapters();
}

// Keeps what a read returned, unless the settings changed while it ran.
function finishRun(view, action, generation, data, error) {
  if (generation !== state.generation) return;
  const t = strings();
  const isCheck = action.command === "check";
  if (isCheck) {
    setConnection(error ? { ...newConnection(), state: "failed" } : connectionFrom(data));
    if (!error && !data.adapterFailed) takeCar(data.car);
  }
  // a new software read is compared with the read before it
  if (!error && view === "versions") state.compare = { ...state.compare, before: 0 };
  // why a check could not be made at all is kept with it, whatever screen is open
  if (isCheck) state.checkProblem = error;
  if (!error) state.results[view] = data;
  else if (isCheck) state.results[view] = null;
  else delete state.results[view];
  if (state.view !== view) return;
  // after a check the confirmation says how it went
  if (isCheck) return setStatus("", false);
  const problem = error && error !== STOPPED ? error : null;
  const text = problem ? `${t.failed}: ${problem}` : error ? t.stopped : t.done;
  setStatus(text, Boolean(problem));
}

// One conversation with the car at a time: no read while another read or a
// recording is running.
async function run(view, action) {
  if (state.busy || (state.rec.active && !action.offline)) return;
  const generation = state.generation;
  setBusy(action, view);
  // the car is asked over one connection: a live reading ends before another read
  await stopWatching();
  if (action.command === "check") loadAdapters();
  const loader = startLoader(view, action);
  let [data, error] = [null, null];
  try {
    // a read that is being worded again holds the line for a moment
    await rewordPass;
    const asked = request();
    data = await invoke(action.command, { request: asked, ...action.args() });
    if (data) data.lang = asked.lang;
  } catch (problem) {
    error = String(problem);
  }
  await endLoader(loader);
  setBusy(null, null);
  finishRun(view, action, generation, data, error);
  // the language may have been changed while the car was read
  await rewordResults();
  drawTabs();
  drawActions();
  // the live chart waited for this read to end, whichever screen started it
  if (state.view === view || state.view === "pids") showView(state.view);
}

function buildActions(box, view) {
  const buttons = (ACTIONS[view] || []).map((action) => {
    const button = el("button", "sd-btn");
    button.type = "button";
    const spinner = el("span", "sd-spinner");
    spinner.hidden = true;
    button.append(spinner);
    if (action.dot) button.append(el("span", "sd-btn__rec"));
    button.append(el("span"));
    button.addEventListener("click", () => (action.run ? action.run() : run(view, action)));
    return button;
  });
  box.replaceChildren(...buttons);
}

function drawAction(t, action, button) {
  const busy = state.loading && state.busyAction === action;
  const label = action.label(t[state.view]);
  const working = action.busyLabel ? action.busyLabel(t) : t.busy;
  button.className = `sd-btn sd-btn--${action.kind ? action.kind() : "primary"}`;
  button.children[button.children.length - 1].textContent = busy ? working : label;
  // its words say what it does: the tooltip is the shortcut alone
  setTip(button, "", action.keys);
  button.hidden = action.hidden ? action.hidden() : false;
  button.disabled = state.busy || (action.disabled ? action.disabled() : state.rec.active);
  button.setAttribute("aria-busy", String(busy));
  button.children[0].hidden = !busy;
}

// Buttons are rebuilt only when the view or language changes. A refresh updates them
// in place, so a click that is in progress is never lost.
function drawActions() {
  const box = byId("actions");
  const key = `${state.view}:${state.settings.lang}`;
  if (key !== actionsKey) {
    buildActions(box, state.view);
    actionsKey = key;
  }
  const t = strings();
  const actions = ACTIONS[state.view] || [];
  actions.forEach((action, index) => drawAction(t, action, box.children[index]));
  // an empty state carries its own single button, and a view may have none
  box.hidden = !actions.length || Boolean(emptyKind(state.view));
  drawRateNote(box, t);
}

// Beside the button that starts a recording: the rate that will be asked for, and
// the way to where it is chosen. Drawn anew only when what it says changes.
function drawRateNote(box, t) {
  const on = state.view === "record" && !state.rec.active;
  const said = on ? `${t.record.requesting(formatNumber(state.settings.hz, t.locale))}${DOT}` : "";
  const old = byId(RATE_NOTE_ID);
  if (old && old.dataset.said === said) return;
  if (old) old.remove();
  if (!on) return;
  const note = el("span", "caption muted", said);
  note.id = RATE_NOTE_ID;
  note.dataset.said = said;
  const link = el("a", "", t.record.inSettings);
  link.href = "#prefs";
  link.addEventListener("click", (event) => {
    event.preventDefault();
    selectView("prefs");
  });
  note.append(link);
  box.append(note);
}

// The design system's icons: each is a list of shapes on a 24 by 24 grid.
const TAB_ICONS = {
  check: [["path", { d: "M9 3v5M15 3v5M6 8h12v4a6 6 0 0 1-12 0zM12 18v3" }]],
  faults: [["path", { d: "M12 4 2.5 20h19zM12 10v4M12 17h.01" }]],
  versions: [
    ["rect", { x: 6, y: 6, width: 12, height: 12, rx: 2 }],
    ["path", { d: "M9 2v4M15 2v4M9 18v4M15 18v4M2 9h4M2 15h4M18 9h4M18 15h4" }],
  ],
  pids: [["path", { d: "M3 12h4l3-8 4 16 3-8h4" }]],
  record: [["circle", { cx: 12, cy: 12, r: 8 }], ["circle", { cx: 12, cy: 12, r: 3 }]],
  analysis: [["path", { d: "M3 3v18h18M7 15l4-5 3 3 5-6" }]],
  prefs: [
    ["circle", { cx: 12, cy: 12, r: 3 }],
    ["path", { d: "M4 12h2M18 12h2M12 4v2M12 18v2M6.3 6.3l1.4 1.4M16.3 16.3l1.4 1.4" }],
    ["path", { d: "M6.3 17.7l1.4-1.4M16.3 7.7l1.4-1.4" }],
  ],
};

function shortcutOf(view) {
  return view === "prefs" ? `${MOD},` : `${MOD}${VIEWS.indexOf(view) + 1}`;
}

// Active faults from the last read, shown beside the Faults tab.
function activeFaults() {
  const report = state.results.faults && state.results.faults.report;
  if (!report || !Array.isArray(report.modules)) return 0;
  const active = (module) => module.faults.filter((fault) => fault.kind === "active").length;
  return report.modules.reduce((sum, module) => sum + active(module), 0);
}

// Analysis has nothing to show before the first recording, so it is dimmed, not hidden.
// It stays open while it is the view on screen, and while the Deleted folder holds any.
function tabDisabled(view) {
  const nothing = !state.recordings.length && !state.library.removed.length;
  return view === "analysis" && nothing && state.view !== "analysis";
}

// A navigation item: an icon and a word, then the fault count or the shortcut.
function buildTab(view) {
  const link = el("a", "sd-nav__item");
  link.href = `#${view}`;
  const icon = svg("svg", { viewBox: "0 0 24 24", "aria-hidden": "true" });
  icon.append(...TAB_ICONS[view].map(([tag, attributes]) => svg(tag, attributes)));
  const isPrefs = view === "prefs";
  const aside = isPrefs ? el("span", "sd-kbd", shortcutOf(view)) : el("span", "sd-nav__count");
  aside.hidden = !isPrefs;
  link.append(icon, el("span"), aside);
  link.addEventListener("click", (event) => {
    event.preventDefault();
    if (!tabDisabled(view)) selectView(view);
  });
  tabLinks[view] = link;
  const item = el("li");
  item.append(link);
  return item;
}

// The items are built once and then updated in place, so a click that is in
// progress is never lost.
function drawTabs() {
  const t = strings();
  if (!tabLinks.check) {
    byId("tabs").replaceChildren(...VIEWS.map(buildTab));
    byId("tabs-bottom").replaceChildren(buildTab("prefs"));
  }
  const faults = activeFaults();
  for (const view of ALL_VIEWS) {
    const link = tabLinks[view];
    const [, name, aside] = link.children;
    name.textContent = t.tabs[view];
    setTip(link, t.tabs[view], shortcutOf(view));
    if (view === "faults") {
      aside.hidden = !faults;
      aside.textContent = String(faults);
    }
    const flags = { "aria-current": view === state.view ? "page" : null,
      "aria-disabled": tabDisabled(view) ? "true" : null };
    for (const [key, value] of Object.entries(flags)) {
      if (value) link.setAttribute(key, value);
      else link.removeAttribute(key);
    }
  }
}

// A mistyped address is not saved, so leaving Settings with one would hide that.
function ipBlocksLeaving(view) {
  const input = byId("set-ip");
  if (state.view !== "prefs" || view === "prefs" || validIp(tidyIp(input.value))) return false;
  drawIpHint(true);
  input.focus();
  return true;
}

function selectView(view) {
  if (ipBlocksLeaving(view)) return;
  if (state.view === "analysis" && view !== "analysis") leaveShelf();
  if (view !== "pids") leaveLive();
  setMenu(false);
  state.view = view;
  const reads = view === "check" || (CAR_VIEWS.includes(view) && view !== "record");
  const waiting = state.rec.active && reads;
  setStatus(waiting ? strings().whileRecording : "", false);
  draw();
  showView(view);
  if (view === "analysis") loadRecordings();
  if (view === "check") loadAdapters();
  // the list of devices is looked up anew each time the screen is opened
  if (view === "check" && byAdapter()) loadDevices();
}

// ---- live values as a chart ----

function liveChartChosen() {
  return liveViewOf(state.settings.liveView) === "chart";
}

// What the Live values screen says under its switch, for the view that is shown.
function liveIntro(text) {
  return el("p", "sd-intro", text);
}

function liveText(t) {
  return liveChartChosen() ? t.pids.chartText : t.pids.text;
}

function liveSwitch(t) {
  const choose = (view) => {
    state.settings.liveView = view;
    saveSettings();
    showView("pids");
  };
  return liveToolbar(t.pids, liveViewOf(state.settings.liveView), choose);
}

// Starts reading for the chart. Nothing is read while a recording runs or before a
// connection check has reached the car.
async function startWatching() {
  if (state.live.active || state.rec.active || state.busy || !connected()) return;
  state.live = { ...newLive(), active: true };
  try {
    await invoke("start_watching", { request: request(), hz: state.settings.hz });
  } catch (error) {
    onWatchEvent({ kind: "failed", message: String(error) });
  }
}

// Asks the reading to end. The answer comes when it has ended.
function stopWatching() {
  const live = state.live;
  if (!live.active) return Promise.resolve();
  if (!live.ended) {
    live.ended = new Promise((resolve) => {
      live.resolve = resolve;
    });
    invoke("stop_watching", {}).catch(live.resolve);
  }
  return live.ended;
}

function leaveLive() {
  document.querySelector(".page").classList.remove("page--live");
  stopWatching();
}

function scheduleLiveDraw() {
  const live = state.live;
  if (live.timer) return;
  live.timer = setTimeout(() => {
    live.timer = null;
    const on = state.view === "pids" && liveChartChosen();
    if (on) drawLive(live, liveWindowOf(state.settings.liveWindow), strings().locale);
  }, LIVE_DRAW_MS);
}

// The events a live reading ends with.
const LIVE_ENDS = ["finished", "nothing", "failed"];

// What the reading says: the values the car gives, a row, the connection, the end.
function onWatchEvent(event) {
  const live = state.live;
  if (event.kind === "row") {
    pushRow(live, event, LIVE_WINDOWS[LIVE_WINDOWS.length - 1]);
    return scheduleLiveDraw();
  }
  if (event.kind === "watching") {
    live.values = event.values;
    live.picks = event.values.slice(0, LIVE_FIRST).map((value) => value.id);
  } else if (event.kind === "connected") {
    live.offline = false;
  } else if (event.kind === "no_connection") {
    live.offline = true;
    pushBreak(live);
  } else if (LIVE_ENDS.includes(event.kind)) {
    live.active = false;
    live.error = event.kind === "failed" ? event.message : null;
    if (live.resolve) live.resolve();
    rewordResults();
  } else {
    // anything else the loop says, such as its count of rows, changes nothing here
    return;
  }
  if (state.view === "pids") showView("pids");
}

// The day and the time on the clock when the live chart was frozen.
function frozenText(t, at) {
  const day = dateText(at, t.locale, { day: "numeric", month: "numeric", year: "numeric" });
  return `${day} ${t.shelf.at} ${timeText(at, t.locale, true)}`;
}

// Everything the picture of the frozen live chart says and shows.
function livePicture(t, live, span) {
  const vin = state.conn.vin;
  return {
    title: t.picture.live, sub: t.picture.frozen[span](frozenText(t, live.frozenClock)),
    sim: state.settings.sim ? t.conn.sim : null,
    vin: vin ? `${t.conn.vin} ${vin}` : null,
    panels: live.nodes.traces.map(soloPanel), span: [-span, 0], nowLabel: t.pids.now,
    pinned: null, deviation: null, locale: t.locale,
    footLeft: `${state.settings.hz} Hz`, footRight: pictureStamp(t),
  };
}

// What saves the frozen live chart as a picture. A chart that moves has no picture:
// it would not be the moment the user looked at.
function livePictureJob(t, live, span) {
  const shown = [live.frozenAt, span, ...live.picks].join("|");
  return {
    key: live.frozen ? `live|${shown}` : null, view: "pids", recording: null,
    t: t.analysis, redraw: () => showView("pids"), about: () => livePicture(t, live, span),
  };
}

function liveControls(job) {
  const live = state.live;
  const again = () => showView("pids");
  return {
    savePicture: () => savePicture(job, "save_picture"),
    pictureActions: pictureActions(strings().picture, job),
    toggle: (id) => {
      live.picks = togglePick(live.picks, id, LIVE_MAX);
      again();
    },
    window: (span) => {
      state.settings.liveWindow = span;
      saveSettings();
      again();
    },
    freeze: () => {
      live.frozen = !live.frozen;
      live.frozenAt = live.now;
      // the chart counts back from its last row; the picture says when that came
      live.frozenClock = live.nowClock || new Date();
      again();
    },
  };
}

// Draws the chart of live values when that is the chosen view, and says whether it
// did. The reading starts by itself and ends when the view is left.
function showLiveChart(t) {
  const chosen = liveChartChosen();
  document.querySelector(".page").classList.toggle("page--live", chosen);
  if (!chosen) {
    stopWatching();
    return false;
  }
  const live = state.live;
  const bar = liveSwitch(t);
  const intro = liveIntro(liveText(t));
  if (state.rec.active) {
    return showResult([bar, intro, el("p", "note", t.whileRecording)]) || true;
  }
  if (live.error) {
    const retry = { label: t.retry, run: () => {
      live.error = null;
      showView("pids");
    } };
    return showResult([bar, intro, empty(t.failed, live.error, retry, true)]) || true;
  }
  startWatching();
  const span = liveWindowOf(state.settings.liveWindow);
  const job = livePictureJob(t, live, span);
  const view = {
    hz: state.settings.hz, span, locale: t.locale, chart: t.analysis, waiting: t.working,
    picture: t.picture, common: t, saved: pictureOf(job.key),
  };
  showResult([bar, intro, ...renderLive(t.pids, state.live, view, liveControls(job))]);
  drawLive(state.live, span, t.locale);
  return true;
}

// The way from a finished recording straight to its charts. Offered once the file
// is in the list, so the name is one the core itself gave.
function analyseAction(t) {
  const name = recordedName(state.rec.path);
  if (state.rec.last !== "finished" || !state.recordings.includes(name)) return null;
  // the screen's primary button is the one that starts a recording
  const run = () => openInAnalysis(name);
  return { label: t.record.openInAnalysis, run, kind: "secondary" };
}

// Goes to the charts of one recording.
function openInAnalysis(name) {
  pickRecording(name);
  selectView("analysis");
  if (state.view === "analysis") openRecording(name);
}

// The newest kept recording as the Recording screen shows it while none runs.
function lastAction(t) {
  const last = lastRecording(state.library.recordings, state.library.live);
  if (!last) return null;
  return { said: lastSaid(t.shelf, last, t.locale), open: () => openInAnalysis(last.name) };
}

function drawRecording() {
  drawRecordState();
  if (state.view !== "record") return;
  drawActions();
  if (emptyKind("record")) return showView("record");
  const t = strings();
  const rec = state.rec;
  const about = {
    locale: t.locale, hz: rec.hz || state.settings.hz, now: Date.now(),
    showInFolder: t.showInFolder, show: showRecorded, analyse: analyseAction(t),
    last: lastAction(t),
    viaAdapter: state.conn.via === "adapter" ? t.adapter.recording : null,
    listOpen: rec.listOpen,
    onList: (open) => {
      rec.listOpen = open;
    },
  };
  // drawn anew twice a second: focus stays on the button it was on
  const focused = document.activeElement ? document.activeElement.id : "";
  showResult(renderRecord(t.record, rec, about));
  // when the recording ends the control is gone, and the focus with it
  const again = REC_FOCUS_IDS.includes(focused) ? byId(focused) : null;
  if (again) again.focus();
}

function showRecorded() {
  const name = recordedName(state.rec.path);
  const failed = (error) => setStatus(String(error), true);
  invoke("show_recording", { request: request(), name, removed: false }).catch(failed);
}

// The state of the recording beside the screen's title, on its own screen only.
function drawRecordState() {
  const t = strings().record;
  const on = state.view === "record" && (state.rec.active || state.rec.last);
  byId("view-state").replaceChildren(...(on ? [status(...recordState(t, state.rec))] : []));
}

// The clock of a recording moves on between the car's answers, on every screen.
function tickRecording() {
  if (!state.rec.active) return;
  const chip = recordChip(strings().record, state.rec, Date.now());
  // in place, so nothing else in the bar is drawn anew
  const shown = byId(REC_CHIP_ID);
  if (shown && chip) {
    shown.className = chip.className;
    shown.textContent = chip.textContent;
  }
  const said = recBarText(strings().record, state.rec, Date.now());
  const words = byId("simbar").firstChild;
  if (words && said !== null) words.nodeValue = said;
  if (state.view === "record") drawRecording();
}

async function startRecording() {
  if (state.busy || state.rec.active) return;
  state.rec = { ...newRecording(), active: true, sim: state.settings.sim };
  drawConnection();
  drawRecording();
  try {
    const hz = state.settings.hz;
    state.rec.hz = hz;
    const dense = state.settings.dense === true;
    const awake = await invoke("start_recording", { request: request(), hz, dense });
    state.rec.awake = awake === true;
    drawRecording();
  } catch (error) {
    onRecordEvent({ kind: "failed", message: String(error) });
  }
}

// The core notices a stop between steps, so show at once that it was heard.
function stopRecording() {
  state.rec.stopping = true;
  drawNarrowBar();
  drawRecording();
  invoke("stop_recording", {}).catch(() => {});
}

function onRecordEvent(event) {
  const rec = state.rec;
  // a row changes what the next tick draws, and nothing else
  if (event.kind === "row") {
    rowTaken(rec.taken, rec.tiles, event, Date.now());
    // the core's own count comes with every status; between two of them it is counted on
    rec.rows += 1;
    rec.offline = false;
    return;
  }
  const was = { active: rec.active, offline: rec.offline };
  for (const field of RECORD_FIELDS) {
    if (Object.hasOwn(event, field)) rec[field] = event[field];
  }
  if (RECORD_ENDINGS.includes(event.kind)) {
    rec.active = false;
    rec.stopping = false;
    rec.last = event.kind;
    // as long as its rows reach: the time of the last one
    rec.seconds = rec.taken.times[rec.taken.times.length - 1] || 0;
    rewordResults();
    loadRecordings(recordedName(rec.path));
  }
  // the file being written shows in the list, marked, from the moment it exists
  if (event.kind === "recording") loadRecordings();
  if (event.kind === "connected" || event.kind === "status") rec.offline = false;
  if (event.kind === "no_connection") rec.offline = true;
  // the bar says on every screen that a recording runs, and when it has no car
  if (was.active !== rec.active || was.offline !== rec.offline) drawConnection();
  drawRecording();
  // the live chart, if open, stood aside for the recording
  if (!rec.active && state.view === "pids") showView("pids");
}

// A window loaded while a recording runs takes up what the core has of it: how it
// opened, its newest row and the number of rows.
function resumeRecording(running) {
  const rec = state.rec;
  rec.awake = running.awake === true;
  rec.sim = running.sim === true;
  if (RATES.includes(running.hz)) rec.hz = running.hz;
  // as the events came: how it opened, then the newest word on the connection
  for (const event of [running.opening, running.link]) {
    if (event) onRecordEvent(event);
  }
  if (Number.isFinite(running.rows)) rec.rows = running.rows;
  if (running.row) rowTaken(rec.taken, rec.tiles, running.row, Date.now());
}

function listenForRecording() {
  const events = window.__TAURI__ && window.__TAURI__.event;
  if (!events) return;
  events.listen("record", (message) => onRecordEvent(message.payload));
  events.listen("watch", (message) => onWatchEvent(message.payload));
  // a reading left running by a page that was loaded again is told to end
  invoke("stop_watching", {}).catch(() => {});
  events.listen("progress", (message) => onProgress(message.payload));
  events.listen("open-settings", () => selectView("prefs"));
  invoke("is_recording", {}).then((running) => {
    state.rec.active = Boolean(running) && running.active === true;
    if (state.rec.active) resumeRecording(running);
    drawConnection();
    drawRecording();
    // without an answer the screen stays as it is until the next event says more
  }).catch(() => {});
}

function drawIpHint(isError) {
  const t = strings();
  const hint = byId("ip-hint");
  hint.textContent = isError ? t.ipBad : t.ipHint;
  hint.className = isError ? "sd-row__d error" : "sd-row__d";
  byId("set-ip").setAttribute("aria-invalid", String(isError));
}

// The fields for what the user says about the car: input, setting, hint, hint text.
const AMOUNT_FIELDS = [
  ["set-mass", "massKg", "mass-hint", "massText"],
  ["set-rated", "ratedKw", "rated-hint", "ratedText"],
];

// A figure filled in from a recognised car says so, until the user types another.
function amountHint(t, key, text) {
  const car = state.settings.car;
  return car && car.filled.includes(key) ? t.fromCar(car.name) : t[text];
}

// After a check: figures from another car go, the recognised car's come in.
function takeCar(car) {
  const { patch, changed } = applyCar(car, state.settings);
  Object.assign(state.settings, patch);
  saveSettings();
  if (changed.length) delete state.results.analysis;
  // only the fields that changed are redrawn: the others may be half typed
  for (const field of AMOUNT_FIELDS.filter((f) => changed.includes(f[1]))) {
    byId(field[0]).value = state.settings[field[1]] === null ? "" : state.settings[field[1]];
    drawAmountHint(field, false);
  }
}

function drawAmountHint([input, key, hint, text], isError) {
  const t = strings().prefs;
  const node = byId(hint);
  node.textContent = isError ? t.amountBad(...AMOUNTS[key]) : amountHint(t, key, text);
  node.className = isError ? "sd-row__d error" : "sd-row__d";
  byId(input).setAttribute("aria-invalid", String(isError));
}

// Checked when the field is left. A new figure drops the analysis made with the old one.
function bindAmounts() {
  for (const field of AMOUNT_FIELDS) {
    const [id, key] = field;
    const input = byId(id);
    const stored = state.settings[key];
    input.value = stored === null ? "" : String(stored);
    input.addEventListener("input", () => drawAmountHint(field, false));
    input.addEventListener("change", () => {
      const value = readAmount(input.value, AMOUNTS[key]);
      if (Number.isNaN(value)) return drawAmountHint(field, true);
      input.value = value === null ? "" : String(value);
      drawAmountHint(field, false);
      state.settings[key] = value;
      state.settings.car = carAfterTyping(state.settings.car, key, value);
      saveSettings();
      delete state.results.analysis;
      drawAmountHint(field, false);
    });
  }
}

// Looks a dotted name up in the strings, for the labels that the page itself holds.
function textAt(t, path) {
  let value = t;
  for (const key of path.split(".")) {
    value = value && Object.hasOwn(value, key) ? value[key] : undefined;
  }
  return typeof value === "string" ? value : "";
}

// macOS shows Settings in the app menu too, in the chosen language.
function nameMenu(t) {
  if (menuLang === state.settings.lang) return;
  menuLang = state.settings.lang;
  invoke("set_settings_label", { label: t.prefs.menu }).catch(() => {});
}

function draw() {
  const t = strings();
  document.documentElement.lang = state.settings.lang;
  for (const [id, key] of SEGMENTS) {
    for (const button of byId(id).querySelectorAll("button")) {
      const chosen = button.dataset.value === String(state.settings[key]);
      button.setAttribute("aria-pressed", String(chosen));
    }
  }
  for (const node of document.querySelectorAll("[data-t]")) {
    node.textContent = textAt(t, node.dataset.t);
  }
  const labels = {
    footer: t.footer, "progress-stop": t.stop,
    "view-title": t[state.view].title, "view-text": t[state.view].text,
  };
  for (const [id, text] of Object.entries(labels)) byId(id).textContent = text;
  drawRecordState();
  // Live values say their text under the switch, one for each of the two views
  byId("view-text").hidden = state.view === "pids";
  byId("topbar-title").textContent = t.tabs[state.view];
  byId("menu").setAttribute("aria-label", t.menuLabel);
  setTip(byId("menu"), t.menuLabel);
  byId("prefs").hidden = state.view !== "prefs";
  byId("set-ip").placeholder = t.ipAuto;
  drawConnection();
  drawTabs();
  drawActions();
  drawShelf(false);
  drawIpHint(byId("set-ip").getAttribute("aria-invalid") === "true");
  for (const field of AMOUNT_FIELDS) {
    drawAmountHint(field, byId(field[0]).getAttribute("aria-invalid") === "true");
  }
  nameMenu(t);
  drawTabs();
  drawActions();
}

// The reads whose answer holds words in the language it was read in.
const WORDED_RESULTS = ["faults", "versions", "pids"];

// A read on hand that is not in the language of the window, if there is one.
function otherLanguageRead() {
  const worded = (view) => state.results[view] && state.results[view].lang;
  return WORDED_RESULTS.find((view) => worded(view) && worded(view) !== state.settings.lang);
}

let rewording = false;
let rewordPass = Promise.resolve();

// How long after a refusal the wording is asked for again when nothing reads the
// car any more: the line is let go a moment after a read says it ended.
const REWORD_RETRY_MS = 500;

function rewordResults() {
  if (!rewording) rewordPass = rewordAll();
  return rewordPass;
}

// Has what was read worded in the language chosen now. The car is not read again.
// One read at a time, and the app refuses while the car is being read: the core
// words in one language at a time. It is asked again when that read ends.
async function rewordAll() {
  rewording = true;
  let refused = false;
  for (let view = otherLanguageRead(); view; view = otherLanguageRead()) {
    const data = state.results[view];
    const asked = request();
    const { report, signals, missing, compared } = data;
    const said = { report, signals, missing, compared };
    let worded = null;
    try {
      worded = await invoke("reword", { request: asked, data: said });
    } catch {
      refused = true;
      break;
    }
    // a newer read is in the language it was asked in
    if (state.results[view] !== data) continue;
    Object.assign(data, worded, { lang: asked.lang });
    if (state.view === view) showView(view);
  }
  rewording = false;
  const idle = !state.busy && !state.rec.active && !state.live.active;
  if (refused && idle) setTimeout(rewordResults, REWORD_RETRY_MS);
}

function changeSetting(key, value) {
  if (key !== "lang") {
    state.generation += 1;
    state.conn = newConnection();
    state.results = {};
  }
  state.settings[key] = value;
  saveSettings();
  if (key !== "lang") state.adapters = [];
  else rewordResults();
  selectView(state.view);
}

// The address is checked when the field is left, not while it is being typed.
function bindIp() {
  const input = byId("set-ip");
  input.value = state.settings.ip;
  input.addEventListener("input", () => drawIpHint(false));
  input.addEventListener("change", () => {
    const value = tidyIp(input.value);
    if (!validIp(value)) return drawIpHint(true);
    input.value = value;
    drawIpHint(false);
    changeSetting("ip", value);
  });
}

// The key that, with the modifier and Shift, saves the chart on screen as a picture.
const PICTURE_KEY = "s";

// Shortcuts: the views by number, Settings by comma, and the connection check.
function onKey(event) {
  if (event.key === "Escape" && menuOpen()) return setMenu(false);
  if (shelfKey(event)) return;
  const held = IS_MAC ? event.metaKey : event.ctrlKey;
  if (held && event.shiftKey && !event.altKey && event.key.toLowerCase() === PICTURE_KEY) {
    // the button knows whether there is a chart to save and whether it may be saved
    // one out of sight, as in the list step of a narrow window, saves nothing
    const save = byId("picture-save");
    if (save && save.offsetParent !== null) save.click();
    return event.preventDefault();
  }
  if (!held || event.altKey || event.shiftKey || event.key.length !== 1) return;
  const index = "123456".indexOf(event.key);
  if (event.key === ",") selectView("prefs");
  else if (index >= 0 && !tabDisabled(VIEWS[index])) selectView(VIEWS[index]);
  else if (event.key.toLowerCase() === "r") checkNow();
  else if (event.key.toLowerCase() === "p") printReport();
  else if (index < 0) return;
  event.preventDefault();
}

// The screens whose result is on the printed page.
const PRINTED_VIEWS = ["faults", "versions"];

// Whether what would be printed was read from the simulated car. An open
// comparison is printed in place of the one recording, and counts when both of
// its recordings are simulated; one alone is said by its own warning.
function printedSim(pair) {
  const analysis = state.results.analysis;
  const open = analysis ? recordingNamed(analysis.name) : null;
  const recorded = pair ? pair.allSim : Boolean(open && open.sim);
  return state.settings.sim || recorded;
}

// Lays out what was read for paper and opens the system's print dialog, which also
// saves a PDF. With nothing read there is nothing to print.
function printReport() {
  const parts = printParts(state.results);
  const pair = shownPair(strings());
  const any = Object.values(parts).some(Boolean) || Boolean(pair);
  if (!any) return setStatus(strings().nothingToPrint, false);
  // an open menu would lie over the page
  setMenu(false);
  for (const old of document.querySelectorAll(`.${PRINT_CLASS}`)) old.remove();
  const before = state.compare.before;
  const about = { conn: state.conn, version: state.version, sim: printedSim(pair), before, pair };
  document.body.append(printSheet(strings(), state.results, about));
  const bridge = window.__TAURI__ && window.__TAURI__.core;
  if (!bridge) return window.print();
  invoke("print_page").catch((error) => setStatus(String(error), true));
}

async function readVersion() {
  const app = window.__TAURI__ && window.__TAURI__.app;
  state.version = app ? await app.getVersion().catch(() => null) : null;
}

function checkNow() {
  if (state.view !== "check") selectView("check");
  if (state.view === "check") run("check", ACTIONS.check[0]);
}

// The orange parts go quiet while another window is in front.
function bindWindow() {
  const root = document.documentElement;
  window.addEventListener("blur", () => root.classList.add("is-inactive"));
  window.addEventListener("focus", () => root.classList.remove("is-inactive"));
  startTips();
  document.addEventListener("keydown", onKey);
  bindMenu();
  bindPanelMenu();
  readVersion();
  byId("progress-stop").addEventListener("click", stopRead);
}

function bindSettings() {
  for (const [id, key] of [["set-sim", "sim"], ["set-hide", "hideVin"]]) {
    const input = byId(id);
    input.checked = state.settings[key];
    input.addEventListener("change", () => changeSetting(key, input.checked === true));
  }
  for (const button of byId("set-lang").querySelectorAll("button")) {
    button.addEventListener("click", () => {
      const lang = button.dataset.value;
      if (Object.hasOwn(STRINGS, lang)) changeSetting("lang", lang);
    });
  }
  const dense = byId("set-dense");
  dense.checked = state.settings.dense;
  dense.addEventListener("change", () => {
    // applies to the next recording; nothing that was read depends on it
    state.settings.dense = dense.checked === true;
    saveSettings();
  });
  for (const button of byId("set-rate").querySelectorAll("button")) {
    button.addEventListener("click", () => {
      const hz = Number(button.dataset.value);
      if (!RATES.includes(hz)) return;
      // applies to the next recording; nothing that was read depends on it
      state.settings.hz = hz;
      saveSettings();
      draw();
    });
  }
  for (const button of byId("set-theme").querySelectorAll("button")) {
    button.addEventListener("click", (event) => {
      const theme = button.dataset.value;
      if (!THEMES.includes(theme)) return;
      state.settings.theme = theme;
      saveSettings();
      if (window.setTheme) window.setTheme(theme, event);
      draw();
    });
  }
  bindIp();
  bindAmounts();
  byId("prefs").addEventListener("submit", (event) => event.preventDefault());
}

bindSettings();
bindWindow();
draw();
showView(state.view);
loadRecordings();
loadAdapters();
if (byAdapter()) loadDevices();
setInterval(watchAdapters, 3000);
setInterval(tickRecording, AGE_TICK_MS);
listenForRecording();
