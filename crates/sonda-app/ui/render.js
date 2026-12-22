// Turns the JSON a command returns into DOM. Text is always set as text, never as HTML.
// Class names starting with sd- are the design system's components (components.css).

const DASH = "\u2014";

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

// Thin space between thousands, and the language's decimal mark.
function formatNumber(value, decimal) {
  if (typeof value !== "number" || !Number.isFinite(value)) return DASH;
  const fixed = Number.isInteger(value) ? String(value) : value.toFixed(1);
  const [whole, fraction] = fixed.split(".");
  const grouped = whole.replace(/\B(?=(\d{3})+(?!\d))/g, "\u202f");
  return fraction ? grouped + decimal + fraction : grouped;
}

function facts(pairs) {
  const list = el("dl", "facts");
  for (const [name, value] of pairs) {
    const cell = el("dd");
    cell.append(code(value));
    list.append(el("dt", "", name), cell);
  }
  return list;
}

function table(headers, rows) {
  const wrap = el("div", "scroll");
  const node = el("table", "sd-faults");
  const head = el("tr");
  headers.forEach((h) => head.append(el("th", "", h)));
  node.appendChild(el("thead")).append(head);
  const body = node.appendChild(el("tbody"));
  for (const row of rows) {
    const tr = body.appendChild(el("tr"));
    for (const cell of row) {
      const td = tr.appendChild(el("td"));
      td.append(...(Array.isArray(cell) ? cell : [cell]).filter(Boolean));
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

function savedNote(common, reply) {
  const paths = reply.saved || [];
  if (!paths.length && !reply.saveError) return null;
  const node = el("div", "saved");
  if (paths.length) node.append(el("p", "note", common.saved), ...paths.map((p) => code(p, true)));
  if (reply.saveError) {
    node.append(el("p", "note error", `${common.notSaved}: ${reply.saveError}`));
  }
  return node;
}

const CONN_STATUS = {
  idle: "", checking: "live", ok: "ok", failed: "danger", noEngine: "danger", mismatch: "danger",
};

// The bar at the top: the one place that says whether the car is connected.
function renderConnection(t, conn, sim) {
  const field = (name, value) => {
    const node = el("div", "sd-conn__field");
    node.append(el("span", "sd-conn__k", name), el("span", "sd-conn__v", value || DASH));
    return node;
  };
  const nodes = [status(CONN_STATUS[conn.state], t.conn[conn.state])];
  if (sim) nodes.push(status("caution", t.conn.sim));
  nodes.push(
    field(t.conn.protocol, conn.link),
    field(t.conn.address, conn.address),
    field(t.conn.vin, conn.vin),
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

// The outcome of an important step, with the proof and the next thing to do.
function confirmBlock(ok, title, detail, next) {
  const node = el("div", ok ? "sd-confirm" : "sd-confirm sd-confirm--fail");
  node.setAttribute("role", ok ? "status" : "alert");
  const icon = el("span", "sd-confirm__icon");
  const drawing = svg("svg", { viewBox: "0 0 24 24", "aria-hidden": "true" });
  drawing.append(svg("path", { d: ok ? CONFIRM_ICONS.ok : CONFIRM_ICONS.fail }));
  icon.append(drawing);
  const text = el("div");
  const sentence = el("div", "sd-confirm__d");
  sentence.append(...detail);
  text.append(el("div", "sd-confirm__t", title), sentence);
  const button = el("button", `sd-btn sd-btn--${ok ? "primary" : "secondary"}`, next.label);
  button.type = "button";
  button.addEventListener("click", next.run);
  node.append(icon, text, button);
  return node;
}

// `next` is the read to offer after a good check, `retry` the one after a bad check.
function renderCheck(t, data, common, steps) {
  const pairs = [
    [t.vinGateway, data.vinGateway || t.missing],
    [t.vinEngine, data.vinEngine || t.missing],
  ];
  const good = data.engineAnswers && !data.vinMismatch;
  const vin = data.vinEngine || data.vinGateway || t.missing;
  const proof = [`${t.car} `, code(vin, true), ` ${t.answers(data.link)}`];
  const head = good
    ? confirmBlock(true, t.okTitle, proof, steps.next)
    : data.vinMismatch
      ? confirmBlock(false, t.mismatchTitle, [t.mismatch], steps.retry)
      : confirmBlock(false, t.noEngineTitle, [t.noEngine], steps.retry);
  return [head, panel(facts(pairs))];
}

// The connection view: the steps always, then the outcome of the last check.
function renderConnectionView(t, view, common, actions) {
  const steps = renderSteps(t.steps, view);
  if (view.check === undefined) return [steps];
  if (view.check === null) return [steps, ...renderCheckFailed(t, actions)];
  if (view.check.failed) {
    const detail = [view.check.failed];
    return [confirmBlock(false, t.readFailedTitle, detail, actions.retry), steps];
  }
  const [head, facts_] = renderCheck(t, view.check, common, actions);
  return [head, steps, facts_];
}

function renderCheckFailed(t, steps) {
  return [confirmBlock(false, t.failTitle, [t.failText], steps.retry), renderAdvice(t)];
}

function renderAdvice(t) {
  return panel(el("h3", "", t.adviceTitle), bullets(t.advice));
}

const KIND_ORDER = ["active", "stored", "historic"];
const KIND_STATUS = { active: "danger", stored: "caution", historic: "hollow" };

function moduleCell(module) {
  const address = "0x" + module.address.toString(16).toUpperCase().padStart(2, "0");
  return [module.name + " ", code(address, true)];
}

function faultRow(t, module, fault) {
  const details = [el("div", "muted", t.unknown), el("div", "note", fault.status_text.join("; "))];
  const kind = status(KIND_STATUS[fault.kind] || "", t.kinds[fault.kind] || fault.kind);
  return [code(fault.code), moduleCell(module), details, kind];
}

// Active faults first, then stored, then historic. Modules without faults stay listed.
function faultRows(t, modules) {
  const rank = (fault) => {
    const index = KIND_ORDER.indexOf(fault.kind);
    return index < 0 ? KIND_ORDER.length : index;
  };
  const found = modules.flatMap((m) => m.faults.map((f) => ({ module: m, fault: f })));
  found.sort((a, b) => rank(a.fault) - rank(b.fault));
  const rows = found.map(({ module, fault }) => faultRow(t, module, fault));
  for (const module of modules.filter((m) => m.note)) {
    rows.push([code(DASH, true), moduleCell(module), el("div", "note", module.note), null]);
  }
  for (const module of modules.filter((m) => !m.note && !m.faults.length)) {
    rows.push([code(DASH, true), moduleCell(module), null, status("ok", t.none)]);
  }
  return rows;
}

function renderFaults(t, reply, common) {
  const data = reply.report;
  if (!data.modules.length) return [panel(el("h3", "", t.empty))];
  const summary = panel(
    el("h3", "", t.summary(data.modules.length, data.total_faults)),
    data.vin ? code("VIN " + data.vin) : null,
    el("p", "note", t.noMeaning),
  );
  const rows = faultRows(t, data.modules);
  return [
    summary,
    table([t.code, t.module, t.details, t.status], rows),
    savedNote(common, reply),
  ].filter(Boolean);
}

function versionModule(t, module) {
  const head = panelHead(module.name);
  if (module.note) return panel(head, el("p", "note", module.note));
  const list = (items) => (items && items.length ? items.join(", ") : DASH);
  const parts = [
    head,
    facts([
      [t.programmed, module.date || t.unknownDate],
      [t.calid, list(module.calid)],
      [t.cvn, list(module.cvn)],
    ]),
  ];
  if (!module.layout_confirmed) {
    parts.push(el("p", "note", t.unreliable), code(module.raw, true));
  }
  const rows = (module.units || []).map((u) => [u.class, code(u.id), code(u.version)]);
  if (rows.length) parts.push(table([t.unit, t.id, t.version], rows));
  return panel(...parts);
}

function renderVersions(t, data, common) {
  const verdict = data.verdict;
  const flagged = verdict.kind === "gearbox_before_engine" || verdict.kind === "unknown";
  const head = panelHead(t.verdict[verdict.kind](verdict), flagged && status("caution", t.check));
  return [
    panel(head, el("p", "note", t.cvnNote)),
    ...data.report.modules.map((m) => versionModule(t, m)),
    savedNote(common, data),
  ].filter(Boolean);
}

function signalRow(t, signal) {
  const sample = signal.values.map((v) => `${v.column} = ${v.value}`).join(", ");
  const name = [signal.label + " ", signal.verified ? null : status("caution", t.unverified)];
  return [code("0x" + signal.pid), name, code(sample), code(signal.raw, true)];
}

function renderPids(t, data) {
  if (!data.engine) return [panel(el("h3", "", t.noEngine))];
  const rows = data.signals.map((s) => signalRow(t, s));
  const absent = data.missing.map((p) => `0x${p.pid} ${p.label}`);
  return [
    panel(el("h3", "", t.engine(data.engine))),
    table(["PID", t.value, t.sample, t.raw], rows),
    panel(el("h3", "", t.missing(absent.length)), bullets(absent)),
  ];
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

function readout(label, value, unit, decimal) {
  const shown = formatNumber(value, decimal);
  const node = el("div", shown === DASH ? "sd-readout sd-readout--stale" : "sd-readout");
  const line = el("span");
  line.append(el("span", "sd-readout__value", shown), el("span", "sd-readout__unit", unit));
  node.append(el("span", "sd-readout__label", label), line);
  return node;
}

function renderRecord(t, rec, common, hz) {
  const head = panelHead(recordMessage(t, rec), recordStatus(t, rec, hz));
  const readouts = el("div", "readouts");
  const number = (value) => formatNumber(value, common.decimal);
  const progress = el("p", "caption progress", t.progress(number(rec.rows), number(rec.rate)));
  readouts.append(
    readout(t.rpm, rec.rpm, "min\u207b\u00b9", common.decimal),
    readout(t.speed, rec.speedKmh, "km/h", common.decimal),
    readout(t.coolant, rec.coolantC, "\u00b0C", common.decimal),
  );
  const nodes = [panel(head, progress, rec.path ? code(rec.path, true) : null), readouts];
  if (rec.columns.length) {
    nodes.push(panel(el("h3", "", t.values), code(rec.columns.join(", "), true)));
  }
  return nodes;
}
