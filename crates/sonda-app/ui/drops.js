// The drop at full throttle on the Analysis screen: what the summary, the strip of
// pulls, the list of findings and the charts say of it. The core finds the drops;
// nothing here reads the car.

// The values the core watches for a drop, in the order they are told (design
// system, components/ScreenPad).
const DROP_VALUES = ["rail", "boost", "maf"];
// The panel each of them is drawn in.
const DROP_PANELS = { rail: "rail", boost: "boost", maf: "air" };
const SPEED_TRACE = "rpm";
// How far apart the two marks of one pull stand under the strip, in pixels from
// the pull's middle: the drop to the left, the deviation to the right.
const MARK_APART_PX = { drop: -6, deviation: 7 };
// The levels before and after a drop are drawn over the seconds they are medians of.
const LEVEL_S = 2;
const DROP_LINE_PX = 1.5;
// The flag at the top of the drop's line: its height, its corner and the room
// round its words, in the design's pixels.
const DROP_FLAG = { tall: 18, corner: 3, pad: 7, font: 11 };
// How far a level fell, written beside the drop's line: the size of its figures,
// how far from the line they stand (`beside`) and from the level they are under or
// over (`off`), the room they need below the level after (`below`) and the room a
// side needs past their width (`spare`). A level stops short of the drop's line by
// `gap`.
const LEVEL_TEXT = { font: 12, beside: 6, off: 4, below: 18, spare: 12, gap: 3 };

// Where the figures of a fall stand, in the chart's own pixels. Under the level
// after, or over the level before when the panel ends too soon below; left of the
// drop's line, or right of it when the left side is too narrow for them. `box` is
// the drawing area, `line` the x of the drop's line, `levels` the y of both levels,
// `width` that of the figures and `ratio` the pixels of the screen in one of CSS.
function levelTextPlace(box, line, levels, width, ratio) {
  const text = LEVEL_TEXT;
  const under = box.top + box.height - levels.after >= text.below * ratio;
  const left = line - box.left >= width + text.spare * ratio;
  return {
    x: line + (left ? -1 : 1) * text.beside * ratio,
    y: under ? levels.after + text.off * ratio : levels.before - text.off * ratio,
    align: left ? "right" : "left",
    baseline: under ? "top" : "bottom",
  };
}

function hasDrop(pull) {
  return pull.drop.state === "drop";
}

// The panels a drop is drawn in: those of the values that fell in one of `pulls`.
function droppedPanels(pulls) {
  const fell = pulls.filter(hasDrop).flatMap((pull) => pull.drop.falls);
  return [...new Set(fell.map((fall) => DROP_PANELS[fall.id]))];
}

// In how many pulls a drop was found, or null when none of them could be checked:
// that is not the same as none with a drop.
function dropsListed(pulls) {
  const counts = dropCounts(pulls);
  return counts.checked ? counts.drops : null;
}

// The value that fell furthest in a drop.
function worstFall(drop) {
  return drop.falls.reduce((worst, fall) => (fall.percent > worst.percent ? fall : worst));
}

// How the pulls of a recording came out of the check: how many there are, in how
// many a drop is, how many were checked, and how many were not for each reason.
function dropCounts(pulls) {
  const why = { short: 0, missing: 0, sparse: 0 };
  for (const pull of pulls.filter((one) => one.drop.state === "unchecked")) {
    why[pull.drop.why] += 1;
  }
  const unchecked = why.short + why.missing + why.sparse;
  return {
    total: pulls.length, drops: pulls.filter(hasDrop).length,
    checked: pulls.length - unchecked, why,
  };
}

// The watched values a recording lacks, and engine speed when that is what is missing.
function missingValues(traces) {
  const has = (id) => traces.some((trace) => trace.id === id);
  const lacking = DROP_VALUES.filter((id) => !has(id));
  return has(SPEED_TRACE) ? lacking : [...lacking, SPEED_TRACE];
}

