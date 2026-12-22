// What a setting may be. Kept apart from the window logic so it can be tested alone.

const THEMES = ["system", "light", "dark"];
// Rows per second a recording may ask for. The core accepts 0.1 to 50.
const RATES = [1, 5, 10];
const DEFAULT_RATE = 5;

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
  if (!raw || typeof raw !== "object") return settings;
  if (typeof raw.sim === "boolean") settings.sim = raw.sim;
  if (typeof raw.hideVin === "boolean") settings.hideVin = raw.hideVin;
  if (typeof raw.lang === "string" && Object.hasOwn(STRINGS, raw.lang)) settings.lang = raw.lang;
  if (typeof raw.ip === "string" && validIp(raw.ip)) settings.ip = raw.ip;
  if (THEMES.includes(raw.theme)) settings.theme = raw.theme;
  if (RATES.includes(raw.hz)) settings.hz = raw.hz;
  return settings;
}
