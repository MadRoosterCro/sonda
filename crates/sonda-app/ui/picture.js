// Draws the charts on screen as one picture (PNG), as the design system's ChartExport
// sets out: always light, on white, 1200 design pixels wide at twice the density,
// drawn from the data and not from the screen. Nothing here reads or sends anything.

// The measures of `.sd-export` in components.css, in the design's pixels.
const PICTURE = {
  width: 1200, density: 2, pad: 32, gap: 16,
  // the head: title and line under it, the room and the rule below
  titleSize: 22, titleLine: 28, subSize: 14, subLine: 20, headRoom: 12, headRule: 2,
  // the lines at the right of the head, and the sentence on the deviation
  metaSize: 13, metaLine: 18, textSize: 14, textLine: 20,
  // a panel: its name, the room under it, its chart, the room to the next
  nameSize: 12, nameLine: 16, nameRoom: 4, panelGap: 8,
  // the band of full throttle over the first panel, and how solid `.state` is
  bandHeight: 8, bandOpacity: 0.35,
  // the foot: its rule, the room above the text, the text
  footRule: 1, footRoom: 10, footSize: 12, footLine: 16,
};
// The design system's logo: its drawing box, the size it has in the head, the room
// to the title, and its shapes.
const LOGO = {
  box: [197, 64], size: [92, 30], room: 24,
  thin: "M8 46 H23 V18 H50", thick: "M8 46 H20 C30 46 31 18 42 18 H50",
  thinWidth: 2.5, thickWidth: 7, dot: [51, 18, 5.5],
  word: "sonda", wordAt: [74, 46], wordSize: 44,
};
// The hatch that marks a deviation, `#sd-hatch-export` of the design: lines this far
// apart and this wide, at 45 degrees.
const PICTURE_HATCH = { step: 7, width: 1.6 };
// The mark before "Simulated car", a rhombus, as wide as this share of the text size.
const RHOMBUS_SHARE = 0.6;
const PNG = "image/png";
// The legend in the head of a comparison's picture, as ScreenUsporedba sets it out:
// a piece of each line this long and thick, then the letter as `.sd-ab` draws it.
const PICTURE_LEGEND = { swatch: 30, line: 2, room: 8, badge: 18, letter: 11, corner: 4 };

// The colours of the light theme, whichever theme the page has.
function lightColors() {
  const probe = el("div");
  probe.dataset.theme = "light";
  probe.hidden = true;
  document.body.append(probe);
  const colors = chartColors(probe);
  probe.remove();
  return colors;
}

// A tile that repeats into lines at 45 degrees, `ratio` canvas pixels to a design one.
function hatchPattern(color, ratio) {
  const size = Math.round(PICTURE_HATCH.step * Math.SQRT2 * ratio);
  const tile = document.createElement("canvas");
  tile.width = size;
  tile.height = size;
  const ctx = tile.getContext("2d");
  ctx.strokeStyle = color;
  ctx.lineWidth = PICTURE_HATCH.width * ratio;
  // the middle line and the two that close the corners, so the tiles join
  for (const shift of [-size, 0, size]) {
    ctx.beginPath();
    ctx.moveTo(shift, size);
    ctx.lineTo(shift + size, 0);
    ctx.stroke();
  }
  return ctx.createPattern(tile, "repeat");
}

// How tall the picture is and where each part starts, from what it holds.
// `lines` is how many sentences stand under the charts.
// `legend` is the room the rows of a legend take in the head beyond its one line.
function pictureLayout(panels, lines, withBand, legend = 0) {
  const m = PICTURE;
  const head = m.pad;
  const band = head + m.titleLine + m.subLine + legend + m.headRoom + m.headRule + m.gap;
  const bandRoom = m.nameLine + m.nameRoom + m.bandHeight + m.panelGap;
  const headEnd = band - m.gap + (withBand ? bandRoom : 0);
  // every panel but the last has no time axis under it
  const panel = m.nameLine + m.nameRoom + panelHeight({ timed: false });
  const first = headEnd + m.gap;
  const tops = [];
  for (let index = 0; index < panels; index += 1) tops.push(first + index * (panel + m.panelGap));
  const axis = panelHeight({ timed: true }) - panelHeight({ timed: false });
  const chartsEnd = first + panels * panel + Math.max(panels - 1, 0) * m.panelGap + axis;
  const said = lines ? chartsEnd + m.gap : null;
  const foot = (lines ? said + lines * m.textLine : chartsEnd) + m.gap;
  const height = foot + m.footRule + m.footRoom + m.footLine + m.pad;
  return { head, band: withBand ? band : null, tops, said, foot, height };
}

