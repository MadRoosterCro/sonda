// Draws the recordings pane of the Analysis view: the list, the Deleted tab, the
// selection bar, the notice and the dialog. Class names are the design system's.
// Every text is set as text. What a click does is given by the caller in `on`.

// The design system's icons, as shapes on a 24 by 24 grid.
const SHELF_ICONS = {
  trash: [["path", { d: "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6" }]],
  folder: [["path", { d: "M3 7V5h6l2 2h10v12H3z" }]],
  done: [["path", { d: "M5 12.5l4.5 4.5L19 7.5" }]],
  undo: [["path", { d: "M4 9h10a5 5 0 0 1 0 10H8M4 9l4-4M4 9l4 4" }]],
  close: [["path", { d: "M6 6l12 12M18 6L6 18" }]],
  warning: [["path", { d: "M12 4 2.5 20h19zM12 10v4M12 17h.01" }]],
  caution: [["path", { d: "M12 3l9 9-9 9-9-9zM12 8v5M12 16h.01" }]],
  search: [["circle", { cx: 11, cy: 11, r: 6 }], ["path", { d: "M20 20l-4-4" }]],
  print: [["path", { d: "M7 9V4h10v5M7 17H4V9h16v8h-3M7 14h10v6H7z" }]],
  expand: [["path", { d: "M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" }]],
  collapse: [["path", { d: "M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5" }]],
  save: [["path", { d: "M12 4v11M7 11l5 5 5-5M5 20h14" }]],
  prev: [["path", { d: "M15 5l-7 7 7 7" }]],
  next: [["path", { d: "M9 5l7 7-7 7" }]],
  copy: [
    ["rect", { x: 8, y: 8, width: 12, height: 12, rx: 2 }],
    ["path", { d: "M16 8V4H4v12h4" }],
  ],
};
const DIALOG_TITLE_ID = "dialog-title";

function shelfIcon(name) {
  const icon = svg("svg", { viewBox: "0 0 24 24", "aria-hidden": "true" });
  icon.append(...SHELF_ICONS[name].map(([tag, attributes]) => svg(tag, attributes)));
  return icon;
}

// `id` lets focus find the button again after the pane is drawn anew.
function smallButton(kind, label, run, icon, id) {
  const node = button(kind, "", run);
  node.classList.add("sd-btn--sm");
  if (id) node.id = id;
  if (icon) node.append(shelfIcon(icon));
  node.append(label);
  return node;
}

function iconButton(label, title, icon, run) {
  const node = el("button", "sd-iconbtn sd-iconbtn--sm");
  node.type = "button";
  node.setAttribute("aria-label", label);
  setTip(node, title);
  node.append(shelfIcon(icon));
  node.addEventListener("click", run);
  return node;
}

// A click on a control inside a row must not also open the row.
function apart(run) {
  return (event) => {
    event.stopPropagation();
    run(event);
  };
}

function rowTime(t, recording, view) {
  const start = recording.start;
  const time = start ? timeText(start, view.locale, true) : recording.name;
  const dated = view.sort === "longest" && start;
  const node = el("div", "sd-item__t");
  // the time and the length stay together; the pulls go to a new line as one
  const day = dated ? `${shortDate(start, view.locale)} ` : "";
  const when = el("span", "sd-item__when", `${day}${time} `);
  const length = view.live ? t.liveLength : durationText(recording.durationS);
  when.append(el("span", "sd-item__dur", `\u00b7 ${length}`));
  node.append(when);
  // the pulls are known once the recording was analysed
  if (!view.live && recording.pulls !== null) {
    const pulls = counted(t.pullCountWords, recording.pulls, view.locale);
    const drops = recording.drops === null
      ? [] : [t.withDrop(formatNumber(recording.drops, view.locale))];
    node.append(el("span", "sd-item__pulls", [pulls, ...drops].join(DOT)));
  }
  if (view.live) node.append(status("live", t.live));
  else if (recording.sim) node.append(status("caution", t.simulated));
  return node;
}

function rowMain(t, recording, view) {
  const main = el("div", "sd-item__main");
  const file = el("div", "sd-item__file", recording.name);
  setTip(file, recording.name);
  main.append(rowTime(t, recording, view), file);
  return main;
}

function rowMeta(t, recording, view) {
  const meta = el("div", "sd-item__meta");
  const size = view.live ? DASH : sizeText(recording.size, view.locale);
  meta.append(rowsText(t, recording.rows, view.locale), el("br"), size);
  return meta;
}

