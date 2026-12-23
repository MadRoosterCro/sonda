import assert from "node:assert/strict";
import { test } from "node:test";

import { loadUi } from "./load.mjs";

const ui = loadUi(["strings.js", "settings.js", "render.js", "library.js"]);
const NOW = new Date(2026, 11, 22, 21, 0, 0);
const recording = (name, more = {}) => ui("recordingOf")({ name, ...more });
const names = (list) => list.map((one) => one.name);

test("a recording's start and kind are read from its name and nothing is made up", () => {
  const real = recording("drive_20261222_182426.csv", { size: 1600000, rows: 14750 });
  assert.equal(real.start.getTime(), new Date(2026, 11, 22, 18, 24, 26).getTime());
  assert.equal(real.sim, false);
  assert.equal(real.durationS, null);
  const sim = recording("drive_SIM_20261222_205240-restored-2.csv", { durationS: 42 });
  assert.equal(sim.sim, true);
  assert.equal(sim.start.getHours(), 20);
  // a name without a real date, and figures of the wrong kind, say nothing
  assert.equal(recording("drive_20261340_000000.csv").start, null);
  assert.equal(recording("drive_a.csv", { size: "9", rows: -1, durationS: NaN }).size, null);
  assert.equal(recording("drive_a.csv", { rows: -1 }).rows, null);
  assert.equal(ui("recordingOf")({ name: 7 }), null);
  const library = ui("cleanLibrary")({ recordings: [{ name: "drive_a.csv" }, null], live: 3 });
  assert.equal(library.recordings.length, 1);
  assert.deepEqual([library.removed.length, library.live], [0, null]);
});

test("days are named today, yesterday and then by the day of the week", () => {
  const label = (date, lang) => ui("groupLabel")(ui("STRINGS")[lang].shelf, date, NOW, lang);
  assert.equal(label(new Date(2026, 11, 22, 9), "hr"), "Danas \u00b7 22. 12.");
  assert.equal(label(new Date(2026, 11, 21, 23, 59), "hr"), "Ju\u010der \u00b7 21. 12.");
  assert.equal(label(new Date(2026, 11, 19, 9), "hr"), "Subota \u00b7 19. 12.");
  assert.equal(label(new Date(2026, 11, 22, 9), "en"), "Today \u00b7 22 Dec");
  // the first day of a month has the last day of the month before as its yesterday
  const first = new Date(2027, 0, 1, 8);
  const t = ui("STRINGS").en.shelf;
  assert.equal(ui("dayName")(t, new Date(2026, 11, 31, 8), first, "en"), "Yesterday");
  assert.equal(ui("titleText")(ui("STRINGS").hr.shelf, new Date(2026, 11, 22, 18, 24), "hr"),
    "Utorak, 22. 12. 2026. u 18:24");
  assert.equal(ui("timeText")(new Date(2026, 11, 22, 20, 52, 40), "en", true), "20:52:40");
});

test("durations, sizes and counts are written as the design system shows them", () => {
  const duration = ui("durationText");
  assert.equal(duration(42), "0 min 42 s");
  assert.equal(duration(724), "12 min 04 s");
  // whole minutes without their zero seconds
  assert.equal(duration(60), "1 min");
  assert.equal(duration(1200), "20 min");
  assert.equal(duration(4324), "1 h 12 min");
  assert.equal(duration(null), "\u2014");
  const size = ui("sizeText");
  assert.equal(size(24000, "hr"), "24 kB");
  assert.equal(size(300, "hr"), "1 kB");
  assert.equal(size(0, "hr"), "0 kB");
  assert.equal(size(3900000, "hr"), "3,9 MB");
  assert.equal(size(3900000, "en"), "3.9 MB");
  assert.equal(size(null, "en"), "\u2014");
  const rows = (n, lang) => ui("rowsText")(ui("STRINGS")[lang].shelf, n, lang);
  assert.deepEqual([rows(1, "hr"), rows(3, "hr"), rows(210, "hr")],
    ["1 redak", "3 retka", "210 redaka"]);
  assert.deepEqual([rows(1, "en"), rows(3620, "en"), rows(null, "en")],
    ["1 row", "3,620 rows", "\u2014"]);
  const sample = ui("sampleText");
  assert.equal(sample({ rows: 211, durationS: 42 }, "en"), "5 Hz");
  assert.equal(sample({ rows: 211, durationS: null }, "en"), null);
  assert.equal(sample({ rows: 1, durationS: 0 }, "en"), null);
  assert.equal(ui("folderText")("/Users/x/Documents/Sonda/Deleted"), "Documents/Sonda/Deleted");
  assert.equal(ui("folderText")("C:\\Users\\x\\Documents\\Sonda"), "x/Documents/Sonda");
});

const LIST = [
  recording("drive_SIM_20261222_205240.csv", { durationS: 42, size: 24000 }),
  recording("drive_20261222_182426.csv", { durationS: 2950, size: 1600000 }),
  recording("drive_20261221_173057.csv", { durationS: 2931, size: 1500000 }),
  recording("drive_20261219_091203.csv", { size: 700000 }),
];

