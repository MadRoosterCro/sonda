// The comparison of two software reads on the Software screen, "before and now"
// (design system, components/ScreenSoftverUsporedba). The app's Rust side finds
// what differs; nothing here reads the car.

// The states a module can be in beside "same", in the order their counts are told,
// with the kind of status mark each gets.
const COMPARED_STATES = { changed: "caution", new: "caution", silent: "hollow" };
const NO_VALUE = "\u2013";
// Focus finds the switch again after the screen is drawn anew.
const COMPARE_IDS = { now: "versions-now", diff: "versions-diff", before: "versions-before" };

const ISO_DAY = "2026-12-24".length;

// The day of a read, from its moment as the report holds it.
function comparedDay(time, locale) {
  return dayText(String(time || "").slice(0, ISO_DAY), locale);
}

// When each read was, the one made now last: its day, and the hour too where two
// of them are of one day and the day alone would not tell them apart.
function comparedTimes(data, locale) {
  const times = [...data.compared.map((comparison) => comparison.time), data.report.time];
  const day = (time) => String(time || "").slice(0, ISO_DAY);
  const shared = (time) => times.filter((other) => day(other) === day(time)).length > 1;
  return times.map((time) => {
    const clock = shared(time) ? clockTime(time, locale) : "";
    return [comparedDay(time, locale), clock].filter(Boolean).join(" ");
  });
}

// "Changed: 1 · New modules: 1 · No answer: 1 · Unchanged: 9"
function comparedCounts(t, counts, locale) {
  const said = [...Object.keys(COMPARED_STATES), "same"];
  return said.map((state) => t.counts[state](formatNumber(counts[state] || 0, locale))).join(DOT);
}

// One field that differs as its row says it: the label and both values, with the
// word for a unit that is new or was removed under the side that lacks nothing.
function comparedField(t, field, locale) {
  const labels = { date: t.programmed, calid: t.calidShort, cvn: t.cvnShort };
  const value = (given) => {
    if (given === null) return NO_VALUE;
    return field.kind === "date" ? dayText(given, locale) : given;
  };
  return {
    label: field.kind === "unit" ? field.label : labels[field.kind],
    before: value(field.before), now: value(field.now),
    note: field.unit ? t.units[field.unit] : null,
  };
}

// The modules that are not what they were, each with its fields, and the names of
// those that are.
function comparedGroups(t, comparison, locale) {
  const differing = comparison.modules.filter((module) => module.state !== "same");
  return {
    groups: differing.map((module) => ({
      name: module.name, address: module.address,
      word: t.states[module.state], mark: COMPARED_STATES[module.state],
      fields: module.fields.map((field) => comparedField(t, field, locale)),
    })),
    same: comparison.modules.filter((module) => module.state === "same").map((one) => one.name),
  };
}

function comparedCell(text, side, note) {
  const cell = el("td", "mono", text);
  cell.dataset.k = side;
  if (note) cell.append(el("small", "", note));
  return cell;
}

// The table: a row for each module that differs, and under it its fields.
function comparedTable(t, groups, heads) {
  const table = el("table", "sd-cmp");
  const top = el("tr");
  top.append(el("th", "", t.moduleField), ...heads.map((head) => {
    const cell = el("th");
    cell.append(...head);
    return cell;
  }));
  const body = el("tbody");
  for (const group of groups) {
    const row = el("tr", "sd-cmp__group");
    const cell = el("td");
    cell.colSpan = heads.length + 1;
    cell.append(...moduleLabel(group), status(group.mark, group.word));
    row.append(cell);
    body.append(row);
    for (const field of group.fields) {
      const line = el("tr");
      line.append(
        el("td", "k", field.label), comparedCell(field.before, t.before),
        comparedCell(field.now, t.now, field.note),
      );
      body.append(line);
    }
  }
  const head = el("thead");
  head.append(top);
  table.append(head, body);
  return table;
}

// The day of the earlier read in the head of its column: a choice among the reads
// when there are several.
function beforeHead(t, times, chosen, choose) {
  const compared = times.slice(0, -1);
  if (compared.length < 2) return [`${t.before}${DOT}${compared[0]}`];
  const select = el("select", "sd-input sd-input--text");
  select.id = COMPARE_IDS.before;
  select.setAttribute("aria-label", t.before);
  compared.forEach((when, index) => {
    const option = el("option", "", when);
    option.value = String(index);
    option.selected = index === chosen;
    select.append(option);
  });
  select.addEventListener("change", () => choose(Number(select.value)));
  return [`${t.before}${DOT}`, select];
}

// The comparison on paper: the counts, and the same rows as on the screen, a
// module's own row saying its state in words.
function printedCompare(t, data, before, locale) {
  const comparison = data.compared[before];
  const told = comparedGroups(t, comparison, locale);
  const rows = told.groups.flatMap((group) => [
    [el("b", "", group.name), group.word, ""],
    ...group.fields.map((field) => [
      field.label, field.before, [field.now, field.note].filter(Boolean).join(DOT),
    ]),
  ]);
  const times = comparedTimes(data, locale);
  const day = times[before];
  const heads = [t.moduleField, `${t.before}${DOT}${day}`, `${t.now}${DOT}${times.at(-1)}`];
  return [
    el("div", "", comparedCounts(t, comparison.counts, locale)),
    rows.length ? printTable(heads, rows, [1, 2]) : el("div", "", t.nothing(day)),
  ];
}

// The switch between the read as it is and what changed since an earlier one.
function compareSwitch(t, view, usable, show) {
  const seg = segmentGroup(t.viewLabel, true);
  const now = segment(COMPARE_IDS.now, t.now, view !== "diff", () => show("now"));
  const diff = segment(COMPARE_IDS.diff, t.beforeNow, view === "diff", () => show("diff"));
  diff.disabled = !usable;
  if (!usable) setTip(seg, t.first);
  seg.append(now, diff);
  return seg;
}

// What changed since the chosen earlier read: the counts, the table or the
// sentence that nothing did, the modules without a change folded away, and a note.
// A narrow window's table has no head, so there the two reads stand above it.
function versionsDiff(t, data, locale, compare) {
  const compared = data.compared;
  const chosen = compared[compare.before] ? compare.before : 0;
  const told = comparedGroups(t, compared[chosen], locale);
  const times = comparedTimes(data, locale);
  const heads = [
    beforeHead(t, times, chosen, compare.choose), [`${t.now}${DOT}${times.at(-1)}`],
  ];
  const above = (parts) => {
    const line = el("p", "note");
    line.append(...parts);
    return line;
  };
  const parts = [el("p", "note", comparedCounts(t, compared[chosen].counts, locale))];
  if (told.groups.length) {
    const table = comparedTable(t, told.groups, compare.narrow ? [[t.before], [t.now]] : heads);
    table.classList.toggle("sd-cmp--stack", compare.narrow);
    const pane = el("section", "sd-pane");
    pane.append(table);
    if (compare.narrow) parts.push(above([...heads[0], DOT, ...heads[1]]));
    parts.push(pane);
  } else {
    const nothing = panel(el("p", "", t.nothing(times[chosen])));
    if (compared.length > 1) nothing.append(above(heads[0]));
    parts.push(nothing);
  }
  if (told.same.length) {
    const details = el("details", "sd-details");
    const list = el("div");
    told.same.forEach((name) => list.append(name, el("br")));
    details.append(el("summary", "", t.sameFolded(formatNumber(told.same.length, locale))), list);
    parts.push(details);
  }
  parts.push(el("p", "sd-note", t.changeNote));
  return parts;
}
