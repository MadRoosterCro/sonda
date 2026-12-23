// Turns the JSON a command returns into DOM. Text is always set as text, never as HTML.
// Class names starting with sd- are the design system's components (components.css).

const DASH = "\u2014";
// Below this width the window is narrow: the navigation folds into the top bar and
// the fault table stacks. The figure is the one the design system's own rules use.
const NARROW = "(max-width: 759px)";
const narrowQuery = window.matchMedia ? window.matchMedia(NARROW) : null;

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined && text !== null) node.textContent = String(text);
  return node;
}

function panel(...children) {
  const node = el("div", "panel");
  node.append(...children.filter(Boolean));
  return node;
}

// A state is always a dot plus a word, never colour alone.
function status(kind, text) {
  return el("span", kind ? `sd-status sd-status--${kind}` : "sd-status", text);
}

function panelHead(title, aside) {
  const head = el("div", "panel-head");
  head.append(el("h3", "", title));
  if (aside) head.append(aside);
  return head;
}

function code(text, muted) {
  return el("span", muted ? "sd-code sd-code--muted" : "sd-code", text);
}

// Parts one thing from the next on a line.
const DOT = " \u00b7 ";

const FORMATS = new Map();

// Numbers follow the chosen language, with at most one decimal.
function formatNumber(value, locale) {
  if (!Number.isFinite(value)) return DASH;
  if (!FORMATS.has(locale)) {
    FORMATS.set(locale, new Intl.NumberFormat(locale, { maximumFractionDigits: 1 }));
  }
  return FORMATS.get(locale).format(value);
}

// A figure of an axis, with every decimal its step needs: a step of 0.25 is not
// to be read as 0.3.
const AXIS_DECIMALS_MOST = 4;

function formatAxis(value, locale) {
  return new Intl.NumberFormat(locale, { maximumFractionDigits: AXIS_DECIMALS_MOST }).format(value);
}

// A share as a percentage in the language's own way, with its sign when asked.
function formatPercent(share, locale, signed) {
  const options = { style: "percent", signDisplay: signed ? "exceptZero" : "auto" };
  return new Intl.NumberFormat(locale, options).format(share);
}

// Hours and minutes of a time the core gave, or "" when it cannot be read.
function clockTime(iso, locale) {
  const time = new Date(iso);
  if (Number.isNaN(time.getTime())) return "";
  const clock = { hour: "2-digit", minute: "2-digit", hourCycle: "h23" };
  return new Intl.DateTimeFormat(locale, clock).format(time);
}

// A day the core gives as 2026-02-24, in the language's own way. Anything else is
// shown as it came.
function dayText(iso, locale) {
  const parts = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso || "");
  if (!parts) return iso;
  const [year, month, day] = parts.slice(1).map(Number);
  const date = new Date(year, month - 1, day);
  // a day that does not exist would roll over into another one: it is shown as it came
  if (date.getMonth() !== month - 1 || date.getDate() !== day) return iso;
  return dateText(date, locale, { day: "numeric", month: "numeric", year: "numeric" });
}

function button(kind, label, run) {
  const node = el("button", `sd-btn sd-btn--${kind}`, label);
  node.type = "button";
  node.addEventListener("click", run);
  return node;
}

// An empty view: what this is, why it is empty and the one thing to do. A dashed
// edge means the car is not connected, a solid one that the empty result is real.
function empty(title, text, action, solid) {
  const node = el("div", "sd-empty");
  if (solid) node.style.borderStyle = "solid";
  node.append(el("div", "sd-empty__t", title), el("div", "sd-empty__d", text));
  if (action) node.append(button(solid ? "secondary" : "primary", action.label, action.run));
  return node;
}

// Stands in for a result while a read runs.
function skeleton() {
  const node = el("div", "panel skeletons");
  node.setAttribute("aria-hidden", "true");
  for (const width of ["40%", "85%", "70%"]) {
    node.appendChild(el("span", "sd-skeleton")).style.width = width;
  }
  return node;
}

