//! The saved recordings: listing them with their figures, moving them to the
//! `Deleted` folder and back, and the one place where a file is erased.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sonda_core::i18n::{detect_lang, set_lang, tr};
use sonda_core::record::table_of;

use crate::commands::stamp;

pub(crate) const PREFIX: &str = "drive_";
const SUFFIX: &str = ".csv";
/// Far above any real drive, and small enough to read into memory.
pub(crate) const MAX_BYTES: u64 = 64 * 1024 * 1024;
/// Where removed recordings are kept, inside the output folder.
pub(crate) const REMOVED_DIR: &str = "Deleted";
/// How many files of one name a folder takes before a move into it is refused.
const MAX_SAME_NAME: u32 = 100;
/// Added to the name of a restored recording when its own name is taken.
const RESTORED_TAG: &str = "-restored";
/// The column that holds the seconds since a recording began.
const TIME_COLUMN: &str = "t_s";
/// A cache file larger than this is not one Sonda wrote.
const MAX_CACHE_BYTES: u64 = 4 * 1024 * 1024;

type Reply = Result<Value, String>;

// The name comes from the window, so it must be a plain file name of a recording.
// Without a path separator it cannot point outside the folder it is joined to.
pub(crate) fn is_name(name: &str) -> bool {
    name.starts_with(PREFIX) && name.ends_with(SUFFIX) && is_file_name(name)
}

// A plain name of a file Sonda writes: it starts with a letter and holds no path
// separator, so it stays in the folder it is joined to.
pub(crate) fn is_file_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.';
    name.starts_with(|c: char| c.is_ascii_alphabetic()) && name.chars().all(plain)
}

/// What a recording holds, as far as its file tells.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Figures {
    rows: u64,
    /// Seconds from the first row to the last. `None` when the file does not say.
    duration_s: Option<f64>,
}

/// The figures of a file as it was when they were worked out.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    size: u64,
    modified_ms: u64,
    figures: Figures,
    /// How many pulls an analysis found in it. `None` until it was analysed.
    #[serde(default)]
    pulls: Option<u64>,
    /// In how many of them it found a drop. `None` when none could be checked.
    #[serde(default)]
    drops: Option<u64>,
}

/// Figures of recordings already read, so a long list is not read again each time
/// it is shown. Kept in a file of the app's own; it holds file names, sizes, row
/// counts, durations and how many pulls were found, nothing else of a recording.
#[derive(Default)]
pub struct Cache {
    file: Option<PathBuf>,
    entries: HashMap<String, Entry>,
    loaded: bool,
}

impl Cache {
    /// A cache kept in `file`. A file that cannot be read or understood is ignored.
    pub fn kept_in(file: PathBuf) -> Cache {
        Cache {
            file: Some(file),
            ..Cache::default()
        }
    }

    fn load(&mut self) {
        if std::mem::replace(&mut self.loaded, true) {
            return;
        }
        let Some(file) = &self.file else { return };
        let small = std::fs::metadata(file).is_ok_and(|m| m.len() <= MAX_CACHE_BYTES);
        let text = small.then(|| std::fs::read_to_string(file).ok()).flatten();
        let read = text.and_then(|text| serde_json::from_str(&text).ok());
        self.entries = read.unwrap_or_default();
    }

    // Keeps only what was just listed, so the file cannot grow without end.
    fn save(&mut self, listed: HashMap<String, Entry>) {
        if listed == self.entries {
            return;
        }
        self.entries = listed;
        self.write();
    }

    /// Notes how many pulls an analysis found in the listed recording `name` and in
    /// how many of them a drop, so that its row can say so. The counts go with the
    /// file as it was listed: a file changed since then is read anew by the next
    /// list, without them.
    pub fn note_pulls(&mut self, name: &str, pulls: u64, drops: Option<u64>) {
        self.load();
        let news = |e: &&mut Entry| e.pulls != Some(pulls) || e.drops != drops;
        let Some(entry) = self.entries.get_mut(name).filter(news) else {
            return;
        };
        (entry.pulls, entry.drops) = (Some(pulls), drops);
        self.write();
    }

