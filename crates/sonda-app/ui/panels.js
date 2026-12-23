// The panels of the analysis chart: which values of a recording are drawn together,
// and the menu that chooses which panels are shown.

// How many of the chosen panels the screen draws. The large view draws them all.
const PANELS_SMALL = 2;

// Every panel the core names, with its name and the traces this recording has for it.
function recordingPanels(t, data) {
  return data.panels.map((panel) => ({
    id: panel.id, unit: panel.unit, label: t.panelNames[panel.id],
    detail: t.panelDetails[panel.id] || null,
    traces: panel.traces
      .map((id) => data.traces.find((trace) => trace.id === id))
      .filter(Boolean),
  }));
}

// The chosen panels the recording has values for, `limit` at most. A panel that is
// chosen but not in the recording is left out, and no other takes its place.
function drawnPanels(panels, picks, limit) {
  const chosen = panels.filter((panel) => picks.includes(panel.id)).slice(0, limit);
  return chosen.filter((panel) => panel.traces.length);
}

// Under the name of a panel in the menu: its unit, and what it holds or that the
// recording does not have it.
function panelNote(t, panel) {
  const said = panel.traces.length ? panel.detail : t.notRecorded;
  return [panel.unit, said].filter(Boolean).join(DOT);
}

function sameChoice(a, b) {
  return a.length === b.length && a.every((id) => b.includes(id));
}

// The menu stays open while its boxes are ticked, though the chart is drawn again.
const panelMenu = { open: false };

// `back` puts the focus on the button again: for a key, not for a click elsewhere.
function closePanelMenu(wrap, back) {
  panelMenu.open = false;
  wrap.querySelector(".sd-menu").hidden = true;
  const opener = wrap.querySelector("button");
  opener.setAttribute("aria-expanded", "false");
  if (back) opener.focus();
}

// One row of the menu: a tick box, the name and what the panel holds.
function panelRow(t, panel, chart) {
  const item = el("li");
  const box = el("input", "sd-check");
  box.type = "checkbox";
  box.id = `panel-${panel.id}`;
  box.checked = chart.picks.includes(panel.id);
  const full = chart.picks.length >= PANEL_MAX;
  // a chosen panel can always be put away, also one this recording does not have
  box.disabled = !box.checked && (full || !panel.traces.length);
  box.setAttribute("aria-label", t.showPanel(panel.label));
  if (box.disabled) item.setAttribute("aria-disabled", "true");
  box.addEventListener("change", () => {
    chart.choose(panelsOf(togglePick(chart.picks, panel.id, PANEL_MAX)), box.id);
  });
  const name = el("span", "sd-pick__l", panel.label);
  name.append(el("small", "", panelNote(t, panel)));
  item.append(box, name, el("span"));
  item.addEventListener("click", (event) => {
    if (event.target !== box && !box.disabled) box.click();
  });
  return item;
}

function panelFoot(t, chart) {
  const full = chart.picks.length >= PANEL_MAX;
  const changed = !sameChoice(chart.picks, panelsOf(null));
  if (!full && !changed) return null;
  const foot = el("div", "sd-menu__foot");
  if (full) foot.append(el("div", "", t.panelsFull(PANEL_MAX)));
  const reset = () => chart.choose(panelsOf(null), "panels-reset");
  if (changed) foot.append(smallButton("ghost", t.panelsReset, reset, null, "panels-reset"));
  return foot;
}

// The button in the head of the chart and the menu it opens. `chart.picks` are the
// chosen panels and `chart.choose` takes a new choice and what to focus afterwards.
function panelPicker(t, panels, chart) {
  const wrap = el("div", "panel-picker");
  const count = formatNumber(chart.picks.length, t.locale);
  const opener = smallButton("secondary", t.panels(count), () => {
    if (panelMenu.open) return closePanelMenu(wrap, true);
    panelMenu.open = true;
    menu.hidden = false;
    opener.setAttribute("aria-expanded", "true");
    (menu.querySelector("input:not(:disabled), button") || menu).focus();
  }, null, "panels-open");
  opener.setAttribute("aria-haspopup", "dialog");
  opener.setAttribute("aria-expanded", String(panelMenu.open));
  const menu = el("div", "sd-menu");
  menu.setAttribute("role", "dialog");
  menu.setAttribute("aria-label", t.panelsTitle);
  menu.tabIndex = -1;
  menu.hidden = !panelMenu.open;
  const title = el("div", "sd-menu__title");
  title.append(el("span", "", t.panelsTitle), el("span", "", t.panelsCount(count, PANEL_MAX)));
  const list = el("ul", "sd-pick");
  list.append(...panels.map((panel) => panelRow(t, panel, chart)));
  menu.append(...[title, list, panelFoot(t, chart)].filter(Boolean));
  wrap.append(opener, menu);
  wrap.addEventListener("keydown", (event) => {
    if (event.key !== "Escape" || !panelMenu.open) return;
    // the key closes the menu and nothing behind it
    event.stopPropagation();
    closePanelMenu(wrap, true);
  });
  return wrap;
}

// A click anywhere else closes the open menu.
function bindPanelMenu() {
  document.addEventListener("click", (event) => {
    // a click that redrew the chart came from the menu that was there before
    if (!panelMenu.open || !event.target.isConnected) return;
    const wrap = document.querySelector(".panel-picker");
    if (!wrap) panelMenu.open = false;
    else if (!wrap.contains(event.target)) closePanelMenu(wrap, false);
  });
}