// A name as it stands inside a sentence: with a small first letter, unless it is an
// abbreviation written in capitals.
function midSentence(name, locale) {
  const [first, second] = name;
  if (second && second === second.toLocaleUpperCase(locale) && /\p{L}/u.test(second)) return name;
  return first.toLocaleLowerCase(locale) + name.slice(1);
}

// The largest deviation of the panels, as the one sentence under the charts: the
// value it is in, how far off and when, and how many there are. Null when none.
function deviationLine(t, panels, locale, total) {
  const found = allGaps(panels.flatMap((panel) => panel.traces));
  if (!found.length) return null;
  const worst = found.reduce((a, b) => (Math.abs(b.gap.percent) > Math.abs(a.gap.percent) ? b : a));
  const seconds = (value) => formatNumber(Math.round(value * 10) / 10, locale);
  const { trace, gap } = worst;
  const off = percentText(gap.percent, locale);
  const name = midSentence(trace.label, locale);
  const text = t.gap(name, off, seconds(gap.from), seconds(gap.to));
  // the recording may hold more, in panels the picture does not show
  const more = total - found.length;
  return {
    lead: found.length > 1 ? t.largest(found.length) : t.deviation,
    text: more > 0 ? `${text} ${t.more(more)}` : text,
  };
}

function pictureText(ctx, text, x, y, font, color, align) {
  ctx.font = font;
  ctx.fillStyle = color;
  ctx.textAlign = align || "left";
  ctx.textBaseline = "middle";
  ctx.fillText(text, x, y);
}

function drawLogo(ctx, x, y, colors) {
  const scale = LOGO.size[0] / LOGO.box[0];
  ctx.save();
  ctx.translate(x, y);
  ctx.scale(scale, scale);
  ctx.strokeStyle = colors.ink;
  ctx.fillStyle = colors.ink;
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  for (const [shape, width] of [[LOGO.thin, LOGO.thinWidth], [LOGO.thick, LOGO.thickWidth]]) {
    ctx.lineWidth = width;
    ctx.stroke(new Path2D(shape));
  }
  ctx.beginPath();
  ctx.arc(...LOGO.dot, 0, 2 * Math.PI);
  ctx.fill();
  ctx.font = `600 ${LOGO.wordSize}px ${colors.font}`;
  ctx.textBaseline = "alphabetic";
  ctx.textAlign = "left";
  ctx.fillText(LOGO.word, ...LOGO.wordAt);
  ctx.restore();
}

// The lines at the right of the head, from the bottom up: the VIN, and above it
// that the car is simulated, with a rhombus so it is not said by words alone.
function drawMeta(ctx, about, right, bottom, colors) {
  const m = PICTURE;
  const font = `500 ${m.metaSize}px ${colors.mono}`;
  const lines = [about.sim, about.vin].filter(Boolean);
  lines.forEach((line, index) => {
    const y = bottom - (lines.length - index - 0.5) * m.metaLine;
    pictureText(ctx, line, right, y, font, colors.ink, "right");
    if (line !== about.sim) return;
    const half = (m.metaSize * RHOMBUS_SHARE) / 2;
    const x = right - ctx.measureText(line).width - m.metaSize;
    ctx.beginPath();
    ctx.moveTo(x, y - half);
    ctx.lineTo(x + half, y);
    ctx.lineTo(x, y + half);
    ctx.lineTo(x - half, y);
    ctx.closePath();
    ctx.fill();
  });
}

// The room a legend takes beyond the one line under the title: its rows, and the
// small line under them in place of that one.
function legendRoom(about) {
  const rows = (about.legend || []).length;
  return rows ? rows * PICTURE.subLine + PICTURE.footLine - PICTURE.subLine : 0;
}

// The letter of a recording as `.sd-ab` draws it: A filled, B an outlined pill in
// the colour of its line.
function drawLetter(ctx, index, x, middle, colors) {
  const g = PICTURE_LEGEND;
  const color = index ? colors.b : colors.ink;
  ctx.save();
  ctx.beginPath();
  ctx.roundRect(x, middle - g.badge / 2, g.badge, g.badge, index ? g.badge / 2 : g.corner);
  ctx.fillStyle = color;
  ctx.strokeStyle = color;
  ctx.lineWidth = 1.5;
  if (index) ctx.stroke();
  else ctx.fill();
  ctx.restore();
  const font = `600 ${g.letter}px ${colors.font}`;
  const centre = x + g.badge / 2;
  pictureText(ctx, PAIR_LETTERS[index], centre, middle, font, index ? color : "#fff", "center");
}

