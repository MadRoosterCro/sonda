// The pulls of a recording on the Analysis screen: one pull as its own stretch of
// the charts, stepping from one to the next, and the band that shows where they are.
// The core finds the pulls; nothing here reads the car.

// How much of the recording is shown before and after a pull, in seconds: enough to
// see what the engine did as the pedal went down and came up.
const PULL_LEAD_S = 1;
// The band of full throttle above the panels: its drawing box, stretched to the
// width of the plot.
const BAND_BOX = [1000, 8];
// The keys that step through the pulls, as the buttons' tooltips name them.
// The keys that step through the pulls. The first of each is on every keyboard and
// is the one a tooltip names; the second serves where the keyboard has it.
const PULL_KEYS = { prev: [",", "PageUp"], next: [".", "PageDown"], whole: ["0", "Home"] };
// Focus finds these again after the charts are drawn anew.
const PULL_IDS = { whole: "pull-whole", pulls: "pull-pulls", prev: "pull-prev", next: "pull-next" };

// Which step a key asks for, or null.
function pullKeyOf(key) {
  return Object.keys(PULL_KEYS).find((name) => PULL_KEYS[name].includes(key)) || null;
}

// The tooltip of a step: its name and the key every keyboard has for it.
function pullTip(node, label, name) {
  return setTip(node, label, PULL_KEYS[name][0]);
}

function overlaps(gap, pull) {
  return gap.from <= pull.to && gap.to >= pull.from;
}

// Which pull a deviation is in, or -1 when it is in none.
function pullOf(gap, pulls) {
  return pulls.findIndex((pull) => overlaps(gap, pull));
}

// The seconds a pull is shown over, counted from the moment of full throttle.
function pullSpan(pull) {
  return [-PULL_LEAD_S, Math.round((pull.to - pull.from + PULL_LEAD_S) * 100) / 100];
}

// One trace cut to a pull, with its seconds counted from the pull's start.
function pullTrace(trace, pull) {
  const [from, to] = [pull.from - PULL_LEAD_S, pull.to + PULL_LEAD_S];
  const kept = trace.t.map((at, index) => index).filter((index) => {
    const at = trace.t[index];
    return at >= from && at <= to;
  });
  const shifted = (at) => Math.round((at - pull.from) * 100) / 100;
  const part = (values) => (values ? kept.map((index) => values[index]) : values);
  const gaps = trace.gaps.filter((gap) => gap.from <= to && gap.to >= from).map((gap) => ({
    ...gap, from: shifted(Math.max(gap.from, from)), to: shifted(Math.min(gap.to, to)),
  }));
  return {
    ...trace, t: kept.map((index) => shifted(trace.t[index])),
    actual: part(trace.actual), setpoint: part(trace.setpoint), gaps,
  };
}

// The analysis of one pull: every trace cut to it. A trace with no row there is left
// out, so its panel is not drawn empty.
function pullData(data, pull) {
  const cut = (trace) => pullTrace(trace, pull);
  const held = (trace) => trace.t.length > 0;
  const power = data.power && data.power.trace ? cut(data.power.trace) : null;
  return {
    ...data, traces: data.traces.map(cut).filter(held),
    power: data.power && { ...data.power, trace: power && held(power) ? power : null },
  };
}

// The pull before or after the one shown. The whole recording, `null`, stands
// before the first pull; there is nothing before it and nothing after the last.
function pullStep(count, shown, forward) {
  if (forward) {
    if (shown === null) return count ? 0 : null;
    return Math.min(shown + 1, count - 1);
  }
  // back from the first pull there is nothing: the switch leads to the whole recording
  return shown === null ? null : Math.max(shown - 1, 0);
}

// What the summary says of the pulls: how many, and in how many a deviation is.
function pullsSaid(t, gaps, pulls, locale) {
  const hit = pulls.filter((pull) => gaps.some(({ gap }) => overlaps(gap, pull))).length;
  return `${formOf(t.pullWords, pulls.length, locale)}, ${t.deviationIn(hit)}`;
}

// The arrows round "2 / 14". They step among the pulls and stop at the first and last.
function pullStepper(t, count, shown, go) {
  const stepper = el("span", "sd-stepper");
  const step = (forward, label, name) => {
    const next = pullStep(count, shown, forward);
    const node = pullTip(iconButton(label, label, name, () => go(next)), label, name);
    node.id = PULL_IDS[name];
    node.disabled = next === shown;
    return node;
  };
  const place = el("span", "sd-stepper__n", `${shown + 1} / ${count}`);
  place.setAttribute("aria-label", t.pullOf(shown + 1, count));
  stepper.append(step(false, t.prevPull, "prev"), place, step(true, t.nextPull, "next"));
  return stepper;
}

// The switch between the whole recording and its pulls, with the arrows beside it
// while a pull is shown. `pull.last` is the pull the switch goes back to.
function pullNav(t, [count, locale], pull, go) {
  const nav = el("div", "sd-trace__nav");
  const seg = segmentGroup(t.pullView, true);
  const whole = segment(PULL_IDS.whole, t.whole, pull.shown === null, () => go(null));
  pullTip(whole, t.whole, "whole");
  const label = t.pullsTab(formatNumber(count, locale));
  const pulls = segment(PULL_IDS.pulls, label, pull.shown !== null, () => go(pull.last));
  pulls.disabled = count === 0;
  seg.append(whole, pulls);
  nav.append(seg);
  if (pull.shown !== null) nav.append(pullStepper(t, count, pull.shown, go));
  return nav;
}

// The band above the panels: where the pedal was fully down, over the shown
// seconds. `room` is what the charts keep free at their left and right, so the
// band lines up with their lines. With `go`, a stretch can be clicked to open it.
function pullBand(t, stretches, span, room, go) {
  const [width, height] = BAND_BOX;
  const band = el("div", "pull-band");
  band.style.paddingLeft = `${room[0]}px`;
  band.style.paddingRight = `${room[1]}px`;
  const box = svg("svg", { viewBox: `0 0 ${width} ${height}`, preserveAspectRatio: "none" });
  box.setAttribute("role", "img");
  box.setAttribute("aria-label", `${t.fullThrottle}: ${stretches.length}`);
  const place = (at) => ((at - span[0]) / (span[1] - span[0])) * width;
  stretches.forEach((stretch, index) => {
    const x = Math.max(place(stretch.from), 0);
    const mark = svg("rect", {
      class: "state", x, y: 0, height, width: Math.max(Math.min(place(stretch.to), width) - x, 1),
    });
    if (go) mark.addEventListener("click", () => go(index));
    box.append(mark);
  });
  band.classList.toggle("pull-band--open", Boolean(go));
  band.append(box);
  return [el("div", "label muted", t.fullThrottle), band];
}