test("the list is searched by name, date and the word for the day, and sorted", () => {
  const t = ui("STRINGS").hr.shelf;
  const shown = (query, sort) => names(ui("shownRecordings")(t, LIST, { query, sort }, NOW, "hr"));
  assert.deepEqual(shown("", "newest"), names(LIST));
  assert.deepEqual(shown("", "oldest"), names(LIST).reverse());
  // the longest first, and the one of unknown length last
  assert.deepEqual(shown("", "longest"), [LIST[1].name, LIST[2].name, LIST[0].name, LIST[3].name]);
  const mixed = [LIST[3], LIST[0], LIST[1]];
  const byLength = ui("shownRecordings")(t, mixed, { query: "", sort: "longest" }, NOW, "hr");
  assert.deepEqual(names(byLength), [LIST[1].name, LIST[0].name, LIST[3].name]);
  assert.deepEqual(shown("", "nonsense"), names(LIST));
  assert.deepEqual(shown("22. 12.", "newest"), [LIST[0].name, LIST[1].name]);
  assert.deepEqual(shown("22.12.", "newest"), [LIST[0].name, LIST[1].name]);
  assert.deepEqual(shown("JU\u010cER", "newest"), [LIST[2].name]);
  assert.deepEqual(shown("subota", "newest"), [LIST[3].name]);
  assert.deepEqual(shown("sim_", "newest"), [LIST[0].name]);
  assert.deepEqual(shown("23. 12.", "newest"), []);
  // the list the core gave is left as it was
  assert.equal(LIST[0].name, "drive_SIM_20261222_205240.csv");
});

test("rows are grouped by day, and not at all when sorted by length", () => {
  const groups = ui("groupedByDay")(LIST, "newest");
  assert.deepEqual([...groups.map((group) => group.items.length)], [2, 1, 1]);
  assert.deepEqual([...groups.map((group) => group.day)], [20261222, 20261221, 20261219]);
  const flat = ui("groupedByDay")(LIST, "longest");
  assert.deepEqual([flat.length, flat[0].day, flat[0].items.length], [1, null, 4]);
  assert.equal(ui("groupedByDay")([], "newest").length, 0);
});

test("focus goes to the next row after a move, else the one before, else nowhere", () => {
  const after = ui("focusAfter");
  const all = ["a", "b", "c", "d"];
  assert.equal(after(all, ["b"]), "c");
  assert.equal(after(all, ["b", "c"]), "d");
  assert.equal(after(all, ["d"]), "c");
  assert.equal(after(all, ["c", "d"]), "b");
  assert.equal(after(all, all), null);
  assert.equal(after(all, ["x"]), null);
});

test("keys step through the list and a range runs between two rows", () => {
  const step = ui("steppedName");
  const all = ["a", "b", "c"];
  assert.equal(step(all, "a", "ArrowDown"), "b");
  assert.equal(step(all, "c", "ArrowDown"), "c");
  assert.equal(step(all, "a", "ArrowUp"), "a");
  assert.equal(step(all, "b", "Home"), "a");
  assert.equal(step(all, "a", "End"), "c");
  assert.equal(step(all, "a", "Enter"), null);
  assert.equal(step([], "a", "End"), null);
  const range = (anchor, to) => [...ui("rangeOf")(all, anchor, to)];
  assert.deepEqual(range("a", "c"), all);
  assert.deepEqual(range("c", "b"), ["b", "c"]);
  assert.deepEqual(range("gone", "b"), ["b"]);
  assert.deepEqual(range("a", "gone"), []);
});

test("Esc closes the dialog first, then leaves selecting, then clears the search", () => {
  const step = ui("escapeStep");
  assert.equal(step({ dialog: {}, selecting: true, query: "x" }), "dialog");
  assert.equal(step({ dialog: null, selecting: true, query: "x" }), "select");
  assert.equal(step({ dialog: null, selecting: false, query: "x" }), "search");
  assert.equal(step({ dialog: null, selecting: false, query: "" }), null);
});

test("a row is read out with its day, and a move of several says from when to when", () => {
  const hr = ui("STRINGS").hr.shelf;
  const row = recording("drive_20261222_182426.csv", { durationS: 2950, rows: 14750 });
  assert.equal(ui("rowLabel")(hr, row, "hr"),
    "Snimka, utorak, 22. prosinca u 18:24, 49 minuta, 14.750 redaka");
  assert.equal(ui("rowLabel")(hr, recording("drive_x.csv"), "hr"), "Snimka, drive_x.csv");
  assert.equal(ui("spanText")(hr, LIST.slice(0, 2), "hr"),
    "Od 22. 12. u 18:24 do 22. 12. u 20:52, ukupno 1,6 MB.");
  assert.equal(ui("spanText")(hr, [recording("drive_x.csv", { size: 5000 })], "hr"),
    "Ukupno 5 kB.");
  assert.equal(ui("totalSize")(LIST), 3824000);
});

test("the texts for counts follow the grammar of each language", () => {
  const { hr, en } = ui("STRINGS");
  assert.deepEqual([...hr.shelf.movedMany(3, "hr")],
    ["", "3 snimke", " premje\u0161tene su u Obrisano."]);
  assert.deepEqual([...hr.shelf.movedMany(5, "hr")],
    ["", "5 snimki", " premje\u0161teno je u Obrisano."]);
  assert.equal(hr.shelf.moveAsk(3, "hr"), "Premjestiti 3 snimke u Obrisano?");
  assert.equal(hr.shelf.moveMany(3, "hr"), "Premjesti 3 snimke");
  assert.equal(hr.shelf.chosen(3, "hr"), "3 odabrane");
  assert.equal(hr.shelf.removedGroup(2, "hr"), "Obrisano \u00b7 2 snimke");
  assert.equal(hr.shelf.found(0, 57, "hr"), "0 od 57 snimki");
  assert.equal(en.shelf.moveAsk(3, "en"), "Move 3 recordings to Deleted?");
  assert.deepEqual([...en.shelf.movedMany(1, "en")], ["", "1 recording", " moved to Deleted."]);
  assert.equal(en.shelf.found(2, 6, "en"), "2 of 6 recordings");
});
