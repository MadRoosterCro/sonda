// The panels of the analysis chart: which values of a recording are drawn together,
// and the menu that chooses which panels are shown.

// How many of the chosen panels the screen draws. The large view draws them all.
const PANELS_SMALL = 2;

// Every panel the core names, with its name, the traces this recording has for it,
// whether one of them `deviates` from its setpoint, whether one `falls` in a drop,
// and so whether the panel is `marked`: such a panel shows itself. `data.dropped`
// names the panels of the one pull that is shown; without it every pull counts.
// With `data.timed`, a timed run is shown, and the panel it is timed by is marked.
function recordingPanels(t, data) {
  const traces = shownTraces(data);
  const dropped = data.dropped || droppedPanels(data.pulls || []);
  return data.panels.map((panel) => {
    const own = panel.traces
      .map((id) => traces.find((trace) => trace.id === id))
      .filter(Boolean)
      .map((trace) => ({ ...trace, estimate: panel.estimate }));
    const deviates = own.some((trace) => trace.gaps.length > 0);
    const falls = own.length > 0 && dropped.includes(panel.id);
    const timed = Boolean(data.timed) && own.length > 0 && panel.id === RUN_PANEL;
    return {
      id: panel.id, unit: panel.unit, estimate: panel.estimate, traces: own,
      label: t.panelNames[panel.id], detail: t.panelDetails[panel.id] || null,
      deviates, falls, timed, marked: deviates || falls || timed,
    };
  });
}

// The panels shown for one recording: the user's choice, and every panel with a
// deviation, which the chart must not keep quiet about. When four are on already,
// such a panel takes the place of the last one without a deviation. `dismissed` are
// the panels the user turned off for this recording. The panel a shown run is
// timed by comes before the others, and takes a place even among four with a
// deviation.
function shownPicks(panels, picks, dismissed) {
  const marked = panels.filter((panel) => panel.marked);
  const timed = marked.filter((panel) => panel.timed).map((panel) => panel.id);
  const deviating = [...marked].sort((a, b) => b.timed - a.timed).map((panel) => panel.id);
  let shown = picks.filter((id) => !dismissed.includes(id));
  for (const id of deviating.filter((one) => !dismissed.includes(one))) {
    if (shown.includes(id)) continue;
    const calm = shown.filter((one) => !deviating.includes(one));
    const yields = calm.length ? calm : shown.filter(() => timed.includes(id));
    if (shown.length >= PANEL_MAX && !yields.length) break;
    if (shown.length >= PANEL_MAX) shown = shown.filter((one) => one !== yields[yields.length - 1]);
    shown.push(id);
  }
  return PANEL_IDS.filter((id) => shown.includes(id));
}

