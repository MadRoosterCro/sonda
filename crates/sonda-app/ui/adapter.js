// Connecting through an OBD adapter in place of the ENET cable (design system,
// components/ScreenVezaAdapter). The window only lists serial devices and names
// one; the Rust side opens it and talks to the car.

// The steps of connecting through an adapter, in the order the core takes them.
const ADAPTER_STEPS = ["device", "adapter", "car"];
// The row of the list that takes a typed path.
const TYPED_DEVICE = "typed";
const ADAPTER_IDS = {
  cable: "via-cable", adapter: "via-adapter", refresh: "devices-refresh",
  connect: "adapter-connect", path: "device-path", other: "adapter-other",
  hint: "adapter-hint",
};

// What the car is reached through, as the connection bar says it: the cable, or
// the adapter with what it is on when the system says so.
function viaText(t, conn) {
  if (conn.via !== "adapter") return conn.via === "cable" ? t.cable : null;
  const on = { usb: t.usb, bluetooth: t.bluetooth }[conn.kind];
  return on ? `${t.adapter}${DOT}${on}` : t.adapter;
}

// The state of the connection with what it goes through, for the narrow bar.
function viaState(t, said, conn) {
  const short = { cable: t.cableShort, adapter: t.adapterShort }[conn.via];
  return short ? `${said}${DOT}${short}` : said;
}

// Which row of the list is chosen: the remembered device when it is listed, the
// typed path when it is not, the first device when nothing is remembered.
function chosenDevice(devices, path, typing) {
  if (typing) return TYPED_DEVICE;
  if (devices.some((device) => device.path === path)) return path;
  if (path) return TYPED_DEVICE;
  return devices.length ? devices[0].path : TYPED_DEVICE;
}

// The three steps of the last try: those before the one that failed are done, it
// says what happened and what to do, and those after it wait. `check` is the reply,
// undefined when none was made.
function adapterSteps(t, check, busy, device) {
  const failed = check && check.adapterFailed;
  const at = failed ? ADAPTER_STEPS.indexOf(failed.step) : -1;
  return ADAPTER_STEPS.map((step, index) => {
    if (failed && index === at) {
      const error = t.errors[step];
      // a device fails to open for more than one reason, and the advice follows it
      const text = error[failed.reason] || error.text;
      return { state: "fail", title: error.title, detail: text(device), said: failed.text || "" };
    }
    const done = failed ? index < at : Boolean(check);
    const now = !check && busy && index === 0;
    const state = done ? "done" : now ? "now" : "";
    return { state, title: t.steps[step], detail: "", said: "" };
  });
}

// ---- drawing ----

// While the car is being asked the way to it stays as it is.
function viaSwitch(t, via, choose, busy) {
  const seg = segmentGroup(t.viaLabel, false);
  const ways = VIAS.map((way) => (
    segment(ADAPTER_IDS[way], t[way], via === way, () => choose(way))
  ));
  for (const way of ways) way.disabled = busy;
  seg.append(...ways);
  return seg;
}

function deviceRow(t, device, model, on) {
  const row = el("label");
  const radio = el("input", "sd-radio");
  const checked = model.chosen === device.path;
  Object.assign(radio, { type: "radio", name: "device", checked, disabled: model.busy });
  radio.addEventListener("change", () => on.pick(device.path));
  const kind = { usb: t.usb, bluetooth: t.bluetooth }[device.kind] || "";
  row.append(
    radio, el("span", "sd-devices__name", device.name), el("span", "sd-devices__kind", kind),
    el("span", "sd-devices__path", device.path),
  );
  return row;
}