function facts(pairs) {
  const list = el("dl", "facts");
  for (const [name, value] of pairs) {
    const cell = el("dd");
    cell.append(code(value));
    const term = el("dt");
    term.append(name);
    list.append(term, cell);
  }
  return list;
}

function table(headers, rows) {
  const wrap = el("div", "scroll");
  const node = el("table", "sd-faults");
  const head = el("tr");
  headers.forEach((h) => head.appendChild(el("th")).append(h));
  node.appendChild(el("thead")).append(head);
  const body = node.appendChild(el("tbody"));
  for (const row of rows) {
    const tr = body.appendChild(el("tr"));
    for (const cell of row) {
      const td = tr.appendChild(el("td"));
      // a cell that stands for several rows says so and holds its content
      const tall = cell && cell.rows;
      if (tall) td.rowSpan = cell.rows;
      const content = tall ? cell.content : cell;
      td.append(...(Array.isArray(content) ? content : [content]).filter(Boolean));
    }
  }
  wrap.append(node);
  return wrap;
}

function bullets(items) {
  const list = el("ul", "plain");
  items.forEach((item) => list.append(el("li", "", item)));
  return list;
}

// Said above a read the engine module did not answer: without it the read is partial.
function incompleteNote(common, reply) {
  if (reply.engineSilent !== true) return null;
  const head = panelHead(common.engineSilent, status("caution", common.incomplete));
  return panel(head, el("p", "note", common.engineSilentText));
}

// The name of a file from its whole path, whichever way the system writes paths.
function fileName(path) {
  return String(path).split(/[\\/]/).pop();
}

// What the saved row says: the table is the file a person opens, so it is the one
// named; without it, the last file saved. Nothing when nothing was saved.
function savedFile(reply) {
  const names = (reply.saved || []).map(fileName);
  return names.find((name) => name.endsWith(".csv")) || names[names.length - 1] || null;
}

// A quiet row under the result: saved, when, as which file, and what to do with it.
// `actions.show` opens the folder with the file marked.
function savedRow(common, reply, actions) {
  const name = reply.saveError ? null : savedFile(reply);
  if (!name) return null;
  const row = el("div", "sd-saved");
  row.setAttribute("role", "status");
  const when = el("span");
  const time = clockTime(reply.savedAt, common.locale);
  when.append(el("b", "", common.saved), ` ${common.savedAt(time)}`);
  const file = el("span", "sd-saved__file", name);
  setTip(file, name);
  const show = smallButton("ghost", "", () => actions.show(name), "folder");
  show.setAttribute("aria-label", common.showInFolder);
  show.append(el("span", "", common.showInFolder));
  const acts = el("span", "sd-saved__actions");
  // a file in a folder of the user's own choice was shown when it was saved
  if (!reply.elsewhere) acts.append(show);
  // only a screen whose result is on the printed page offers to print
  if (actions.print) {
    const print = smallButton("ghost", "", actions.print, "print");
    print.setAttribute("aria-label", common.printLabel);
    print.append(el("span", "", common.printLabel));
    acts.append(print);
  }
  if (actions.copy) acts.append(copyAction(actions));
  row.append(shelfIcon("done"), when, file, acts);
  return row;
}

// The button that copies what was saved, and says for a moment that it did.
// `actions.copy` answers whether it worked; `actions.copyLabels` are its two texts.
function copyAction(actions) {
  const [label, copied] = actions.copyLabels;
  const fill = (icon, text) => [shelfIcon(icon), el("span", "", text)];
  const node = smallButton("ghost", "", async () => {
    if (!(await actions.copy())) return;
    node.replaceChildren(...fill("done", copied));
    setTimeout(() => node.replaceChildren(...fill("copy", label)), COPIED_MS);
  });
  node.setAttribute("aria-label", label);
  node.append(...fill("copy", label));
  return node;
}

