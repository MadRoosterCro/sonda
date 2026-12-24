import assert from "node:assert/strict";
import { test } from "node:test";

import { loadUi } from "./load.mjs";

const FILES = [
  "strings.js", "settings.js", "render.js", "tip.js", "trace.js", "library.js", "faults.js",
  "print.js", "live.js", "panels.js", "pulls.js", "drops.js", "accel.js", "picture.js",
  "recording.js", "versions.js", "compare.js", "adapter.js",
];
const ui = loadUi(FILES);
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

test("the cursor of the large charts steps a sample, or a second, and stays inside", () => {
  const step = ui("steppedTime");
  const times = [0, 0.2, 0.4, 0.6, 2];
  assert.equal(step(times, 0.2, true, false), 0.4);
  assert.equal(step(times, 0.2, false, false), 0);
  assert.equal(step(times, 0.2, true, true), 1.2);
  assert.equal(step(times, 0, false, true), 0);
  assert.equal(step(times, 2, true, false), 2);
  // with no cursor yet, a key puts it at the end it moves away from
  assert.equal(step(times, null, true, false), 0);
  assert.equal(step(times, null, false, false), 2);
  assert.equal(ui("nearestIndex")(times, 0.55), 3);
});

test("a day from the core is written in the language's own way", () => {
  const day = ui("dayText");
  assert.equal(day("2026-02-24", "hr"), "24. 02. 2026.");
  assert.equal(day("2026-02-24", "en"), "24 Feb 2026");
  // what is not a day is shown as it came
  assert.equal(day("2026-02", "hr"), "2026-02");
  assert.equal(day("2026-02-31", "hr"), "2026-02-31");
  assert.equal(day(null, "hr"), null);
  const said = ui("verdictDates")({ kind: "x", gearbox: "2023-04-24", engine: null }, "hr");
  assert.equal(said.gearbox, "24. 04. 2023.");
  assert.equal(said.engine, null);
});

test("the arrow keys step along every moment any panel has", () => {
  const traces = [{ t: [40, 41] }, { t: [0, 41, 90] }];
  assert.deepEqual(plain(ui("allTimes")(traces)), [0, 40, 41, 90]);
});

test("the list beside the large charts holds every deviation in the order of time", () => {
  const traces = [
    { label: "a", gaps: [{ from: 9, to: 10 }, { from: 1, to: 2 }] },
    { label: "b", gaps: [{ from: 5, to: 6 }] }, { label: "c", gaps: [] },
  ];
  const order = ui("allGaps")(traces).map((one) => `${one.trace.label}${one.gap.from}`);
  assert.deepEqual(plain(order), ["a1", "b5", "a9"]);
});

test("a deviation counts only the charted samples that have both values", () => {
  assert.deepEqual(plain(ui("gapSamples")(trace, trace.gaps[0])), [1, 2]);
  assert.deepEqual(plain(ui("gapSamples")(trace, { from: 2.2, to: 2.8 })), []);
});

test("a deviation is written with its direction", () => {
  assert.equal(ui("percentText")(-34, "hr"), "\u221234\u00a0%");
  assert.equal(ui("percentText")(12, "hr"), "+12\u00a0%");
  assert.equal(ui("percentText")(-34, "en"), "\u221234%");
});

test("numbers follow the language of the interface", () => {
  const number = ui("formatNumber");
  assert.equal(number(3620, "hr"), "3.620");
  assert.equal(number(185.2, "hr"), "185,2");
  assert.equal(number(3620, "en"), "3,620");
  assert.equal(number(185.2, "en"), "185.2");
  assert.equal(ui("formatPercent")(0.62, "en", false), "62%");
});

test("the summary counts deviations and values, and names the largest", () => {
  const hr = ui("STRINGS").hr.analysis;
  const en = ui("STRINGS").en.analysis;
  const clean = (said) => {
    for (const key of Object.keys(said)) {
      if (typeof said[key] === "string") said[key] = said[key].replace(/\u00a0/g, " ");
    }
    return said;
  };
  const steady = { state: "steady" };
  const told = (t, traces, locale, pulls = [{ from: 0, to: 5, drop: steady }]) => (
    clean(plain(ui("summaryOf")(t, { traces, pulls }, locale)))
  );
  // the deviations by themselves, as a recording without pulls is told
  const counted = (t, traces, locale) => clean(plain(ui("deviationsSaid")(t, traces, locale)));
  const gap = (percent) => ({ from: 1, to: 3, percent });
  const boost = { id: "boost", label: "Tlak punjenja", setpoint: [1], gaps: [gap(-61), gap(-20)] };
  const egr = { id: "egr", label: "EGR", setpoint: [1], gaps: [gap(38)] };
  const rpm = { id: "rpm", label: "Okretaji", setpoint: null, gaps: [] };
  const calm = { id: "rail", label: "Tlak u railu", setpoint: [1], gaps: [] };
  assert.deepEqual(told(hr, [boost, egr, rpm], "hr"), {
    count: 1,
    facts: [
      { n: "0", mark: "none", text: "s padom pod punim gasom", zero: true },
      { n: "1", mark: "dev", text: "s odstupanjem od zadanog", zero: false },
    ],
    detail: "najveće: tlak punjenja \u221261 %",
  });
  // without a pull, or without a pedal to know them by, the recording is told whole
  for (const none of [[], null]) {
    assert.deepEqual(told(hr, [boost, egr, rpm], "hr", none), {
      count: 3, said: "odstupanja na 2 veličine",
      detail: "0 vuča punim gasom \u00b7 najveće: tlak punjenja \u221261 %",
    });
  }
  // nothing to compare: the pulls are counted all the same
  const bare = told(hr, [rpm], "hr");
  assert.equal(bare.count, 1);
  assert.equal(bare.detail, hr.noSetpoint);
  assert.deepEqual(bare.facts[1], {
    n: "\u2014", mark: "none", text: "odstupanje od zadanog nije provjereno", zero: true,
  });
  assert.equal(told(hr, [rpm], "hr", []).plain, `0 vuča punim gasom \u00b7 ${hr.noSetpoint}`);
  // a pull counts as deviating only when a deviation is within it
  const pulls = [0, 10, 20].map((from) => ({ from, to: from + 2, drop: steady }));
  const three = told(en, [{ ...boost, label: "Boost pressure" }], "en", pulls);
  assert.equal(three.count, 3);
  assert.equal(three.facts[1].n, "1");
  assert.equal(three.detail, "largest: boost pressure \u221261%");
  // a deviation outside the pulls with a drop is said to be elsewhere
  const rail = { id: "rail", before: 2, after: 1, percent: 50 };
  const far = [{ from: 10, to: 16, drop: fallen(13, [rail]) }];
  assert.equal(told(en, [{ ...boost, label: "Boost pressure" }], "en", far).facts[1].n, "0");
  assert.equal(
    told(en, [{ ...boost, label: "Boost pressure" }], "en", far).detail,
    `${en.drop.dropDeviationElsewhere} largest: boost pressure \u221261%`,
  );
  // and so is one in a pull that has no drop itself
  const apart = [{ from: 0, to: 6, drop: steady }, ...far];
  assert.ok(
    told(en, [{ ...boost, label: "Boost pressure" }], "en", apart).detail
      .startsWith(en.drop.dropDeviationElsewhere),
  );
  // a pull with a drop and a deviation in it: the rows of the summary say both
  const near = [{ from: 0, to: 6, drop: fallen(3, [rail]) }];
  assert.equal(
    told(en, [{ ...boost, label: "Boost pressure" }], "en", near).detail,
    "largest: boost pressure \u221261%",
  );
  assert.ok(told(en, [calm], "en", far).detail.startsWith(en.drop.dropNoDeviation));
  assert.deepEqual(counted(hr, [egr, calm], "hr"), {
    count: 1, said: "odstupanje na 1 veličini", detail: "najveće: EGR +38 %",
  });
  const english = { ...boost, label: "Boost pressure" };
  assert.deepEqual(counted(en, [english, calm], "en"), {
    count: 2, said: "deviations across 1 value", detail: "largest: boost pressure \u221261%",
  });
  // nothing found, where everything or only a part could be compared, or nothing
  assert.deepEqual(counted(hr, [calm], "hr"), { count: 0, said: "Nema odstupanja", detail: "" });
  assert.equal(counted(hr, [calm, rpm], "hr").detail, hr.cleanSome(1, 2));
  assert.deepEqual(counted(hr, [rpm], "hr"), { plain: hr.noSetpoint });
});

test("a value axis has from three to five round figures", () => {
  const figures = ui("valueFigures");
  assert.deepEqual(plain(figures(0, 100)), [0, 25, 50, 75, 100]);
  assert.deepEqual(plain(figures(250, 2000)), [500, 1000, 1500, 2000]);
  assert.deepEqual(plain(figures(500, 3500)), [1000, 2000, 3000]);
  assert.deepEqual(plain(figures(98, 262)), [100, 150, 200, 250]);
  assert.deepEqual(plain(figures(0.1, 0.9)), [0.2, 0.4, 0.6, 0.8]);
  assert.deepEqual(plain(figures(-3, 3)), [-2, 0, 2]);
  for (const [min, max] of [[0, 5], [0.95, 6.05], [13, 88], [0, 7000], [29.9, 70.2], [1, 1.001]]) {
    const count = figures(min, max).length;
    assert.ok(count >= 3 && count <= 5, `${min} to ${max}: ${count}`);
  }
  // a flat range has the one figure it holds
  assert.deepEqual(plain(figures(5, 5)), [5]);
});

test("a line's name carries its figure under the cursor, and the setpoint is named so", () => {
  const read = ui("readText");
  assert.equal(ui("STRINGS").en.analysis.setpoint, "Setpoint");
  // without a figure only the name; the setpoint has no unit and a live line no name
  assert.equal(read("Boost pressure", null, "en", "kPa"), "Boost pressure");
  assert.equal(read("Tlak punjenja", 185.24, "hr", "kPa"), "Tlak punjenja 185,2 kPa");
  assert.equal(read("Zadano", 280, "hr", ""), "Zadano 280");
  assert.equal(read("", 1850, "en", "rpm"), "1,850 rpm");
  // a value read less often is read from its nearest figure, while that is near enough
  const near = ui("valueNear");
  const times = [0, 0.5, 1, 1.5, 6, 9];
  const values = [10, undefined, undefined, 40, undefined, undefined];
  assert.equal(near(times, values, 0.1), 10);
  assert.equal(near(times, values, 0.7), 10);
  assert.equal(near(times, values, 0.8), 40);
  assert.equal(near(times, values, 3.4), 40);
  assert.equal(near(times, values, 3.6), null);
  assert.equal(near(times, values, -1), 10);
  assert.equal(near(times, values, 20), null);
  assert.equal(near(times, values, null), null);
  assert.equal(near(times, null, 1), null);
  // the moment read is where the cursor's line stands, not the nearest row's
  const plot = (idx) => ({ cursor: { idx, left: 50 }, posToVal: (x) => x / 10 });
  assert.equal(ui("cursorTime")(plot(1), [0, 1.1, 9]), 5);
  assert.equal(ui("cursorTime")(plot(null), [0, 1.1, 9]), null);
  // within a pixel of a row it is that row's moment, to the last digit
  assert.equal(ui("cursorTime")(plot(1), [0, 5.04, 9]), 5.04);
  assert.equal(ui("cursorTime")(plot(1), [0, 5.2, 9]), 5);
  // the room for it is measured with the longest figure the line can show
  const widest = ui("widestRead");
  assert.equal(widest("EGR", [3, 12.5, 99], "en", "%"), "EGR 99.9 %");
  assert.equal(widest("Torque", [-120, 80], "en", "Nm"), "Torque -120.9 Nm");
  assert.equal(widest("Torque", [null], "en", "Nm"), "Torque");
});

test("the power panel says the figure, the share, or why there is none", () => {
  const t = ui("STRINGS").en.analysis;
  const lines = (data) => plain(ui("powerLines")(t, data, "en-GB"));
  const power = {
    best_kw: 90.4, share: 0.75, expected_kw: 120.4, rated_kw: 140, best_over_s: 2,
    stretches: 3, mass_kg: 1720,
  };
  const full = lines({ car_known: true, power });
  assert.equal(full.title, "About 90 kW at the wheels.");
  assert.match(full.share, /about 75% of the 120 kW .* from a 140 kW engine/);
  assert.match(full.note, /mass of 1,720 kg/);
  const bare = lines({ car_known: true, power: { ...power, share: null, rated_kw: null } });
  assert.equal(bare.title, full.title);
  assert.equal(bare.share, null);
  assert.deepEqual(lines({ car_known: false, power: null }), { note: t.powerNoCar });
  const missing = (why) => lines({ car_known: true, power: { best_kw: null, missing: why } });
  assert.deepEqual(missing("stretch"), { note: t.powerNone });
  assert.deepEqual(missing("slow"), { note: t.powerMissing.slow });
  assert.deepEqual(missing("gentle"), { note: t.powerMissing.gentle });
  assert.deepEqual(missing("toString"), { note: t.powerNone });
});

