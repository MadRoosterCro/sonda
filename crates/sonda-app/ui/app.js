// Window logic: settings, navigation, calling the core and showing what it returns.

const VIEWS = ["check", "faults", "versions", "pids", "record"];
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
  const settings = { sim: false, hideVin: false, lang: "en", ip: "" };
  if (!raw || typeof raw !== "object") return settings;
  if (typeof raw.sim === "boolean") settings.sim = raw.sim;
  if (typeof raw.hideVin === "boolean") settings.hideVin = raw.hideVin;
  if (typeof raw.lang === "string" && Object.hasOwn(STRINGS, raw.lang)) settings.lang = raw.lang;
  if (typeof raw.ip === "string" && validIp(raw.ip)) settings.ip = raw.ip;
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

const RENDERERS = {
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
  const state_ = data.vinMismatch ? "mismatch" : data.engineAnswers ? "ok" : "noEngine";
  const vin = data.vinEngine || data.vinGateway;
  return { state: state_, link: data.link, address: data.address, vin };
}

function setBusy(action) {
  state.busy = action !== null;
  state.busyAction = action;
  drawActions();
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

function showStored(view) {
  const data = state.results[view];
  if (data === undefined) return;
  const t = strings();
  showResult(data === null ? [renderAdvice(t.check)] : RENDERERS[view](t[view], data, t));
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
  if (state.view !== view) return;
  setStatus(error ? `${t.failed}: ${error}` : t.done, Boolean(error));
  showStored(view);
}

// One conversation with the car at a time: no read while another read or a
// recording is running.
async function run(view, action) {
  if (state.busy || state.rec.active) return;
  const t = strings();
  const generation = state.generation;
  setBusy(action);
  delete state.results[view];
  showResult([]);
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
  }
}

function buildActions(box, view) {
  const buttons = ACTIONS[view].map((action) => {
    const button = el("button", `sd-btn sd-btn--${action.kind || "primary"}`);
    button.type = "button";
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
  });
}

function drawTabs() {
  const t = strings();
  const buttons = VIEWS.map((view) => {
    const button = el("button", "", t.tabs[view]);
    button.type = "button";
    if (view === state.view) button.setAttribute("aria-current", "page");
    button.addEventListener("click", () => selectView(view));
    return button;
  });
  byId("tabs").replaceChildren(...buttons);
}

function selectView(view) {
  state.view = view;
  state.recordShown = false;
  showResult([]);
  const waiting = state.rec.active && view !== "record";
  setStatus(waiting ? strings().whileRecording : "", false);
  draw();
  if (view === "record") drawRecording();
  else showStored(view);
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
  }
  if (event.kind === "connected" || event.kind === "status") rec.offline = false;
  if (event.kind === "no_connection") rec.offline = true;
  drawRecording();
}

function listenForRecording() {
  const events = window.__TAURI__ && window.__TAURI__.event;
  if (!events) return;
  events.listen("record", (message) => onRecordEvent(message.payload));
  invoke("is_recording", {}).then((active) => {
    state.rec.active = active === true;
    drawRecording();
  });
}

function drawIpHint(isError) {
  const t = strings();
  const hint = byId("ip-hint");
  hint.textContent = isError ? t.ipBad : t.ipHint;
  hint.className = isError ? "error" : "";
  byId("set-ip").setAttribute("aria-invalid", String(isError));
}

function draw() {
  const t = strings();
  document.documentElement.lang = state.settings.lang;
  const labels = {
    tagline: t.tagline, footer: t.footer, "label-settings": t.settings, "label-sim": t.sim,
    "label-hide": t.hide, "label-lang": t.lang, "label-advanced": t.advanced, "label-ip": t.ip,
    "view-title": t[state.view].title, "view-text": t[state.view].text,
  };
  for (const [id, text] of Object.entries(labels)) byId(id).textContent = text;
  drawConnection();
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
  selectView(state.view);
}

function bindIp() {
  const input = byId("set-ip");
  input.value = state.settings.ip;
  input.addEventListener("change", () => {
    const value = input.value.trim();
    if (!validIp(value)) {
      drawIpHint(true);
      replay(input, "shake");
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
  const lang = byId("set-lang");
  lang.value = state.settings.lang;
  lang.addEventListener("change", () => {
    if (Object.hasOwn(STRINGS, lang.value)) changeSetting("lang", lang.value);
  });
  bindIp();
  byId("settings").addEventListener("submit", (event) => event.preventDefault());
}

bindSettings();
draw();
listenForRecording();