// The last row: a path typed by hand, for a device the list does not see.
function typedRow(t, model, on) {
  const row = el("label");
  const radio = el("input", "sd-radio");
  const typed = model.chosen === TYPED_DEVICE;
  Object.assign(radio, { type: "radio", name: "device", checked: typed, disabled: model.busy });
  // the row is only opened here: the device stays until a path is typed
  radio.addEventListener("change", on.typing);
  row.append(radio, el("span", "sd-devices__name", t.typePath));
  if (!typed) return row;
  const input = el("input", "sd-input sd-input--text");
  Object.assign(input, { id: ADAPTER_IDS.path, type: "text", value: model.path });
  input.disabled = model.busy;
  input.maxLength = DEVICE_PATH_MAX;
  input.spellcheck = false;
  input.setAttribute("aria-label", t.pathLabel);
  input.placeholder = t.pathLabel;
  input.addEventListener("input", () => on.type(input.value));
  row.append(input);
  return row;
}

// The devices found, one of them chosen, with the way to look again and the row
// for a typed path. An empty list says what to do.
function deviceList(t, model, on) {
  const list = el("div", "sd-devices");
  list.setAttribute("role", "radiogroup");
  list.setAttribute("aria-label", t.devices);
  const head = el("div", "sd-devices__head");
  const count = formatNumber(model.devices.length, model.locale);
  head.append(
    `${t.devices}${DOT}${count}`,
    smallButton("ghost", t.refresh, on.refresh, null, ADAPTER_IDS.refresh),
  );
  list.append(head);
  if (!model.devices.length) list.append(el("div", "sd-devices__empty", t.noDevices));
  for (const device of model.devices) list.append(deviceRow(t, device, model, on));
  list.append(typedRow(t, model, on));
  return list;
}

// What the system or the core said, in its own words and its own row.
function systemSaid(t, text) {
  const row = el("div", "sd-steps__d", `${t.systemSays} `);
  row.append(el("code", "sd-code sd-code--muted", text));
  return row;
}

// The steps of the last try as the design system's Steps, the failed one with its
// message beside it and under that what the system said.
function adapterStepList(t, a, steps) {
  const list = el("ol", "sd-steps");
  steps.forEach((step, index) => {
    const row = stepRow(t, index + 1, step.state, step.title, step.detail);
    if (step.said) row.querySelector(".sd-steps__d").after(systemSaid(a, step.said));
    list.append(row);
  });
  return list;
}

// Said under the one main button when a check could not be made at all.
function notStarted(t, problem) {
  const node = el("div", "sd-notice sd-notice--danger sd-notice--block");
  node.setAttribute("role", "alert");
  const text = el("div");
  text.append(el("b", "", t.notStarted), systemSaid(t, problem));
  node.append(shelfIcon("warning"), text);
  return node;
}

// The Connection screen while the adapter is chosen: the list and its one main
// button, the sentence about speed, and after a try its steps.
function adapterView(t, model, on) {
  const a = t.adapter;
  const failed = model.check && model.check.adapterFailed;
  const parts = [deviceList(a, model, on), el("p", "sd-note", a.slower)];
  // once the car is reached the outcome above carries the screen's main button
  if (!failed && !model.reached) {
    const connect = button("primary", a.connect, on.connect);
    connect.id = ADAPTER_IDS.connect;
    connect.disabled = model.busy || !model.device;
    const row = el("div", "sd-toolbar");
    row.append(connect);
    parts.push(row);
    // always there, so that typing a path shows and hides it without a redraw
    const hint = el("div", "sd-field__hint", a.noDevice);
    Object.assign(hint, { id: ADAPTER_IDS.hint, hidden: Boolean(model.device) });
    parts.push(hint);
    // no step began, so none is shown
    if (model.problem && !model.busy) parts.push(notStarted(a, model.problem));
  }
  if (!model.check && !model.busy) return parts;
  const steps = adapterSteps(a, model.check, model.busy, model.device);
  parts.push(adapterStepList(t.check.steps, a, steps));
  if (failed) {
    const again = el("div", "sd-toolbar");
    const other = smallButton("ghost", a.other, on.other, null, ADAPTER_IDS.other);
    again.append(button("secondary", a.again, on.connect), other);
    parts.push(again);
  }
  return parts;
}