test("a changed programming date is shown with the earlier one", () => {
  const t = ui("STRINGS").en.versions;
  const text = (module) => ui("programmedText")(t, module, "en");
  assert.equal(text({ date: "2026-02-24" }), "24 Feb 2026");
  const same = { date: "2026-02-24", changed: false, date_before: "2023-04-24" };
  assert.equal(text(same), "24 Feb 2026");
  const changed = { date: "2026-02-24", changed: true, date_before: "2023-04-24" };
  assert.equal(text(changed), "24 Feb 2026 (at the last saved read: 24 Apr 2023)");
  // only the units changed: the date stands alone
  const units = { date: "2026-02-24", changed: true, date_before: "2026-02-24" };
  assert.equal(text(units), "24 Feb 2026");
  assert.match(text({ date: null, changed: true, date_before: "2023-04-24" }), /^cannot interpret/);
  assert.match(text({ date: "2026-02-24", changed: true, date_before: null }), /read: cannot/);
});

test("a recording's clock reads minutes and seconds, and hours once there is one", () => {
  const clock = ui("clockText");
  assert.equal(clock(0), "00:00");
  assert.equal(clock(192.9), "03:12");
  assert.equal(clock(3599), "59:59");
  assert.equal(clock(3792), "1:03:12");
  assert.equal(clock(36000), "10:00:00");
});

// Rows `step` seconds apart from the start of a recording to `until`.
function rowsUntil(until, step, tiles = []) {
  const rows = ui("newRows")();
  for (let t = 0; t <= until + 1e-9; t += step) {
    ui("rowTaken")(rows, tiles, { t, values: [] }, 1000000 + t * 1000);
  }
  return rows;
}

test("the read rate is the mean of the last ten seconds, and silent before the first", () => {
  const rate = ui("readRate");
  assert.equal(rate(ui("newRows")()), null);
  assert.equal(rate(rowsUntil(0.5, 0.25)), null);
  assert.equal(rate(rowsUntil(2, 0.25)), 4);
  assert.equal(rate(rowsUntil(30, 0.25)), 4);
  // only the rows the rate is worked out from are kept
  assert.equal(rowsUntil(300, 0.25).times.length, 40);
  // ten rows a second at first and two a second since: only the last ten count
  const slowed = rowsUntil(20, 0.1);
  for (let t = 20.5; t <= 40; t += 0.5) ui("rowTaken")(slowed, [], { t, values: [] }, 0);
  assert.equal(rate(slowed), 2);
  const slow = ui("slowerThanAsked");
  assert.equal(slow(rowsUntil(30, 0.25), 10), true);
  assert.equal(slow(rowsUntil(30, 0.25), 5), false);
  assert.equal(slow(rowsUntil(30, 0.26), 5), true);
  // a few slow seconds at the start say nothing yet
  assert.equal(slow(rowsUntil(7, 0.25), 10), false);
  assert.equal(slow(rowsUntil(8, 0.25), 10), true);
  // an outage is not a slow car: its seconds are left out of the rate
  const lost = rowsUntil(20, 0.2);
  for (let t = 23; t <= 26; t += 0.2) ui("rowTaken")(lost, [], { t, values: [] }, 0);
  assert.equal(Math.round(rate(lost) * 10) / 10, 5);
  assert.equal(slow(lost, 5), false);
  const back = rowsUntil(20, 0.2);
  ui("rowTaken")(back, [], { t: 35, values: [] }, 0);
  assert.equal(rate(back), null);
  assert.equal(slow(ui("newRows")(), 10), false);
});

test("a recording counts its time from its first row, through an outage too", () => {
  const seconds = ui("recordedSeconds");
  const rows = ui("newRows")();
  assert.equal(seconds(rows, 5000), null);
  // the first row seen is 3 s into the recording, as after a window opened late
  ui("rowTaken")(rows, [], { t: 3, values: [] }, 10000);
  assert.equal(seconds(rows, 10000), 3);
  assert.equal(seconds(rows, 199000), 192);
  ui("rowTaken")(rows, [], { t: 4, values: [] }, 11000);
  assert.equal(seconds(rows, 11500), 4.5);
});

test("a tile keeps its newest figures and the last half minute of its line", () => {
  const tiles = [{ id: "egr", actual: 1, setpoint: 0 }, { id: "rpm", actual: 2, setpoint: null }];
  const rows = ui("newRows")();
  const take = (t, values) => ui("rowTaken")(rows, tiles, { t, values }, 0);
  take(0, [24, 20, 800]);
  // a value not read for a row keeps its last figure and adds no sample
  take(1, [null, null, 900]);
  assert.deepEqual(plain(rows.latest), {
    egr: { actual: 20, setpoint: 24, at: 0, every: 0 },
    rpm: { actual: 900, setpoint: null, at: 0, every: 0 },
  });
  assert.deepEqual(plain(rows.lines.egr), [[0, 20]]);
  take(31, [25, 21, 1000]);
  assert.deepEqual(plain(rows.lines.rpm), [[1, 900], [31, 1000]]);
  assert.deepEqual(plain(rows.lines.egr), [[31, 21]]);
});

test("a tile is late only past its own pace, so a value read now and then is not stale", () => {
  const tiles = [{ id: "coolant", actual: 0, setpoint: null }];
  const rows = ui("newRows")();
  const age = (now) => ui("tileAge")(rows.latest.coolant, now);
  assert.equal(ui("tileAge")({ at: null, every: 0 }, 5000), 0);
  ui("rowTaken")(rows, tiles, { t: 0, values: [80] }, 1000);
  assert.equal(age(2500), 1500);
  // rows without it come and go; it is read again 2.3 s later, which is its pace
  ui("rowTaken")(rows, tiles, { t: 1, values: [null] }, 2000);
  ui("rowTaken")(rows, tiles, { t: 2.3, values: [81] }, 3300);
  assert.equal(age(5600), 0);
  assert.equal(age(7700), 2100);
  assert.ok(age(7700) > ui("STALE_AFTER_MS"));
});

test("a tile's line fills its box, the newest sample at the right edge", () => {
  const places = ui("sparkPlaces");
  assert.deepEqual(plain(places([])), []);
  assert.deepEqual(plain(places([[0, 10], [15, 30], [30, 20]])), [[0, 24], [100, 4], [200, 14]]);
  // the box is the last half minute, wherever in the recording that is
  assert.deepEqual(plain(places([[70, 1], [100, 2]])), [[0, 24], [200, 4]]);
  // a value that does not change is a line through the middle
  assert.deepEqual(plain(places([[20, 5], [30, 5]])), [[133.3, 14], [200, 14]]);
});

test("the recording's states read as the design system words them", () => {
  const t = ui("STRINGS").hr.record;
  const text = (rec) => ui("recordState")(t, rec)[1];
  const live = { active: true, link: "ENET", offline: false, stopping: false, last: null };
  assert.equal(text(live), "Snima");
  assert.equal(text({ ...live, offline: true }), "Bez veze");
  assert.equal(text({ ...live, link: null }), "Spajam se");
  assert.equal(text({ ...live, stopping: true }), "Zaustavljam");
  assert.equal(text({ ...live, active: false, last: "finished" }), "Završeno");
  assert.deepEqual(plain(ui("recordState")(t, { ...live, offline: true })), ["danger", "Bez veze"]);
  const bar = (rec, now) => plain(ui("barState")(t, rec, now));
  const taken = rowsUntil(192, 1);
  assert.deepEqual(bar({ ...live, taken }, 1000000 + 192400), ["live", "Snima \u00b7 03:12"]);
  assert.deepEqual(bar({ ...live, taken: ui("newRows")() }, 0), ["live", "Snima"]);
  const lost = ["danger", "Bez veze \u00b7 Ponovno se spajam\u2026"];
  assert.deepEqual(bar({ ...live, taken, offline: true }, 0), lost);
  assert.equal(bar({ ...live, active: false, taken }, 0), null);
  assert.equal(ui("recordedName")("/a/b/drive_1.csv"), "drive_1.csv");
  assert.equal(ui("recordedName")("C:\\a\\drive_1.csv"), "drive_1.csv");
  assert.equal(t.listHead(25), "Snima se 25 veličina");
});

test("a rate under what the power estimate needs is said, and a made-up car in the bar", () => {
  const slow = ui("tooSlowForPower");
  assert.equal(slow(3.4), true);
  assert.equal(slow(3.5), false);
  assert.equal(slow(null), false);
  // the whole recording is judged with its outage left out, as the last seconds are
  const rows = ui("newRows")();
  assert.equal(ui("meanRate")(rows), null);
  for (const time of [0, 0.5, 1, 1.5, 61.5, 62, 62.5]) {
    ui("rowTaken")(rows, [], { t: time, values: [] }, 1000000 + time * 1000);
  }
  assert.equal(ui("meanRate")(rows), 2);
  const t = ui("STRINGS").hr.record;
  assert.equal(t.tooSlowWhy("3,5"), "Ispod 3,5 redaka/s Analiza neće procijeniti snagu.");
  const live = { active: true, link: "ENET", offline: false, taken: rowsUntil(192, 1) };
  const bar = (rec) => ui("recBarText")(t, rec, 1000000 + 192400);
  assert.equal(bar(live), "Snima \u00b7 03:12");
  assert.equal(bar({ ...live, sim: true }), "Snima \u00b7 03:12 \u00b7 simulirani auto");
  assert.equal(bar({ ...live, sim: true, active: false }), null);
});

test("the last recording is the newest one that is kept and not being written", () => {
  const at = (name, day) => ({ name, start: new Date(2026, 11, day) });
  const list = [at("a", 21), at("c", 23), at("b", 22), { name: "odd", start: null }];
  const last = ui("lastRecording");
  assert.equal(last(list, null).name, "c");
  assert.equal(last(list, "c").name, "b");
  assert.equal(last([], null), null);
  assert.equal(last([at("c", 23)], "c"), null);
  const t = ui("STRINGS").hr.shelf;
  const kept = { start: new Date(2026, 11, 23, 14, 5), durationS: 1522, pulls: 14 };
  const said = (recording) => ui("lastSaid")(t, recording, "hr").replace(/\s/g, " ");
  assert.match(said(kept), /23\. 12\. u 14:05 \u00b7 25 min 22 s \u00b7 14 vuča$/);
  // pulls are said only once they are counted
  assert.match(said({ ...kept, pulls: null }), /25 min 22 s$/);
});

test("a fault shows the stored distance only when the core read one", () => {
  const t = ui("STRINGS").en.faults;
  const text = (fault) => ui("storedText")(t, fault, "en-GB");
  const read = { freeze_frame: { raw: "5904", km: 123456 } };
  assert.equal(text(read), "First stored record at 123,456 km");
  assert.equal(text({ freeze_frame: { raw: "5904", km: 0 } }), "First stored record at 0 km");
  for (const km of [null, undefined, "123456", -1, 12.5, NaN]) {
    assert.equal(text({ freeze_frame: { raw: "5904", km } }), null, String(km));
  }
  assert.equal(text({ freeze_frame: { unavailable: "no response" } }), null);
  assert.equal(text({}), null);
});

test("a fault says what its code means only for its own module", () => {
  const t = ui("STRINGS").hr.faults;
  const said = ui("meaningText");
  const possible = [{ text: "A", module: "Seats" }, { text: "B", module: "Climate" }];
  const known = { meaning: { text: "EGR actuator" }, possible, status_text: [] };
  assert.equal(said(t, known), "EGR actuator");
  assert.equal(said(t, { possible }), "Opis nije potvrđen za ovaj modul");
  assert.equal(said(t, { possible, depends: "engine" }), "Opis ovisi o motoru");
  assert.equal(said(t, { possible: [], depends: "engine" }), "Opis nije poznat");
  assert.equal(said(t, {}), "Opis nije poznat");
  // what the code means elsewhere is offered only when this module has no words
  assert.equal(ui("possibleOf")(known).length, 0);
  assert.equal(ui("possibleOf")({ possible }).length, 2);
  const note = ui("possibleNote");
  assert.equal(note(t, { engine: "diesel", module: "DDE" }), "Dizel \u00b7 DDE");
  assert.equal(note(t, { engine: null, module: "Seats" }), "Seats");
  const line = ui("possibleText");
  assert.equal(line(t, { possible }), "Mogući opisi \u00b7 2: A (Seats); B (Climate)");
  assert.equal(line(t, known), "");
  assert.equal(line(t, {}), "");
});