// The saved row as a pane of its own, under a result that is not one pane.
function savedPane(common, reply, actions) {
  const row = savedRow(common, reply, actions);
  if (!row) return null;
  const pane = el("section", "sd-pane");
  pane.append(row);
  return pane;
}

// Said above the result when it could not be saved, or the folder did not open. The
// result stays on the screen. `actions.retry` saves again without reading the car.
function saveNotice(common, reply, actions) {
  if (!reply.saveError && !reply.showError) return null;
  const failed = Boolean(reply.saveError);
  const node = el("div", "sd-notice sd-notice--danger");
  node.setAttribute("role", "alert");
  const text = el("div");
  // a save with a title of its own, as a picture's, says only why it failed
  const own = failed && actions.failedTitle;
  const why = own ? reply.saveError : `${reply.saveError}. ${common.stillShown}`;
  const reason = failed ? why : reply.showError;
  const title = own || (failed ? common.notSaved : common.notShown);
  text.append(el("b", "", title), ` ${reason}`);
  const acts = el("div", "sd-notice__actions");
  const again = smallButton("secondary", common.retry, actions.retry, null, "save-again");
  const other = smallButton("ghost", common.saveAs, actions.saveAs, null, "save-as");
  if (failed) acts.append(again, other);
  node.append(shelfIcon("warning"), text, acts);
  return node;
}

const CONN_STATUS = {
  idle: "", checking: "live", ok: "ok", failed: "danger", noEngine: "danger", mismatch: "danger",
};

// The bar at the top: the one place that says whether the car is connected.
function renderConnection(t, conn, sim) {
  const field = (name, value, tip) => {
    const node = el("div", "sd-conn__field");
    const key = el("span", "sd-conn__k");
    key.append(abbr(name, tip));
    node.append(key, el("span", "sd-conn__v", value || DASH));
    return node;
  };
  const nodes = [status(CONN_STATUS[conn.state], t.conn[conn.state])];
  if (sim) nodes.push(status("caution", t.conn.sim));
  nodes.push(
    field(t.conn.protocol, conn.link, t.conn.linkTips[conn.link]),
    field(t.conn.address, conn.address, t.conn.addressTip),
    field(t.conn.vin, conn.vin, t.conn.vinTip),
    el("span", "sd-conn__spacer"),
  );
  if (conn.state !== "ok") nodes.push(el("span", "caption hint", t.conn.hint));
  return nodes;
}

// One row of the connection steps. `state` is "done", "now", "fail" or "" (waiting).
function stepRow(t, number, state, title, detail) {
  const row = el("li");
  if (state) row.dataset.state = state;
  const text = el("div");
  text.append(el("div", "sd-steps__t", title), el("div", "sd-steps__d", detail));
  const badges = {
    done: () => status("ok", t.ok),
    now: () => status("live", t.now),
    fail: () => status("danger", t.fail),
  };
  const mark = el("span", "sd-steps__mark", state === "done" ? "\u2713" : String(number));
  row.append(mark, text, badges[state] ? badges[state]() : el("span"));
  return row;
}

// What Sonda checks before it can read: the adapter, the car, the engine module.
// `check` is the last check's reply, null when it failed, undefined when none ran.
function renderSteps(t, view) {
  const { adapters, sim, check, busy } = view;
  const found = adapters.map((a) => `${a.name} (${a.ip})`).join(", ");
  // a car reached at a set address needs no link-local adapter
  const reached = sim || found || check;
  const cable = reached ? "done" : check === null ? "fail" : busy ? "now" : "";
  const cableText = sim
    ? t.adapterSim
    : found ? t.adapterDone(found) : check ? t.adapterDirect : t.adapterTodo;
  const car = check ? "done" : check === null ? "fail" : busy ? "now" : "";
  const carText = check ? t.carDone(check.link, check.address) : t.carTodo;
  const engine = !check ? "" : check.engineAnswers ? "done" : "fail";
  const withVin = check && check.vinEngine && !check.vinMismatch;
  const engineText = check && check.failed
    ? check.failed
    : engine !== "done" ? t.engineTodo : withVin ? t.engineDone : t.engineNoVin;
  const list = el("ol", "sd-steps");
  list.append(
    stepRow(t, 1, cable, t.adapter, cableText),
    stepRow(t, 2, car, t.car, carText),
    stepRow(t, 3, engine, t.engine, engineText),
  );
  return list;
}

