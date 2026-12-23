// What the recordings list shows, worked out from the names and figures the core gives.
// Nothing here touches the page, so all of it can be tested.

// drive_[SIM_]YYYYMMDD_HHMMSS[-tag].csv, the name the core gives a recording
const NAME_SHAPE =
  /^drive_(SIM_)?(\d{4})(\d{2})(\d{2})_(\d{2})(\d{2})(\d{2})(?:-[A-Za-z0-9-]+)?\.csv$/;
// The design system shows search and sort once a list is this long.
const SEARCH_FROM = 8;
const SORTS = ["newest", "oldest", "longest"];
const BYTES_PER_KB = 1000;
const BYTES_PER_MB = 1000 * 1000;
const MS_PER_SECOND = 1000;
const SECONDS_PER_MINUTE = 60;
const MINUTES_PER_HOUR = 60;
// How many folders of a path the footer shows, counted from the end.
const SHOWN_FOLDERS = 3;

function finiteOrNull(value) {
  return typeof value === "number" && Number.isFinite(value) && value >= 0 ? value : null;
}

// The start of a recording, read from its name. `null` when the name does not say.
function startOf(name) {
  const parts = NAME_SHAPE.exec(name);
  if (!parts) return null;
  const [year, month, day, hour, minute, second] = parts.slice(2).map(Number);
  const start = new Date(year, month - 1, day, hour, minute, second);
  // a date that does not exist rolls over into another month: such a name says nothing
  return start.getMonth() === month - 1 && start.getDate() === day ? start : null;
}

// One row of the core's list, with only what is known and of the right kind.
function recordingOf(row) {
  if (!row || typeof row.name !== "string") return null;
  const parts = NAME_SHAPE.exec(row.name);
  return {
    name: row.name,
    size: finiteOrNull(row.size),
    rows: finiteOrNull(row.rows),
    durationS: finiteOrNull(row.durationS),
    pulls: finiteOrNull(row.pulls),
    drops: finiteOrNull(row.drops),
    start: startOf(row.name),
    sim: Boolean(parts && parts[1]),
  };
}

function cleanLibrary(reply) {
  const data = reply && typeof reply === "object" ? reply : {};
  const list = (rows) => (Array.isArray(rows) ? rows.map(recordingOf).filter(Boolean) : []);
  const text = (value) => (typeof value === "string" ? value : null);
  return {
    recordings: list(data.recordings),
    removed: list(data.removed),
    live: text(data.live),
    folder: text(data.folder),
    removedFolder: text(data.removedFolder),
  };
}

// The local day a time falls on, as one number that sorts by date.
function dayKey(date) {
  if (!date) return 0;
  return date.getFullYear() * 10000 + (date.getMonth() + 1) * 100 + date.getDate();
}

function capital(text) {
  return text ? text[0].toLocaleUpperCase() + text.slice(1) : text;
}

// English dates name the month and put the day first ("22 Dec 2026"): a date in
// figures reads as the 22nd of the 12th or the other way round outside the US.
const DATE_LOCALES = { en: "en-GB" };

// Day and month in figures take two places, as Croatian dates are written by rule.
const DATE_FIGURES = 2;

// WebKit writes a Croatian date in figures without its spaces ("21.12.2026."), so
// the figures are put together here and only the day's name is asked for.
function figureDate(date, locale, options) {
  const two = (figure) => String(figure).padStart(DATE_FIGURES, "0");
  const figures = [two(date.getDate()), two(date.getMonth() + 1)];
  if (options.year) figures.push(date.getFullYear());
  const text = figures.map((figure) => `${figure}.`).join(" ");
  if (!options.weekday) return text;
  const day = new Intl.DateTimeFormat(locale, { weekday: options.weekday }).format(date);
  return `${day}, ${text}`;
}

function dateText(date, locale, options) {
  const named = DATE_LOCALES[locale];
  if (!named && options.month === "numeric") return figureDate(date, locale, options);
  const shape = named && options.month === "numeric" ? { ...options, month: "short" } : options;
  return new Intl.DateTimeFormat(named || locale, shape).format(date);
}

// The hour is counted to 23 in both languages, as the file names do.
function timeText(date, locale, withSeconds) {
  if (!date) return DASH;
  const options = { hour: "2-digit", minute: "2-digit", hourCycle: "h23" };
  if (withSeconds) options.second = "2-digit";
  return dateText(date, locale, options);
}

function shortDate(date, locale) {
  return dateText(date, locale, { day: "numeric", month: "numeric" });
}

