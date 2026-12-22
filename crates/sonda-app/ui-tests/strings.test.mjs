import assert from "node:assert/strict";
import { test } from "node:test";

import { loadUi } from "./load.mjs";

const strings = loadUi(["strings.js"])("STRINGS");

// Every dotted name in a language, with the kind of thing it holds.
function shape(value, prefix = "") {
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    return [`${prefix}: ${Array.isArray(value) ? "list" : typeof value}`];
  }
  return Object.keys(value).sort().flatMap((key) => shape(value[key], `${prefix}.${key}`));
}

test("both languages hold the same texts", () => {
  assert.deepEqual(shape(strings.hr), shape(strings.en));
});

test("a text that takes values takes as many in both languages", () => {
  const counts = (value) => {
    if (typeof value === "function") return [value.length];
    if (value === null || typeof value !== "object") return [];
    return Object.keys(value).sort().flatMap((key) => counts(value[key]));
  };
  assert.deepEqual(counts(strings.hr), counts(strings.en));
});