const CONFIRM_ICONS = { ok: "M5 12.5l4.5 4.5L19 7.5", fail: "M7 7l10 10M17 7L7 17" };

// The outcome of an important step: what happened, the proof, and what to do next.
// `proof` is a list of [label, value] shown as chips.
function confirmBlock(ok, title, detail, next, proof) {
  const node = el("div", ok ? "sd-confirm" : "sd-confirm sd-confirm--fail");
  node.setAttribute("role", ok ? "status" : "alert");
  const icon = el("span", "sd-confirm__icon");
  const drawing = svg("svg", { viewBox: "0 0 24 24", "aria-hidden": "true" });
  drawing.append(svg("path", { d: ok ? CONFIRM_ICONS.ok : CONFIRM_ICONS.fail }));
  icon.append(drawing);
  const text = el("div");
  text.append(el("div", "sd-confirm__t", title), el("div", "sd-confirm__d", detail));
  if (proof && proof.length) {
    const chips = el("div", "sd-confirm__proof");
    for (const [label, value] of proof) {
      const chip = el("span", "sd-chip");
      chip.append(el("b", "", label), value);
      chips.append(chip);
    }
    text.append(chips);
  }
  node.append(icon, text, button(ok ? "primary" : "secondary", next.label, next.run));
  return node;
}

// `next` is the read to offer after a good check, `retry` the one after a bad check.
function renderCheck(t, data, steps) {
  if (data.engineAnswers && !data.vinMismatch) {
    const proof = [[t.proofVin, data.vinEngine || data.vinGateway || t.missing]];
    proof.push([t.proofLink, data.link]);
    return [confirmBlock(true, t.okTitle, t.okText, steps.next, proof)];
  }
  if (!data.vinMismatch) return [confirmBlock(false, t.noEngineTitle, t.noEngine, steps.retry)];
  const pairs = [
    [t.vinGateway, data.vinGateway || t.missing],
    [t.vinEngine, data.vinEngine || t.missing],
  ];
  return [confirmBlock(false, t.mismatchTitle, t.mismatch, steps.retry), panel(facts(pairs))];
}

// The connection view: the outcome of the last check, then the steps it took.
function renderConnectionView(t, view, actions) {
  const steps = renderSteps(t.steps, view);
  if (view.check === undefined) return [steps];
  if (view.check === null) {
    return [confirmBlock(false, t.failTitle, t.failText, actions.retry), steps, renderAdvice(t)];
  }
  if (view.check.failed) {
    return [confirmBlock(false, t.readFailedTitle, view.check.failed, actions.retry), steps];
  }
  const [head, ...rest] = renderCheck(t, view.check, actions);
  return [head, steps, ...rest];
}

function renderAdvice(t) {
  return panel(el("h3", "", t.adviceTitle), bullets(t.advice));
}

const KIND_ORDER = ["active", "stored", "historic"];
const KIND_STATUS = { active: "danger", stored: "caution", historic: "hollow" };

const COPIED_MS = 1500;

// A fault code that copies itself when clicked, and shows a check mark while it says so.
function copyCode(t, text) {
  const node = el("button", "sd-code", text);
  node.type = "button";
  setTip(node, t.copy);
  node.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      return;
    }
    node.style.minWidth = `${node.offsetWidth}px`;
    node.textContent = "\u2713";
    node.setAttribute("aria-label", t.copied);
    setTimeout(() => {
      node.textContent = text;
      node.removeAttribute("aria-label");
    }, COPIED_MS);
  });
  return node;
}

