import assert from "node:assert/strict";
import { test } from "node:test";

import { loadUi } from "./load.mjs";

const ui = loadUi(["strings.js", "settings.js", "render.js", "trace.js"]);
const plain = (value) => JSON.parse(JSON.stringify(value));

test("numbers follow the chosen language and keep one decimal", () => {
  const formatNumber = ui("formatNumber");
  assert.equal(formatNumber(185.24, "hr"), "185,2");
  assert.equal(formatNumber(185.24, "en"), "185.2");
  assert.equal(formatNumber(12345, "en"), "12,345");
  assert.equal(formatNumber(12345, "hr"), "12.345");
});

test("a value that is not a number is a dash, never a made-up figure", () => {
  const formatNumber = ui("formatNumber");
  for (const value of [null, undefined, NaN, Infinity, "12"]) {
    assert.equal(formatNumber(value, "en"), "\u2014");
  }
});

const trace = {
  t: [0, 1, 2, 3, 4, 5],
  actual: [100, 150, 160, null, 300, 250],
  setpoint: [100, 250, 250, 250, null, 250],
  gaps: [{ from: 1, to: 4, percent: -40 }],
};

test("the fill of a deviation exists only inside it and where both values do", () => {
  const [upper, lower] = plain(ui("gapEdges")(trace));
  assert.deepEqual(upper, [null, 250, 250, null, null, null]);
  assert.deepEqual(lower, [null, 150, 160, null, null, null]);
});

test("the fill takes the higher value as its upper edge whichever line that is", () => {
  const above = { ...trace, actual: [100, 300, 160, null, 300, 250] };
  const [upper, lower] = plain(ui("gapEdges")(above));
  assert.equal(upper[1], 300);
  assert.equal(lower[1], 250);
});

test("a deviation counts only the charted samples that have both values", () => {
  assert.deepEqual(plain(ui("gapSamples")(trace, trace.gaps[0])), [1, 2]);
  assert.deepEqual(plain(ui("gapSamples")(trace, { from: 2.2, to: 2.8 })), []);
});

test("a deviation is written with its direction", () => {
  assert.equal(ui("percentText")(-34), "\u221234 %");
  assert.equal(ui("percentText")(12), "+12 %");
});

test("a recording is called clean only for values that have a commanded figure", () => {
  const t = {
    found: (n) => `found ${n}`, clean: "clean", noSetpoint: "nothing to compare",
    cleanSome: (n, all) => `clean ${n} of ${all}`,
  };
  const [both, alone] = [{ setpoint: [1, 2], gaps: [] }, { setpoint: null, gaps: [] }];
  const verdict = ui("verdict");
  assert.equal(verdict(t, [alone, alone], 0), "nothing to compare");
  assert.equal(verdict(t, [both, alone, alone], 0), "clean 1 of 3");
  assert.equal(verdict(t, [both, both], 0), "clean");
  assert.equal(verdict(t, [both, alone], 1), "found 1");
});
