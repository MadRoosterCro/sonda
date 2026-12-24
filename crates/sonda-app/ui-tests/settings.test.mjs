import assert from "node:assert/strict";
import { test } from "node:test";

import { loadUi } from "./load.mjs";

const ui = loadUi(["strings.js", "settings.js"]);
const [tidyIp, validIp, cleanSettings] = ["tidyIp", "validIp", "cleanSettings"].map(ui);
const plain = (value) => JSON.parse(JSON.stringify(value));

const NO_CAR = { massKg: null, ratedKw: null, car: null };
const FIRST_PANELS = ["power", "boost", "torque", "rpm"];

test("an address is four plain numbers up to 255, or empty for automatic", () => {
  assert.equal(validIp(""), true);
  assert.equal(validIp("169.254.10.20"), true);
  assert.equal(validIp("169.254.10"), false);
  assert.equal(validIp("169.254.10.256"), false);
  assert.equal(validIp("169.254.10.20.1"), false);
  // the core refuses leading zeros, and some tools read them as octal
  assert.equal(validIp("169.254.010.20"), false);
  assert.equal(validIp("169.254.10.2a"), false);
});

test("a typed address is forgiven spaces and a comma for a dot", () => {
  assert.equal(tidyIp(" 169,254. 10.20 "), "169.254.10.20");
  assert.equal(validIp(tidyIp(" 169,254. 10.20 ")), true);
});

test("stored settings keep only known keys of the right kind", () => {
  const stored = { sim: "yes", hideVin: true, lang: "hr", ip: "10.0.0.1", theme: "dark", x: 1 };
  assert.deepEqual(plain(cleanSettings(stored)), {
    sim: false, hideVin: true, lang: "hr", ip: "10.0.0.1", theme: "dark", hz: 5, dense: false,
    ...NO_CAR, faultFilter: "all", liveView: "table", liveWindow: 120,
    panels: FIRST_PANELS, via: "cable", adapterDevice: "",
  });
  assert.equal(cleanSettings({ faultFilter: "active" }).faultFilter, "active");
  assert.equal(cleanSettings({ faultFilter: "odd" }).faultFilter, "all");
});

test("stored settings that make no sense fall back to the defaults", () => {
  const base = { sim: false, hideVin: false, lang: "en", ip: "", theme: "system", hz: 5 };
  base.dense = false;
  base.panels = FIRST_PANELS;
  Object.assign(base, { via: "cable", adapterDevice: "" });
  const defaults = { ...base, ...NO_CAR, faultFilter: "all", liveView: "table", liveWindow: 120 };
  assert.deepEqual(plain(cleanSettings(null)), defaults);
  assert.deepEqual(plain(cleanSettings("text")), defaults);
  const odd = { lang: "toString", ip: "999.1.1.1", theme: "pink" };
  assert.deepEqual(plain(cleanSettings(odd)), defaults);
  assert.equal(cleanSettings({ lang: "de" }).lang, "en");
});

test("the recording rate is one of the offered ones, or the default", () => {
  assert.equal(cleanSettings({ hz: 10 }).hz, 10);
  assert.equal(cleanSettings({ hz: 1 }).hz, 1);
  for (const hz of [0, 7, 1000, -5, "10", null, NaN]) {
    assert.equal(cleanSettings({ hz }).hz, 5);
  }
});

test("a typed amount is empty, a number within its limits, or refused", () => {
  const read = ui("readAmount");
  const mass = ui("AMOUNTS").massKg;
  assert.equal(read("", mass), null);
  assert.equal(read("  ", mass), null);
  assert.equal(read("1 720", mass), 1720);
  assert.equal(read("1720,5", mass), 1720.5);
  assert.equal(read("500", mass), 500);
  assert.equal(read("5000", mass), 5000);
  for (const bad of ["499", "5001", "abc", "1e3", "-900", "17.2.0", "0x700"]) {
    assert.ok(Number.isNaN(read(bad, mass)), bad);
  }
});