// The bin of a kept recording. The one being written has it switched off, with the reason.
function moveButton(t, recording, view, on) {
  const time = timeText(recording.start, view.locale, true);
  if (!view.live) {
    const run = apart(() => on.move([recording.name]));
    const node = iconButton(t.moveOne(time), view.moveTitle, "trash", run);
    node.tabIndex = -1;
    return node;
  }
  const node = iconButton(t.cannotMove, t.cannotMove, "trash", apart(() => {}));
  node.setAttribute("aria-disabled", "true");
  node.tabIndex = -1;
  return node;
}

function rowActions(t, recording, view, on) {
  const actions = el("div", "sd-item__actions");
  if (view.selecting) return null;
  if (!view.removed) {
    actions.append(moveButton(t, recording, view, on));
    return actions;
  }
  const time = timeText(recording.start, view.locale, true);
  const restore = smallButton("secondary", t.restore, apart(() => on.restore(recording)));
  restore.setAttribute("aria-label", t.restoreOne(time));
  const erase = apart(() => on.purge(recording));
  actions.append(restore, iconButton(t.purgeOne(time), t.purge, "trash", erase));
  return actions;
}

function rowCheck(t, recording, view, on) {
  const box = el("input", "sd-check");
  box.type = "checkbox";
  box.checked = view.selected;
  box.disabled = view.live;
  box.tabIndex = -1;
  box.setAttribute("aria-label", t.selectOne(timeText(recording.start, view.locale, true)));
  box.addEventListener("click", apart(() => on.toggle(recording.name)));
  return box;
}

// One recording. `view` says how this row stands: open, chosen, being written.
function recordingRow(t, recording, view, on) {
  const row = el("li", view.selecting ? "sd-item sd-item--check" : "sd-item");
  row.setAttribute("role", "option");
  row.dataset.name = recording.name;
  row.tabIndex = view.focused ? 0 : -1;
  row.setAttribute("aria-label", rowLabel(t, recording, view.locale));
  if (view.current) row.setAttribute("aria-current", "true");
  if (view.selecting) row.setAttribute("aria-selected", String(view.selected));
  if (view.live) row.setAttribute("aria-disabled", "true");
  const parts = [
    view.selecting ? rowCheck(t, recording, view, on) : null,
    rowMain(t, recording, view), rowMeta(t, recording, view),
    rowActions(t, recording, view, on),
  ];
  row.append(...parts.filter(Boolean));
  row.addEventListener("click", (event) => on.rowClick(recording.name, event));
  return row;
}

function groupHead(text) {
  const head = el("li", "sd-list__group", text);
  head.setAttribute("role", "presentation");
  return head;
}

function listRows(t, model, on) {
  const rows = [];
  // the Deleted folder is one group with its count, the recordings one group per day
  const groups = model.removed
    ? [{ day: null, items: model.shown }] : groupedByDay(model.shown, model.sort);
  if (model.removed) rows.push(groupHead(t.removedGroup(model.shown.length, model.locale)));
  for (const group of groups) {
    if (group.day !== null) {
      rows.push(groupHead(groupLabel(t, group.start, model.now, model.locale)));
    }
    for (const recording of group.items) {
      const view = {
        locale: model.locale, sort: model.sort, removed: model.removed,
        selecting: model.selecting, moveTitle: model.moveTitle,
        live: !model.removed && recording.name === model.live,
        current: !model.removed && recording.name === model.current,
        selected: model.selected.has(recording.name),
        focused: recording.name === model.focus,
      };
      rows.push(recordingRow(t, recording, view, on));
    }
  }
  return rows;
}

function recordingList(t, model, on) {
  const list = el("ul", "sd-list");
  list.setAttribute("role", "listbox");
  list.setAttribute("aria-label", model.removed ? t.tabs.removed : t.tabs.kept);
  if (model.selecting) list.setAttribute("aria-multiselectable", "true");
  list.append(...listRows(t, model, on));
  list.addEventListener("keydown", on.listKey);
  return list;
}

// The frame of a switch between views; its choices are `segment`s.
function segmentGroup(label, small) {
  const seg = el("div", small ? "sd-seg sd-seg--sm" : "sd-seg");
  seg.setAttribute("role", "group");
  seg.setAttribute("aria-label", label);
  return seg;
}

function segment(id, label, pressed, run) {
  const node = el("button", "", label);
  node.type = "button";
  node.id = id;
  node.setAttribute("aria-pressed", String(pressed));
  node.addEventListener("click", run);
  return node;
}