// The distance on the clock when the fault was stored, when the core could read it.
function storedText(t, fault, locale) {
  const km = fault.freeze_frame ? fault.freeze_frame.km : null;
  if (!Number.isInteger(km) || km < 0) return null;
  return t.storedAt(formatNumber(km, locale));
}

// Engine, gearbox and stability come first among modules; the rest go by address.
const MODULES_FIRST = [0x12, 0x18, 0x29];

// `actions.again` reads once more; `actions.view` holds what is open in the list and
// the filter, `actions.filter` chooses a filter and `actions.redraw` draws again.
function renderFaults(t, reply, common, actions) {
  const data = reply.report;
  if (!data.modules.length) {
    const none = empty(t.emptyTitle, t.empty, actions.again, false);
    return [incompleteNote(common, reply), none].filter(Boolean);
  }
  const silent = data.modules.some((module) => module.note) || reply.engineSilent === true;
  if (!data.total_faults && !silent) {
    const time = clockTime(data.time, common.locale);
    const clean = t.clean(data.modules.length);
    const text = time ? `${clean} ${t.readAt(time)}` : clean;
    const none = empty(t.cleanTitle, text, actions.again, true);
    const parts = [saveNotice(common, reply, actions), none, savedPane(common, reply, actions)];
    return parts.filter(Boolean);
  }
  return [
    saveNotice(common, reply, actions),
    incompleteNote(common, reply),
    ...faultList(t, reply, common, actions.view, actions),
    el("p", "note", t.noMeaning),
  ].filter(Boolean);
}

// The programming date, with the earlier one when the last saved read had another.
function programmedText(t, module, locale) {
  const day = (iso) => (iso ? dayText(iso, locale) : t.unknownDate);
  const before = module.changed === true ? module.date_before : undefined;
  if (before === undefined || before === module.date) return day(module.date);
  return t.wasDate(day(module.date), day(before));
}

// The verdict with its two days written in the language's own way.
function verdictDates(verdict, locale) {
  const day = (iso) => dayText(iso, locale);
  return { ...verdict, gearbox: day(verdict.gearbox), engine: day(verdict.engine) };
}

function versionModule(t, module, locale) {
  const changed = module.changed === true ? el("span", "sd-new", t.changed) : null;
  const head = panelHead(module.name, changed);
  if (module.note) return panel(head, el("p", "note", module.note));
  const list = (items) => (items && items.length ? items.join(", ") : DASH);
  const parts = [
    head,
    facts([
      [t.programmed, programmedText(t, module, locale)],
      [abbr(t.calid, t.calidTip), list(module.calid)],
      [abbr(t.cvn, t.cvnTip), list(module.cvn)],
    ]),
  ];
  if (!module.layout_confirmed) {
    parts.push(el("p", "note", t.unreliable), code(module.raw, true));
  }
  const kind = (u) => abbr(u.class, t.unitTips[u.class]);
  const rows = (module.units || []).map((u) => [kind(u), code(u.id), code(u.version)]);
  if (rows.length) parts.push(table([t.unit, t.id, t.version], rows));
  return panel(...parts);
}

function renderVersions(t, data, common, actions) {
  const verdict = data.verdict;
  const flagged = verdict.kind === "gearbox_before_engine" || verdict.kind === "unknown";
  const said = t.verdict[verdict.kind](verdictDates(verdict, common.locale));
  const head = panelHead(said, flagged && status("caution", t.check));
  return [
    saveNotice(common, data, actions),
    incompleteNote(common, data),
    panel(head, el("p", "note", t.cvnNote)),
    ...data.report.modules.map((m) => versionModule(t, m, common.locale)),
    savedPane(common, data, actions),
  ].filter(Boolean);
}