test("stored car figures survive only as numbers within their limits", () => {
  const clean = ui("cleanSettings");
  assert.equal(clean({}).massKg, null);
  assert.equal(clean({}).ratedKw, null);
  assert.equal(clean({ massKg: 1720, ratedKw: 140 }).massKg, 1720);
  assert.equal(clean({ massKg: 1720, ratedKw: 140 }).ratedKw, 140);
  assert.equal(clean({ massKg: "1720" }).massKg, null);
  assert.equal(clean({ massKg: 100 }).massKg, null);
  assert.equal(clean({ ratedKw: 5000 }).ratedKw, null);
  assert.equal(clean({ massKg: NaN }).massKg, null);
});

const CAR = { name: "Some car", ratedKw: 140, massKg: 1600 };
const applied = (car, settings) => {
  const { patch, changed } = plain(ui("applyCar")(car, settings));
  return { settings: { ...settings, ...patch }, changed };
};

test("a recognised car fills only what the user left empty, and only sound figures", () => {
  const empty = { massKg: null, ratedKw: null, car: null };
  const first = applied(CAR, empty);
  assert.deepEqual(first.changed, ["massKg", "ratedKw"]);
  assert.equal(first.settings.massKg, 1600);
  const record = { name: "Some car", code: null, filled: ["massKg", "ratedKw"], declined: [] };
  assert.deepEqual(first.settings.car, record);
  const typed = applied(CAR, { massKg: 1720, ratedKw: null, car: null });
  assert.deepEqual(typed.changed, ["ratedKw"]);
  assert.equal(typed.settings.massKg, 1720);
  const odd = applied({ name: "Odd", ratedKw: "140", massKg: 99999 }, empty);
  assert.deepEqual(odd.changed, []);
  assert.equal(odd.settings.ratedKw, null);
  // the same car again changes nothing
  assert.deepEqual(applied(CAR, first.settings).changed, []);
  assert.deepEqual(applied(CAR, first.settings).settings, first.settings);
});

test("figures filled in from one car do not stay for another", () => {
  const empty = { massKg: null, ratedKw: null, car: null };
  const first = applied(CAR, empty).settings;
  const other = applied({ name: "Other car", ratedKw: 100, massKg: null }, first);
  assert.equal(other.settings.ratedKw, 100);
  assert.equal(other.settings.massKg, null);
  assert.deepEqual(other.changed, ["massKg", "ratedKw"]);
  const unknown = applied(null, first);
  assert.deepEqual([unknown.settings.massKg, unknown.settings.ratedKw], [null, null]);
  assert.equal(unknown.settings.car, null);
  // what the user typed stays whatever car comes next
  const mine = { ...first, massKg: 1720, car: ui("carAfterTyping")(first.car, "massKg", 1720) };
  const next = applied(null, plain(mine));
  assert.deepEqual([next.settings.massKg, next.settings.ratedKw], [1720, null]);
});

test("a car record from before type codes were kept is the same car by its name", () => {
  const old = { name: "Some car", code: null, filled: ["ratedKw"], declined: ["massKg"] };
  const again = applied({ ...CAR, code: "1A1A" }, { massKg: null, ratedKw: 140, car: old });
  assert.equal(again.settings.massKg, null);
  assert.deepEqual(again.settings.car, { ...old, code: "1A1A" });
});

test("two cars of one name are told apart by their type code", () => {
  const empty = { massKg: null, ratedKw: null, car: null };
  const first = applied({ ...CAR, code: "1A1A" }, empty).settings;
  assert.equal(first.car.code, "1A1A");
  const other = applied({ ...CAR, code: "2B2B", massKg: 1765 }, first);
  assert.equal(other.settings.massKg, 1765);
  assert.equal(other.settings.car.code, "2B2B");
  // the same code again changes nothing
  assert.deepEqual(applied({ ...CAR, code: "2B2B", massKg: 1765 }, other.settings).changed, []);
  const kept = plain(ui("cleanSettings")({ car: { ...first.car, code: "x".repeat(20) } }).car);
  assert.equal(kept.code.length, 8);
  assert.equal(plain(ui("carAfterTyping")(first.car, "massKg", 1700)).code, "1A1A");
});