test("under a fault stand what it may mean, its other flags and its stored record", () => {
  const t = ui("STRINGS").hr.faults;
  const parts = (fault, stored) => plain(ui("detailParts")(t, fault, stored));
  const possible = [{ text: "A", module: "Seats" }];
  const lit = { lamp: true, status_text: ["confirmed", "lamp"], possible };
  assert.deepEqual(parts(lit, "na 5 km"), [
    { label: "Mogući opisi \u00b7 1", kind: "possible", lines: possible },
    { label: "Stanje", kind: "flags", lines: ["confirmed"] },
    { label: "Zamrznuti okvir", kind: "stored", lines: ["na 5 km"] },
  ]);
  // the lamp has its mark in the row; a row with nothing under it does not open
  assert.deepEqual(parts({ lamp: true, status_text: ["lamp"] }, null), []);
  const flags = parts({ lamp: false, status_text: ["confirmed"] }, null);
  assert.deepEqual(flags.map((part) => part.kind), ["flags"]);
  // with words for its own module the possible ones are not shown
  const known = { meaning: { text: "x" }, status_text: [], possible };
  assert.deepEqual(parts(known, null), []);
  const id = ui("faultRowId");
  assert.notEqual(id({ address: 18 }, { code: "255C00" }), id({ address: 24 }, { code: "255C00" }));
});

test("the saved row names the table, or the last file when there is none", () => {
  const file = ui("savedFile");
  const saved = ["/d/Sonda/faults_1.json", "C:\\d\\Sonda\\faults_1.csv", "/d/faults_1.txt"];
  assert.equal(file({ saved }), "faults_1.csv");
  assert.equal(file({ saved: ["/d/Sonda/faults_1.json", "/d/faults_1.txt"] }), "faults_1.txt");
  assert.equal(file({ saved: [] }), null);
  assert.equal(file({}), null);
});

test("faults are grouped by module, the worst module first, and a filter keeps the active", () => {
  const module = (address, ...kinds) => ({ address, faults: kinds.map((kind) => ({ kind })) });
  const modules = [
    module(0x10, "stored", "active"), module(0x12, "stored"), module(0x29, "historic"),
    module(0x18, "historic", "active"), module(0x40), module(0x01, "active"),
    { ...module(0x60), note: "refused" },
  ];
  const groups = ui("faultGroups");
  const all = groups(modules, "all");
  const names = (list) => plain(list.map((entry) => (entry.module || entry).address));
  assert.deepEqual(names(all.groups), [0x18, 0x01, 0x10, 0x12, 0x29]);
  assert.deepEqual(plain(all.groups[0].faults.map((fault) => fault.kind)), ["active", "historic"]);
  assert.deepEqual(plain(all.groups[0].counts), [1, 0, 1]);
  assert.deepEqual(names(all.clean), [0x40]);
  assert.deepEqual(names(all.silent), [0x60]);
  const active = groups(modules, "active");
  assert.deepEqual(names(active.groups), [0x18, 0x01, 0x10]);
  assert.deepEqual(plain(active.groups[2].faults.map((fault) => fault.kind)), ["active"]);
  // the counts of a group stay whole under the filter
  assert.deepEqual(plain(active.groups[2].counts), [1, 1, 0]);
  // a module that did not answer is said under both filters, a clean one is not
  assert.deepEqual([active.clean.length, names(active.silent)], [0, [0x60]]);
  const totals = ui("faultTotals")(modules);
  assert.deepEqual({ ...totals }, { all: 7, active: 3, stored: 2, historic: 2 });
});

test("a group says its kinds with the right word for the count", () => {
  const text = ui("countsText");
  const strings = ui("STRINGS");
  const croatian = "2 aktivne \u00b7 1 spremljena \u00b7 5 povijesnih";
  assert.equal(text(strings.hr.faults, [2, 1, 5], "hr"), croatian);
  assert.equal(text(strings.en.faults, [2, 0, 1], "en"), "2 active \u00b7 1 historical");
  const parts = { ...ui("moduleParts")("DME/DDE (engine)") };
  assert.deepEqual(parts, { short: "DME/DDE", role: "engine" });
  assert.deepEqual({ ...ui("moduleParts")("unknown") }, { short: "unknown", role: "" });
  assert.equal(ui("faultFilterOf")("active"), "active");
  assert.equal(ui("faultFilterOf")("odd"), "all");
});

test("paper charts the traces with the largest deviations first, and only those", () => {
  const trace = (label, ...percents) => ({ label, gaps: percents.map((percent) => ({ percent })) });
  const traces = [trace("a", -20), trace("b"), trace("c", 10, -61), trace("d", 35), trace("e", 5)];
  const printed = ui("printedTraces")(traces, 3).map((one) => one.label);
  assert.deepEqual(plain(printed), ["c", "d", "a"]);
  assert.equal(ui("worstGap")(traces[2]).percent, -61);
  assert.equal(ui("worstGap")(traces[1]), null);
});

test("only what was read is printed", () => {
  const parts = ui("printParts");
  assert.deepEqual(plain(parts({})), { faults: false, versions: false, analysis: false });
  const read = { faults: { report: {} }, versions: {}, analysis: { traces: [] } };
  assert.deepEqual(plain(parts(read)), { faults: true, versions: false, analysis: true });
});

test("a printed line breaks where a value is missing", () => {
  const path = ui("pathData");
  assert.equal(path([0, 1, 2, 3], [5, 6, null, 7]), "M0.0 5.0 L1.0 6.0 M3.0 7.0");
  assert.equal(path([0, 1], [null, null]), "");
});

test("a printed chart keeps its lines inside the drawing", () => {
  const box = ui("PRINT_CHART");
  const scale = ui("printScale")({ t: [10, 20], actual: [100, null], setpoint: [300, 200] });
  assert.equal(scale.x(10), box.left);
  assert.equal(scale.x(20), box.width - box.right);
  assert.equal(scale.y(100), box.height - box.bottom);
  assert.equal(scale.y(300), box.top);
  // one value or one moment has no span: it is drawn at the start, not off the page
  const flat = ui("printScale")({ t: [5, 5], actual: [7, 7] });
  assert.equal(flat.x(5), box.left);
  assert.equal(flat.y(7), box.height - box.bottom);
});

test("the names of two lines that end close together are moved apart", () => {
  const places = ui("labelPlaces");
  assert.deepEqual(plain(places(100, 50, 14)), [100, 50]);
  assert.deepEqual(plain(places(100, 104, 14)), [95, 109]);
  assert.deepEqual(plain(places(104, 100, 14)), [109, 95]);
  assert.deepEqual(plain(places(5, null, 14)), [5, null]);
  assert.deepEqual(plain(places(null, 3, 14)), [null, 3]);
});

test("the printed page carries the time of the newest read", () => {
  const time = ui("readTime");
  assert.equal(time({}), null);
  const results = {
    faults: { savedAt: "2026-12-22T21:04:12" }, versions: { savedAt: "2026-12-22T21:05:40" },
  };
  assert.equal(time(results).getMinutes(), 5);
  assert.equal(time({ faults: { savedAt: "nonsense" } }), null);
});

test("a live value is charted by a tick, four at most", () => {
  const toggle = ui("togglePick");
  assert.deepEqual(plain(toggle(["a"], "b", 4)), ["a", "b"]);
  assert.deepEqual(plain(toggle(["a", "b"], "a", 4)), ["b"]);
  assert.deepEqual(plain(toggle(["a", "b", "c", "d"], "e", 4)), ["a", "b", "c", "d"]);
  assert.deepEqual(plain(toggle(["a", "b", "c", "d"], "d", 4)), ["a", "b", "c"]);
});

test("live rows become samples, old ones are let go, and a break breaks the line", () => {
  const live = ui("newLive")();
  live.values = [{ id: "boost", actual: 1, setpoint: 2 }, { id: "rpm", actual: 0, setpoint: null }];
  const push = (t, values) => ui("pushRow")(live, { t, values }, 10);
  push(0, [800, 100, 110]);
  push(1, [null, 120, null]);
  push(2, [900, 130, 140]);
  const series = (id) => live.series.get(id);
  assert.deepEqual(plain(series("boost").t), [0, 1, 2]);
  assert.deepEqual(plain(series("boost").setpoint), [110, null, 140]);
  // a row without the value adds no sample of it
  assert.deepEqual(plain(series("rpm").t), [0, 2]);
  assert.equal(live.now, 2);
  assert.equal(ui("liveLatest")(live, "rpm"), 900);
  assert.equal(ui("liveLatest")(live, "none"), null);
  ui("pushBreak")(live);
  ui("pushBreak")(live);
  assert.deepEqual(plain(series("rpm").actual), [800, 900, null]);
  assert.ok(series("rpm").t[2] > 2);
  push(11.5, [950, 150, 160]);
  assert.deepEqual(plain(series("boost").t.slice(0, 1)), [2]);
  assert.deepEqual(plain(series("rpm").actual), [900, null, 950]);
});

test("a frozen live chart keeps the samples it shows", () => {
  const live = ui("newLive")();
  live.values = [{ id: "rpm", actual: 0, setpoint: null }];
  ui("pushRow")(live, { t: 0, values: [800] }, 10);
  Object.assign(live, { frozen: true, frozenAt: 0 });
  ui("pushRow")(live, { t: 50, values: [900] }, 10);
  assert.deepEqual(plain(live.series.get("rpm").t), [0, 50]);
  live.frozen = false;
  ui("pushRow")(live, { t: 51, values: [900] }, 10);
  assert.deepEqual(plain(live.series.get("rpm").t), [50, 51]);
});

test("the live chart shows the last stretch of time, counted back from now", () => {
  const one = { t: [0, 10, 20, 30], actual: [1, 2, 3, 4], setpoint: [5, 6, 7, 8] };
  const seen = ui("windowed")(one, 30, 20);
  assert.deepEqual(plain(seen.t), [-20, -10, 0]);
  assert.deepEqual(plain(seen.actual), [2, 3, 4]);
  assert.deepEqual(plain(seen.setpoint), [6, 7, 8]);
  assert.deepEqual(plain(ui("windowed")(one, 100, 20).t), []);
  // frozen at an earlier moment: what was read after it is not shown
  assert.deepEqual(plain(ui("windowed")(one, 20, 15).actual), [2, 3]);
});

test("values of one panel are put on one list of times, each where it was read", () => {
  const pedal = { id: "pedal", t: [0, 1, 2], actual: [10, 20, 30], setpoint: null };
  const egr = { id: "egr", t: [1, 3], actual: [5, 6], setpoint: [7, null] };
  const [first, second] = plain(ui("alignTraces")([pedal, egr]));
  assert.deepEqual(first.t, [0, 1, 2, 3]);
  assert.deepEqual(first.actual, [10, 20, 30, null]);
  // not read at that moment, which is not the same as asked for and not given
  const aligned = ui("alignTraces")([pedal, egr]);
  assert.equal(aligned[0].actual[3], undefined);
  assert.equal(aligned[1].setpoint[3], null);
  const gap = { ...aligned[1], setpoint: [undefined, 7, undefined, 9], gaps: [{ from: 1, to: 3 }] };
  const [upper] = ui("gapEdges")(gap);
  assert.deepEqual([upper[0], upper[1], upper[2], upper[3]], [null, 7, undefined, 9]);
  assert.equal(ui("lastValue")([1, null, undefined]), 1);
  assert.equal(first.setpoint, null);
  assert.deepEqual(second.actual, [null, 5, null, 6]);
  assert.deepEqual(second.setpoint, [null, 7, null, null]);
  // a panel of one value is left as it is
  assert.equal(ui("alignTraces")([egr])[0], egr);
});

test("each line of a panel knows where its series stand in the chart", () => {
  const lines = [{ setpoint: null }, { setpoint: [] }, { setpoint: null }];
  assert.deepEqual(plain(ui("lineSlots")(lines)), [
    { actual: 1, setpoint: null }, { actual: 2, setpoint: 3 }, { actual: 6, setpoint: null },
  ]);
  const data = ui("chartData")([
    { t: [0], actual: [1], setpoint: null, gaps: [] },
    { t: [0], actual: [2], setpoint: [3], gaps: [] },
  ]);
  assert.deepEqual(plain(data), [[0], [1], [2], [3], [null], [null]]);
});

test("names of lines that end close together are moved apart, in their order", () => {
  const spread = ui("spreadPlaces");
  assert.deepEqual(plain(spread([10, 50, 90], 14)), [10, 50, 90]);
  assert.deepEqual(plain(spread([50, 52, null, 20], 14)), [50, 64, null, 20]);
  assert.deepEqual(plain(spread([52, 50, 51], 10)), [70, 50, 60]);
});

// A trace as the core sends it, as far as the panels look at it.
function traceOf(id, gaps = []) {
  return { id, gaps };
}

const PANEL_DATA = {
  panels: [
    { id: "power", unit: "kW", traces: ["wheel_power"], estimate: true },
    { id: "boost", unit: "kPa", traces: ["boost", "map"], estimate: false },
    { id: "torque", unit: "%", traces: ["torque"], estimate: false },
    { id: "rpm", unit: "rpm", traces: ["rpm"], estimate: false },
    { id: "positions", unit: "%", traces: ["pedal", "egr", "vgt"], estimate: false },
    { id: "speed", unit: "km/h", traces: ["speed"], estimate: false },
  ],
  power: { trace: traceOf("wheel_power") },
  traces: [
    traceOf("egr", [{ from: 1, to: 3 }]), traceOf("boost"), traceOf("pedal"), traceOf("rpm"),
    traceOf("torque"),
  ],
};

