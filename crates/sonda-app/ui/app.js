// Window logic: settings, navigation, calling the core and showing what it returns.

const VIEWS = ["check", "faults", "versions", "pids", "record", "analysis", "prefs"];
const THEMES = ["system", "light", "dark"];
// Segmented controls: element id and the setting each one shows.
const SEGMENTS = [["set-lang", "lang"], ["set-theme", "theme"]];
const SETTINGS_KEY = "sonda.settings";
const RECORD_HZ = 5;
const RECORD_FIELDS = [
  "message", "link", "path", "columns", "rows", "rate", "rpm", "speedKmh", "coolantC",
];
const RECORD_ENDINGS = ["finished", "nothing", "failed"];

const state = {
  view: "check",
  busy: false,
  busyAction: null,
  settings: loadSettings(),
  rec: newRecording(),
  conn: newConnection(),
  recordShown: false,
  // Bumped when a setting changes, so a reply to an older request is ignored.
  generation: 0,
  // The last data each view read, so leaving a view does not lose a slow read.
  results: {},
  recordings: [],
  recording: "",
  // Network adapters with a link-local address, as the core last saw them.
  adapters: [],
};
let actionsKey = null;

function newRecording() {
  return {
    active: false, stopping: false, offline: false, last: null, message: null, link: null,
    path: null,
    columns: [], rows: 0, rate: null, rpm: null, speedKmh: null, coolantC: null,
  };
}

function newConnection() {
  return { state: "idle", link: null, address: null, vin: null };
}

function validIp(text) {
  if (text === "") return true;
  const parts = text.split(".");
  // No leading zeros: the core refuses them, and some tools read them as octal.
  const octet = (p) => /^\d{1,3}$/.test(p) && String(Number(p)) === p && Number(p) <= 255;
  return parts.length === 4 && parts.every(octet);
}

// Stored settings are untrusted input: only known keys with the right type survive.
function cleanSettings(raw) {
  const settings = { sim: false, hideVin: false, lang: "en", ip: "", theme: "system" };
  if (!raw || typeof raw !== "object") return settings;
  if (typeof raw.sim === "boolean") settings.sim = raw.sim;
  if (typeof raw.hideVin === "boolean") settings.hideVin = raw.hideVin;
  if (typeof raw.lang === "string" && Object.hasOwn(STRINGS, raw.lang)) settings.lang = raw.lang;
  if (typeof raw.ip === "string" && validIp(raw.ip)) settings.ip = raw.ip;
  if (THEMES.includes(raw.theme)) settings.theme = raw.theme;
  return settings;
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
  const { sim, hideVin, lang, ip } = state.settings;
  return { sim, hideVin, lang, ip: ip || null };
}

const ACTIONS = {
  check: [{ label: (t) => t.run, command: "check", args: () => ({}) }],
  faults: [{ label: (t) => t.run, command: "read_faults", args: () => ({}) }],
  versions: [
    { label: (t) => t.run, command: "read_versions", args: () => ({ all: false }) },
    {
      label: (t) => t.runAll,
      command: "read_versions",
      args: () => ({ all: true }),
      kind: "secondary",
    },
  ],
  pids: [{ label: (t) => t.run, command: "read_pids", args: () => ({}) }],
  record: [
    {
      label: (t) => t.start,
      run: startRecording,
      disabled: () => state.rec.active || state.busy,
      dot: true,
    },
    {
      label: (t) => t.stop,
      run: stopRecording,
      disabled: () => !state.rec.active || state.rec.stopping,
      kind: "danger",
    },
  ],
};

// Reads a file, not the car, so it is allowed while a recording runs.
ACTIONS.analysis = [
  {
    label: (t) => t.run,
    command: "analyse_recording",
    args: () => ({ name: state.recording }),
    disabled: () => !state.recording,
    offline: true,
  },
];

ACTIONS.prefs = [];

const RENDERERS = {
  analysis: renderAnalysis,
  check: renderCheck,
  faults: renderFaults,
  versions: renderVersions,
  pids: renderPids,
};

// Sets a class again so its animation replays.
function replay(node, className) {
  node.className = "";
  void node.offsetWidth;
  node.className = className;
}

function setStatus(text, isError) {
  const node = byId("status");
  node.textContent = text;
  if (isError) replay(node, "status caption error");
  else node.className = "status caption";
}

// `still` skips the entrance animation, for content that only refreshes.
function showResult(nodes, still) {
  const box = byId("result");
  box.className = still ? "result still" : "result";
  box.replaceChildren(...nodes);
}

function drawConnection() {
  byId("conn").replaceChildren(...renderConnection(strings(), state.conn, state.settings.sim));
}