function searchField(t, model, on) {
  const field = el("label", "sd-search");
  const input = el("input", "sd-input sd-input--text");
  input.type = "search";
  input.id = "shelf-search";
  input.value = model.query;
  input.placeholder = t.search;
  input.setAttribute("aria-label", t.searchLabel);
  input.addEventListener("input", () => on.search(input.value));
  field.append(shelfIcon("search"), input);
  return field;
}

function sortField(t, model, on) {
  const select = el("select", "sd-input sd-input--text shelf-sort");
  select.id = "shelf-sort";
  select.setAttribute("aria-label", t.sortLabel);
  for (const sort of SORTS) {
    const option = el("option", "", t.sorts[sort]);
    option.value = sort;
    select.append(option);
  }
  select.value = model.sort;
  select.addEventListener("change", () => on.sort(select.value));
  return select;
}

// Tabs and the select switch, then search and sort once the list is long enough.
function shelfHead(t, model, on) {
  const row = el("div", "sd-pane__row");
  if (model.removedCount) {
    const tabs = segmentGroup(t.viewLabel, false);
    const count = t.removedTab(formatNumber(model.removedCount, model.locale));
    tabs.append(
      segment("shelf-tab-kept", t.tabs.kept, !model.removed, () => on.tab("kept")),
      segment("shelf-tab-removed", count, model.removed, () => on.tab("removed")),
    );
    row.append(tabs);
  } else {
    row.append(el("span", "sd-pane__title", t.tabs.kept));
  }
  if (!model.removed && model.total) {
    const label = model.selecting ? t.done : t.select;
    const flip = () => on.selecting(!model.selecting);
    const toggle = smallButton("ghost", label, flip, null, "shelf-select");
    const all = smallButton("ghost", t.selectAll, on.selectAll, null, "shelf-all");
    // while choosing, the head carries both, so the bar below stays one line
    const ends = model.selecting ? [all, toggle] : [toggle];
    ends[0].classList.add("shelf-end");
    row.append(...ends);
  }
  const head = [row];
  // a search or an order that is in force keeps its controls, however short the list
  const narrowed = Boolean(model.query) || model.sort !== SORTS[0];
  if (!model.removed && (model.total >= SEARCH_FROM || narrowed)) {
    const tools = el("div", "sd-pane__row");
    tools.append(searchField(t, model, on), sortField(t, model, on));
    head.push(tools);
  }
  return head;
}

function emptyShelf(t, on) {
  const box = el("div", "shelf-pad");
  const node = el("div", "sd-empty");
  // the only thing to do on the screen, so it is the main button
  const open = button("primary", t.open, on.openRecord);
  open.id = "shelf-empty-open";
  node.append(el("div", "sd-empty__t", t.noneTitle), el("div", "sd-empty__d", t.none), open);
  box.append(node);
  return box;
}

function noResults(t, model, on) {
  const box = el("div", "shelf-none");
  box.append(
    el("div", "body-strong", t.noResults(model.query.trim())),
    el("div", "caption muted", t.noResultsHint),
    smallButton("secondary", t.clearSearch, on.clearSearch, null, "shelf-clear"),
  );
  return box;
}

function shelfBody(t, model, on) {
  const body = el("div", "sd-pane__body");
  if (!model.total) body.append(emptyShelf(t, on));
  else if (!model.shown.length) body.append(noResults(t, model, on));
  else body.append(recordingList(t, model, on));
  return body;
}

function bulkBar(t, model, on) {
  const bar = el("div", "sd-bulk");
  const chosen = model.shown.filter((recording) => model.selected.has(recording.name));
  const text = el("span", "sd-bulk__n", t.chosen(chosen.length, model.locale));
  // the size is the first thing to go when the window is too narrow for one line
  const size = ` \u00b7 ${sizeText(totalSize(chosen), model.locale)}`;
  text.append(el("span", "bulk-size", size));
  const move = smallButton("danger", t.move, on.moveSelected, "trash", "shelf-move");
  move.disabled = !chosen.length;
  bar.append(text);
  // two recordings can be compared
  if (chosen.length === PAIR_SIZE) {
    bar.append(smallButton("secondary", t.compare, on.compare, null, PAIR_IDS.open));
  }
  bar.append(move);
  return bar;
}

function shelfFoot(t, model, on) {
  const foot = el("div", "sd-pane__foot");
  const size = sizeText(totalSize(model.shownAll), model.locale);
  let text = `${counted(t.recordingWords, model.total, model.locale)} \u00b7 ${size}`;
  if (model.removed) text = `${folderText(model.folder)} \u00b7 ${size}`;
  else if (model.query.trim()) text = t.found(model.shown.length, model.total, model.locale);
  foot.append(el("span", "shelf-grow", text));
  if (model.shown.length) {
    foot.append(smallButton("ghost", t.openFolder, on.openFolder, "folder", "shelf-folder"));
  }
  return foot;
}

