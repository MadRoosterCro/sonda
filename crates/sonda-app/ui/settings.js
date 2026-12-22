// What a setting may be. Kept apart from the window logic so it can be tested alone.

const THEMES = ["system", "light", "dark"];
// Rows per second a recording may ask for. The core accepts 0.1 to 50.
const RATES = [1, 5, 10];
const DEFAULT_RATE = 5;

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

// Whether an analysis reply was made with the car figures the settings hold now.
function analysisFits(reply, settings) {
  const power = reply && reply.power;
  if (!power) return settings.massKg === null;
  const asked = (value) => (value === undefined ? null : value);
  return asked(power.mass_kg) === settings.massKg && asked(power.rated_kw) === settings.ratedKw;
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

// Stored settings are untrusted input: only known keys with the right type survive.
function cleanSettings(raw) {
  const settings = { sim: false, hideVin: false, lang: "en", ip: "", theme: "system" };
  settings.hz = DEFAULT_RATE;
  settings.massKg = null;
  settings.ratedKw = null;
  if (!raw || typeof raw !== "object") return settings;
  if (typeof raw.sim === "boolean") settings.sim = raw.sim;
  if (typeof raw.hideVin === "boolean") settings.hideVin = raw.hideVin;
  if (typeof raw.lang === "string" && Object.hasOwn(STRINGS, raw.lang)) settings.lang = raw.lang;
  if (typeof raw.ip === "string" && validIp(raw.ip)) settings.ip = raw.ip;
  if (THEMES.includes(raw.theme)) settings.theme = raw.theme;
  if (RATES.includes(raw.hz)) settings.hz = raw.hz;
  for (const [key, [low, high]] of Object.entries(AMOUNTS)) {
    if (typeof raw[key] === "number" && raw[key] >= low && raw[key] <= high) {
      settings[key] = raw[key];
    }
  }
  return settings;
}
