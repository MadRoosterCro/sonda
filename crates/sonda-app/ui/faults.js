// The fault list: faults grouped by module, with a filter. The first part has no
// DOM in it, so it can be tested alone.

const FAULT_FILTERS = ["all", "active"];
const CHEVRON = { open: "\u25be", closed: "\u25b8" };
const CLEAN_ROW_ID = "fault-group-clean";
// The language of the descriptions in the core's table. They are never translated.
const MEANING_LANG = "en";

function filterId(filter) {
  return `fault-filter-${filter}`;
}

// How many faults of each kind a list holds, in the order they are listed.
function kindCounts(faults) {
  return KIND_ORDER.map((kind) => faults.filter((fault) => fault.kind === kind).length);
}

// The short name of a module and what it does: "DME/DDE (engine)" is two parts.
function moduleParts(name) {
  const found = /^(.*?)\s*\(([^)]*)\)\s*$/.exec(name);
  return found ? { short: found[1], role: found[2] } : { short: name, role: "" };
}

// Which kinds of trouble a module comes first for: an active fault, then a stored
// one, then a historic one. Engine, gearbox and stability lead among equals.
function groupOrder(a, b) {
  const place = (list, item) => (list.indexOf(item) + 1 || list.length + 1);
  const worst = (module) => kindCounts(module.faults).findIndex((count) => count > 0);
  const key = (module) => [worst(module), place(MODULES_FIRST, module.address), module.address];
  const [x, y] = [key(a), key(b)];
  return x[0] - y[0] || x[1] - y[1] || x[2] - y[2];
}

// The modules sorted into what the list shows: groups with faults, modules that did
// not answer, and modules without faults. `filter` "active" keeps only active faults
// and the groups that have one.
function faultGroups(modules, filter) {
  const place = (fault) => KIND_ORDER.indexOf(fault.kind);
  const kept = (fault) => filter !== "active" || fault.kind === "active";
  const groups = modules
    .filter((module) => module.faults.some(kept))
    .sort(groupOrder)
    .map((module) => ({
      module,
      counts: kindCounts(module.faults),
      faults: module.faults.filter(kept).sort((a, b) => place(a) - place(b)),
    }));
  const rest = modules.filter((module) => !module.faults.length);
  return {
    groups,
    // a module that did not answer is said under every filter: it was not read
    silent: rest.filter((module) => module.note),
    clean: filter === "active" ? [] : rest.filter((module) => !module.note),
  };
}

// The figures on the filter and in the empty state: all faults, and each kind.
function faultTotals(modules) {
  const [active, stored, historic] = kindCounts(modules.flatMap((module) => module.faults));
  return { all: active + stored + historic, active, stored, historic };
}

// A word given in its forms, as the function of the plural rule that `counted` takes.
function wordOf(forms) {
  return (rule) => forms[rule] || forms.other;
}

// The kinds a list has, each with its count: "2 active", "1 stored".
function kindTexts(t, counts, locale) {
  const parts = KIND_ORDER.map((kind, index) => {
    return counts[index] ? counted(wordOf(t.kindWords[kind]), counts[index], locale) : null;
  });
  return parts.filter(Boolean);
}

// "2 active · 1 stored": the kinds a module has.
function countsText(t, counts, locale) {
  return kindTexts(t, counts, locale).join(" \u00b7 ");
}

function faultFilterOf(value) {
  return FAULT_FILTERS.includes(value) ? value : FAULT_FILTERS[0];
}

// What a fault's code means, as one line: the table's words for this module, or
// that the code is known only for other modules, or that it is not known at all.
function meaningText(t, fault) {
  if (fault.meaning) return fault.meaning.text;
  return possibleOf(fault).length ? t.unconfirmed : t.unknown;
}

// What the code means for other kinds of module, when it is not known for this one.
function possibleOf(fault) {
  return fault.meaning ? [] : fault.possible || [];
}

// What the code may mean, as one line for the printed page; empty when there is none.
function possibleText(t, fault) {
  const maybe = possibleOf(fault).map(({ text, module }) => `${text} (${module})`);
  return maybe.length ? `${t.possible(maybe.length)}: ${maybe.join("; ")}` : "";
}

// The car's flags that the row itself does not show. The lamp has its own mark, and
// the core says it last.
function otherFlags(fault) {
  return fault.lamp ? fault.status_text.slice(0, -1) : fault.status_text;
}

// Whether a fault's row opens: only when there is something under it.
function faultOpens(fault) {
  return possibleOf(fault).length + otherFlags(fault).length > 0;
}

function faultRowId(module, fault) {
  return `fault-row-${module.address}-${fault.code}`;
}