// The shown panels that are drawn: those the recording has values for, `limit` at
// most, in the fixed order: the panel a shown run is timed by before any other, and
// a panel with a deviation before one without.
function drawnPanels(panels, shown, limit) {
  const on = panels.filter((panel) => shown.includes(panel.id) && panel.traces.length);
  const rank = (panel) => (panel.timed ? 0 : 1) + (panel.marked ? 0 : 1);
  const first = [...on].sort((a, b) => rank(a) - rank(b)).slice(0, limit);
  return on.filter((panel) => first.includes(panel));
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

// What a tick in the menu does to the stored choice and to the panels turned off for
// this recording. A panel with a deviation is on by itself, so turning it off or on
// is remembered for the recording only and the stored choice stays as it is.
function toggledPanel(panel, chart) {
  const { picks, dismissed, shown } = chart;
  const back = dismissed.filter((id) => id !== panel.id);
  if (panel.marked) {
    return { picks, dismissed: shown.includes(panel.id) ? [...dismissed, panel.id] : back };
  }
  if (shown.includes(panel.id)) {
    // a chosen panel that gave its place to a deviating one must not take the room made
    const waiting = picks.filter((id) => !shown.includes(id) && !dismissed.includes(id));
    return {
      picks: picks.filter((id) => id !== panel.id), dismissed: [...dismissed, ...waiting],
    };
  }
  // with four chosen, the new one takes the place of those turned off here
  const full = picks.length >= PANEL_MAX;
  const kept = full ? picks.filter((id) => !dismissed.includes(id)) : picks;
  return { picks: panelsOf([...kept, panel.id]), dismissed: back };
}

// Whether a shown panel has to stay on: the last one shown, or the last one chosen,
// since a choice of none would leave the next recording with nothing. Turning off a
// panel with a deviation does not change the choice.
function panelLocked(panel, chart) {
  const only = chart.picks.length === 1 && chart.picks[0] === panel.id;
  return chart.shown.length === 1 || (only && !panel.marked);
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

// One row of the menu: a tick box, the name and what the panel holds, and beside
// them that it has a deviation or why it cannot be turned off.
function panelRow(t, panel, chart) {
  const item = el("li");
  const box = el("input", "sd-check");
  box.type = "checkbox";
  box.id = `panel-${panel.id}`;
  box.checked = chart.shown.includes(panel.id);
  const full = chart.shown.length >= PANEL_MAX;
  const locked = box.checked && panelLocked(panel, chart);
  // a shown panel can be put away, also one this recording has no values for
  box.disabled = locked || (!box.checked && (full || !panel.traces.length));
  box.setAttribute("aria-label", t.showPanel(panel.label));
  if (box.disabled) item.setAttribute("aria-disabled", "true");
  box.addEventListener("change", () => chart.choose(toggledPanel(panel, chart), box.id));
  const name = el("span", "sd-pick__l", panel.label);
  name.append(el("small", "", panelNote(t, panel)));
  const aside = el("span");
  if (panel.falls) aside.append(status("danger", t.drop.short));
  if (panel.deviates) aside.append(status("danger", t.deviation));
  if (!panel.marked && locked) aside.append(el("span", "caption muted", t.panelLast));
  item.append(box, name, aside);
  item.addEventListener("click", (event) => {
    if (event.target !== box && !box.disabled) box.click();
  });
  return item;
}

// Under the list: why no more can be ticked, which panels are on by themselves, and
// the way back to the first choice.
function panelFoot(t, panels, chart) {
  const lines = [];
  if (chart.shown.length >= PANEL_MAX) lines.push(t.panelsFull(PANEL_MAX));
  const own = (panel) => chart.shown.includes(panel.id) && !chart.picks.includes(panel.id);
  lines.push(...panels.filter(own).map((panel) => t.panelAuto(panel.label)));
  const changed = !sameChoice(chart.picks, panelsOf(null));
  if (!lines.length && !changed) return null;
  const foot = el("div", "sd-menu__foot");
  foot.append(...lines.map((line) => el("div", "", line)));
  const reset = () => chart.choose({ picks: panelsOf(null), dismissed: [] }, "panels-reset");
  if (changed) foot.append(smallButton("ghost", t.panelsReset, reset, null, "panels-reset"));
  return foot;
}

// What stands in place of the charts when the recording has none of the shown
// panels: the reason, and the way to the menu.
function emptyPanels(t) {
  const node = el("div", "sd-trace__empty");
  const open = (event) => {
    // the click must not reach the listener that closes the menu it opens
    event.stopPropagation();
    byId("panels-open").click();
  };
  node.append(
    el("b", "", t.panelsNone),
    el("span", "", t.panelsOther),
    smallButton("secondary", t.panelsTitle, open, null, "panels-empty"),
  );
  return node;
}

// The button in the head of the chart and the menu it opens. `chart.shown` are the
// panels that are on, and `chart.choose` takes a new choice and what to focus afterwards.
function panelPicker(t, panels, chart, locale) {
  const wrap = el("div", "panel-picker");
  const count = formatNumber(chart.shown.length, locale);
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
  menu.append(...[title, list, panelFoot(t, panels, chart)].filter(Boolean));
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