// Names in a sentence that says none of them is there: "a, b nor c".
function noneOf(t, names) {
  if (names.length < 2) return names.join("");
  return `${names.slice(0, -1).join(", ")}${t.nor}${names[names.length - 1]}`;
}

// The two rows of the summary: the pulls with a drop and the pulls with a
// deviation, each with its figure, the shape of its mark and its words. A row that
// counts none is `zero`; a check that could not be made has a dash, never a nought.
// `deviating` is null when the car gave no setpoint to compare with.
function summaryFacts(t, counts, deviating, locale) {
  const figure = (value) => formatNumber(value, locale);
  const partly = counts.checked < counts.total
    ? `${DOT}${t.checkedOf(figure(counts.checked), figure(counts.total))}` : "";
  const drop = counts.checked === 0
    ? { n: DASH, mark: "none", text: t.unchecked, zero: true }
    : {
      n: figure(counts.drops), mark: counts.drops ? "drop" : "none",
      text: `${t.withDrop}${partly}`, zero: counts.drops === 0,
    };
  const deviation = deviating === null
    ? { n: DASH, mark: "none", text: t.deviationUnchecked, zero: true }
    : {
      n: figure(deviating), mark: deviating ? "dev" : "none",
      text: t.withDeviation, zero: deviating === 0,
    };
  return [drop, deviation];
}

// `counts.gaps` is how many deviations the whole recording has.
// What the figures of the summary mean, as sentences: why a check was not made,
// that a drop stands though no deviation was found, and that finding nothing
// confirms nothing. Why a drop came is never said: whether the engine asked for
// less is not looked at.
function summarySaid(t, counts, deviating, lacking, locale) {
  const said = [];
  if (counts.why.missing) said.push(t.missing(noneOf(t, lacking.map((id) => t.values[id]))));
  const short = formatNumber(counts.why.short, locale);
  if (counts.why.short) {
    said.push(formOf((rule) => t.shortPulls(rule, short), counts.why.short, locale));
  }
  if (counts.why.sparse === counts.total) said.push(t.allSparse);
  else if (counts.why.sparse) {
    const sparse = formatNumber(counts.why.sparse, locale);
    said.push(formOf((rule) => t.sparsePulls(rule, sparse), counts.why.sparse, locale));
  }
  // with a pull that has both, the two rows of the summary say it already
  if (counts.drops && deviating !== null && !counts.both) {
    said.push(deviating || counts.gaps ? t.dropDeviationElsewhere : t.dropNoDeviation);
  }
  if (counts.checked && !counts.drops && deviating === 0) {
    said.push(counts.total === 1 ? t.nothingOne : t.nothing);
  }
  return said;
}

// What the strip's tooltip adds for one pull: its drop, or why it was not checked,
// and its largest deviation. `gaps` are the deviations within the pull.
function pullFindings(t, pull, gaps, locale) {
  const said = [];
  if (hasDrop(pull)) said.push(t.tipDrop(fallText(worstFall(pull.drop).percent, locale)));
  if (pull.drop.state === "unchecked") {
    said.push({ short: t.tipShort, sparse: t.tipSparse }[pull.drop.why] || t.tipUnchecked);
  }
  if (gaps.length) {
    const worst = gaps.reduce((a, b) => (Math.abs(b.percent) > Math.abs(a.percent) ? b : a));
    said.push(t.tipDeviation(percentText(worst.percent, locale)));
  }
  return said;
}

// A fall as it is written: a whole percent with the minus before it.
function fallText(percent, locale) {
  return percentText(-percent, locale);
}

// The marks under the strip: for each pull which shapes stand under it, and where,
// in hundredths of the strip and pixels from there.
function stripMarks(pulls, places, deviates) {
  return pulls.flatMap((pull, index) => {
    const middle = places[index].left + places[index].width / 2;
    const both = hasDrop(pull) && deviates(pull);
    const at = (kind) => ({ kind, left: middle, shift: both ? MARK_APART_PX[kind] : 0 });
    return [hasDrop(pull) ? at("drop") : null, deviates(pull) ? at("deviation") : null];
  }).filter(Boolean);
}