// The rows that name the two recordings and are the legend: a piece of the line,
// the letter, the day and the pull. Under them the small line of `about.sub`.
function drawLegend(ctx, about, x, top, colors) {
  const [m, g] = [PICTURE, PICTURE_LEGEND];
  about.legend.forEach((text, index) => {
    const middle = top + index * m.subLine + m.subLine / 2;
    ctx.save();
    ctx.strokeStyle = index ? colors.b : colors.actual;
    ctx.lineWidth = g.line;
    ctx.setLineDash(index ? DASH_SHAPE : []);
    ctx.beginPath();
    ctx.moveTo(x, middle);
    ctx.lineTo(x + g.swatch, middle);
    ctx.stroke();
    ctx.restore();
    const letter = x + g.swatch + g.room;
    drawLetter(ctx, index, letter, middle, colors);
    const font = `400 ${m.subSize}px ${colors.font}`;
    pictureText(ctx, text, letter + g.badge + g.room, middle, font, colors.ink);
  });
  const under = top + about.legend.length * m.subLine + m.footLine / 2;
  pictureText(ctx, about.sub, x, under, `400 ${m.footSize}px ${colors.font}`, colors.muted);
}

function drawHead(ctx, about, top, colors) {
  const m = PICTURE;
  const right = m.width - m.pad;
  const lineBottom = top + m.titleLine + m.subLine;
  const textBottom = lineBottom + legendRoom(about);
  drawLogo(ctx, m.pad, lineBottom - LOGO.size[1], colors);
  const x = m.pad + LOGO.size[0] + LOGO.room;
  const title = `600 ${m.titleSize}px ${colors.font}`;
  pictureText(ctx, about.title, x, top + m.titleLine / 2, title, colors.ink);
  const sub = `400 ${m.subSize}px ${colors.font}`;
  if (about.legend) drawLegend(ctx, about, x, top + m.titleLine, colors);
  else pictureText(ctx, about.sub, x, top + m.titleLine + m.subLine / 2, sub, colors.muted);
  drawMeta(ctx, about, right, textBottom, colors);
  ctx.fillStyle = colors.ink;
  ctx.fillRect(m.pad, textBottom + m.headRoom, right - m.pad, m.headRule);
}

function drawFoot(ctx, about, top, colors) {
  const m = PICTURE;
  const right = m.width - m.pad;
  ctx.fillStyle = colors.strong;
  ctx.fillRect(m.pad, top, right - m.pad, m.footRule);
  const y = top + m.footRule + m.footRoom + m.footLine / 2;
  const font = `400 ${m.footSize}px ${colors.mono}`;
  pictureText(ctx, about.footLeft, m.pad, y, font, colors.muted);
  pictureText(ctx, about.footRight, right, y, font, colors.muted, "right");
}

// One panel drawn by uPlot outside the page, as a canvas of the picture's density.
function panelCanvas(t, panel, view) {
  const lines = alignTraces(panel.traces);
  const host = el("div", "picture-host");
  document.body.append(host);
  return new Promise((resolve) => {
    const options = chartOptions(t, lines, view, () => {});
    let done = false;
    options.hooks.draw.push((plot) => {
      if (done) return;
      done = true;
      // the canvas is copied before the chart and its box are let go
      const copy = document.createElement("canvas");
      copy.width = plot.ctx.canvas.width;
      copy.height = plot.ctx.canvas.height;
      copy.getContext("2d").drawImage(plot.ctx.canvas, 0, 0);
      queueMicrotask(() => {
        plot.destroy();
        host.remove();
      });
      resolve(copy);
    });
    new uPlot(options, chartData(lines), host);
  });
}

// Waits for every face the picture is written in. A face the screen has not shown
// yet is not loaded by itself, and a canvas does not wait for it.
async function pictureFonts(about, colors) {
  const told = about.said.flatMap((line) => Object.values(line)).filter(Boolean);
  const texts = [...Object.values(about), ...told, ...(about.legend || [])];
  const said = texts.filter((value) => typeof value === "string").join(" ");
  const names = about.panels.flatMap((panel) => [panel.label, panel.unit]).join(" ");
  const faces = [`400 1em ${colors.font}`, `600 1em ${colors.font}`];
  faces.push(`400 1em ${colors.mono}`, `500 1em ${colors.mono}`);
  await Promise.all(faces.map((face) => document.fonts.load(face, `${said} ${names}`)));
  await document.fonts.ready;
}