function weekday(date, locale) {
  return dateText(date, locale, { weekday: "long" });
}

function yesterdayOf(now) {
  return new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
}

// "Today", "Yesterday" or the day of the week.
function dayName(t, date, now, locale) {
  if (dayKey(date) === dayKey(now)) return t.today;
  if (dayKey(date) === dayKey(yesterdayOf(now))) return t.yesterday;
  return capital(weekday(date, locale));
}

function groupLabel(t, date, now, locale) {
  if (!date) return DASH;
  return `${dayName(t, date, now, locale)} \u00b7 ${shortDate(date, locale)}`;
}

// The heading of an open recording: the day, the date and the time.
function titleText(t, date, locale) {
  if (!date) return DASH;
  // the day's name and the date are asked for apart: together, browsers differ on
  // the comma between them
  const day = dateText(date, locale, { day: "numeric", month: "numeric", year: "numeric" });
  const named = `${capital(weekday(date, locale))}, ${day}`;
  return `${named} ${t.at} ${timeText(date, locale, false)}`;
}

// The same heading where room is short: the day's first letters, no year.
function shortTitleText(t, date, locale) {
  if (!date) return DASH;
  const day = capital(dateText(date, locale, { weekday: "short" }));
  return t.shortTitle(`${day} ${shortDate(date, locale)}`, timeText(date, locale, false));
}

function durationText(seconds) {
  if (seconds === null) return DASH;
  const whole = Math.round(seconds);
  const minutes = Math.floor(whole / SECONDS_PER_MINUTE);
  const rest = String(whole % SECONDS_PER_MINUTE).padStart(2, "0");
  // whole minutes are said without their zero seconds
  if (minutes < MINUTES_PER_HOUR && minutes && whole % SECONDS_PER_MINUTE === 0) {
    return `${minutes} min`;
  }
  if (minutes < MINUTES_PER_HOUR) return `${minutes} min ${rest} s`;
  const left = String(minutes % MINUTES_PER_HOUR).padStart(2, "0");
  return `${Math.floor(minutes / MINUTES_PER_HOUR)} h ${left} min`;
}

// The duration in words, for a screen reader.
function durationSpoken(seconds, locale) {
  if (seconds === null) return "";
  const short = seconds < SECONDS_PER_MINUTE;
  const amount = Math.round(short ? seconds : seconds / SECONDS_PER_MINUTE);
  const unit = { style: "unit", unit: short ? "second" : "minute", unitDisplay: "long" };
  return new Intl.NumberFormat(locale, unit).format(amount);
}

function sizeText(bytes, locale) {
  if (bytes === null) return DASH;
  if (bytes >= BYTES_PER_MB) return `${formatNumber(bytes / BYTES_PER_MB, locale)} MB`;
  const kb = Math.round(bytes / BYTES_PER_KB);
  return `${bytes > 0 ? Math.max(kb, 1) : 0} kB`;
}

// The word that goes with a count in the chosen language.
// `word` is given the language's rule for the count: "one", "few", "other".
function formOf(word, count, locale) {
  return word(new Intl.PluralRules(locale).select(count));
}

function counted(word, count, locale) {
  return `${formatNumber(count, locale)} ${formOf(word, count, locale)}`;
}

function rowsText(t, rows, locale) {
  return rows === null ? DASH : counted(t.rowWords, rows, locale);
}

// Rows per second of a recording, when both figures are known.
function sampleText(recording, locale) {
  const { rows, durationS } = recording;
  if (rows === null || !durationS || rows < 2) return null;
  return `${formatNumber(Math.round((rows - 1) / durationS), locale)} Hz`;
}

function totalSize(list) {
  return list.reduce((sum, recording) => sum + (recording.size || 0), 0);
}

// The end of a folder's path, as the footer shows it.
function folderText(path) {
  return String(path || "").split(/[\\/]/).filter(Boolean).slice(-SHOWN_FOLDERS).join("/");
}

function squeezed(text) {
  return text.toLocaleLowerCase().replace(/\s+/g, "");
}

// Everything a recording can be found by: its name, its date and the word for its day.
function searchText(t, recording, now, locale) {
  const start = recording.start;
  if (!start) return squeezed(recording.name);
  const words = [
    recording.name, shortDate(start, locale), dayName(t, start, now, locale),
    weekday(start, locale), dateText(start, locale, { day: "numeric", month: "long" }),
    timeText(start, locale, true),
    // the month first and the date in figures, as some type them
    ...[{ month: "long" }, { month: "numeric" }].map(
      (month) => new Intl.DateTimeFormat(locale, { day: "numeric", ...month }).format(start),
    ),
  ];
  return squeezed(words.join("|"));
}