test("the panels of a recording hold its traces, the estimate and whether one deviates", () => {
  const t = ui("STRINGS").hr.analysis;
  const panels = ui("recordingPanels")(t, PANEL_DATA);
  const labels = ["Snaga na kotačima", "Tlak punjenja", "Moment", "Okretaji", "Položaji"];
  assert.deepEqual(panels.map((panel) => panel.label), [...labels, "Brzina"]);
  assert.deepEqual(panels[4].traces.map((trace) => trace.id), ["pedal", "egr"]);
  const loud = panels.filter((panel) => panel.deviates).map((panel) => panel.id);
  assert.deepEqual(loud, ["positions"]);
  // the estimate is said by the panel and by its line, and by no other
  assert.equal(panels[0].traces[0].estimate, true);
  assert.equal(panels[1].traces[0].estimate, false);
  assert.equal(ui("lineName")(t, panels[0].traces[0]), "Snaga, procjena");
  assert.equal(ui("lineName")(t, panels[1].traces[0]), t.actual);
  const note = ui("panelNote");
  assert.equal(note(t, panels[0]), "kW \u00b7 procjena iz ubrzanja");
  assert.equal(note(t, panels[5]), "km/h \u00b7 nema u ovoj snimci");
});

test("a panel with a deviation is on by itself and leaves the stored choice alone", () => {
  const t = ui("STRINGS").hr.analysis;
  const panels = ui("recordingPanels")(t, PANEL_DATA);
  const shown = (picks, dismissed = []) => plain(ui("shownPicks")(panels, picks, dismissed));
  assert.deepEqual(shown(["boost"]), ["boost", "positions"]);
  // four on already: it takes the place of the last one without a deviation
  const four = ["power", "boost", "torque", "rpm"];
  assert.deepEqual(shown(four), ["power", "boost", "torque", "positions"]);
  assert.deepEqual(four, ["power", "boost", "torque", "rpm"]);
  // turned off for this recording, it stays off and nothing is replaced
  assert.deepEqual(shown(four, ["positions"]), four);
  assert.deepEqual(shown(["positions", "boost"], ["positions"]), ["boost"]);
  const calm = ui("recordingPanels")(t, { ...PANEL_DATA, traces: [traceOf("boost")] });
  assert.deepEqual(plain(ui("shownPicks")(calm, four, [])), four);
});

test("four deviating panels leave no room for a fifth", () => {
  const ids = ["power", "boost", "torque", "rpm", "rail"];
  const panels = ids.map((id) => ({ id, deviates: true, traces: [traceOf(id)] }));
  const shown = plain(ui("shownPicks")(panels, ["power", "boost", "torque", "rpm"], []));
  assert.deepEqual(shown, ["power", "boost", "torque", "rpm"]);
});

test("the shown panels are drawn in their order, the deviating one among the first", () => {
  const t = ui("STRINGS").hr.analysis;
  const panels = ui("recordingPanels")(t, PANEL_DATA);
  const drawn = (shown, limit) => ui("drawnPanels")(panels, shown, limit).map((one) => one.id);
  const all = ["power", "boost", "positions", "speed"];
  assert.deepEqual(drawn(all, 4), ["power", "boost", "positions"]);
  assert.deepEqual(drawn(["power", "boost", "torque", "positions"], 2), ["power", "positions"]);
  assert.deepEqual(drawn(["boost", "torque"], 1), ["boost"]);
  // a shown panel the recording lacks takes no place from one it has
  const bare = ui("recordingPanels")(t, { ...PANEL_DATA, power: null, traces: [traceOf("rpm")] });
  const few = ui("drawnPanels")(bare, ["power", "boost", "rpm"], 1).map((one) => one.id);
  assert.deepEqual(few, ["rpm"]);
  assert.deepEqual(drawn(["speed"], 4), []);
});

test("a tick changes the stored choice, or only this recording for a deviating panel", () => {
  const toggled = (panel, chart) => plain(ui("toggledPanel")(panel, chart));
  const calm = { id: "rpm", marked: false };
  const loud = { id: "positions", marked: true };
  const chart = { picks: ["boost", "rpm"], dismissed: [], shown: ["boost", "rpm", "positions"] };
  assert.deepEqual(toggled(calm, chart), { picks: ["boost"], dismissed: [] });
  assert.deepEqual(toggled(loud, chart), { picks: ["boost", "rpm"], dismissed: ["positions"] });
  const off = { picks: ["boost"], dismissed: ["positions"], shown: ["boost"] };
  assert.deepEqual(toggled(loud, off), { picks: ["boost"], dismissed: [] });
  assert.deepEqual(toggled(calm, off), { picks: ["boost", "rpm"], dismissed: ["positions"] });
  // a stored deviating panel that is turned off and on again stays in the choice
  const both = ["boost", "positions"];
  const kept = { picks: both, dismissed: [], shown: both };
  assert.deepEqual(toggled(loud, kept), { picks: both, dismissed: ["positions"] });
  const again = { picks: both, dismissed: ["positions"], shown: ["boost"] };
  assert.deepEqual(toggled(loud, again), { picks: both, dismissed: [] });
});

test("room made in a full menu is not taken by the panel that had given way", () => {
  const toggled = (panel, chart) => plain(ui("toggledPanel")(panel, chart));
  const picks = ["power", "boost", "torque", "rpm"];
  const chart = { picks, dismissed: [], shown: ["power", "boost", "torque", "positions"] };
  const less = toggled({ id: "torque", deviates: false }, chart);
  assert.deepEqual(less, { picks: ["power", "boost", "rpm"], dismissed: ["rpm"] });
  // a fifth choice takes the place of the one turned off here
  const full = { picks, dismissed: ["rpm"], shown: ["power", "boost", "torque"] };
  const more = toggled({ id: "speed", deviates: false }, full);
  assert.deepEqual(more.picks, ["power", "boost", "torque", "speed"]);
});

test("the last panel shown, and the last one chosen, cannot be turned off", () => {
  const locked = ui("panelLocked");
  const boost = { id: "boost" };
  const both = ["boost", "positions"];
  assert.equal(locked(boost, { picks: ["boost", "rpm"], shown: ["boost", "rpm"] }), false);
  assert.equal(locked(boost, { picks: ["boost", "rpm"], shown: ["boost"] }), true);
  assert.equal(locked(boost, { picks: ["boost"], shown: both }), true);
  assert.equal(locked({ id: "positions" }, { picks: ["boost"], shown: both }), false);
  // turning off a deviating panel leaves the choice, so the only chosen one may go
  const loud = { id: "boost", marked: true };
  assert.equal(locked(loud, { picks: ["boost"], shown: both }), false);
});

test("a picture grows with its panels and has room for a deviation only when there is one", () => {
  const layout = ui("pictureLayout");
  const one = layout(1, 0);
  const four = layout(4, 0);
  const m = ui("PICTURE");
  const bare = ui("panelHeight")({ timed: false });
  const axis = ui("panelHeight")({ timed: true }) - bare;
  // the time axis is drawn once, under the last panel
  assert.equal(axis, ui("TIME_AXIS_ROOM") - ui("CHART_TOP_ROOM"));
  const panel = m.nameLine + m.nameRoom + bare;
  assert.equal(four.tops.length, 4);
  assert.equal(four.tops[1] - four.tops[0], panel + m.panelGap);
  assert.equal(four.height - one.height, 3 * (panel + m.panelGap));
  assert.equal(one.said, null);
  // a pull has the band of full throttle over its first panel, and is taller by it
  const banded = layout(1, 0, true);
  const band = m.nameLine + m.nameRoom + m.bandHeight + m.panelGap;
  assert.equal(one.band, null);
  assert.equal(banded.tops[0] - banded.band, band);
  assert.equal(banded.height - one.height, band);
  const told = layout(1, 1);
  assert.equal(told.said, one.tops[0] + panel + axis + m.gap);
  assert.equal(told.height - one.height, m.textLine + m.gap);
  // a drop and a deviation are a sentence each
  assert.equal(layout(1, 2).height - told.height, m.textLine);
  // the foot starts under the last thing above it, and the rest is its own height
  assert.equal(one.foot, one.tops[0] + panel + axis + m.gap);
  assert.equal(one.height - one.foot, m.footRule + m.footRoom + m.footLine + m.pad);
});

test("the sentence under a picture is the largest deviation of its panels", () => {
  const t = ui("STRINGS").hr.picture;
  // Intl puts a space that does not break before the percent sign
  const line = (...given) => {
    const said = ui("deviationLine")(...given);
    return said === null ? null : `${said.lead}: ${said.text}`.replace(/\u00a0/g, " ");
  };
  const boost = { label: "Tlak punjenja", gaps: [{ from: 8.12, to: 12.7, percent: -34 }] };
  const gaps = [{ from: 20, to: 26, percent: 12 }, { from: 30, to: 31, percent: -61 }];
  const egr = { label: "EGR", gaps };
  const panels = [{ traces: [boost] }, { traces: [egr, { label: "x", gaps: [] }] }];
  // a name starts small inside the sentence, but an abbreviation keeps its capitals
  assert.equal(
    line(t, panels, "hr", 3),
    "Najveće od 3 odstupanja na slici: EGR \u221261 % od zadanog, od 30 s do 31 s.",
  );
  assert.equal(
    line(t, [panels[0]], "hr", 1),
    "Odstupanje: tlak punjenja \u221234 % od zadanog, od 8,1 s do 12,7 s.",
  );
  // what the recording holds in panels that are not in the picture is said too
  assert.equal(
    line(t, [panels[0]], "hr", 3),
    "Odstupanje: tlak punjenja \u221234 % od zadanog, od 8,1 s do 12,7 s. Snimka ih ima još 2.",
  );
  assert.equal(line(t, [{ traces: [{ label: "x", gaps: [] }] }], "hr", 3), null);
});

test("one pull is cut from the recording with its seconds counted from its start", () => {
  const trace = {
    id: "boost", label: "Boost", t: [0, 9, 10, 12, 14, 15, 30],
    actual: [1, 2, 3, 4, 5, 6, 7], setpoint: null,
    gaps: [{ from: 8, to: 11, percent: -30 }, { from: 20, to: 22, percent: 40 }],
  };
  const pull = { from: 10, to: 14, drop: { state: "steady" } };
  const far = { ...trace, id: "far", t: [0, 30], actual: [1, 2] };
  // only the break of its line falls in the pull: that is no sample
  const holed = { ...trace, id: "holed", t: [0, 12, 30], actual: [1, null, 2] };
  const data = { traces: [trace, far, holed], power: null };
  const cut = plain(ui("pullData")(data, pull));
  // a second before and after is kept, and a trace with no sample there is left out
  assert.deepEqual(cut.traces.map((one) => one.id), ["boost"]);
  assert.deepEqual(cut.traces[0].t, [-1, 0, 2, 4, 5]);
  assert.deepEqual(cut.traces[0].actual, [2, 3, 4, 5, 6]);
  assert.equal(cut.traces[0].setpoint, null);
  // a deviation that begins before the shown seconds is cut to them, others are left out
  assert.deepEqual(cut.traces[0].gaps, [{ from: -1, to: 1, percent: -30 }]);
  assert.deepEqual(plain(ui("pullSpan")(pull)), [-1, 5]);
  // the estimate of power says when it is joined from so few points that each is drawn
  const few = { id: "wheel_power", t: [10, 11, 12], actual: [1, null, 2], gaps: [] };
  const many = { ...few, t: Array.from({ length: 40 }, (_, i) => 10 + i / 10) };
  many.actual = many.t.map(() => 1);
  const power = (one) => ui("pullData")({ traces: [], power: { trace: one } }, pull).power.trace;
  assert.equal(power(few).dotted, true);
  assert.equal(power(many).dotted, false);
  assert.equal(ui("DOTTED_UNDER"), 30);
  // the pull's own readings stand in for the thinned ones of the whole recording
  const own = { t: [9.5, 10, 10.5, 11, 16], actual: [2, 3, 3.5, 4, 9], setpoint: [1, 1, 1, 1, 1] };
  const dense = plain(ui("pullTrace")(trace, { ...pull, traces: { boost: own } }));
  assert.deepEqual(dense.t, [-0.5, 0, 0.5, 1]);
  assert.deepEqual(dense.actual, [2, 3, 3.5, 4]);
  assert.deepEqual(dense.setpoint, [1, 1, 1, 1]);
  assert.deepEqual([dense.label, dense.gaps.length], ["Boost", 1]);
  // a trace the pull has no readings of is cut from the whole recording's
  const other = plain(ui("pullTrace")(trace, { ...pull, traces: { rail: own } }));
  assert.deepEqual(other.t, [-1, 0, 2, 4, 5]);
});

test("stepping through pulls starts at the whole recording and stops at both ends", () => {
  const step = ui("pullStep");
  assert.equal(step(3, null, true), 0);
  assert.equal(step(3, 0, true), 1);
  assert.equal(step(3, 2, true), 2);
  assert.equal(step(3, 2, false), 1);
  assert.equal(step(3, 0, false), 0);
  assert.equal(step(3, null, false), null);
  assert.equal(step(0, null, true), null);
});