// The rows of one signal in the wide table: one for each value, with the PID, the
// name and the raw bytes once, in cells as tall as the group.
function signalRows(t, signal) {
  const name = [signal.label + " ", signal.verified ? null : status("caution", t.unverified)];
  const sample = (value) => el("span", "sd-code wrap", `${value.column} = ${value.value}`);
  const samples = signal.values.map(sample);
  const rows = Math.max(samples.length, 1);
  const tall = (content) => ({ rows, content });
  const first = [
    tall(code("0x" + signal.pid)), tall(name), samples[0] || "", tall(code(signal.raw, true)),
  ];
  return [first, ...samples.slice(1).map((sample) => [sample])];
}

// One value of a signal for the stacked list: the name and the sample with its unit,
// under them `id`, and the raw bytes unless the group above says them.
function stackedValue(t, signal, value, id, locale) {
  const item = el("li");
  const name = el("span", "sd-vals__n", signal.label + " ");
  if (!signal.verified) name.append(status("caution", t.unverified));
  const figure = el("span", "sd-vals__v", formatNumber(value.value, locale));
  if (value.unit) figure.append(el("span", "", value.unit));
  const raw = id === value.column ? el("span") : el("span", "sd-vals__raw", signal.raw);
  item.append(name, figure, el("span", "sd-vals__id", id), raw);
  return item;
}

// The rows of one signal in the stacked list. A PID of several values has a row for
// the group, with the PID and the raw bytes once, and under it a row for each value.
function stackedSignal(t, signal, locale) {
  const pid = `0x${signal.pid}`;
  if (signal.values.length <= 1) {
    // answered but not understood: the raw answer is still worth a row
    const value = signal.values[0] || { value: NaN, column: "" };
    const id = [pid, value.column].filter(Boolean).join(DOT);
    return [stackedValue(t, signal, value, id, locale)];
  }
  const group = el("li", "sd-vals__group");
  const count = formatNumber(signal.values.length, locale);
  group.append(
    el("span", "sd-vals__id", t.several(pid, count)), el("span", "sd-vals__raw", signal.raw),
  );
  return [group, ...signal.values.map((v) => stackedValue(t, signal, v, v.column, locale))];
}

// The values in a narrow window: stacked, nothing to scroll sideways.
function stackedValues(t, signals, locale) {
  const list = el("ul", "sd-vals");
  list.setAttribute("aria-label", t.listLabel);
  for (const signal of signals) list.append(...stackedSignal(t, signal, locale));
  const pane = el("section", "sd-pane");
  pane.append(list);
  return pane;
}

function renderPids(t, data, common, actions) {
  if (!data.engine) return [panel(el("h3", "", t.noEngine))];
  const rows = data.signals.flatMap((s) => signalRows(t, s));
  const absent = data.missing.map((p) => `0x${p.pid} ${p.label}`);
  const heads = [abbr("PID", t.pidTip), t.value, t.sample, abbr(t.raw, t.rawTip)];
  const wide = table(heads, rows);
  return [
    saveNotice(common, data, actions),
    panel(el("h3", "", t.engine(data.engine))),
    narrowQuery && narrowQuery.matches ? stackedValues(t, data.signals, common.locale) : wide,
    panel(el("h3", "", t.missing(absent.length)), bullets(absent)),
    savedPane(common, data, actions),
  ].filter(Boolean);
}

function recordMessage(t, rec) {
  if (rec.last === "finished") return t.finished(rec.rows);
  if (rec.last === "nothing") return t.nothing;
  if (rec.last === "failed") return rec.message;
  if (!rec.active) return t.idle;
  if (rec.offline) return t.noConnection;
  return rec.link ? t.connected(rec.link) : t.starting;
}

