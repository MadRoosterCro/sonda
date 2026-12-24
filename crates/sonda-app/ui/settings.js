// What a setting may be. Kept apart from the window logic so it can be tested alone.

const THEMES = ["system", "light", "dark"];
// Rows per second a recording may ask for. The core accepts 0.1 to 50.
const RATES = [1, 5, 10];
const DEFAULT_RATE = 5;

// Live values are shown as a table or as a chart; the table is the usual one.
const LIVE_VIEWS = ["table", "chart"];
// The stretches of time the live chart can show, in seconds, and the usual one.
const LIVE_WINDOWS = [30, 120, 600];
const LIVE_WINDOW = 120;

// The panels of the analysis chart in their fixed order, as the core names them, how
// many can be shown at once, and the first ones, which are shown until chosen otherwise.
const PANEL_IDS = ["power", "boost", "torque", "rpm", "rail", "positions", "air", "speed"];
const PANEL_MAX = 4;

// The first choice before the power estimate became a panel. Every save wrote it
// down, so it is read as no choice, not as one the user made.
const PANELS_BEFORE = ["boost", "torque", "rail", "rpm"];

// A stored choice of panels made safe: known ones, once each, in the fixed order,
// and never none.
function panelsOf(value) {
  const known = Array.isArray(value) ? PANEL_IDS.filter((id) => value.includes(id)) : [];
  const former = known.length === PANELS_BEFORE.length
    && PANELS_BEFORE.every((id) => known.includes(id));
  return (known.length && !former ? known : PANEL_IDS).slice(0, PANEL_MAX);
}

function liveViewOf(value) {
  return LIVE_VIEWS.includes(value) ? value : LIVE_VIEWS[0];
}

function liveWindowOf(value) {
  return LIVE_WINDOWS.includes(value) ? value : LIVE_WINDOW;
}

// What the user says about the car, for the power estimate. The core has the same
// limits and drops anything outside them.
const AMOUNTS = { massKg: [500, 5000], ratedKw: [20, 1000] };

// A typed amount: null when left empty, NaN when it is not a number within the limits.
function readAmount(text, [low, high]) {
  const tidy = String(text || "").replace(/\s+/g, "").replace(/,/g, ".");
  if (tidy === "") return null;
  const value = /^\d+(\.\d+)?$/.test(tidy) ? Number(tidy) : NaN;
  return value >= low && value <= high ? value : NaN;
}

// How long a car's type code may be in a stored record.
const CAR_CODE_LENGTH = 8;

// A car's type code as a record keeps it, or null: two cars may share a name.
function carCode(raw) {
  return typeof raw === "string" ? raw.slice(0, CAR_CODE_LENGTH) : null;
}

// The recognised car that figures in settings came from: its name and type code,
// which figures were filled in from it, and which the user emptied again and wants
// left empty.
function cleanCar(raw) {
  if (!raw || typeof raw !== "object" || typeof raw.name !== "string") return null;
  const known = (list) => Object.keys(AMOUNTS).filter((key) => list.includes(key));
  const keys = (list) => (Array.isArray(list) ? known(list) : []);
  const [filled, declined] = [keys(raw.filled), keys(raw.declined)];
  return { name: raw.name.slice(0, 80), code: carCode(raw.code), filled, declined };
}

// What a finished check does to the car figures. Figures filled in from another car
// are taken out, then the recognised car fills what is empty and was not declined.
// Gives the settings to change and the keys whose value changed.
function applyCar(car, settings) {
  const known = car && typeof car === "object" && typeof car.name === "string" ? car : null;
  const before = settings.car;
  const code = known ? carCode(known.code) : null;
  // a record from before type codes were kept is the same car by its name
  const coded = before && (before.code === null || before.code === code);
  const same = before && known && before.name === known.name && coded;
  const patch = {};
  if (before && !same) for (const key of before.filled) patch[key] = null;
  const record = known ? { name: known.name, code, filled: [], declined: [] } : null;
  if (same) Object.assign(record, { filled: [...before.filled], declined: [...before.declined] });
  for (const [key, [low, high]] of Object.entries(AMOUNTS)) {
    const value = known ? known[key] : null;
    const sound = typeof value === "number" && value >= low && value <= high;
    const empty = (key in patch ? patch[key] : settings[key]) === null;
    if (!sound || !empty || record.declined.includes(key)) continue;
    patch[key] = value;
    record.filled.push(key);
  }
  const changed = Object.keys(patch).filter((key) => patch[key] !== settings[key]);
  return { patch: { ...patch, car: record }, changed };
}