test("the pulls are stepped by keys every keyboard has, with spare ones beside them", () => {
  const of = ui("pullKeyOf");
  assert.deepEqual([",", ".", "0"].map(of), ["prev", "next", "whole"]);
  assert.deepEqual(["PageUp", "PageDown", "Home"].map(of), ["prev", "next", "whole"]);
  assert.equal(of("ArrowLeft"), null);
  // a tooltip names the key that is on every keyboard
  const t = ui("STRINGS").hr.analysis;
  const tip = (label, name) => plain(ui("pullTip")(bareNode(), label, name).dataset);
  assert.deepEqual(tip(t.prevPull, "prev"), { tip: "Prethodna vuča", tipKeys: "," });
  assert.deepEqual(tip(t.nextPull, "next"), { tip: "Sljedeća vuča", tipKeys: "." });
  assert.deepEqual(tip(t.whole, "whole"), { tip: "Cijela snimka", tipKeys: "0" });
  assert.equal(t.pullsTab("14"), "Vuče \u00b7 14");
  assert.equal(ui("STRINGS").en.analysis.pullsTab("14"), "Pulls \u00b7 14");
});

// What a tooltip needs of an element: a place for its text and a title to take away.
function bareNode() {
  const node = { dataset: {}, title: "old" };
  node.removeAttribute = (name) => delete node[name];
  return node;
}

test("a tooltip replaces the native one and goes away with its text", () => {
  const set = ui("setTip");
  const node = set(bareNode(), "Save chart as image", "\u2318\u21e7S");
  assert.equal(node.title, undefined);
  assert.deepEqual(plain(node.dataset), { tip: "Save chart as image", tipKeys: "\u2318\u21e7S" });
  assert.deepEqual(plain(set(node, "Menu").dataset), { tip: "Menu" });
  assert.deepEqual(plain(set(node, "").dataset), {});
  // a button whose words say what it does has its shortcut alone
  assert.deepEqual(plain(set(node, "", "F").dataset), { tip: "", tipKeys: "F" });
  assert.deepEqual(plain(set(node, "", "").dataset), {});
});

test("a short form is explained where it first comes up and is plain after that", () => {
  const once = ui("abbrOnce");
  const seen = new Set(["CVN"]);
  assert.equal(once(seen, "CVN", "CVN", "tip"), "CVN");
  // without a tip it is plain words either way, and still counts as come up
  assert.equal(once(seen, "HWEL", "HWEL", ""), "HWEL");
  assert.deepEqual([...seen], ["CVN", "HWEL"]);
});

test("under the cursor each line has its row, its setpoint the next, then how far off", () => {
  const t = ui("STRINGS").hr.analysis;
  // the platform puts its own kind of space before the percent sign
  const even = (row) => ({ ...row, text: row.text.replace(/\s/g, " ") });
  const spaced = (list) => plain(list).map(even);
  const rows = (...args) => spaced(ui("readRows")(...args));
  const boost = {
    label: "Tlak punjenja", unit: "kPa", t: [0, 1, 2], actual: [180, 185, 190],
    setpoint: [280, 280, 190], gaps: [{ from: 0, to: 1 }],
  };
  assert.deepEqual(rows(t, [boost], 1, "hr"), [
    { kind: "actual", mark: 0, text: "Stvarno 185 kPa" },
    { kind: "setpoint", text: "Zadano 280" },
    { kind: "off", text: "\u221234 %" },
  ]);
  // outside the marked stretch there is no row for the difference
  assert.equal(rows(t, [boost], 2, "hr").length, 2);
  const pedal = { label: "Papučica", unit: "%", t: [0, 1, 2], actual: [10, 90, 91] };
  const egr = { ...boost, label: "EGR", unit: "%", actual: [20, 16, 5], setpoint: [24, 24, 5] };
  assert.deepEqual(rows(t, [pedal, egr], 1, "hr"), [
    { kind: "actual", mark: 0, text: "Papučica 90 %" },
    { kind: "actual", mark: 1, text: "EGR 16 %" },
    { kind: "setpoint", text: "EGR zadano 24" },
    { kind: "off", text: "\u221233 %" },
  ]);
  const off = ui("offAt");
  const one = (actual, asked) => ({ ...boost, actual: [0, actual, 0], setpoint: [0, asked, 0] });
  assert.equal(off(one(null, 280), 1), null);
  assert.equal(off(one(185, 0), 1), null);
  assert.equal(off(one(185, null), 1), null);
  assert.equal(off(one(140, -280), 1), 150);
  assert.equal(off(boost, null), null);
  // the difference is of one row: a setpoint from another moment says nothing
  const parted = { ...boost, t: [0, 0.5, 1], setpoint: [280, undefined, 280] };
  assert.equal(rows(t, [parted], 0.5, "hr").length, 2);
  // in a hole, where the line is broken, there is no figure
  const holed = {
    ...boost, t: [0, 0.6, 1.2], actual: [180, null, 190], setpoint: [280, null, 190],
  };
  assert.deepEqual(rows(t, [holed], 0.6, "hr"), [
    { kind: "actual", mark: 0, text: "Stvarno" }, { kind: "setpoint", text: "Zadano" },
  ]);
  const near = ui("valueNear");
  assert.equal(near([0, 0.6, 1.2], [180, null, 190], 0.5), null);
  assert.equal(ui("rowNear")([0, 0.6, 1.2], [180, null, 190], 0.5), null);
  assert.equal(near([0, 0.6, 1.2], [180, null, 190], 0.7), null);
  // a sample is read at its own moment, with a break on either side of it
  assert.equal(near([0, 0.6, 1.2, 1.8, 2.4], [180, null, 190, null, 200], 1.2), 190);
  assert.equal(near([0, 0.6, 1.2], [180, null, 190], 0), 180);
  assert.deepEqual(plain(ui("sampleTimes")([holed, { t: [0.3], actual: [1] }])), [0, 0.3, 1.2]);
});

test("a sample that no line reaches is found, to be drawn as a dot", () => {
  const lone = ui("loneSamples");
  assert.deepEqual(plain(lone([1, 2, null, 3, null, 4, 5])), [3]);
  assert.deepEqual(plain(lone([7])), [0]);
  assert.deepEqual(plain(lone([7, null, 8])), [0, 2]);
  assert.deepEqual(plain(lone([1, 2, 3])), []);
  assert.deepEqual(plain(lone([null, null])), []);
  // moments only another line was read at do not part two samples, nor join them
  assert.deepEqual(plain(lone([1, undefined, 2, undefined, null, undefined, 3])), [6]);
  assert.deepEqual(plain(lone([])), []);
});

test("a tooltip knows its element again after a redraw, by its id", () => {
  const same = ui("sameTipOwner");
  const node = { id: "pull-next" };
  assert.equal(same(node, node), true);
  assert.equal(same(node, { id: "pull-next" }), true);
  assert.equal(same(node, { id: "pull-prev" }), false);
  assert.equal(same({ id: "" }, { id: "" }), false);
  assert.equal(same(node, null), false);
});

test("a tooltip waits half a second, but not after another or from the keyboard", () => {
  const wait = ui("tipWait");
  assert.equal(wait(10000, -Infinity, false), 500);
  assert.equal(wait(10000, 9700, false), 0);
  assert.equal(wait(10000, 9699, false), 500);
  assert.equal(wait(10000, -Infinity, true), 0);
});

test("a tooltip sits above its element, below without room, and inside the window", () => {
  const place = ui("tipPlace");
  const size = { width: 100, height: 30 };
  const middle = { left: 300, top: 200, bottom: 224, width: 40 };
  const above = { left: 270, top: 162, below: false, arrow: 50 };
  assert.deepEqual(plain(place(middle, size, 800)), above);
  const high = { left: 300, top: 20, bottom: 44, width: 40 };
  assert.deepEqual(plain(place(high, size, 800)), { left: 270, top: 52, below: true, arrow: 50 });
  const atLeft = { left: 4, top: 200, bottom: 224, width: 24 };
  assert.deepEqual(plain(place(atLeft, size, 800)), { left: 8, top: 162, below: false, arrow: 8 });
  const atRight = { left: 770, top: 200, bottom: 224, width: 24 };
  const pulledIn = { left: 692, top: 162, below: false, arrow: 90 };
  assert.deepEqual(plain(place(atRight, size, 800)), pulledIn);
});

test("the strip places each pull on the recording's time line and says what it is", () => {
  const places = ui("pullPlaces");
  const pulls = [{ from: 110, to: 116.3 }, { from: 190, to: 230 }];
  assert.deepEqual(plain(places(pulls, [100, 200])), [
    { left: 10, width: 6.299999999999997 }, { left: 90, width: 10 },
  ]);
  const none = { left: 0, width: 0 };
  assert.deepEqual(plain(places(pulls, [100, 100])), [none, none]);
  const words = ui("pullWords");
  const start = new Date(2026, 11, 23, 17, 40, 0);
  const hr = ui("STRINGS").hr.analysis;
  const found = ["pad \u221224 %"];
  assert.deepEqual(plain(words(hr, 2, { from: 72, to: 78.3 }, [start, "hr"], found)), {
    label: "Vuča 3, 17:41:12, 6,3 s, pad \u221224 %",
    tip: "Vuča 3 \u00b7 17:41:12 \u00b7 6,3 s \u00b7 pad \u221224 % \u00b7 Klikni za otvaranje",
  });
  const en = ui("STRINGS").en.analysis;
  assert.deepEqual(plain(words(en, 0, { from: 72, to: 78.3 }, [null, "en"], [])), {
    label: "Pull 1, 6.3 s", tip: "Pull 1 \u00b7 6.3 s \u00b7 Click to open",
  });
  assert.equal(hr.pullsHead("14"), "Vuče punim gasom \u00b7 14");
});

test("the arrows move along the strip and stop at its ends", () => {
  const step = ui("stripStep");
  assert.equal(step(14, 3, "ArrowRight"), 4);
  assert.equal(step(14, 3, "ArrowLeft"), 2);
  assert.equal(step(14, 13, "ArrowRight"), 13);
  assert.equal(step(14, 0, "ArrowLeft"), 0);
  assert.equal(step(14, 3, "Enter"), 3);
});

test("the short heading of a recording drops the year and shortens the day", () => {
  const short = ui("shortTitleText");
  const start = new Date(2026, 11, 22, 18, 30, 50);
  assert.equal(short(ui("STRINGS").hr.shelf, start, "hr"), "Uto 22. 12. u 18:30");
  assert.equal(short(ui("STRINGS").en.shelf, start, "en"), "Tue 22 Dec, 18:30");
  const full = ui("titleText");
  assert.equal(full(ui("STRINGS").en.shelf, start, "en"), "Tuesday, 22 Dec 2026 at 18:30");
  const figures = ui("figureDate");
  assert.equal(figures(start, "hr", { year: "numeric" }), "22. 12. 2026.");
  assert.equal(figures(new Date(2026, 1, 5), "hr", {}), "05. 02.");
  assert.equal(figures(start, "hr", { weekday: "short" }), "uto, 22. 12.");
  assert.equal(short(ui("STRINGS").en.shelf, null, "en"), "\u2014");
});

const entry2 = (percent) => ({ gap: { from: 1, to: 2, percent } });

test("a deviation belongs to the pull it touches, or to none", () => {
  const pulls = [{ from: 10, to: 14 }, { from: 20, to: 30 }];
  const of = (from, to) => ui("pullOf")({ from, to }, pulls);
  assert.equal(of(13, 16), 0);
  assert.equal(of(30, 31), 1);
  assert.equal(of(15, 19), -1);
  // its row names the pull and counts the seconds from the pull's start
  const t = ui("STRINGS").hr.analysis;
  const entry = { trace: { label: "Tlak punjenja" }, gap: { from: 21.5, to: 24 }, pull: 1 };
  const place = (one) => plain(ui("findingPlace")(t, one, pulls, "hr"));
  const named = "Tlak punjenja";
  // a pull's number and the seconds hold to their words where the row wraps
  assert.deepEqual(place(entry), [
    "vuča\u00a02 \u00b7 Odstupanje \u00b7 1,5\u20134\u00a0s", named,
  ]);
  assert.deepEqual(place({ ...entry, pull: -1 }), [
    "Odstupanje \u00b7 21,5\u201324\u00a0s", named,
  ]);
  // a drop is told by the value that fell furthest, at its second within the pull
  const falls = [{ id: "boost", percent: 13 }, { id: "maf", percent: 24.4 }];
  const drop = { drop: { state: "drop", at: 23.6, falls }, pull: 1, at: 23.6 };
  assert.deepEqual(place(drop), ["vuča\u00a02 \u00b7 Pad \u00b7 3,6\u00a0s", "Protok zraka"]);
  assert.equal(ui("findingPercent")(drop, "hr").replace(/\u00a0/g, " "), "\u221224 %");
  assert.equal(ui("findingPercent")(entry2(-38), "hr").replace(/\u00a0/g, " "), "\u221238 %");
});