const ORDERS = {
  newest: (a, b) => (b.start ? b.start.getTime() : 0) - (a.start ? a.start.getTime() : 0),
  oldest: (a, b) => -ORDERS.newest(a, b),
  // a recording of unknown length goes last
  longest: (a, b) => (b.durationS === null ? -1 : b.durationS)
    - (a.durationS === null ? -1 : a.durationS),
};

// The recordings that match the search, in the chosen order. The core's own order,
// newest first, settles ties.
function shownRecordings(t, list, view, now, locale) {
  const query = squeezed(view.query || "");
  const found = query
    ? list.filter((recording) => searchText(t, recording, now, locale).includes(query))
    : list.slice();
  const order = Object.hasOwn(ORDERS, view.sort) ? ORDERS[view.sort] : ORDERS.newest;
  return found.sort(order);
}

// Rows under a heading per day. Sorted by length there are no days to group by.
function groupedByDay(list, sort) {
  if (sort === "longest") return [{ day: null, items: list }];
  const groups = [];
  for (const recording of list) {
    const day = dayKey(recording.start);
    const last = groups[groups.length - 1];
    if (last && last.day === day) last.items.push(recording);
    else groups.push({ day, start: recording.start, items: [recording] });
  }
  return groups;
}

// The names from `anchor` to `to` in the shown order, both included.
function rangeOf(names, anchor, to) {
  const [a, b] = [names.indexOf(anchor), names.indexOf(to)];
  if (b < 0) return [];
  if (a < 0) return [to];
  return names.slice(Math.min(a, b), Math.max(a, b) + 1);
}

// Where focus goes when rows leave the list: the next row, or else the one before.
function focusAfter(names, moved) {
  const gone = new Set(moved);
  const first = names.findIndex((name) => gone.has(name));
  if (first < 0) return null;
  const next = names.slice(first).find((name) => !gone.has(name));
  if (next !== undefined) return next;
  const before = names.slice(0, first).reverse().find((name) => !gone.has(name));
  return before === undefined ? null : before;
}

// The row an arrow, Home or End key leads to.
function steppedName(names, from, key) {
  if (!names.length) return null;
  const at = names.indexOf(from);
  const last = names.length - 1;
  const to = { ArrowDown: Math.min(at + 1, last), ArrowUp: Math.max(at - 1, 0), Home: 0,
    End: last };
  return Object.hasOwn(to, key) ? names[to[key]] : null;
}

// What a screen reader says for a row: the day is in the heading a reader skips.
function rowLabel(t, recording, locale) {
  const start = recording.start;
  const day = start && dateText(start, locale, { weekday: "long", day: "numeric", month: "long" });
  const when = start ? `${day} ${t.at} ${timeText(start, locale, false)}` : recording.name;
  const rows = recording.rows === null ? "" : rowsText(t, recording.rows, locale);
  const parts = [t.recording, when, durationSpoken(recording.durationS, locale), rows];
  return parts.filter(Boolean).join(", ");
}

// From when to when the chosen recordings run, and how much they hold together.
function spanText(t, list, locale) {
  const starts = list.map((recording) => recording.start).filter(Boolean);
  const size = sizeText(totalSize(list), locale);
  if (!starts.length) return t.spanSize(size);
  const times = starts.map((start) => start.getTime());
  const point = (time) => {
    const date = new Date(time);
    return `${shortDate(date, locale)} ${t.at} ${timeText(date, locale, false)}`;
  };
  return t.span(point(Math.min(...times)), point(Math.max(...times)), size);
}

// What Esc does, in the order the design system sets.
function escapeStep(shelf) {
  if (shelf.dialog) return "dialog";
  if (shelf.selecting) return "select";
  return shelf.query ? "search" : null;
}

// A length of time as a clock shows it: "03:12", and from an hour on "1:03:12".
function clockText(seconds) {
  const whole = Math.floor(seconds);
  const two = (figure) => String(figure).padStart(DATE_FIGURES, "0");
  const minutes = Math.floor(whole / SECONDS_PER_MINUTE);
  const tail = `${two(minutes % MINUTES_PER_HOUR)}:${two(whole % SECONDS_PER_MINUTE)}`;
  const hours = Math.floor(minutes / MINUTES_PER_HOUR);
  return hours ? `${hours}:${tail}` : tail;
}