// The car record after the user typed a figure: it is no longer the car's, and
// emptying it means the car's own figure is not wanted.
function carAfterTyping(record, key, value) {
  if (!record) return null;
  const without = (list) => list.filter((name) => name !== key);
  const declined = value === null ? [...without(record.declined), key] : without(record.declined);
  return { name: record.name, code: record.code, filled: without(record.filled), declined };
}

// Typed addresses are forgiven spaces and a comma for a dot.
function tidyIp(text) {
  return String(text || "").replace(/\s+/g, "").replace(/,/g, ".");
}

function validIp(text) {
  if (text === "") return true;
  const parts = text.split(".");
  // No leading zeros: the core refuses them, and some tools read them as octal.
  const octet = (p) => /^\d{1,3}$/.test(p) && String(Number(p)) === p && Number(p) <= 255;
  return parts.length === 4 && parts.every(octet);
}

// What the car is reached through: the ENET cable, or an OBD adapter behind a
// serial device.
const VIAS = ["cable", "adapter"];
// A path is a few dozen characters; a longer one is not a device's.
const DEVICE_PATH_MAX = 260;

function viaOf(raw) {
  return VIAS.includes(raw) ? raw : VIAS[0];
}

function devicePathOf(raw) {
  const path = typeof raw === "string" ? raw.trim() : "";
  return path.length <= DEVICE_PATH_MAX ? path : "";
}

// Stored settings are untrusted input: only known keys with the right type survive.
function cleanSettings(raw) {
  const settings = { sim: false, hideVin: false, lang: "en", ip: "", theme: "system" };
  settings.hz = DEFAULT_RATE;
  settings.dense = false;
  settings.massKg = null;
  settings.ratedKw = null;
  settings.car = null;
  settings.faultFilter = "all";
  settings.liveView = liveViewOf(null);
  settings.liveWindow = liveWindowOf(null);
  settings.panels = panelsOf(null);
  settings.via = viaOf(null);
  settings.adapterDevice = "";
  if (!raw || typeof raw !== "object") return settings;
  settings.via = viaOf(raw.via);
  settings.adapterDevice = devicePathOf(raw.adapterDevice);
  if (typeof raw.sim === "boolean") settings.sim = raw.sim;
  if (typeof raw.hideVin === "boolean") settings.hideVin = raw.hideVin;
  if (typeof raw.lang === "string" && Object.hasOwn(STRINGS, raw.lang)) settings.lang = raw.lang;
  if (typeof raw.ip === "string" && validIp(raw.ip)) settings.ip = raw.ip;
  if (THEMES.includes(raw.theme)) settings.theme = raw.theme;
  if (RATES.includes(raw.hz)) settings.hz = raw.hz;
  if (typeof raw.dense === "boolean") settings.dense = raw.dense;
  for (const [key, [low, high]] of Object.entries(AMOUNTS)) {
    if (typeof raw[key] === "number" && raw[key] >= low && raw[key] <= high) {
      settings[key] = raw[key];
    }
  }
  settings.car = cleanCar(raw.car);
  if (raw.faultFilter === "active") settings.faultFilter = raw.faultFilter;
  settings.liveView = liveViewOf(raw.liveView);
  settings.liveWindow = liveWindowOf(raw.liveWindow);
  settings.panels = panelsOf(raw.panels);
  return settings;
}