test("a read that is not the whole car names the modules that gave no answer", () => {
  const t = ui("STRINGS").hr.faults;
  const silent = [
    { address: 0x12, name: "DME/DDE (motor)" }, { address: 0x18, name: "EGS (mjenjač)" },
  ];
  const note = { dropped: false, answered: 1234, before: 12, silent };
  const rows = (given, engineSaid) => (
    plain(ui("partialRows")(t, given, "hr", engineSaid)).map((row) => row.replace(/\u00a0/g, " "))
  );
  assert.deepEqual(rows(note, false), [
    "Moduli koji su odgovorili: 1.234 \u00b7 prošli put: 12",
    "Bez odgovora (2): DME/DDE (motor), EGS (mjenjač)",
  ]);
  // a first read has no earlier count
  assert.equal(rows({ ...note, before: null }, false)[0], "Moduli koji su odgovorili: 1.234");
  // a read before that went the other way says so
  assert.equal(
    rows({ ...note, beforeVia: "cable" }, false)[0],
    "Moduli koji su odgovorili: 1.234 \u00b7 prošli put: 12 (kabelom)",
  );
  assert.ok(rows({ ...note, beforeVia: "adapter" }, false)[0].endsWith("12 (adapterom)"));
  // beside the engine's own warning the engine is not named again
  assert.equal(rows(note, true)[1], "Bez odgovora (1): EGS (mjenjač)");
  assert.deepEqual(rows({ ...note, silent: silent.slice(0, 1) }, true), []);
  assert.deepEqual(rows(undefined, false), []);
  // the notice adds what follows, unless there is no module to name
  const lines = (given) => plain(ui("partialLines")(t, given, "hr"));
  assert.equal(lines(note).length, 3);
  assert.equal(lines(note)[2], t.partialFollows);
  assert.deepEqual(lines({ ...note, dropped: true, silent: [] }), []);
  const en = ui("STRINGS").en.faults;
  assert.deepEqual(plain(ui("partialRows")(en, { ...note, answered: 9 }, "en", true)), [
    "Modules that answered: 9 \u00b7 last time: 12", "No answer (1): EGS (mjenjač)",
  ]);
});

test("how far a panel's values fell stands in its title, the deepest fall of them", () => {
  const panel = { traces: [{ id: "rail" }, { id: "boost" }] };
  const drop = (levels) => [{ at: 3.6, levels }];
  const fall = ui("panelFall");
  const levels = {
    rail: { id: "rail", percent: 12, text: "\u221212\u00a0%" },
    boost: { id: "boost", percent: 24, text: "\u221224\u00a0%" },
    maf: { id: "maf", percent: 40, text: "\u221240\u00a0%" },
  };
  assert.equal(fall(panel, drop(levels)), "\u221224\u00a0%");
  // a panel none of whose values fell, a drop without levels and no drops at all
  assert.equal(fall({ traces: [{ id: "egr" }] }, drop(levels)), null);
  assert.equal(fall(panel, drop({})), null);
  assert.equal(fall(panel, undefined), null);
  // the word and the figure never part
  const said = ui("panelFallWords")(ui("STRINGS").hr.analysis.drop, "\u221224\u00a0%");
  assert.equal(said, "pad\u00a0\u221224\u00a0%");
});

const RUNS = [
  { from: 0, to: 100, seconds: null, at: null, pull: null },
  { from: 80, to: 120, seconds: 11.49, at: 286.85, pull: false, traces: {} },
  { from: 100, to: 200, seconds: 30.04, at: 1184.2, pull: true, traces: {} },
];

test("the card tells all three ranges, a time to one decimal and the state in words", () => {
  const t = ui("STRINGS").hr.analysis.accel;
  const rows = plain(ui("runRows")(t, RUNS, "hr"));
  assert.deepEqual(rows[0], {
    state: "none", range: "0\u2013100\u00a0km/h", word: "nema u snimci", tip: null,
    time: "\u2013", at: null, index: null,
  });
  assert.deepEqual(rows[1], {
    state: "part", range: "80\u2013120\u00a0km/h", word: "gas nije bio do kraja",
    tip: t.tips.part, time: "11,5\u00a0s", at: "od\u00a0287\u00a0s", index: 0,
  });
  // a whole number keeps its decimal, and the rows with a run are counted apart
  assert.equal(rows[2].time, "30,0\u00a0s");
  assert.equal(rows[2].at, "od\u00a01.184\u00a0s");
  assert.deepEqual([rows[2].state, rows[2].index], ["full", 1]);
  const unknown = ui("runRows")(t, [{ ...RUNS[1], pull: null }], "en")[0];
  assert.deepEqual([unknown.state, unknown.time], ["unknown", "11.5\u00a0s"]);
  assert.equal(ui("measuredRuns")({ timers: RUNS }).length, 2);
  assert.equal(ui("measuredRuns")({}).length, 0);
  assert.deepEqual(plain(ui("printedRuns")(t, RUNS, "hr"))[0], [
    "0\u2013100\u00a0km/h", "\u2013", "nema u snimci", "",
  ]);
});

test("a run is charted as a pull of its own, two seconds round it, with its panel on", () => {
  const trace = (id, t, actual) => ({ id, t, actual, setpoint: null, gaps: [] });
  const data = {
    timers: RUNS, pulls: [], power: null, panels: [
      { id: "speed", unit: "km/h", traces: ["speed"], estimate: false },
      { id: "rpm", unit: "", traces: ["rpm"], estimate: false },
    ],
    traces: [trace("speed", [280, 285, 286, 290, 299, 301], [70, 78, 79, 90, 125, 126]),
      trace("rpm", [280, 290, 300], [1, 2, 3])],
  };
  const seen = ui("chartView")(data, { pull: null, run: 0 }, "hr");
  assert.deepEqual(plain(seen.span), [-2, 13.49]);
  const label = "80\u2013120\u00a0km/h \u00b7 11,5\u00a0s";
  assert.deepEqual(plain(seen.run), { seconds: 11.49, label });
  assert.equal(seen.start, 286.85);
  // readings from two seconds before the run to two after, counted from its start
  assert.deepEqual(plain(seen.data.traces[0].t), [-1.85, -0.85, 3.15, 12.15]);
  const t = ui("STRINGS").hr.analysis;
  const marked = (given) => ui("recordingPanels")(t, given).filter((panel) => panel.marked);
  assert.deepEqual(marked(seen.data).map((panel) => panel.id), ["speed"]);
  assert.deepEqual(marked(data), []);
  // the timed panel is drawn before any other, and takes a place among four marked
  const panel = (id, more) => ({ id, traces: [1], marked: true, timed: false, ...more });
  const five = ["power", "boost", "torque", "rpm"].map((id) => panel(id));
  five.push(panel("speed", { timed: true }));
  const picks = ["power", "boost", "torque", "rpm"];
  const shown = plain(ui("shownPicks")(five, picks, []));
  assert.deepEqual(shown, ["power", "boost", "torque", "speed"]);
  const small = ui("drawnPanels")(five, shown, 2).map((one) => one.id);
  assert.deepEqual(plain(small), ["power", "speed"]);
  // without a run the fifth marked panel waits, as before
  five[4].timed = false;
  assert.deepEqual(plain(ui("shownPicks")(five, picks, [])), picks);
  assert.equal(ui("timedBy")(data, { run: 0 }).timed, true);
  assert.equal(ui("timedBy")(data, { run: null }).timed, false);
  // no run asked for, or one the recording does not hold: the whole recording
  assert.equal(ui("chartView")(data, { pull: null, run: null }, "hr").run, undefined);
  assert.equal(ui("chartView")(data, { pull: null, run: 5 }, "hr").run, undefined);
  const pull = plain(ui("runPull")(RUNS[1]));
  assert.deepEqual([pull.from, pull.to, pull.drop.state], [286.85, 298.34, "unchecked"]);
});

const DROP_T = () => ui("STRINGS").hr.analysis.drop;
const fallen = (at, falls, held = []) => ({ state: "drop", at, falls, held });
const unchecked = (why) => ({ state: "unchecked", why });
const spaced = (said) => said.replace(/\u00a0/g, " ");

test("the pulls are counted by how the drop check came out", () => {
  const rail = { id: "rail", before: 1820, after: 1390, percent: 23.63 };
  const pulls = [
    { drop: fallen(3.6, [rail]) }, { drop: { state: "steady" } },
    { drop: unchecked("short") }, { drop: unchecked("short") }, { drop: unchecked("sparse") },
  ];
  assert.deepEqual(plain(ui("dropCounts")(pulls)), {
    total: 5, drops: 1, checked: 2, why: { short: 2, missing: 0, sparse: 1 },
  });
  // the list of recordings says a count only where a pull was checked
  assert.equal(ui("dropsListed")(pulls), 1);
  assert.equal(ui("dropsListed")(pulls.slice(1, 2)), 0);
  assert.equal(ui("dropsListed")(pulls.slice(2)), null);
});

test("the summary never says nought for a drop that was not checked", () => {
  const t = DROP_T();
  const facts = (counts, deviating) => plain(ui("summaryFacts")(t, counts, deviating, "hr"));
  const why = { short: 0, missing: 0, sparse: 0 };
  const all = { total: 8, drops: 8, checked: 8, why };
  assert.deepEqual(facts(all, 0), [
    { n: "8", mark: "drop", text: "s padom pod punim gasom", zero: false },
    { n: "0", mark: "none", text: "s odstupanjem od zadanog", zero: true },
  ]);
  const some = { total: 8, drops: 5, checked: 6, why: { ...why, short: 2 } };
  assert.equal(facts(some, 0)[0].text, "s padom pod punim gasom \u00b7 provjereno 6 od 8");
  const none = { total: 3, drops: 0, checked: 0, why: { ...why, missing: 3 } };
  assert.deepEqual(facts(none, 2)[0], {
    n: "\u2014", mark: "none", text: "pad pod punim gasom nije provjeren", zero: true,
  });
  const said = (counts, deviating, lacking = []) => (
    plain(ui("summarySaid")(t, counts, deviating, lacking, "hr"))
  );
  // a drop stands though no deviation was found; why it came is never said
  assert.deepEqual(said(all, 0), [t.dropNoDeviation]);
  // a deviation that is in no pull with a drop is said to be elsewhere
  assert.deepEqual(said({ ...all, gaps: 1 }, 0), [t.dropDeviationElsewhere]);
  assert.deepEqual(said({ ...all, both: 0 }, 1), [t.dropDeviationElsewhere]);
  // a pull with both needs no sentence, and neither does a car without setpoints
  assert.deepEqual(said({ ...all, gaps: 2, both: 1 }, 1), []);
  assert.deepEqual(said(all, null), []);
  // each reason has its own sentence, the short pulls before the sparse readings
  const mixed = { total: 9, drops: 1, checked: 3, why: { short: 1, missing: 0, sparse: 5 } };
  assert.deepEqual(said({ ...mixed, both: 1 }, 2), [
    "1 vuča je kraća od 4 s, pa pad u njoj nije provjeren.",
    "5 vuča ima prerijetka očitanja, pa pad u njima nije provjeren.",
  ]);
  const sparse = { total: 3, drops: 0, checked: 0, why: { ...why, sparse: 3 } };
  assert.deepEqual(said(sparse, 1), [t.allSparse]);
  assert.deepEqual(said({ ...all, drops: 0 }, 0), [t.nothing]);
  assert.deepEqual(said({ ...all, total: 1, checked: 1, drops: 0 }, 0), [t.nothingOne]);
  // nothing was checked: that nothing was found is not said
  assert.deepEqual(said(none, 0, ["rail", "maf"]), [
    "Snimka nema tlak goriva ni protok zraka; "
      + "za provjeru pada trebaju barem dvije od tri veličine.",
  ]);
  assert.deepEqual(said({ ...some, both: 1 }, 2), [
    "2 vuče su kraće od 4 s, pa pad u njima nije provjeren.",
  ]);
  const en = ui("STRINGS").en.analysis.drop;
  const one = { total: 2, drops: 1, checked: 1, both: 1, why: { ...why, short: 1 } };
  assert.deepEqual(plain(ui("summarySaid")(en, one, 1, [], "en")), [
    "1 pull is shorter than 4 s, so it was not checked for a drop.",
  ]);
});

test("the values a drop check lacks are named, engine speed among them", () => {
  const missing = (ids) => plain(ui("missingValues")(ids.map((id) => ({ id }))));
  assert.deepEqual(missing(["rail", "boost", "maf", "rpm"]), []);
  assert.deepEqual(missing(["boost", "rpm"]), ["rail", "maf"]);
  assert.deepEqual(missing(["rail", "boost", "maf"]), ["rpm"]);
  const t = DROP_T();
  assert.equal(ui("noneOf")(t, ["a"]), "a");
  assert.equal(ui("noneOf")(t, ["a", "b", "c"]), "a, b ni c");
});

