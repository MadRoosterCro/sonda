import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";

const UI = new URL("../ui/", import.meta.url);
// A name at the start of a line belongs to the whole window: the scripts share one scope.
const NAMED = /^(?:async )?(?:function|const|let) ([A-Za-z0-9_$]+)/gm;

test("no two scripts of the window give the same name", () => {
  const seen = new Map();
  const twice = [];
  for (const file of readdirSync(UI).filter((name) => name.endsWith(".js")).sort()) {
    for (const [, name] of readFileSync(new URL(file, UI), "utf8").matchAll(NAMED)) {
      if (seen.has(name)) twice.push(`${name}: ${seen.get(name)} and ${file}`);
      seen.set(name, file);
    }
  }
  assert.deepEqual(twice, []);
});
