// Loads the window's scripts the way the page does, in order and into one scope,
// with just enough of a browser around them for the parts that touch no page.

import { readFileSync } from "node:fs";
import vm from "node:vm";

const UI = new URL("../ui/", import.meta.url);

export function loadUi(files) {
  const context = vm.createContext({
    Intl,
    window: { devicePixelRatio: 1 },
    document: { documentElement: {} },
    MutationObserver: class {
      observe() {}
    },
  });
  for (const file of files) {
    vm.runInContext(readFileSync(new URL(file, UI), "utf8"), context, { filename: file });
  }
  // top-level `const` is not a property of the scope, so names are looked up by running them
  return (name) => vm.runInContext(name, context);
}