test("a pull on the strip says its drop, or why it was not checked, and its deviation", () => {
  const t = DROP_T();
  const said = (drop, gaps = []) => (
    plain(ui("pullFindings")(t, { drop }, gaps, "hr")).map(spaced)
  );
  const falls = [{ id: "boost", percent: 22 }, { id: "rail", percent: 23.63 }];
  const gaps = [{ percent: 20 }, { percent: -38 }];
  assert.deepEqual(said(fallen(3.6, falls), gaps), ["pad \u221224 %", "odstupanje \u221238 %"]);
  assert.deepEqual(said({ state: "steady" }), []);
  assert.deepEqual(said(unchecked("short")), ["pad nije provjeren: kraća od 4 s"]);
  assert.deepEqual(said(unchecked("sparse")), ["pad nije provjeren: prerijetka očitanja"]);
  assert.deepEqual(said(unchecked("missing")), ["pad nije provjeren"]);
});

test("the marks under the strip stand under their pulls, apart when a pull has both", () => {
  const rail = { id: "rail", percent: 24 };
  const pulls = [
    { from: 0, drop: fallen(3, [rail]) }, { from: 10, drop: { state: "steady" } },
    { from: 20, drop: fallen(23, [rail]) }, { from: 30, drop: { state: "steady" } },
  ];
  const places = [10, 30, 50, 70].map((left) => ({ left, width: 4 }));
  const marks = ui("stripMarks")(pulls, places, (pull) => pull.from >= 20);
  assert.deepEqual(plain(marks), [
    { kind: "drop", left: 12, shift: 0 },
    { kind: "drop", left: 52, shift: -6 }, { kind: "deviation", left: 52, shift: 7 },
    { kind: "deviation", left: 72, shift: 0 },
  ]);
});

test("drops and deviations make one list of findings in the order they happened", () => {
  const rail = { id: "rail", percent: 24 };
  const steady = { state: "steady" };
  const pulls = [
    { from: 10, to: 20, drop: fallen(13.6, [rail]) }, { from: 30, to: 40, drop: steady },
  ];
  const gaps = [{ gap: { from: 15, to: 17 }, pull: 0 }, { gap: { from: 2, to: 4 }, pull: -1 }];
  const found = plain(ui("findingsOf")(gaps, pulls));
  assert.deepEqual(found.map((one) => [one.at, one.pull, Boolean(one.drop)]), [
    [2, -1, false], [13.6, 0, true], [15, 0, false],
  ]);
});

test("the chart draws an open pull's drop with its levels, else only the moments", () => {
  const t = DROP_T();
  const rail = { id: "rail", before: 1820, after: 1390, percent: 23.63 };
  const steady = { state: "steady" };
  const pulls = [
    { from: 10, to: 20, drop: fallen(13.62, [rail]) }, { from: 30, to: 40, drop: steady },
    { from: 50, to: 60, drop: fallen(55, [rail]) },
  ];
  const drawn = (open) => plain(ui("drawnDrops")(t, pulls, open, "hr"));
  assert.deepEqual(drawn(null), [{ at: 13.62, levels: {} }, { at: 55, levels: {} }]);
  assert.deepEqual(drawn(1), []);
  const [own] = drawn(0);
  assert.equal(own.at, 3.62);
  assert.equal(own.flag, "Pad \u00b7 3,6 s");
  assert.equal(spaced(own.levels.rail.text), "\u221224 %");
  assert.equal(own.levels.rail.before, 1820);
  // the panels of the values that fell show themselves
  assert.deepEqual(plain(ui("droppedPanels")(pulls)), ["rail"]);
  const air = { id: "maf", percent: 12 };
  assert.deepEqual(plain(ui("droppedPanels")([{ drop: fallen(1, [air, rail]) }])), ["air", "rail"]);
  assert.deepEqual(plain(ui("droppedPanels")([pulls[1]])), []);
});

test("the table of a drop keeps the values that did not fall and those not recorded", () => {
  const t = DROP_T();
  const names = ui("STRINGS").hr.analysis.panelNames;
  const rail = { id: "rail", before: 1820, after: 1390, percent: 23.63 };
  const boost = { id: "boost", before: 256, after: 250, percent: 2.34 };
  const traces = [{ id: "rail", unit: "bar" }, { id: "boost", unit: "kPa" }];
  // a recorded value that could not be compared round the drop is not called missing
  const sparse = plain(ui("dropRows")(t, names, fallen(3.6, [rail]), traces, "hr"));
  assert.deepEqual([sparse[1].said, sparse[2].said], ["premalo očitanja", "nema u snimci"]);
  // the two medians of a row have as many decimals as each other
  const pair = (before, after) => plain(ui("levelPair")(before, after, "hr"));
  assert.deepEqual(pair(2462, 1976.2), ["2.462,0", "1.976,2"]);
  assert.deepEqual(pair(2462, 1976.04), ["2.462", "1.976"]);
  assert.deepEqual(pair(null, 1976), ["\u2014", "1.976"]);
  const rows = plain(ui("dropRows")(t, names, fallen(3.6, [rail], [boost]), traces, "hr"));
  const told = rows.map((row) => [row.label, row.before, row.after, spaced(row.said), row.none]);
  assert.deepEqual(told, [
    ["Tlak u railu", "1.820 bar", "1.390 bar", "\u221224 %", false],
    ["Tlak punjenja", "256 kPa", "250 kPa", "bez pada", true],
    ["Protok zraka", "\u2014", "\u2014", "nema u snimci", true],
  ]);
});

test("a panel whose value fell in a drop shows itself like one with a deviation", () => {
  const t = ui("STRINGS").en.analysis;
  const rail = { id: "boost", percent: 20 };
  const pulls = [{ from: 0, to: 5, drop: fallen(3, [rail]) }];
  const panels = ui("recordingPanels")(t, { ...PANEL_DATA, pulls });
  const of = (id) => panels.find((panel) => panel.id === id);
  assert.deepEqual([of("boost").falls, of("boost").marked], [true, true]);
  assert.deepEqual([of("positions").deviates, of("positions").marked], [true, true]);
  assert.equal(of("rpm").marked, false);
  assert.deepEqual(plain(ui("shownPicks")(panels, ["rpm"], [])), ["boost", "rpm", "positions"]);
  // an open pull counts only its own drop
  const calm = ui("recordingPanels")(t, { ...PANEL_DATA, pulls, dropped: [] });
  assert.equal(calm.find((panel) => panel.id === "boost").marked, false);
});

test("a picture and the print say an open pull's drop in one sentence", () => {
  const t = DROP_T();
  const names = ui("STRINGS").hr.analysis.panelNames;
  const falls = [
    { id: "rail", before: 1820, after: 1390, percent: 23.63 }, { id: "boost", percent: 22.2 },
  ];
  const pull = { from: 72, to: 78.3, drop: fallen(75.62, falls) };
  const line = plain(ui("dropLine")(t, names, pull, "hr"));
  assert.equal(
    spaced(`${line.lead}: ${line.text}`),
    "Pad pod punim gasom: tlak u railu \u221224 %, tlak punjenja \u221222 %, "
      + "3,6 s nakon početka punog gasa.",
  );
  assert.equal(ui("dropLine")(t, names, { drop: { state: "steady" } }, "hr"), null);
  assert.equal(ui("dropLine")(t, names, undefined, "hr"), null);
  // the printed table has a row for each pull with a drop
  const pulls = [{ from: 0, to: 5, drop: { state: "steady" } }, pull];
  const start = new Date(2026, 11, 23, 17, 40, 0);
  const rows = plain(ui("printedDrops")(names, pulls, start, "hr"));
  assert.deepEqual(rows.map((row) => row.map(spaced)), [
    ["2", "17:41:12", "3,6 s", "Tlak u railu \u221224 %, Tlak punjenja \u221222 %"],
  ]);
  // the deepest fall is named first, whatever order the values came in
  const swapped = { ...pull, drop: fallen(75.62, [...falls].reverse()) };
  assert.equal(ui("dropLine")(t, names, swapped, "hr").text, line.text);
  // a picture of the whole recording says in how many pulls a drop is
  const whole = (given) => plain(ui("dropsLine")(t, given, "hr"));
  assert.deepEqual(whole(pulls), { lead: null, text: "Pad pod punim gasom u 1 od 2 vuče." });
  const short = { from: 80, to: 82, drop: unchecked("short") };
  const checked = "Pad pod punim gasom u 1 od 2 provjerene vuče.";
  assert.equal(whole([...pulls, short]).text, checked);
  // the word follows the second number, and one pull is not counted at all
  const many = (count) => Array.from({ length: count }, () => pull);
  assert.equal(whole(many(5)).text, "Pad pod punim gasom u 5 od 5 vuča.");
  const steady = Array.from({ length: 4 }, () => pulls[0]);
  assert.equal(whole([pull, ...steady]).text, "Pad pod punim gasom u 1 od 5 vuča.");
  assert.equal(whole(many(21)).text, "Pad pod punim gasom u 21 od 21 vuče.");
  assert.equal(whole([...many(5), short]).text, "Pad pod punim gasom u 5 od 5 provjerenih vuča.");
  assert.equal(whole(many(1)).text, "Pad pod punim gasom u jedinoj vuči.");
  assert.equal(whole([...many(1), short]).text, "Pad pod punim gasom u jedinoj provjerenoj vuči.");
  const english = ui("STRINGS").en.analysis.drop;
  assert.equal(
    ui("dropsLine")(english, many(2), "en").text, "Drop at full throttle in 2 of 2 pulls.",
  );
  assert.equal(whole(pulls.slice(0, 1)), null);
  // the chart on paper is of the deepest fall
  const air = { id: "maf", percent: 31 };
  const deeper = { from: 90, to: 99, drop: fallen(94, [air]) };
  const deepest = plain(ui("deepestDrop")([...pulls, deeper]));
  assert.deepEqual([deepest.pull, deepest.fall.id], [2, "maf"]);
  assert.equal(ui("deepestDrop")(pulls.slice(0, 1)), null);
});

test("a dotted line has a point on every reading, another only on the lone ones", () => {
  const colors = { actual: "#000", b: "#111", c: "#222" };
  const values = [1, 2, null, 3, null, 4, 5];
  const filter = (line) => {
    const [, series] = ui("chartSeries")([line], colors);
    return plain(series.points.filter({ data: [[], values] }, 1));
  };
  assert.deepEqual(filter({ dotted: true }), [0, 1, 3, 5, 6]);
  assert.deepEqual(filter({}), [3]);
  assert.equal(ui("chartSeries")([{}], colors)[1].points.filter({ data: [[], [1, 2]] }, 1), null);
  // the commanded line of a value has only its lone samples too
  const asked = ui("chartSeries")([{ setpoint: [1] }], colors)[2];
  assert.deepEqual(plain(asked.points.filter({ data: [[], [], values] }, 2)), [3]);
});

test("a software comparison says its counts, states and differing fields", () => {
  const t = ui("STRINGS").hr.versions.compare;
  const field = (kind, label, before, now, unit = null) => ({ kind, label, before, now, unit });
  const comparison = {
    time: "2026-12-21T10:02:11",
    counts: { changed: 1, silent: 1, same: 9 },
    modules: [
      { address: 18, name: "DME/DDE (motor)", state: "changed", fields: [
        field("date", null, "2023-04-24", "2026-02-24"),
        field("unit", "SWFL 00003A61", null, "001.000.004", "new"),
        field("unit", "BTLD 00001B22", "002.000.001", null, "removed"),
        field("cvn", null, "5E0A71C2", "A91B33F0"),
      ] },
      { address: 24, name: "EGS (mjenjač)", state: "same", fields: [] },
      { address: 41, name: "DSC (kočnice/stabilnost)", state: "silent", fields: [] },
    ],
  };
  // a state no module is in is told as zero, in the fixed order
  assert.equal(
    ui("comparedCounts")(t, comparison.counts, "hr"),
    "Promijenjeno: 1 · Novi moduli: 0 · Bez odgovora: 1 · Bez promjene: 9",
  );
  const told = plain(ui("comparedGroups")(t, comparison, "hr"));
  assert.deepEqual(told.same, ["EGS (mjenjač)"]);
  assert.deepEqual(told.groups.map((group) => [group.word, group.mark]), [
    ["Promijenjeno", "caution"], ["Bez odgovora", "hollow"],
  ]);
  const day = (iso) => ui("dayText")(iso, "hr");
  const [was, is] = [day("2023-04-24"), day("2026-02-24")];
  assert.deepEqual(told.groups[0].fields, [
    { label: "Zadnje programiranje", before: was, now: is, note: null },
    { label: "SWFL 00003A61", before: "–", now: "001.000.004", note: "nova jedinica" },
    { label: "BTLD 00001B22", before: "002.000.001", now: "–", note: "uklonjena jedinica" },
    { label: "CVN", before: "5E0A71C2", now: "A91B33F0", note: null },
  ]);
  assert.equal(ui("comparedDay")(comparison.time, "hr"), day("2026-12-21"));
  // two reads of one day are told apart by the hour, another day needs none
  const read = (time) => ({ time });
  const data = {
    compared: [read("2026-12-24T09:15:00"), read("2026-12-21T10:02:11")],
    report: read("2026-12-24T18:40:00"),
  };
  assert.deepEqual(plain(ui("comparedTimes")(data, "hr")), [
    `${day("2026-12-24")} 09:15`, day("2026-12-21"), `${day("2026-12-24")} 18:40`,
  ]);
});