// A lasting message about what an action did, with one action of its own.
function renderNotice(t, notice, on) {
  const node = el("div", notice.danger ? "sd-notice sd-notice--danger" : "sd-notice");
  node.setAttribute("role", notice.danger ? "alert" : "status");
  const text = el("div");
  const [before, strong, after] = notice.parts;
  text.append(before, el("b", "", strong), after);
  const actions = el("div", "sd-notice__actions");
  if (notice.action) {
    const act = smallButton("secondary", notice.action.label, notice.action.run,
      notice.action.icon, "notice-act");
    setTip(act, "", notice.action.keys);
    actions.append(act);
  }
  const close = iconButton(t.dismiss, t.dismiss, "close", on.dismiss);
  close.id = "notice-close";
  actions.append(close);
  node.append(shelfIcon(notice.danger ? "warning" : "done"), text, actions);
  return node;
}

// The whole pane below its head: list, selection bar or footer, and the notice.
function shelfRest(t, model, on) {
  const rest = [shelfBody(t, model, on)];
  // with any other number than two chosen, a line says how many a comparison takes
  const chosen = model.shown.filter((recording) => model.selected.has(recording.name)).length;
  if (model.selecting && chosen !== PAIR_SIZE) rest.push(el("p", "note bulk-hint", t.compareHint));
  if (model.selecting) rest.push(bulkBar(t, model, on));
  else if (model.total) rest.push(shelfFoot(t, model, on));
  if (model.notice) {
    const holder = el("div", "sd-pane__notice");
    holder.append(renderNotice(t, model.notice, on));
    rest.push(holder);
  }
  return rest;
}

// A question that stops the work. The safe answer comes first and takes focus.
function renderDialog(t, dialog, on) {
  const scrim = el("div", "sd-scrim");
  const box = el("div", "sd-dialog");
  box.setAttribute("role", "alertdialog");
  box.setAttribute("aria-modal", "true");
  box.setAttribute("aria-labelledby", DIALOG_TITLE_ID);
  const title = el("div", "sd-dialog__t", dialog.title);
  title.id = DIALOG_TITLE_ID;
  const fact = el("div", "sd-dialog__d");
  if (dialog.file) fact.append(code(dialog.file, false), el("br"));
  fact.append(dialog.fact);
  const actions = el("div", "sd-dialog__actions");
  const cancel = button("secondary", t.cancel, on.cancel);
  cancel.id = "dialog-cancel";
  const confirm = button(dialog.solid ? "danger-solid" : "danger", dialog.confirm, on.confirm);
  actions.append(cancel, confirm);
  box.append(title, fact, el("div", "sd-dialog__d", dialog.consequence), actions);
  scrim.append(box);
  scrim.addEventListener("click", (event) => {
    if (event.target === scrim) on.cancel();
  });
  scrim.addEventListener("keydown", (event) => on.dialogKey(event, [cancel, confirm]));
  return scrim;
}

function chip(label, value) {
  const node = el("span", "sd-chip");
  node.append(el("b", "", label), value);
  return node;
}

// The heading of the open recording: when it was made, its file and its figures.
// `via` is what the recording says it was made through, in words, when it says.
function recordingHead(t, recording, locale, on, via) {
  const head = el("div", "shelf-head");
  const top = el("div", "shelf-head__top");
  const name = el("div", "shelf-grow");
  name.append(
    el("div", "title", titleText(t, recording.start, locale)),
    el("div", "sd-code sd-code--muted", recording.name),
  );
  const acts = el("div", "shelf-head__acts");
  acts.append(
    smallButton("ghost", t.showInFolder, () => on.show(recording.name), "folder"),
    smallButton("ghost", t.move, () => on.move([recording.name]), "trash"),
  );
  top.append(name, acts);
  const chips = el("div", "sd-confirm__proof");
  const sample = sampleText(recording, locale);
  const rows = recording.rows === null ? DASH : formatNumber(recording.rows, locale);
  chips.append(
    chip(t.chips.duration, durationText(recording.durationS)), chip(t.chips.rows, rows),
    ...(sample ? [chip(t.chips.sample, sample)] : []),
    ...(via ? [chip(t.chips.via, via)] : []),
    chip(t.chips.size, sizeText(recording.size, locale)),
  );
  head.append(top, chips);
  return head;
}

// The way back to the list where the window shows one step at a time.
function backButton(t, on) {
  const node = smallButton("ghost", t.back, on.back);
  node.classList.add("shelf-back");
  return node;
}
