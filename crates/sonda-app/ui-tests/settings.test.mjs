import assert from "node:assert/strict";
import { test } from "node:test";

import { loadUi } from "./load.mjs";

const ui = loadUi(["strings.js", "settings.js"]);
const [tidyIp, validIp, cleanSettings] = ["tidyIp", "validIp", "cleanSettings"].map(ui);
const plain = (value) => JSON.parse(JSON.stringify(value));

const NO_CAR = { massKg: null, ratedKw: null };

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
    sim: false, hideVin: true, lang: "hr", ip: "10.0.0.1", theme: "dark", hz: 5, ...NO_CAR,
  });
});

test("stored settings that make no sense fall back to the defaults", () => {
  const base = { sim: false, hideVin: false, lang: "en", ip: "", theme: "system", hz: 5 };
  const defaults = { ...base, ...NO_CAR };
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

test("an analysis counts only for the car figures it was made with", () => {
  const fits = ui("analysisFits");
  const power = { best_kw: 90, mass_kg: 1720, rated_kw: 140 };
  assert.ok(fits({ power }, { massKg: 1720, ratedKw: 140 }));
  assert.ok(!fits({ power }, { massKg: 2100, ratedKw: 140 }));
  assert.ok(!fits({ power }, { massKg: 1720, ratedKw: null }));
  assert.ok(!fits({ power }, { massKg: null, ratedKw: null }));
  assert.ok(fits({ power: null }, { massKg: null, ratedKw: 140 }));
  assert.ok(!fits({ power: null }, { massKg: 1720, ratedKw: null }));
  const bare = { best_kw: null, missing: "slow" };
  assert.ok(!fits({ power: bare }, { massKg: 1720, ratedKw: null }));
});