// ---- drawing ----

// In a narrow window the table stacks: code and state above, description below.
function setStacked(table) {
  table.classList.toggle("sd-faults--stack", Boolean(narrowQuery && narrowQuery.matches));
}

if (narrowQuery) {
  narrowQuery.addEventListener("change", () => {
    document.querySelectorAll("table.sd-faults--plain").forEach(setStacked);
  });
}

// Draws again and puts the focus back on what was used, since drawing replaces it.
function redrawKeeping(id, redraw) {
  redraw();
  const again = document.getElementById(id);
  if (again) again.focus();
}

// Makes a row open and close what is under it, by a click or one of `keys`. A click
// or key on a control inside the row is that control's own, and so is a click that
// ends a selection of text.
function opensUnder(row, id, open, keys, toggle) {
  row.id = id;
  row.tabIndex = 0;
  row.setAttribute("aria-expanded", String(open));
  row.addEventListener("click", (event) => {
    if (event.target.closest("button, [data-tip]")) return;
    if (String(getSelection()) === "") toggle();
  });
  row.addEventListener("keydown", (event) => {
    if (event.target !== row || !keys.includes(event.key)) return;
    event.preventDefault();
    toggle();
  });
}

// A row that opens and closes its group, by click, Enter or Space.
function groupRow(id, open, toggle, parts) {
  const row = el("tr", "sd-faults__group");
  opensUnder(row, id, open, ["Enter", " "], toggle);
  const cell = el("td");
  cell.colSpan = 3;
  cell.append(el("span", "sd-faults__chev", open ? CHEVRON.open : CHEVRON.closed), ...parts);
  row.append(cell);
  return row;
}

function moduleLabel(module) {
  const { short, role } = moduleParts(module.name);
  const address = "0x" + module.address.toString(16).toUpperCase().padStart(2, "0");
  const parts = [`${short} `, code(address, true)];
  if (role) parts.push(el("span", "group-role", ` \u00b7 ${role}`));
  return parts;
}

// The first line of a fault's description: what its code means and, when the car
// asks for it, the lamp.
function meaningLine(t, fault, locale) {
  const line = el("div", fault.meaning ? "" : "muted");
  const words = el("span", "", meaningText(t, fault));
  line.append(words);
  if (fault.meaning) {
    words.lang = MEANING_LANG;
    const foreign = !locale.startsWith(MEANING_LANG);
    const mark = el("span", "sd-lang", MEANING_LANG.toUpperCase());
    if (foreign) line.append(tipped(mark, t.inEnglish));
  }
  if (fault.lamp) line.append(" ", el("span", "sd-flag", t.lamp));
  return line;
}

// The row under an opened fault: what its code may mean, each with the kind of module
// it is said of, and the car's other flags, each on its own line.
function faultDetail(t, fault) {
  const row = el("tr", "sd-faults__detail");
  const cell = el("td");
  cell.colSpan = 3;
  const possible = possibleOf(fault);
  if (possible.length) cell.append(el("div", "", t.possible(possible.length)));
  for (const { text, module } of possible) {
    const line = el("div");
    const words = el("span", "", text);
    words.lang = MEANING_LANG;
    line.append(words, ` \u00b7 ${module}`);
    cell.append(line);
  }
  for (const flag of otherFlags(fault)) cell.append(el("div", "", flag));
  row.append(cell);
  return row;
}

// One fault. `opens` is null for a row with nothing under it, and otherwise holds
// its `id`, whether it is `open`, and `toggle`.
function faultLine(t, fault, locale, opens) {
  const stored = storedText(t, fault, locale);
  const row = el("tr");
  if (opens) opensUnder(row, opens.id, opens.open, ["Enter"], opens.toggle);
  const first = el("td");
  first.append(copyCode(t, fault.code));
  if (fault.new === true) first.append(tipped(el("span", "sd-new", t.isNew), t.newTip));
  const details = el("td", "desc");
  details.append(meaningLine(t, fault, locale));
  if (stored) details.append(el("div", "note", stored));
  const state = el("td");
  const mark = status(KIND_STATUS[fault.kind] || "", t.kinds[fault.kind] || fault.kind);
  // what the mark means; the car's own flags are under the row and in the report
  if (t.kindTips[fault.kind]) tipped(mark, t.kindTips[fault.kind]);
  state.append(mark);
  row.append(first, details, state);
  return row;
}

// One plain line under a group row: a module name, and what there is to say of it.
function moduleLine(module, text) {
  const row = el("tr");
  const name = el("td");
  name.append(...moduleLabel(module));
  const details = el("td", "desc");
  if (text) details.append(el("div", "note", text));
  row.append(name, details, el("td"));
  return row;
}