    fn write(&self) {
        let Some(file) = &self.file else { return };
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        if let Ok(text) = serde_json::to_string(&self.entries) {
            let _ = std::fs::write(file, text);
        }
    }
}

fn modified_ms(file: &std::fs::Metadata) -> u64 {
    let since = file
        .modified()
        .ok()
        .and_then(|at| at.duration_since(UNIX_EPOCH).ok());
    since.map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

// Rows and duration of a recording, read from the file. `None` when it is too large
// or cannot be read.
fn figures_of(path: &Path, size: u64) -> Option<Figures> {
    if size > MAX_BYTES {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    let table = table_of(&text);
    let mut lines = table.lines().filter(|line| !line.trim().is_empty());
    let at = lines
        .next()?
        .split(',')
        .position(|column| column == TIME_COLUMN);
    let time = |line: &str| line.split(',').nth(at?)?.parse::<f64>().ok();
    let rows: Vec<&str> = lines.collect();
    let ends = rows.first().zip(rows.last());
    let span = ends.and_then(|(first, last)| Some(time(last)? - time(first)?));
    Some(Figures {
        rows: rows.len() as u64,
        duration_s: span.filter(|s| s.is_finite() && *s >= 0.0),
    })
}

// One recording as the window lists it. Figures it cannot have are null.
fn listed(folder: &Path, key: &str, name: &str, cache: &Cache) -> Option<(Value, Option<Entry>)> {
    let path = folder.join(name);
    let file = std::fs::symlink_metadata(&path)
        .ok()
        .filter(|f| f.file_type().is_file())?;
    let (size, modified_ms) = (file.len(), modified_ms(&file));
    let known = cache
        .entries
        .get(key)
        .filter(|e| e.size == size && e.modified_ms == modified_ms);
    let figures = known
        .map(|entry| entry.figures)
        .or_else(|| figures_of(&path, size));
    let pulls = known.and_then(|entry| entry.pulls);
    let drops = known.and_then(|entry| entry.drops);
    let entry = figures.map(|figures| Entry {
        size,
        modified_ms,
        figures,
        pulls,
        drops,
    });
    let row = json!({
        "name": name, "size": size,
        "rows": figures.map(|f| f.rows),
        "durationS": figures.and_then(|f| f.duration_s),
        "pulls": pulls, "drops": drops,
    });
    Some((row, entry))
}

fn names_in(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).into_iter().flatten();
    let names = entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
    let mut names: Vec<String> = names.filter(|name| is_name(name)).collect();
    // the time stamp is the last part of the name, so this sorts by time
    names.sort_by(|a, b| stamp(b, PREFIX).cmp(stamp(a, PREFIX)));
    names
}

/// The recordings in `out` and those in its `Deleted` folder, newest first, each
/// with its size, row count and duration.
pub fn list(out: &Path, cache: &mut Cache) -> Value {
    cache.load();
    let mut seen = HashMap::new();
    let mut rows_of = |folder: &Path, prefix: &str| -> Vec<Value> {
        let mut rows = Vec::new();
        for name in names_in(folder) {
            let key = format!("{prefix}{name}");
            let Some((row, entry)) = listed(folder, &key, &name, cache) else {
                continue;
            };
            rows.push(row);
            seen.extend(entry.map(|entry| (key, entry)));
        }
        rows
    };
    let kept = rows_of(out, "");
    let removed = rows_of(&out.join(REMOVED_DIR), "Deleted/");
    cache.save(seen);
    json!({ "recordings": kept, "removed": removed })
}

// The name a moved file gets when its own is taken: with `tag`, then numbered.
fn free_name(name: &str, tag: &str, attempt: u32) -> String {
    // the number goes before the extension, whichever kind of file it is
    let (stem, suffix) = match name.rfind('.') {
        Some(at) => name.split_at(at),
        None => (name, ""),
    };
    match attempt {
        0 | 1 => name.to_string(),
        2 if !tag.is_empty() => format!("{stem}{tag}{suffix}"),
        n if tag.is_empty() => format!("{stem}-{n}{suffix}"),
        // the tag alone is the first of its kind, so the next one is the second
        n => format!("{stem}{tag}-{}{suffix}", n - 1),
    }
}

// Holds a free name in `folder` with an empty file. Creating it fails when the name
// is taken, so a file already there is never replaced.
pub(crate) fn hold_free_name(folder: &Path, name: &str, tag: &str) -> Result<PathBuf, String> {
    for attempt in 1..=MAX_SAME_NAME {
        let path = folder.join(free_name(name, tag, attempt));
        match std::fs::File::create_new(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    let full = tr(
        "the folder already holds too many files of this name",
        "mapa već ima previše datoteka ovog imena",
    );
    Err(full.into())
}

// Moves `from` onto the empty file that holds its new name. When the move fails
// that empty file is taken away again, so nothing false is left in the folder.
fn move_onto_held(from: &Path, held: &Path) -> Result<(), String> {
    let Err(e) = std::fs::rename(from, held) else {
        return Ok(());
    };
    let left = std::fs::remove_file(held).err();
    let also = left.map(|e| format!("; {}: {e}", held.display()));
    Err(format!("{e}{}", also.unwrap_or_default()))
}

// A plain recording file named `name` in `folder`. A link could stand for a file
// elsewhere, so only a plain file counts.
fn plain_file(folder: &Path, name: &str) -> Result<PathBuf, String> {
    if !is_name(name) {
        return Err(tr("not a recording", "nije snimka").into());
    }
    let missing = || tr("no such recording", "nema te snimke").to_string();
    existing(folder, name).ok_or_else(missing)
}

// The file of that name in the folder, when it is there and is a plain file.
fn existing(folder: &Path, name: &str) -> Option<PathBuf> {
    let path = folder.join(name);
    let plain = std::fs::symlink_metadata(&path).is_ok_and(|file| file.file_type().is_file());
    plain.then_some(path)
}

/// A file Sonda saved in `out`, by its name, to show it in the file manager.
pub fn saved_file(lang: &str, out: &Path, name: &str) -> Result<PathBuf, String> {
    set_lang(detect_lang(Some(lang)));
    let missing = || tr("no such file", "nema te datoteke").to_string();
    let found = is_file_name(name).then(|| existing(out, name)).flatten();
    found.ok_or_else(missing)
}

pub(crate) fn file_name(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    name.unwrap_or_default()
}

// Moves one recording into `Deleted` and answers the name it has there.
fn remove_one(out: &Path, name: &str, live: Option<&str>) -> Result<String, String> {
    let from = plain_file(out, name)?;
    if live == Some(name) {
        return Err(tr("it is being recorded", "upravo se snima").into());
    }
    let folder = out.join(REMOVED_DIR);
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let to = hold_free_name(&folder, name, "")?;
    move_onto_held(&from, &to)?;
    Ok(file_name(&to))
}

/// Takes recordings off the list by moving them to the `Deleted` folder inside
/// `out`. Nothing is erased. `live` is the recording being written, which stays.
/// The answer names each file moved, with the name it has in `Deleted`, and each
/// one that could not be moved, with the reason.
pub fn remove(lang: &str, out: &Path, names: &[String], live: Option<&str>) -> Value {
    set_lang(detect_lang(Some(lang)));
    let (mut moved, mut failed) = (Vec::new(), Vec::new());
    for name in names {
        match remove_one(out, name, live) {
            Ok(kept) => moved.push(json!({ "name": name, "kept": kept })),
            Err(error) => failed.push(json!({ "name": name, "error": error })),
        }
    }
    json!({ "moved": moved, "failed": failed })
}

/// Brings the file `kept` back from `Deleted` into `out` as `name`, its name before
/// it was moved. When that name is taken it gets a tag, so nothing is replaced.
/// The answer is the name it has now.
pub fn restore(lang: &str, out: &Path, kept: &str, name: &str) -> Reply {
    set_lang(detect_lang(Some(lang)));
    let from = plain_file(&out.join(REMOVED_DIR), kept)?;
    if !is_name(name) {
        return Err(tr("not a recording", "nije snimka").into());
    }
    let to = hold_free_name(out, name, RESTORED_TAG)?;
    move_onto_held(&from, &to)?;
    Ok(json!({ "name": file_name(&to) }))
}

/// Erases the file `kept` in the `Deleted` folder for good. The only place where
/// Sonda erases a recording, and only one named file at a time.
pub fn purge(lang: &str, out: &Path, kept: &str) -> Reply {
    set_lang(detect_lang(Some(lang)));
    let path = plain_file(&out.join(REMOVED_DIR), kept)?;
    std::fs::remove_file(&path).map_err(|e| e.to_string())?;
    Ok(json!({ "name": kept }))
}

/// The program and arguments that show `path` in the system's file manager; with
/// `select` the file itself is marked where the system can do that.
pub fn shown_with(path: &Path, select: bool) -> (&'static str, Vec<std::ffi::OsString>) {
    let folder = || path.parent().unwrap_or(path).as_os_str().to_owned();
    let whole = path.as_os_str().to_owned();
    if cfg!(target_os = "macos") {
        let args = if select {
            vec!["-R".into(), whole]
        } else {
            vec![whole]
        };
        ("open", args)
    } else if cfg!(target_os = "windows") {
        let mut marked = std::ffi::OsString::from("/select,");
        marked.push(&whole);
        ("explorer", vec![if select { marked } else { whole }])
    } else {
        ("xdg-open", vec![if select { folder() } else { whole }])
    }
}

/// The path to show for a recording in `out`, or for a folder: the recordings
/// when `name` is `None`, the `Deleted` folder when `removed`.
pub fn place(lang: &str, out: &Path, name: Option<&str>, removed: bool) -> Result<PathBuf, String> {
    set_lang(detect_lang(Some(lang)));
    let folder = if removed {
        out.join(REMOVED_DIR)
    } else {
        out.to_path_buf()
    };
    match name {
        Some(name) => plain_file(&folder, name),
        None if folder.is_dir() => Ok(folder),
        None => Err(tr("the folder does not exist yet", "mapa još ne postoji").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Out;

    const A: &str = "drive_20200101_000000.csv";
    const B: &str = "drive_20200102_000000.csv";
    const BODY: &str = "# vin=TESTCAR0000000001\ntime,t_s,rpm\nx,0.5,800\nx,1.5,900\nx,12.75,950\n";

    fn put(out: &Out, name: &str, text: &str) {
        std::fs::write(out.0.join(name), text).unwrap();
    }

    fn text(path: PathBuf) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    fn removed(out: &Out, names: &[&str], live: Option<&str>) -> Value {
        let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        remove("en", &out.0, &names, live)
    }

    fn names(listed: &Value, key: &str) -> Vec<String> {
        let rows = listed[key].as_array().unwrap();
        rows.iter()
            .map(|row| row["name"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn only_plain_recording_names_are_taken() {
        for name in [
            "drive_a.csv",
            "drive_SIM_20261222_150000.csv",
            "drive_a-restored-2.csv",
        ] {
            assert!(is_name(name), "{name}");
        }
        for name in [
            "drive_a.csv.txt",
            "drive_ a.csv",
            "../drive_a.csv",
            "notes.csv",
            "",
        ] {
            assert!(!is_name(name), "{name}");
        }
    }

    #[test]
    fn the_list_gives_each_recording_its_figures_newest_first() {
        let out = Out::made("list");
        put(&out, A, BODY);
        put(&out, B, "time,t_s\n");
        put(&out, "notes.csv", "x");
        put(&out, "drive_20200103_000000.csv", "time,rpm\nx,800\n");
        let listed = list(&out.0, &mut Cache::default());
        assert_eq!(
            names(&listed, "recordings"),
            ["drive_20200103_000000.csv", B, A]
        );
        assert_eq!(listed["removed"], json!([]));
        let rows = listed["recordings"].as_array().unwrap();
        assert_eq!(rows[2]["rows"], 3);
        assert_eq!(rows[2]["durationS"], 12.25);
        assert_eq!(rows[2]["size"], BODY.len());
        // no rows, or no time column: the count stands and the duration is not made up
        assert_eq!(
            (&rows[1]["rows"], &rows[1]["durationS"]),
            (&json!(0), &Value::Null)
        );
        assert_eq!(
            (&rows[0]["rows"], &rows[0]["durationS"]),
            (&json!(1), &Value::Null)
        );
        let none = list(&out.0.join("missing"), &mut Cache::default());
        assert_eq!(none, json!({ "recordings": [], "removed": [] }));
    }

    #[test]
    fn figures_are_read_once_and_again_only_when_the_file_changes() {
        let out = Out::made("cache");
        let file = out.0.join("cache").join("recordings.json");
        put(&out, A, BODY);
        let mut cache = Cache::kept_in(file.clone());
        assert_eq!(list(&out.0, &mut cache)["recordings"][0]["rows"], 3);
        // a new start reads the figures from the cache file, not from the recording
        let mut stored: HashMap<String, Entry> = serde_json::from_str(&text(file.clone())).unwrap();
        stored.get_mut(A).unwrap().figures.rows = 77;
        std::fs::write(&file, serde_json::to_string(&stored).unwrap()).unwrap();
        let mut again = Cache::kept_in(file.clone());
        assert_eq!(list(&out.0, &mut again)["recordings"][0]["rows"], 77);
        // a file of another size is read again, and a file that is gone leaves the cache
        put(&out, A, &format!("{BODY}x,13.0,900\n"));
        assert_eq!(list(&out.0, &mut again)["recordings"][0]["rows"], 4);
        std::fs::remove_file(out.0.join(A)).unwrap();
        list(&out.0, &mut again);
        assert_eq!(text(file.clone()), "{}");
        // a cache file that makes no sense is ignored
        std::fs::write(&file, "not json").unwrap();
        put(&out, A, BODY);
        assert_eq!(
            list(&out.0, &mut Cache::kept_in(file))["recordings"][0]["rows"],
            3
        );
    }

    #[test]
    fn the_pulls_an_analysis_found_stay_with_the_file_they_were_found_in() {
        let out = Out::made("pulls");
        let file = out.0.join("cache").join("recordings.json");
        put(&out, A, BODY);
        let mut cache = Cache::kept_in(file.clone());
        // not known before an analysis, and not noted for a file that was never listed
        cache.note_pulls(A, 5, None);
        assert!(list(&out.0, &mut cache)["recordings"][0]["pulls"].is_null());
        cache.note_pulls(A, 13, None);
        assert_eq!(list(&out.0, &mut cache)["recordings"][0]["pulls"], 13);
        // no pull could be checked for a drop: that is not none with a drop
        assert!(list(&out.0, &mut cache)["recordings"][0]["drops"].is_null());
        cache.note_pulls(A, 13, Some(11));
        assert_eq!(list(&out.0, &mut cache)["recordings"][0]["drops"], 11);
        // a new start knows it from the cache file
        let mut again = Cache::kept_in(file);
        assert_eq!(list(&out.0, &mut again)["recordings"][0]["pulls"], 13);
        assert_eq!(list(&out.0, &mut again)["recordings"][0]["drops"], 11);
        // another file under the same name was not analysed: the count is not its own
        put(&out, A, &format!("{BODY}x,13.0,900\n"));
        again.note_pulls(B, 2, Some(1));
        assert!(list(&out.0, &mut again)["recordings"][0]["pulls"].is_null());
        assert!(list(&out.0, &mut again)["recordings"][0]["drops"].is_null());
    }

    #[test]
    fn a_removed_recording_is_moved_aside_and_comes_back_whole() {
        let out = Out::made("remove");
        put(&out, A, "first");
        put(&out, B, "second");
        put(&out, "notes.txt", "mine");
        let reply = removed(&out, &[A], None);
        assert_eq!(
            reply,
            json!({ "moved": [{ "name": A, "kept": A }], "failed": [] })
        );
        let kept = out.0.join(REMOVED_DIR).join(A);
        assert_eq!(text(kept.clone()), "first");
        let listed = list(&out.0, &mut Cache::default());
        assert_eq!(
            (names(&listed, "recordings"), names(&listed, "removed")),
            (vec![B.into()], vec![A.into()])
        );
        assert_eq!(text(out.0.join("notes.txt")), "mine");
        // a second file of the same name is kept beside the first, not over it
        put(&out, A, "newer");
        let again = removed(&out, &[A], None);
        let beside = "drive_20200101_000000-2.csv";
        assert_eq!(again["moved"][0]["kept"], beside);
        assert_eq!(text(kept), "first");
        // undo: back under its own name
        let back = restore("en", &out.0, beside, A).unwrap();
        assert_eq!(back["name"], A);
        assert_eq!(text(out.0.join(A)), "newer");
        assert!(!out.0.join(REMOVED_DIR).join(beside).exists());
    }

    #[test]
    fn a_restored_recording_never_replaces_one_of_its_name() {
        let out = Out::made("restore");
        put(&out, A, "old");
        removed(&out, &[A], None);
        put(&out, A, "new");
        let back = restore("en", &out.0, A, A).unwrap();
        assert_eq!(back["name"], "drive_20200101_000000-restored.csv");
        assert_eq!(text(out.0.join(A)), "new");
        assert_eq!(
            text(out.0.join("drive_20200101_000000-restored.csv")),
            "old"
        );
        assert!(is_name(back["name"].as_str().unwrap()));
        // and a third of that name is numbered
        removed(&out, &[A], None);
        let third = restore("en", &out.0, A, "drive_20200101_000000-restored.csv").unwrap();
        assert_eq!(third["name"], "drive_20200101_000000-restored-restored.csv");
        assert_eq!(
            free_name(A, RESTORED_TAG, 3),
            "drive_20200101_000000-restored-2.csv"
        );
        assert_eq!(free_name(A, "", 2), "drive_20200101_000000-2.csv");
        assert_eq!(free_name("chart_a.png", "", 3), "chart_a-3.png");
        assert_eq!(free_name("plain", "", 2), "plain-2");
        // nothing comes back from outside the Deleted folder or under an odd name
        put(&out, B, "kept");
        assert_eq!(
            restore("en", &out.0, B, B).unwrap_err(),
            "no such recording"
        );
        removed(&out, &[B], None);
        for bad in ["../x.csv", "notes.txt", ""] {
            assert_eq!(
                restore("en", &out.0, B, bad).unwrap_err(),
                "not a recording"
            );
            assert_eq!(
                restore("en", &out.0, bad, B).unwrap_err(),
                "not a recording"
            );
        }
        assert!(out.0.join(REMOVED_DIR).join(B).exists());
    }

    #[test]
    fn the_recording_being_written_stays_and_the_others_move() {
        let out = Out::made("live");
        put(&out, A, "a");
        put(&out, B, "b");
        let reply = removed(&out, &[A, B, "drive_gone.csv", "../x.csv"], Some(B));
        assert_eq!(reply["moved"], json!([{ "name": A, "kept": A }]));
        let failed: Vec<(&str, &str)> = reply["failed"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| (f["name"].as_str().unwrap(), f["error"].as_str().unwrap()))
            .collect();
        let expected = [
            (B, "it is being recorded"),
            ("drive_gone.csv", "no such recording"),
            ("../x.csv", "not a recording"),
        ];
        assert_eq!(failed, expected);
        assert_eq!(text(out.0.join(B)), "b");
        // a refused move leaves no empty file behind
        assert_eq!(
            std::fs::read_dir(out.0.join(REMOVED_DIR)).unwrap().count(),
            1
        );
    }

    #[test]
    fn only_a_named_file_in_deleted_is_erased() {
        let out = Out::made("purge");
        put(&out, A, "a");
        put(&out, B, "b");
        removed(&out, &[A], None);
        // a recording still on the list cannot be erased, only one in Deleted
        assert_eq!(purge("en", &out.0, B).unwrap_err(), "no such recording");
        for bad in ["../drive_20200102_000000.csv", "notes.txt", ""] {
            assert_eq!(purge("en", &out.0, bad).unwrap_err(), "not a recording");
        }
        assert_eq!(text(out.0.join(B)), "b");
        assert_eq!(purge("en", &out.0, A).unwrap(), json!({ "name": A }));
        assert!(!out.0.join(REMOVED_DIR).join(A).exists());
        assert_eq!(purge("en", &out.0, A).unwrap_err(), "no such recording");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_named_like_a_recording_is_not_moved_or_listed() {
        let out = Out::made("link");
        let target = out.0.join("elsewhere.txt");
        std::fs::write(&target, "mine").unwrap();
        std::os::unix::fs::symlink(&target, out.0.join("drive_link.csv")).unwrap();
        let reply = removed(&out, &["drive_link.csv"], None);
        assert_eq!(reply["failed"][0]["error"], "no such recording");
        assert!(target.exists() && !out.0.join(REMOVED_DIR).join("drive_link.csv").exists());
        assert_eq!(list(&out.0, &mut Cache::default())["recordings"], json!([]));
    }

    #[test]
    fn a_folder_takes_a_bounded_number_of_files_of_one_name() {
        let out = Out::made("full");
        let folder = out.0.join(REMOVED_DIR);
        std::fs::create_dir_all(&folder).unwrap();
        for attempt in 1..=MAX_SAME_NAME {
            std::fs::write(folder.join(free_name(A, "", attempt)), "kept").unwrap();
        }
        put(&out, A, "new");
        let reply = removed(&out, &[A], None);
        assert!(reply["failed"][0]["error"]
            .as_str()
            .unwrap()
            .contains("too many"));
        assert_eq!(text(out.0.join(A)), "new");
        assert_eq!(
            std::fs::read_dir(&folder).unwrap().count(),
            MAX_SAME_NAME as usize
        );
        // a move that fails takes its empty file away again
        std::fs::remove_file(folder.join(A)).unwrap();
        let held = hold_free_name(&folder, A, "").unwrap();
        assert!(move_onto_held(&out.0.join("drive_gone.csv"), &held).is_err());
        assert!(!held.exists());
    }

    #[test]
    fn a_place_to_show_is_a_listed_file_or_one_of_the_two_folders() {
        let out = Out::made("place");
        put(&out, A, "a");
        assert_eq!(place("en", &out.0, Some(A), false).unwrap(), out.0.join(A));
        assert_eq!(place("en", &out.0, None, false).unwrap(), out.0);
        assert!(place("en", &out.0, None, true).is_err());
        assert_eq!(
            place("en", &out.0, Some("../x.csv"), false).unwrap_err(),
            "not a recording"
        );
        assert_eq!(
            place("en", &out.0, Some(A), true).unwrap_err(),
            "no such recording"
        );
        removed(&out, &[A], None);
        assert_eq!(
            place("en", &out.0, None, true).unwrap(),
            out.0.join(REMOVED_DIR)
        );
        let (program, args) = shown_with(&out.0.join(B), true);
        assert!(!program.is_empty() && args.iter().all(|arg| !arg.is_empty()));
        assert!(
            args.last().unwrap().to_string_lossy().contains("drive_") || !cfg!(target_os = "macos")
        );
    }
}
