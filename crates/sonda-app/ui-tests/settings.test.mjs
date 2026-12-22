import assert from "node:assert/strict";
import { test } from "node:test";

import { loadUi } from "./load.mjs";

const ui = loadUi(["strings.js", "settings.js"]);
const [tidyIp, validIp, cleanSettings] = ["tidyIp", "validIp", "cleanSettings"].map(ui);
const plain = (value) => JSON.parse(JSON.stringify(value));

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
    sim: false, hideVin: true, lang: "hr", ip: "10.0.0.1", theme: "dark", hz: 5,
  });
});

test("stored settings that make no sense fall back to the defaults", () => {
  const defaults = { sim: false, hideVin: false, lang: "en", ip: "", theme: "system", hz: 5 };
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