// The drops of a recording as findings: one for each pull that has one, with the
// value that fell furthest.
function dropFindings(pulls) {
  return pulls.map((pull, index) => ({ pull, index })).filter(({ pull }) => hasDrop(pull))
    .map(({ pull, index }) => ({ drop: pull.drop, pull: index, at: pull.drop.at }));
}

// Deviations and drops as one list, in the order they happened.
function findingsOf(gaps, pulls) {
  const deviations = gaps.map((entry) => ({ ...entry, at: entry.gap.from }));
  return [...deviations, ...dropFindings(pulls)].sort((a, b) => a.at - b.at);
}

// How far into a pull its drop came, in tenths of a second.
function secondsInto(pull, locale) {
  return formatNumber(Math.round((pull.drop.at - pull.from) * 10) / 10, locale);
}

// The values that fell in a drop with how far each fell, the deepest first.
// `names` are the names of the panels; inside a sentence they start small.
function fallsSaid(names, drop, locale, inSentence) {
  return [...drop.falls].sort((a, b) => b.percent - a.percent).map((fall) => {
    const name = names[DROP_PANELS[fall.id]];
    const said = inSentence ? midSentence(name, locale) : name;
    return `${said} ${fallText(fall.percent, locale)}`;
  });
}

// Under a picture of the whole recording: in how many of its pulls a drop is, of
// those that were checked when not all were. Null when there is none.
function dropsLine(t, pulls, locale) {
  const counts = dropCounts(pulls);
  if (!counts.drops) return null;
  const figure = (value) => formatNumber(value, locale);
  const all = counts.checked === counts.total;
  // of one pull there is nothing to count
  if (counts.checked === 1) return { lead: null, text: all ? t.inOnlyPull : t.inOnlyChecked };
  const said = (rule) => (all ? t.inPulls : t.inChecked)(
    rule, figure(counts.drops), figure(counts.checked),
  );
  return { lead: null, text: formOf(said, counts.checked, locale) };
}

// A median before a drop and the one after it, written with as many decimals as
// each other.
function levelPair(before, after, locale) {
  const tenths = (value) => Math.round(value * 10) / 10;
  const whole = [before, after].every((value) => Number.isInteger(tenths(value)));
  const digits = whole ? 0 : 1;
  const format = new Intl.NumberFormat(locale, {
    minimumFractionDigits: digits, maximumFractionDigits: digits,
  });
  return [before, after].map((value) => (Number.isFinite(value) ? format.format(value) : DASH));
}

// The drop of an open pull as the one sentence under a picture: the values that
// fell and how far, and when. Null when the pull has none.
function dropLine(t, names, pull, locale) {
  if (!pull || !hasDrop(pull)) return null;
  const fell = fallsSaid(names, pull.drop, locale, true);
  const said = [...fell, t.after(secondsInto(pull, locale))];
  return { lead: t.name, text: said.join(", ") };
}

// The pulls with a drop as the rows of the printed table: the pull, when it began,
// the second of the drop within it and the values that fell.
function printedDrops(names, pulls, start, locale) {
  return dropFindings(pulls).map(({ pull, drop }) => {
    const began = start ? new Date(start.getTime() + pulls[pull].from * MS_PER_SECOND) : null;
    return [
      formatNumber(pull + 1, locale), began ? timeText(began, locale, true) : DASH,
      `${secondsInto(pulls[pull], locale)} s`, fallsSaid(names, drop, locale).join(", "),
    ];
  });
}

// The drop that is charted on paper: the deepest fall of the recording, with the
// index of its pull and the value that fell. Null when no pull has a drop.
function deepestDrop(pulls) {
  const found = dropFindings(pulls).map((one) => ({ ...one, fall: worstFall(one.drop) }));
  if (!found.length) return null;
  return found.reduce((a, b) => (b.fall.percent > a.fall.percent ? b : a));
}