function setConnection(conn) {
  state.conn = conn;
  drawConnection();
}

// What the top bar says after a connection check.
function connectionFrom(data) {
  if (data.failed) return { ...newConnection(), state: "failed" };
  const state_ = data.vinMismatch ? "mismatch" : data.engineAnswers ? "ok" : "noEngine";
  const vin = data.vinEngine || data.vinGateway;
  return { state: state_, link: data.link, address: data.address, vin };
}

function setBusy(action) {
  state.busy = action !== null;
  state.busyAction = action;
  byId("progress").hidden = true;
  drawActions();
}

// A step of a slow read: the module scan first, then one step per module read.
function onProgress(step) {
  const count = (value) => (Number.isInteger(value) && value >= 0 ? value : 0);
  if (!state.busy || !step || (step.phase !== "scan" && step.phase !== "read")) return;
  const t = strings();
  const [done, total] = [count(step.done), count(step.total)];
  const scanning = step.phase === "scan";
  const label = scanning ? t.scanStep(count(step.found)) : t.readStep(done, total);
  byId("progress-label").textContent = label;
  const share = total ? Math.min(done / total, 1) : 0;
  byId("progress-bar").style.setProperty("--p", `${Math.round(share * 100)}%`);
  byId("progress").hidden = false;
}

// Shows how long a read has been running, so a slow car never looks like a hang.
function startClock(t) {
  const started = Date.now();
  setStatus(t.working, false);
  return setInterval(() => {
    const seconds = Math.round((Date.now() - started) / 1000);
    setStatus(`${t.working} ${t.seconds(seconds)}`, false);
  }, 1000);
}

// The connection view always shows its steps, also before and during a check.
function showConnection(still) {
  const t = strings();
  const actions = {
    next: { label: t.faults.run, run: () => selectView("faults") },
    retry: { label: t.check.retry, run: () => run("check", ACTIONS.check[0]) },
  };
  const view = {
    adapters: state.adapters, sim: state.settings.sim, check: state.results.check,
    busy: state.busy && state.busyAction === ACTIONS.check[0],
  };
  showResult(renderConnectionView(t.check, view, t, actions), still);
}

function showStored(view) {
  if (view === "check") return showConnection(false);
  const data = state.results[view];
  if (data === undefined) return;
  const t = strings();
  showResult(RENDERERS[view](t[view], data, t));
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
  if (!same && state.view === "check") showConnection(true);
}

// While the Connection view waits for the cable, look for the adapter again by itself.
function watchAdapters() {
  const waiting = state.view === "check" && !state.settings.sim && !state.adapters.length;
  if (waiting && !state.busy) loadAdapters();
}

// Keeps what a read returned, unless the settings changed while it ran.
function finishRun(view, action, generation, data, error) {
  const t = strings();
  if (generation !== state.generation) return;
  const isCheck = action.command === "check";
  if (isCheck) {
    setConnection(error ? { ...newConnection(), state: "failed" } : connectionFrom(data));
  }
  if (!error) state.results[view] = data;
  else if (isCheck) state.results[view] = null;
  drawTabs();
  if (state.view !== view) return;
  const problem = error || (isCheck && data.failed) || null;
  setStatus(problem ? `${t.failed}: ${problem}` : t.done, Boolean(problem));
  showStored(view);
}

// One conversation with the car at a time: no read while another read or a
// recording is running.
async function run(view, action) {
  if (state.busy || (state.rec.active && !action.offline)) return;
  const t = strings();
  const generation = state.generation;
  setBusy(action);
  delete state.results[view];
  showResult([]);
  if (action.command === "check") {
    showConnection(true);
    loadAdapters();
  }
  if (action.command === "check") setConnection({ ...newConnection(), state: "checking" });
  const clock = startClock(t);
  try {
    const data = await invoke(action.command, { request: request(), ...action.args() });
    finishRun(view, action, generation, data, null);
  } catch (error) {
    finishRun(view, action, generation, null, String(error));
  } finally {
    clearInterval(clock);
    setBusy(null);
    // also after a reply that was dropped, so the steps never stay on "Checking"
    if (action.command === "check" && state.view === "check") showConnection(true);
  }
}