test("a figure the user emptied is not filled in again for the same car", () => {
  const empty = { massKg: null, ratedKw: null, car: null };
  const first = applied(CAR, empty).settings;
  const car = plain(ui("carAfterTyping")(first.car, "ratedKw", null));
  const declined = ["ratedKw"];
  assert.deepEqual(car, { name: "Some car", code: null, filled: ["massKg"], declined });
  const again = applied(CAR, { ...first, ratedKw: null, car });
  assert.deepEqual(again.changed, []);
  assert.equal(again.settings.ratedKw, null);
  // typing a figure after all takes the refusal back
  const back = plain(ui("carAfterTyping")(car, "ratedKw", 150));
  assert.deepEqual(back.declined, []);
  assert.equal(ui("carAfterTyping")(null, "ratedKw", 150), null);
});

test("a stored car record keeps only a name and known keys", () => {
  const clean = (car) => plain(ui("cleanSettings")({ car }).car);
  const kept = clean({ name: "Some car", filled: ["massKg", "x"], declined: "ratedKw", y: 1 });
  assert.deepEqual(kept, { name: "Some car", code: null, filled: ["massKg"], declined: [] });
  assert.equal(clean({ filled: ["massKg"] }), null);
  assert.equal(clean("car"), null);
  assert.equal(clean({ name: "n".repeat(200), filled: [], declined: [] }).name.length, 80);
});

test("the dense recording setting is kept only as a plain yes or no", () => {
  assert.equal(cleanSettings({ dense: true }).dense, true);
  assert.equal(cleanSettings({ dense: false }).dense, false);
  for (const odd of ["true", 1, null, {}]) assert.equal(cleanSettings({ dense: odd }).dense, false);
});

test("the live view and its window are kept only when they are known ones", () => {
  const clean = ui("cleanSettings");
  assert.equal(clean({}).liveView, "table");
  assert.equal(clean({}).liveWindow, 120);
  assert.equal(clean({ liveView: "chart", liveWindow: 600 }).liveView, "chart");
  assert.equal(clean({ liveView: "chart", liveWindow: 600 }).liveWindow, 600);
  assert.equal(clean({ liveView: "pie", liveWindow: 45 }).liveView, "table");
  assert.equal(clean({ liveView: "pie", liveWindow: 45 }).liveWindow, 120);
  assert.equal(clean(null).liveWindow, 120);
});

test("a stored choice of panels keeps known ones, once, in the fixed order, four at most", () => {
  assert.deepEqual(plain(ui("panelsOf")(null)), FIRST_PANELS);
  assert.deepEqual(plain(ui("panelsOf")("boost")), FIRST_PANELS);
  assert.deepEqual(plain(ui("panelsOf")(["speed", "x", "boost", "boost"])), ["boost", "speed"]);
  // a choice of none would leave the chart with nothing to turn on from
  assert.deepEqual(plain(ui("panelsOf")([])), FIRST_PANELS);
  assert.deepEqual(plain(ui("panelsOf")(["x"])), FIRST_PANELS);
  // the first choice of before was written by every save and is nobody's choice
  assert.deepEqual(plain(ui("panelsOf")(["rpm", "rail", "torque", "boost"])), FIRST_PANELS);
  assert.deepEqual(plain(ui("panelsOf")(["rail", "torque", "boost"])), ["boost", "torque", "rail"]);
  const wider = ["boost", "torque", "rail", "rpm", "speed"];
  assert.deepEqual(plain(ui("panelsOf")(wider)), ["boost", "torque", "rpm", "rail"]);
  const all = ["speed", "air", "positions", "rpm", "rail"];
  assert.deepEqual(plain(ui("panelsOf")(all)), ["rpm", "rail", "positions", "air"]);
  assert.deepEqual(plain(ui("cleanSettings")({ panels: ["air"] }).panels), ["air"]);
});

test("the way to the car is the cable unless the adapter was chosen", () => {
  const clean = (raw) => cleanSettings(raw);
  assert.equal(clean({}).via, "cable");
  assert.equal(clean({ via: "adapter" }).via, "adapter");
  assert.equal(clean({ via: "wifi" }).via, "cable");
  assert.equal(clean({ adapterDevice: " /dev/cu.OBDII " }).adapterDevice, "/dev/cu.OBDII");
  // what is not a path of a sane length is not kept
  assert.equal(clean({ adapterDevice: 7 }).adapterDevice, "");
  assert.equal(clean({ adapterDevice: "x".repeat(261) }).adapterDevice, "");
});