// What is drawn of the drops: in an open pull its own drop with the levels of
// each value that fell, counted from the pull's start; over the whole recording
// the moment of every drop alone.
function drawnDrops(t, pulls, open, locale) {
  const pull = open === null ? null : pulls[open];
  if (!pull) return pulls.filter(hasDrop).map((one) => ({ at: one.drop.at, levels: {} }));
  if (!hasDrop(pull)) return [];
  const at = Math.round((pull.drop.at - pull.from) * 100) / 100;
  const levels = {};
  for (const fall of pull.drop.falls) {
    levels[fall.id] = { ...fall, text: fallText(fall.percent, locale) };
  }
  return [{ at, levels, flag: t.flag(secondsInto(pull, locale)) }];
}

// The rows of the table under an open pull's drop: every watched value, with its
// medians when it was compared and how far it fell when it did.
// `names` are the names of the panels.
function dropRows(t, names, drop, traces, locale) {
  return DROP_VALUES.map((id) => {
    const trace = traces.find((one) => one.id === id);
    const label = names[DROP_PANELS[id]];
    const fall = drop.falls.find((one) => one.id === id);
    const held = drop.held.find((one) => one.id === id);
    const level = fall || held;
    // recorded, but read too seldom round the drop to compare: that is said as it is
    const said = trace ? t.fewReadings : t.notRecorded;
    if (!trace || !level) return { label, before: DASH, after: DASH, said, none: true };
    const [before, after] = levelPair(level.before, level.after, locale)
      .map((figure) => `${figure} ${trace.unit}`);
    if (!fall) return { label, before, after, said: t.noDrop, none: true };
    return { label, before, after, said: fallText(fall.percent, locale), none: false };
  });
}

function shapeMark(kind) {
  return el("i", `sd-mark sd-mark--${kind}`);
}

function summaryList(facts) {
  const list = el("ul", "sd-summary__facts");
  for (const fact of facts) {
    const row = el("li");
    if (fact.zero) row.dataset.zero = "";
    row.append(el("b", "", fact.n), shapeMark(fact.mark), el("span", "", fact.text));
    list.append(row);
  }
  return list;
}

// How Sonda counts, folded away under the summary, and the one sentence that
// always shows.
function howCounted(t) {
  const details = el("details", "sd-details");
  const body = el("div");
  for (const [name, said] of [t.defPull, t.defDeviation, t.defDrop]) {
    body.append(el("b", "", name), ` ${said}`, el("br"));
  }
  body.append(t.limits);
  details.append(el("summary", "", t.how), body);
  return [details, el("p", "sd-note", t.markNote)];
}

// The legend in the strip's head: the two shapes and their names.
function stripLegend(t) {
  const legend = el("span", "sd-pulls__legend");
  legend.append(shapeMark("drop"), ` ${t.legend[0]} `, shapeMark("dev"), ` ${t.legend[1]}`);
  return legend;
}

function stripMarkRow(marks) {
  const row = el("div", "sd-pulls__marks");
  for (const mark of marks) {
    const node = shapeMark(mark.kind === "drop" ? "drop" : "dev");
    node.style.left = `calc(${mark.left}% + ${mark.shift}px)`;
    row.append(node);
  }
  return row;
}

// The pane of an open pull's drop: when it came, and each watched value before
// and after it. `seen` holds the traces, the names of the panels and the language.
function dropPane(t, pull, index, seen) {
  const { traces, names, locale } = seen;
  const pane = el("section", "sd-pane shelf-flat");
  const head = el("div", "sd-pane__head");
  const row = el("div", "sd-pane__row");
  const title = `${t.name}${DOT}${t.inPull(formatNumber(index + 1, locale))}`;
  row.append(shapeMark("drop"), el("span", "sd-pane__title", title));
  const after = t.after(secondsInto(pull, locale));
  head.append(row, el("div", "caption muted", `${after} ${t.held}`));
  const table = el("table", "sd-drop");
  const titles = el("tr");
  t.columns.forEach((title, at) => titles.append(el("th", at ? "num" : "", title)));
  const body = el("tbody");
  for (const line of dropRows(t, names, pull.drop, traces, locale)) {
    const item = el("tr");
    if (line.none) item.dataset.none = "";
    item.append(
      el("td", "", line.label), el("td", "num", line.before), el("td", "num", line.after),
      el("td", "pct", line.said),
    );
    body.append(item);
  }
  const top = el("thead");
  top.append(titles);
  table.append(top, body);
  pane.append(head, table, el("div", "sd-pane__foot", t.medians));
  return pane;
}