function buildActions(box, view) {
  const buttons = ACTIONS[view].map((action) => {
    const button = el("button", `sd-btn sd-btn--${action.kind || "primary"}`);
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

// Buttons are rebuilt only when the view or language changes. A refresh updates them
// in place, so a click that is in progress is never lost.
function drawActions() {
  const box = byId("actions");
  const t = strings();
  const key = `${state.view}:${state.settings.lang}`;
  if (key !== actionsKey) {
    buildActions(box, state.view);
    actionsKey = key;
  }
  ACTIONS[state.view].forEach((action, index) => {
    const button = box.children[index];
    const busy = state.busy && state.busyAction === action;
    const label = button.children[button.children.length - 1];
    label.textContent = busy ? t.busy : action.label(t[state.view]);
    const blocked = action.disabled ? action.disabled() : state.rec.active;
    button.disabled = state.busy || blocked;
    button.setAttribute("aria-busy", String(busy));
    button.children[0].hidden = !busy;
  });
}

const TAB_ICONS = {
  check: "M9 3v5M15 3v5M6 8h12v4a6 6 0 0 1-12 0zM12 18v3",
  faults: "M12 4 2.5 20h19zM12 10v4M12 17h.01",
  versions: "M8 6h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2z"
    + "M9 2v4M15 2v4M9 18v4M15 18v4M2 9h4M2 15h4M18 9h4M18 15h4",
  pids: "M3 12h4l3-8 4 16 3-8h4",
  record: "M12 4a8 8 0 1 0 0 16a8 8 0 1 0 0-16M12 9a3 3 0 1 0 0 6a3 3 0 1 0 0-6",
  analysis: "M3 3v18h18M7 15l4-5 3 3 5-6",
  prefs: "M4 7h16M4 12h16M4 17h16M9 5v4M15 10v4M7 15v4",
};

// Active faults from the last read, shown beside the Faults tab.
function activeFaults() {
  const report = state.results.faults && state.results.faults.report;
  if (!report || !Array.isArray(report.modules)) return 0;
  const active = (module) => module.faults.filter((fault) => fault.kind === "active").length;
  return report.modules.reduce((sum, module) => sum + active(module), 0);
}

// Analysis has nothing to show before the first recording, so it is dimmed, not hidden.
function tabDisabled(view) {
  return view === "analysis" && !state.recordings.length;
}

// The tab buttons are built once: each holds an icon, a name and a fault count.
function buildTabs() {
  const buttons = VIEWS.map((view) => {
    const button = el("button", "sd-nav__item");
    button.type = "button";
    const icon = svg("svg", { viewBox: "0 0 24 24", "aria-hidden": "true" });
    icon.append(svg("path", { d: TAB_ICONS[view] }));
    const count = el("span", "sd-nav__count");
    count.hidden = true;
    button.append(icon, el("span"), count);
    button.addEventListener("click", () => {
      if (!tabDisabled(view)) selectView(view);
    });
    return button;
  });
  byId("tabs").replaceChildren(...buttons);
}

// Updates the tabs in place, so a click that is in progress is never lost.
function drawTabs() {
  const t = strings();
  const box = byId("tabs");
  if (box.children.length !== VIEWS.length) buildTabs();
  const faults = activeFaults();
  VIEWS.forEach((view, index) => {
    const [, name, count] = box.children[index].children;
    name.textContent = t.tabs[view];
    count.hidden = view !== "faults" || !faults;
    count.textContent = String(faults);
    const flags = { "aria-current": view === state.view ? "page" : null,
      "aria-disabled": tabDisabled(view) ? "true" : null };
    for (const [key, value] of Object.entries(flags)) {
      if (value) box.children[index].setAttribute(key, value);
      else box.children[index].removeAttribute(key);
    }
  });
}

// A mistyped address is not saved, so leaving Settings with one would hide that.
function ipBlocksLeaving(view) {
  const input = byId("set-ip");
  if (state.view !== "prefs" || view === "prefs" || validIp(input.value.trim())) return false;
  drawIpHint(true);
  replay(input, "sd-input shake");
  return true;
}

function selectView(view) {
  if (ipBlocksLeaving(view)) return;
  state.view = view;
  state.recordShown = false;
  showResult([]);
  const reads = !["record", "analysis", "prefs"].includes(view);
  const waiting = state.rec.active && reads;
  setStatus(waiting ? strings().whileRecording : "", false);
  draw();
  if (view === "record") drawRecording();
  else showStored(view);
  if (view === "analysis") loadRecordings();
  if (view === "check") loadAdapters();
}

// The file picker of the analysis view. Names come from the core and are set as text.
function drawRecordings() {
  const t = strings().analysis;
  const names = state.recordings;
  if (!names.includes(state.recording)) state.recording = names[0] || "";
  byId("pick").hidden = state.view !== "analysis" || !names.length;
  byId("label-pick").textContent = t.pick;
  const options = names.map((name) => {
    const option = el("option", "", name);
    option.value = name;
    return option;
  });
  const select = byId("set-recording");
  select.replaceChildren(...options);
  select.value = state.recording;
  if (state.view === "analysis" && !names.length && !state.busy) setStatus(t.none, false);
  drawTabs();
  drawActions();
}

async function loadRecordings() {
  try {
    const names = await invoke("list_recordings", {});
    state.recordings = Array.isArray(names) ? names.filter((n) => typeof n === "string") : [];
  } catch {
    state.recordings = [];
  }
  drawRecordings();
}

function drawRecording() {
  if (state.view !== "record") return;
  const t = strings();
  showResult(renderRecord(t.record, state.rec, t, RECORD_HZ), state.recordShown);
  state.recordShown = true;
  drawActions();
}

async function startRecording() {
  if (state.busy || state.rec.active) return;
  state.rec = { ...newRecording(), active: true };
  drawRecording();
  try {
    await invoke("start_recording", { request: request(), hz: RECORD_HZ });
  } catch (error) {
    onRecordEvent({ kind: "failed", message: String(error) });
  }
}

// The core notices a stop between steps, so show at once that it was heard.
function stopRecording() {
  state.rec.stopping = true;
  drawRecording();
  invoke("stop_recording", {}).catch(() => {});
}

function onRecordEvent(event) {
  const rec = state.rec;
  for (const field of RECORD_FIELDS) {
    if (Object.hasOwn(event, field)) rec[field] = event[field];
  }
  if (RECORD_ENDINGS.includes(event.kind)) {
    rec.active = false;
    rec.stopping = false;
    rec.last = event.kind;
    loadRecordings();
  }
  if (event.kind === "connected" || event.kind === "status") rec.offline = false;
  if (event.kind === "no_connection") rec.offline = true;
  drawRecording();
}

function listenForRecording() {
  const events = window.__TAURI__ && window.__TAURI__.event;
  if (!events) return;
  events.listen("record", (message) => onRecordEvent(message.payload));
  events.listen("progress", (message) => onProgress(message.payload));
  invoke("is_recording", {}).then((active) => {
    state.rec.active = active === true;
    drawRecording();
  });
}

function drawIpHint(isError) {
  const t = strings();
  const hint = byId("ip-hint");
  hint.textContent = isError ? t.ipBad : t.ipHint;
  hint.className = isError ? "sd-field__hint error" : "sd-field__hint";
  byId("set-ip").setAttribute("aria-invalid", String(isError));
}

function draw() {
  const t = strings();
  document.documentElement.lang = state.settings.lang;
  for (const [id, key] of SEGMENTS) {
    for (const button of byId(id).querySelectorAll("button")) {
      button.setAttribute("aria-pressed", String(button.dataset.value === state.settings[key]));
    }
  }
  const labels = {
    footer: t.footer, "label-sim": t.sim,
    "label-hide": t.hide, "label-lang": t.lang, "label-ip": t.ip,
    "view-title": t[state.view].title, "view-text": t[state.view].text, "label-theme": t.theme,
    "theme-system": t.themes.system, "theme-light": t.themes.light, "theme-dark": t.themes.dark,
  };
  for (const [id, text] of Object.entries(labels)) byId(id).textContent = text;
  byId("prefs").hidden = state.view !== "prefs";
  byId("set-ip").placeholder = t.ipAuto;
  drawConnection();
  drawRecordings();
  byId("tabs").setAttribute("aria-label", "Sonda");
  drawIpHint(!validIp(String(byId("set-ip").value || "").trim()));
  drawTabs();
  drawActions();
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
  selectView(state.view);
}

function bindIp() {
  const input = byId("set-ip");
  input.value = state.settings.ip;
  input.addEventListener("input", () => drawIpHint(!validIp(input.value.trim())));
  input.addEventListener("change", () => {
    const value = input.value.trim();
    if (!validIp(value)) {
      drawIpHint(true);
      replay(input, "sd-input shake");
      return;
    }
    input.value = value;
    changeSetting("ip", value);
  });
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
  for (const button of byId("set-theme").querySelectorAll("button")) {
    button.addEventListener("click", () => {
      const theme = button.dataset.value;
      if (!THEMES.includes(theme)) return;
      state.settings.theme = theme;
      saveSettings();
      if (window.setTheme) window.setTheme(theme);
      draw();
    });
  }
  byId("set-recording").addEventListener("change", () => {
    state.recording = byId("set-recording").value;
    drawActions();
  });
  bindIp();
  for (const id of ["settings", "prefs"]) {
    byId(id).addEventListener("submit", (event) => event.preventDefault());
  }
}

bindSettings();
draw();
showStored(state.view);
loadRecordings();
loadAdapters();
setInterval(watchAdapters, 3000);
listenForRecording();