// `view` holds what is closed and open: `closed` the addresses of closed groups,
// `cleanOpen` whether the modules without faults are listed. `redraw` draws again.
function faultRowsOf(t, sorted, view, locale, redraw) {
  const rows = [];
  const idOf = (address) => `fault-group-${address}`;
  const flip = (address) => () => {
    if (!view.closed.delete(address)) view.closed.add(address);
    redrawKeeping(idOf(address), redraw);
  };
  const faultRows = (module, fault) => {
    if (!faultOpens(fault)) return [faultLine(t, fault, locale, null)];
    const id = faultRowId(module, fault);
    const open = view.opened.has(id);
    const toggle = () => {
      if (!view.opened.delete(id)) view.opened.add(id);
      redrawKeeping(id, redraw);
    };
    const line = faultLine(t, fault, locale, { id, open, toggle });
    return open ? [line, faultDetail(t, fault)] : [line];
  };
  for (const { module, counts, faults } of sorted.groups) {
    const open = !view.closed.has(module.address);
    const aside = el("span", "group-aside", countsText(t, counts, locale));
    const parts = [...moduleLabel(module), aside];
    rows.push(groupRow(idOf(module.address), open, flip(module.address), parts));
    if (open) rows.push(...faults.flatMap((fault) => faultRows(module, fault)));
  }
  for (const module of sorted.silent) {
    const row = el("tr", "sd-faults__group");
    const cell = el("td");
    cell.colSpan = 3;
    cell.append(el("span", "sd-faults__chev"), ...moduleLabel(module), status("", t.silent));
    row.append(cell);
    rows.push(row, moduleLine(module, module.note));
  }
  if (sorted.clean.length) {
    const toggle = () => {
      view.cleanOpen = !view.cleanOpen;
      redrawKeeping(CLEAN_ROW_ID, redraw);
    };
    const label = counted(t.cleanWords, sorted.clean.length, locale);
    const parts = [label, status("ok", t.none)];
    rows.push(groupRow(CLEAN_ROW_ID, view.cleanOpen, toggle, parts));
    if (view.cleanOpen) rows.push(...sorted.clean.map((module) => moduleLine(module, "")));
  }
  return rows;
}

function faultTable(t, rows) {
  const table = el("table", "sd-faults sd-faults--plain");
  const head = el("tr");
  for (const title of [t.code, t.details, t.status]) head.append(el("th", "", title));
  table.appendChild(el("thead")).append(head);
  table.appendChild(el("tbody")).append(...rows);
  setStacked(table);
  return table;
}

// The filter above the list, with how many faults each choice shows.
function faultFilter(t, totals, chosen, locale, choose) {
  const bar = el("div", "sd-toolbar");
  const seg = segmentGroup(t.filter, false);
  for (const filter of FAULT_FILTERS) {
    const label = `${t.filters[filter]} \u00b7 ${formatNumber(totals[filter], locale)}`;
    const id = filterId(filter);
    const pick = () => redrawKeeping(id, () => choose(filter));
    seg.append(segment(id, label, filter === chosen, pick));
  }
  bar.append(seg);
  return bar;
}

// Said when the filter is on active faults and there are none.
function noActive(t, totals, locale, showAll) {
  const rest = [
    totals.stored ? counted(wordOf(t.kindWords.stored), totals.stored, locale) : null,
    totals.historic ? counted(wordOf(t.kindWords.historic), totals.historic, locale) : null,
  ].filter(Boolean).join(" \u00b7 ");
  return empty(t.noActive, rest, { label: t.showAll, run: showAll }, true);
}

// The filter, the grouped list and the saved row. `view` is the open and closed
// state kept between draws, `on.filter` chooses a filter, `on.redraw` draws again.
function faultList(t, reply, common, view, on) {
  const modules = reply.report.modules;
  const totals = faultTotals(modules);
  const filter = faultFilterOf(view.filter);
  const sorted = faultGroups(modules, filter);
  const pane = el("section", "sd-pane");
  const nothing = !sorted.groups.length && !sorted.silent.length;
  if (filter === "active" && nothing) {
    const all = () => redrawKeeping(filterId("all"), () => on.filter("all"));
    pane.append(noActive(t, totals, common.locale, all));
  } else {
    pane.append(faultTable(t, faultRowsOf(t, sorted, view, common.locale, on.redraw)));
  }
  const saved = savedRow(common, reply, on);
  if (saved) pane.append(saved);
  return [faultFilter(t, totals, filter, common.locale, on.filter), pane];
}