// The charts of `about.panels` over `about.span`, with a head and a foot, as a PNG.
// `about` holds every text of the picture; `t` the texts of the charts.
async function drawPicture(t, about) {
  const m = PICTURE;
  const colors = lightColors();
  await pictureFonts(about, colors);
  const banded = Boolean(about.full && about.full.length);
  const layout = pictureLayout(
    about.panels.length, about.said.length, banded, legendRoom(about),
  );
  const canvas = document.createElement("canvas");
  canvas.width = m.width * m.density;
  canvas.height = layout.height * m.density;
  const ctx = canvas.getContext("2d");
  ctx.scale(m.density, m.density);
  ctx.fillStyle = "#fff";
  ctx.fillRect(0, 0, m.width, layout.height);
  drawHead(ctx, about, layout.head, colors);
  // uPlot draws as dense as the screen, so the chart is made larger by what is missing
  const scale = m.density / (window.devicePixelRatio || 1);
  const inner = m.width - 2 * m.pad;
  const view = {
    locale: about.locale, span: about.span, nowLabel: about.nowLabel, scale,
    drops: about.drops, run: about.run,
    width: inner * scale, room: nameRoom(about.panels),
    still: {
      colors, pinned: about.pinned, fill: hatchPattern(colors.danger, m.density),
    },
  };
  const name = `600 ${m.nameSize}px ${colors.font}`;
  if (banded) drawBand(ctx, t, about, layout.band, [view.room, name, colors.muted]);
  for (const [index, panel] of about.panels.entries()) {
    const top = layout.tops[index];
    const title = panelTitle(t, panel);
    pictureText(ctx, title, m.pad, top + m.nameLine / 2, name, colors.muted);
    const fell = panelFall(panel, about.drops);
    if (fell) {
      const said = `${DROP_GLYPH} ${panelFallWords(t.drop, fell)}`;
      const after = m.pad + ctx.measureText(`${title}  `).width;
      pictureText(ctx, said, after, top + m.nameLine / 2, name, colors.danger);
    }
    const timed = { ...view, first: index === 0, timed: index === about.panels.length - 1 };
    const chart = await panelCanvas(t, panel, timed);
    ctx.drawImage(chart, m.pad, top + m.nameLine + m.nameRoom, inner, panelHeight(timed));
  }
  about.said.forEach((line, index) => {
    drawSaid(ctx, line, layout.said + index * m.textLine, colors);
  });
  drawFoot(ctx, about, layout.foot, colors);
  return new Promise((resolve, reject) => {
    canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error(PNG))), PNG);
  });
}

// The band of full throttle over the first panel, as wide as the plots under it.
function drawBand(ctx, t, about, top, [room, font, color]) {
  const m = PICTURE;
  pictureText(ctx, t.fullThrottle, m.pad, top + m.nameLine / 2, font, color);
  const left = m.pad + AXIS_ROOM;
  const wide = m.width - m.pad - room - left;
  const [from, to] = about.span;
  const place = (at) => left + (Math.min(Math.max(at, from), to) - from) / (to - from) * wide;
  ctx.save();
  ctx.globalAlpha = m.bandOpacity;
  ctx.fillStyle = color;
  for (const stretch of about.full) {
    const x = place(stretch.from);
    const y = top + m.nameLine + m.nameRoom;
    ctx.fillRect(x, y, Math.max(place(stretch.to) - x, 1), m.bandHeight);
  }
  ctx.restore();
}

// A sentence under the charts: what it is of in bold, when it has that, then where
// and how far.
function drawSaid(ctx, line, top, colors) {
  const m = PICTURE;
  const y = top + m.textLine / 2;
  const lead = line.lead ? `${line.lead}: ` : "";
  pictureText(ctx, lead, m.pad, y, `600 ${m.textSize}px ${colors.font}`, colors.ink);
  const x = m.pad + ctx.measureText(lead).width;
  pictureText(ctx, line.text, x, y, `400 ${m.textSize}px ${colors.font}`, colors.ink);
}