test("two recordings are compared by their figures, without a verdict", () => {
  const t = ui("STRINGS").hr.analysis;
  const run = (from, to, seconds, pull) => ({ from, to, seconds, pull, at: seconds && 10 });
  const pull = (from, to, fell) => ({
    from, to, traces: {},
    drop: fell ? { state: "drop", at: from + 1, falls: [{ id: "boost", percent: fell }] }
      : { state: "steady" },
  });
  const line = (id, setpoint) => ({
    id, label: id, unit: "", t: [0, 1, 2, 11, 12, 13], actual: [1, 2, 3, 4, 5, 6], setpoint,
    gaps: [],
  });
  const recording = (pulls, timers, kw) => ({
    pulls, timers, car_known: true, power: { best_kw: kw, trace: null }, vin: null,
    traces: [line("boost", null)], panels: [{ id: "boost", unit: "kPa", traces: ["boost"] }],
  });
  const a = recording(
    [pull(0, 5, 0), pull(10, 13, 34)],
    [run(0, 100, 11.52, true), run(80, 120, 7.9, false), run(100, 200, null, null)], 95.4,
  );
  const b = recording(
    [pull(0, 2, 0)],
    [run(0, 100, 9.8, true), run(80, 120, 6.4, true), run(100, 200, null, null)], 118.2,
  );
  // the older recording is A, whichever was chosen first
  const names = ["drive_20261223_140500.csv", "drive_20261222_183000.csv"];
  assert.deepEqual(plain(ui("pairNames")(names)), [names[1], names[0]]);
  // also when the older one is of the simulated car, whose name has a word more
  const sim = ["drive_20261223_140500.csv", "drive_SIM_20261201_100000.csv"];
  assert.deepEqual(plain(ui("pairNames")(sim)), [sim[1], sim[0]]);
  // pulls that could not be checked for a drop say nothing of one
  const blind = { state: "unchecked", why: "missing" };
  const unchecked = { ...b, pulls: b.pulls.map((one) => ({ ...one, drop: blind })) };
  assert.equal(ui("pairFigures")(unchecked).drops, null);
  const ways = ui("STRINGS").hr.adapter;
  const rows = plain(ui("pairRows")(t, [a, b], "hr", ways));
  // made in different ways, the first row says so; alike or unsaid, there is none
  const byWay = (first, second) => (
    plain(ui("pairRows")(t, [{ ...a, via: first }, { ...b, via: second }], "hr", ways))
  );
  assert.deepEqual(byWay("cable", "adapter")[0], {
    label: "Preko", a: "ENET kabel", b: "OBD adapter", diff: "\u2013", muted: true,
    notes: [null, null],
  });
  assert.equal(byWay("cable", "adapter").length, rows.length + 1);
  assert.equal(byWay("cable", "cable").length, rows.length);
  assert.equal(byWay("adapter", undefined).length, rows.length);
  const said = rows.map((row) => [row.a, row.b, row.diff, row.muted]);
  assert.deepEqual(said, [
    // the count of pulls is never subtracted
    ["2", "1", "–", true],
    ["1", "0", "−1", false],
    // the car gave nothing to compare with: the deviation was not looked for
    ["–", "–", "–", true],
    ["oko 95\u00a0kW", "oko 118\u00a0kW", "+23\u00a0kW", false],
    ["11,5\u00a0s", "9,8\u00a0s", "−1,7\u00a0s", false],
    ["7,9\u00a0s", "6,4\u00a0s", "nije usporedivo", true],
    ["–", "–", "–", true],
  ]);
  assert.deepEqual(rows[5].notes, ["gas nije bio do kraja", null]);
  assert.equal(ui("signedText")(0.04, 1, "hr"), "0,0");
  // the pull first shown has the deepest drop, or else is the longest
  assert.equal(ui("firstPairPull")(a.pulls), 1);
  assert.equal(ui("firstPairPull")([pull(0, 2, 0), pull(5, 9, 0), pull(20, 21, 0)]), 1);
  assert.equal(ui("firstPairPull")([]), null);
  const c = t.compare;
  const cars = (one, two) => [{ ...a, vin: one }, { ...b, vin: two }];
  const real = [{ sim: false }, { sim: false }];
  assert.deepEqual(plain(ui("pairWarnings")(c, cars("X", "Y"), real)), [c.differentCars]);
  // a chassis number that is not known says nothing about the car
  assert.deepEqual(plain(ui("pairWarnings")(c, cars("X", null), real)), []);
  const mixed = plain(ui("pairWarnings")(c, cars("X", "X"), [{ sim: true }, { sim: false }]));
  assert.deepEqual(mixed, [c.oneSimulated]);
  const made = [{ sim: true }, { sim: true }];
  assert.deepEqual(plain(ui("pairWarnings")(c, cars("X", "X"), made)), []);
  // A's line and B's, counted from the start of each pull; B's is the dashed one
  const [panel] = plain(ui("pairPanels")(t, [a, b], [1, 0]));
  assert.deepEqual(panel.traces.map((one) => [one.label, one.dashed, one.t[0]]), [
    ["A", false, 1], ["B", true, 0],
  ]);
  assert.deepEqual(plain(ui("pairSpan")([a, b], [1, 0])), [-1, 4]);
  // a value only one recording has is not drawn
  const bare = { ...b, traces: [] };
  assert.deepEqual(plain(ui("pairPanels")(t, [a, bare], [1, 0]))[0].traces, []);
  // of a panel with several values, the first that both have, and the same one
  const several = (ids) => ({
    ...a, traces: ids.map((id) => line(id, null)),
    panels: [{ id: "positions", unit: "%", traces: ["pedal", "egr", "vanes"] }],
  });
  const mixedPanels = [several(["pedal", "egr"]), several(["egr", "vanes"])];
  const [positions] = plain(ui("pairPanels")(t, mixedPanels, [1, 1]));
  assert.deepEqual(positions.traces.map((one) => one.id), ["egr", "egr"]);
  // panels are matched by what they are, not by where they stand
  const turned = several(["egr"]);
  turned.panels = [{ id: "boost", unit: "kPa", traces: ["boost"] }, ...turned.panels];
  const [matched] = plain(ui("pairPanels")(t, [several(["egr"]), turned], [1, 1]));
  assert.deepEqual(matched.traces.map((one) => one.id), ["egr", "egr"]);
  // a panel the other recording does not have at all is not drawn
  const fewer = { ...several(["egr"]), panels: [] };
  assert.deepEqual(plain(ui("pairPanels")(t, [several(["egr"]), fewer], [1, 1]))[0].traces, []);
});

test("the adapter's steps say where connecting stopped, and the bar what it goes through", () => {
  const a = ui("STRINGS").hr.adapter;
  const states = (check, busy) => (
    plain(ui("adapterSteps")(a, check, busy, "/dev/cu.OBDII")).map((step) => step.state)
  );
  assert.deepEqual(states(undefined, false), ["", "", ""]);
  assert.deepEqual(states(undefined, true), ["now", "", ""]);
  assert.deepEqual(states({ link: "ELM327" }, false), ["done", "done", "done"]);
  const failed = (step) => ({ adapterFailed: { step, text: "x" } });
  assert.deepEqual(states(failed("device"), false), ["fail", "", ""]);
  assert.deepEqual(states(failed("adapter"), false), ["done", "fail", ""]);
  assert.deepEqual(states(failed("car"), false), ["done", "done", "fail"]);
  const [first] = plain(ui("adapterSteps")(a, failed("device"), false, "/dev/cu.OBDII"));
  assert.equal(first.title, "Uređaj se ne može otvoriti");
  assert.ok(first.detail.startsWith("/dev/cu.OBDII je zauzet"));
  // what the system said stands apart from the advice, at whichever step failed
  assert.equal(first.said, "x");
  const second = plain(ui("adapterSteps")(a, failed("adapter"), false, "/dev/cu.OBDII"))[1];
  assert.deepEqual([second.said, second.detail.includes("x)")], ["x", false]);
  // the advice for a device follows the reason, and is the general one without it
  const advice = (reason) => {
    const check = { adapterFailed: { step: "device", text: "x", reason } };
    return plain(ui("adapterSteps")(a, check, false, "/dev/cu.OBDII"))[0].detail;
  };
  assert.ok(advice("missing").startsWith("Uređaj /dev/cu.OBDII ne postoji. Provjeri putanju"));
  assert.ok(advice("busy").startsWith("/dev/cu.OBDII je zauzet. Zatvori drugi program"));
  assert.equal(advice("denied"), "Sonda nema dopuštenje otvoriti /dev/cu.OBDII.");
  assert.equal(advice("other"), first.detail);
  assert.equal(advice(null), first.detail);
  // a check that could not be made at all leaves the steps as they were
  assert.deepEqual(states(null, false), ["", "", ""]);
  // the remembered device when it is listed, the typed path when it is not
  const devices = [{ path: "/dev/cu.a" }, { path: "/dev/cu.b" }];
  const chosen = ui("chosenDevice");
  assert.equal(chosen(devices, "/dev/cu.b", false), "/dev/cu.b");
  assert.equal(chosen(devices, "/dev/cu.gone", false), "typed");
  assert.equal(chosen(devices, "", false), "/dev/cu.a");
  assert.equal(chosen([], "", false), "typed");
  assert.equal(chosen(devices, "/dev/cu.b", true), "typed");
  const via = (conn) => ui("viaText")(a, conn);
  assert.equal(via({ via: "cable" }), "ENET kabel");
  assert.equal(via({ via: "adapter", kind: "usb" }), "OBD adapter · USB");
  assert.equal(via({ via: "adapter", kind: "bluetooth" }), "OBD adapter · Bluetooth");
  // a kind the system does not tell is not made up
  assert.equal(via({ via: "adapter", kind: "other" }), "OBD adapter");
  assert.equal(via({ via: null }), null);
  assert.equal(ui("viaState")(a, "Spojeno", { via: "adapter" }), "Spojeno · adapter");
  assert.equal(ui("viaState")(a, "Spojeno", { via: "cable" }), "Spojeno · kabel");
  assert.equal(ui("viaState")(a, "Nije provjereno", { via: null }), "Nije provjereno");
});

test("a comparison's picture and page name both recordings, and the head makes room", () => {
  const t = ui("STRINGS").hr;
  const names = ["drive_20261221_173057.csv", "drive_20261222_182426.csv"];
  const both = [{ pulls: new Array(14).fill({}) }, { pulls: new Array(8).fill({}) }];
  const legend = plain(ui("pairLegend")(t.analysis, t.shelf, { names, both, pulls: [4, 6] }, "hr"));
  assert.deepEqual(legend.map((row) => row.replace(/\u00a0/g, " ")), [
    "Ponedjeljak, 21. 12. 2026. u 17:30 \u00b7 vuča 5 od 14",
    "Utorak, 22. 12. 2026. u 18:24 \u00b7 vuča 7 od 8",
  ]);
  // a recording without pulls is named by its day alone
  const bare = { names, both: [both[0], { pulls: [] }], pulls: [4, null] };
  const named = plain(ui("pairLegend")(t.analysis, t.shelf, bare, "hr"));
  assert.equal(named[1].replace(/\u00a0/g, " "), "Utorak, 22. 12. 2026. u 18:24");
  // each row has its car's number when the cars differ; one car is said once
  const vins = (a, b) => plain(ui("pairVins")(t, [{ vin: a }, { vin: b }]));
  assert.deepEqual(vins("TESTCAR0000000001", "TESTCAR0000000002"), {
    rows: ["VIN TESTCAR0000000001", "VIN TESTCAR0000000002"], under: null,
  });
  assert.deepEqual(vins("TESTCAR0000000001", "TESTCAR0000000001"), {
    rows: [null, null], under: "VIN TESTCAR0000000001",
  });
  assert.deepEqual(vins(null, "TESTCAR0000000002").rows, [null, "VIN TESTCAR0000000002"]);
  assert.deepEqual(vins(undefined, undefined), { rows: [null, null], under: null });
  // two rows and the small line take the place of the one line under the title
  const m = ui("PICTURE");
  const room = ui("legendRoom");
  assert.equal(room({ legend: ["a", "b"] }), m.subLine + m.footLine);
  assert.equal(room({}), 0);
  const layout = ui("pictureLayout");
  const [plain1, with2] = [layout(2, 0, false), layout(2, 0, false, room({ legend: ["a", "b"] }))];
  assert.equal(with2.tops[0] - plain1.tops[0], m.subLine + m.footLine);
  assert.equal(with2.height - plain1.height, m.subLine + m.footLine);
});