// The flag at the top of a drop's line, kept inside the chart.
function drawDropFlag(plot, x, text, colors) {
  const { ctx, bbox } = plot;
  const ratio = colors.ratio;
  ctx.font = `600 ${DROP_FLAG.font * ratio}px ${colors.font}`;
  const wide = ctx.measureText(text).width + 2 * DROP_FLAG.pad * ratio;
  const left = Math.min(x + ratio, bbox.left + bbox.width - wide);
  ctx.fillStyle = colors.danger;
  ctx.beginPath();
  ctx.roundRect(left, bbox.top, wide, DROP_FLAG.tall * ratio, DROP_FLAG.corner * ratio);
  ctx.fill();
  ctx.fillStyle = colors.surface;
  ctx.textAlign = "left";
  ctx.textBaseline = "middle";
  ctx.fillText(text, left + DROP_FLAG.pad * ratio, bbox.top + (DROP_FLAG.tall * ratio) / 2);
}

// The levels of one value round a drop: its median over the seconds before and
// over the seconds after, and by the second how far it fell.
function drawLevels(plot, at, level, colors) {
  const ctx = plot.ctx;
  const ratio = colors.ratio;
  const x = (seconds) => plot.valToPos(seconds, "x", true);
  const y = (value) => plot.valToPos(value, "y", true);
  ctx.beginPath();
  const gap = LEVEL_TEXT.gap * ratio;
  ctx.moveTo(x(at - LEVEL_S), y(level.before));
  ctx.lineTo(x(at) - gap, y(level.before));
  ctx.moveTo(x(at) + gap, y(level.after));
  ctx.lineTo(x(at + LEVEL_S), y(level.after));
  ctx.stroke();
  ctx.font = `600 ${LEVEL_TEXT.font * ratio}px ${colors.font}`;
  const levels = { before: y(level.before), after: y(level.after) };
  const width = ctx.measureText(level.text).width;
  const place = levelTextPlace(plot.bbox, x(at), levels, width, ratio);
  ctx.textAlign = place.align;
  ctx.textBaseline = place.baseline;
  ctx.lineJoin = "round";
  ctx.lineWidth = PERCENT_HALO * ratio;
  ctx.strokeStyle = colors.surface;
  ctx.strokeText(level.text, place.x, place.y);
  ctx.fillStyle = colors.danger;
  ctx.fillText(level.text, place.x, place.y);
}

// Draws the drops over one panel: a line through it at each, the flag on the top
// panel, and the levels of the panel's own values that fell.
function drawDrops(plot, lines, view, colors) {
  const { ctx, bbox } = plot;
  const ratio = colors.ratio;
  for (const drop of view.drops || []) {
    const x = plot.valToPos(drop.at, "x", true);
    if (x < bbox.left || x > bbox.left + bbox.width) continue;
    ctx.save();
    ctx.strokeStyle = colors.danger;
    ctx.lineWidth = DROP_LINE_PX * ratio;
    ctx.beginPath();
    ctx.moveTo(x, bbox.top);
    ctx.lineTo(x, bbox.top + bbox.height);
    ctx.stroke();
    for (const line of lines.filter((one) => drop.levels[one.id])) {
      ctx.strokeStyle = colors.danger;
      ctx.lineWidth = DROP_LINE_PX * ratio;
      drawLevels(plot, drop.at, drop.levels[line.id], colors);
    }
    if (drop.flag && view.first) drawDropFlag(plot, x, drop.flag, colors);
    ctx.restore();
  }
}
