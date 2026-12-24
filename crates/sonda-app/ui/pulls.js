// The pulls of a recording on the Analysis screen: one pull as its own stretch of
// the charts, stepping from one to the next, and the strip that shows where they are.
// The core finds the pulls; nothing here reads the car.

// How much of the recording is shown before and after a pull, in seconds: enough to
// see what the engine did as the pedal went down and came up.
const PULL_LEAD_S = 1;
// A pull narrower than this on the strip does not carry its number (design system,
// components/ScreenGrafDetalji).
const PULL_NUMBER_PX = 20;
const PULL_STRIP_ID = "pull-strip-";
// The keys that move along the strip, and by how many pulls.
const STRIP_KEYS = { ArrowLeft: -1, ArrowRight: 1 };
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
// `lead` is how many seconds are shown before and after it.
function pullSpan(pull, lead = PULL_LEAD_S) {
  return [-lead, Math.round((pull.to - pull.from + lead) * 100) / 100];
}

// One trace cut to a pull, with its seconds counted from the pull's start. The pull
// has its own readings of the trace, as they were read: those of the whole recording
// are thinned. The estimate of power has none, and is cut from the thinned ones.
function pullTrace(whole, pull, lead = PULL_LEAD_S) {
  const own = pull.traces && pull.traces[whole.id];
  const trace = own ? { ...whole, ...own } : whole;
  const [from, to] = [pull.from - lead, pull.to + lead];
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

// The estimate of power in an open pull is joined from a few points. Under this
// many of them each is drawn, so that the line is not read as measured throughout.
const DOTTED_UNDER = 30;

function dotted(trace) {
  const readings = trace.actual.filter((value) => !isMissing(value)).length;
  return { ...trace, dotted: readings < DOTTED_UNDER };
}

// The analysis of one pull: every trace cut to it. A trace with no sample there is
// left out, so its panel is not drawn empty. A break in a line is a row, not a sample.
function pullData(data, pull, lead = PULL_LEAD_S) {
  const cut = (trace) => pullTrace(trace, pull, lead);
  const held = (trace) => trace.actual.some((value) => !isMissing(value));
  const power = data.power && data.power.trace ? dotted(cut(data.power.trace)) : null;
  return {
    ...data, traces: data.traces.map(cut).filter(held), dropped: droppedPanels([pull]),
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

// The deviations within one pull.
function gapsIn(gaps, pull) {
  return gaps.filter(({ gap }) => overlaps(gap, pull)).map(({ gap }) => gap);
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

// The switch between the whole recording, its pulls and its timed runs, with the
// arrows beside it while a pull or a run is shown. `pull.last` is the pull the
// switch goes back to. `runs` holds how many ranges have a run, the one shown or
// null, and how to show one; the third choice is there only when there are any.
function pullNav(t, [count, locale], pull, go, runs) {
  const nav = el("div", "sd-trace__nav");
  const seg = segmentGroup(t.pullView, true);
  const timed = runs.shown !== null;
  const whole = segment(PULL_IDS.whole, t.whole, pull.shown === null && !timed, () => go(null));
  // a segment's word says what it does: its tooltip is the key alone
  pullTip(whole, "", "whole");
  const label = t.pullsTab(formatNumber(count, locale));
  const pulls = segment(PULL_IDS.pulls, label, pull.shown !== null, () => go(pull.last));
  pulls.disabled = count === 0;
  seg.append(whole, pulls);
  if (runs.count) {
    const tab = t.accel.tab(formatNumber(runs.count, locale));
    seg.append(segment(RUN_TAB_ID, tab, timed, () => runs.go(runs.shown || 0)));
  }
  nav.append(seg);
  if (timed) nav.append(pullStepper(t.accel, runs.count, runs.shown, runs.go));
  else if (pull.shown !== null) nav.append(pullStepper(t, count, pull.shown, go));
  return nav;
}

// Where each pull stands on the strip, in hundredths of the recording's length.
function pullPlaces(pulls, span) {
  const length = span[1] - span[0];
  const share = (seconds) => (length > 0 ? (seconds / length) * 100 : 0);
  return pulls.map((pull) => {
    const left = share(pull.from - span[0]);
    return { left, width: Math.min(share(pull.to - pull.from), 100 - left) };
  });
}

// What a pull on the strip says: its number, when it began, how long it took and
// what was `found` in it.
function pullWords(t, index, pull, [start, locale], found) {
  const began = start ? new Date(start.getTime() + pull.from * MS_PER_SECOND) : null;
  const seconds = `${formatNumber(pull.to - pull.from, locale)} s`;
  const facts = [index + 1, began ? timeText(began, locale, true) : null, seconds, ...found];
  return { label: t.pullLabel(facts.filter(Boolean)), tip: t.pullTip(facts.filter(Boolean)) };
}

// The pull the arrow keys go to from `at`, or `at` itself at either end.
function stripStep(count, at, key) {
  const by = STRIP_KEYS[key];
  if (!by) return at;
  return Math.min(Math.max(at + by, 0), count - 1);
}

function stripPull(words, place, open, go) {
  const node = el("button", "sd-pulls__pull");
  node.type = "button";
  node.style.left = `${place.left}%`;
  node.style.width = `${place.width}%`;
  node.setAttribute("aria-label", words.label);
  if (open) node.setAttribute("aria-current", "true");
  // Tab stops at one pull; the arrows reach the others
  node.tabIndex = open ? 0 : -1;
  node.addEventListener("click", go);
  return setTip(node, words.tip);
}

// Wide pulls carry their number, and narrow ones lose it as the strip narrows.
function numberPulls(track) {
  const number = () => [...track.children].forEach((pull, index) => {
    pull.textContent = pull.offsetWidth >= PULL_NUMBER_PX ? String(index + 1) : "";
  });
  new ResizeObserver(number).observe(track);
}

// The strip above the panels: every pull of the recording on its time line, the
// open one marked, and under it the marks of what was found in each. `room` is what
// the charts keep free at their left and right, so the strip lines up with them.
// `view` holds the open pull, how to open one, the recording's start, the language
// and the recording's deviations.
function pullStrip(t, pulls, span, room, view) {
  const strip = el("div", "sd-pulls");
  strip.style.paddingLeft = `${room[0]}px`;
  strip.style.paddingRight = `${room[1]}px`;
  const head = el("div", "sd-pulls__head", t.pullsHead(formatNumber(pulls.length, view.locale)));
  head.append(" ", el("span", "", t.pullsHint));
  const track = el("div", "sd-pulls__track");
  const places = pullPlaces(pulls, span);
  pulls.forEach((pull, index) => {
    const found = pullFindings(t.drop, pull, gapsIn(view.gaps, pull), view.locale);
    const words = pullWords(t, index, pull, [view.start, view.locale], found);
    const node = stripPull(words, places[index], index === view.open, () => view.go(index));
    // focus finds the pull again after the charts are drawn anew
    node.id = `${PULL_STRIP_ID}${index}`;
    track.append(node);
  });
  if (view.open === null && track.firstChild) track.firstChild.tabIndex = 0;
  track.addEventListener("keydown", (event) => {
    const at = [...track.children].indexOf(event.target);
    if (at < 0 || !STRIP_KEYS[event.key]) return;
    // the arrows belong to the strip here, not to the cursor of the charts
    event.stopPropagation();
    event.preventDefault();
    track.children[stripStep(pulls.length, at, event.key)].focus();
  });
  // two clicks on a pull are not a wish for the large view
  track.addEventListener("dblclick", (event) => event.stopPropagation());
  numberPulls(track);
  const deviates = (pull) => gapsIn(view.gaps, pull).length > 0;
  const marks = stripMarkRow(stripMarks(pulls, places, deviates));
  strip.append(head, track, marks, stripLegend(t.drop));
  return strip;
}