// The button that saves the chart as a picture: an icon on the screen, an icon and
// a word in the large view. With `blocked` it stays in place and says why it does
// nothing, as the live chart does until it is frozen.
function pictureButton(t, wide, run, blocked) {
  const label = blocked ? t.blocked : t.label;
  const keys = IS_MAC ? `${MOD}\u21e7S` : `${MOD}Shift+S`;
  const act = () => {
    if (!blocked) run();
  };
  const node = wide
    ? smallButton("ghost", el("span", "btn-word", t.save), act, "save")
    : iconButton(label, label, "save", act);
  node.id = "picture-save";
  node.setAttribute("aria-label", label);
  // the name stays in the tooltip: a narrow large view hides the button's word
  setTip(node, label, blocked ? "" : keys);
  if (blocked) node.setAttribute("aria-disabled", "true");
  return node;
}

// Shows for a moment, in the button, that the picture was saved.
function flashSaved() {
  const node = byId("picture-save");
  if (!node) return;
  const icon = node.querySelector("svg");
  icon.replaceWith(shelfIcon("done"));
  setTimeout(() => {
    const now = node.querySelector("svg");
    if (now) now.replaceWith(shelfIcon("save"));
  }, COPIED_MS);
}

// When the picture was saved, as its foot says it: the app, and the day and time.
function pictureStamp(t) {
  const now = new Date();
  const day = dateText(now, t.locale, { day: "numeric", month: "numeric", year: "numeric" });
  const app = ["Sonda", state.version].filter(Boolean).join(" ");
  return `${app}${DOT}${t.picture.saved} ${day} ${t.shelf.at} ${timeText(now, t.locale, false)}`;
}

// The picture saved of what is on screen now, or the failure to save it. A picture
// of another screen, or of other panels, says nothing about this one and is dropped.
function pictureOf(key) {
  if (state.picture && state.picture.key !== key) state.picture = null;
  return state.picture;
}

// Draws the picture `job` describes and has it saved by `command`: in Sonda's folder,
// or in one the user picks. `job` holds the key of the screen it shows, the view
// and how to redraw it, the recording (none for the live chart), and `about()`.
async function savePicture(job, command) {
  if (state.picturing) return;
  state.picturing = true;
  const kept = { key: job.key };
  try {
    const about = job.about();
    // nothing charted, nothing to save: a picture of a head and a foot says nothing
    if (!about.panels.length) return;
    kept.blob = await drawPicture(job.t, about);
    const bytes = Array.from(new Uint8Array(await kept.blob.arrayBuffer()));
    const of = { recording: job.recording, pull: job.pull, run: job.run || null };
    // a comparison names its second recording and that one's pull
    Object.assign(of, { other: job.other || null, otherPull: job.otherPull || null });
    const sent = { request: request(), of, bytes };
    const answer = await invoke(command, sent);
    // no answer: the dialog for another folder was closed without a choice
    if (answer === null) return;
    Object.assign(kept, answer);
    // a copy that failed for the last picture may have failed for the moment only
    state.noPictureCopy = false;
  } catch (error) {
    kept.saveError = String(error);
  } finally {
    state.picturing = false;
  }
  state.picture = kept;
  if (state.view !== job.view) return;
  job.redraw();
  if (!kept.saveError) flashSaved();
}

// Whether a picture can be put on the clipboard here. Where the window has no way
// to, or it failed once, "Copy image" is not offered.
function canCopyPicture() {
  return !state.noPictureCopy && Boolean(navigator.clipboard) && "ClipboardItem" in window;
}

// Puts the saved picture on the clipboard and says whether it did.
async function copyPicture(t) {
  try {
    await navigator.clipboard.write([new ClipboardItem({ [PNG]: state.picture.blob })]);
    return true;
  } catch {
    state.noPictureCopy = true;
    setStatus(t.notCopied, true);
    return false;
  }
}

// What the saved row and the notice of a failed save do for a picture.
function pictureActions(t, job) {
  const show = (name) => {
    invoke("show_saved", { request: request(), name }).catch((e) => setStatus(String(e), true));
  };
  const copy = async () => {
    const done = await copyPicture(t);
    // the button goes where it turned out not to work
    if (!done && state.view === job.view) job.redraw();
    return done;
  };
  return {
    show,
    copy: canCopyPicture() ? copy : null,
    copyLabels: [t.copy, t.copied],
    retry: () => savePicture(job, "save_picture"),
    saveAs: () => savePicture(job, "save_picture_elsewhere"),
    failedTitle: t.notSaved,
  };
}