function recordStatus(t, rec, hz) {
  if (rec.last === "finished") return status("ok", t.stDone);
  if (rec.last === "failed") return status("danger", t.stFailed);
  if (rec.last === "nothing") return status("", t.stNothing);
  if (!rec.active) return status("", t.stIdle);
  if (rec.stopping) return status("live", t.stStopping);
  if (rec.offline || !rec.link) return status("live", t.stConnecting);
  return status("live", t.stLive(hz));
}

const STALE_MS = 2500;

// One live value with where it comes from and how old it is. Three blanks differ:
// a dash alone is "not here yet", a dimmed dash "it stopped coming".
function readout(t, label, value, unit, rec, locale) {
  const age = rec.at === null ? null : (Date.now() - rec.at) / 1000;
  const stale = age !== null && age * 1000 > STALE_MS;
  const shown = stale ? DASH : formatNumber(value, locale);
  const node = el("div", stale ? "sd-readout sd-readout--stale" : "sd-readout");
  const line = el("span");
  line.append(el("span", "sd-readout__value", shown), el("span", "sd-readout__unit", unit));
  const seconds = age === null ? "" : formatNumber(Math.round(age * 10) / 10, locale);
  const origin = age === null
    ? t.source
    : stale ? t.stale(seconds) : `${t.source} \u00b7 ${t.age(seconds)}`;
  node.append(el("span", "sd-readout__label", label), line, el("span", "sd-readout__ref", origin));
  return node;
}

// `analyse`, when given, opens the charts of the recording that has just ended.
// A recording is slower than asked when, over its last seconds, the car answers
// clearly fewer rows a second than the setting. One slow second says nothing.
const SLOW_WINDOWS = 10;
const SLOW_SHARE = 0.8;
// Under this many rows a second the analysis cannot estimate power.
const POWER_NEEDS_HZ = 3.5;

// The rates of the last seconds with a new one added. A second without rows is
// an outage, not a slow car, so it is left out.
function ratesAfter(rates, rate) {
  if (!Number.isFinite(rate) || rate <= 0) return rates;
  return [...rates, rate].slice(-SLOW_WINDOWS);
}

function slowText(t, rec, hz, locale) {
  const rates = rec.rates || [];
  if (!rec.active || rec.offline || rates.length < SLOW_WINDOWS) return null;
  const mean = rates.reduce((sum, rate) => sum + rate, 0) / rates.length;
  if (mean >= hz * SLOW_SHARE) return null;
  const text = mean < POWER_NEEDS_HZ ? t.slowerNoPower : t.slower;
  return text(formatNumber(mean, locale), formatNumber(hz, locale));
}

function renderRecord(t, rec, common, hz, analyse) {
  const head = panelHead(recordMessage(t, rec), recordStatus(t, rec, hz));
  const number = (value) => formatNumber(value, common.locale);
  const progress = el("p", "caption muted", t.progress(number(rec.rows), number(rec.rate)));
  const awake = rec.active && rec.awake !== null
    ? el("p", "note", rec.awake ? t.awakeOn : t.awakeOff)
    : null;
  // in a block of its own, so the button keeps its width
  const next = analyse ? el("div") : null;
  if (next) next.append(button("secondary", analyse.label, analyse.run));
  const slowly = slowText(t, rec, hz, common.locale);
  const slow = slowly ? el("p", "note", slowly) : null;
  const file = rec.path ? code(rec.path, true) : null;
  const nodes = [panel(head, progress, file, slow, awake, next)];
  if (rec.active) {
    const readouts = el("div", "readouts");
    readouts.append(
      readout(t, t.rpm, rec.rpm, "min\u207b\u00b9", rec, common.locale),
      readout(t, t.speed, rec.speedKmh, "km/h", rec, common.locale),
      readout(t, t.coolant, rec.coolantC, "\u00b0C", rec, common.locale),
    );
    nodes.push(readouts);
  }
  if (rec.columns.length) {
    nodes.push(panel(el("h3", "", t.values), code(rec.columns.join(", "), true)));
  }
  return nodes;
}
