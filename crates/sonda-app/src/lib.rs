//! Sonda app: a window on top of `sonda-core`. It adds no way to change the car.

pub mod commands;
mod export;
mod history;
mod picture;
pub mod recordings;
#[cfg(test)]
mod testing;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use commands::Request;
use serde_json::Value;
use sonda_core::power::Awake;
use sonda_core::wheel::Car;
use tauri::{AppHandle, Emitter, Manager, State};

const RECORD_EVENT: &str = "record";
const WATCH_EVENT: &str = "watch";
/// How long a recording waits for a live reading to let go of the car, and how often
/// it looks. The reading may be in the middle of a connection attempt of 3 seconds
/// followed by a search for the engine, neither of which a stop cuts short.
const LINE_WAIT: Duration = Duration::from_secs(8);
const LINE_STEP: Duration = Duration::from_millis(20);
const PROGRESS_EVENT: &str = "progress";
#[cfg(target_os = "macos")]
const SETTINGS_EVENT: &str = "open-settings";
#[cfg(target_os = "macos")]
const SETTINGS_MENU: &str = "settings";
const MAX_LABEL_CHARS: usize = 40;
/// The file in the app's own cache folder that holds the figures of recordings.
/// Where a reply carries the files it could not save.
const UNSAVED_KEY: &str = "unsaved";
/// The cache of the recordings list. Its number goes up when a figure in it is
/// worked out by another rule, so that figures of the old rule are not shown.
const FIGURES_FILE: &str = "recordings-2.json";
/// Far more recordings than one request of the window can name in earnest.
const MAX_NAMES: usize = 2000;

/// Set when the user stops a module read; cleared when the next read starts.
#[derive(Default)]
struct Reading {
    stop: Arc<AtomicBool>,
}

#[derive(Default)]
struct Recording {
    stop: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
    /// Whether the computer is kept awake for the recording that is running.
    awake: Arc<AtomicBool>,
    /// Rows per second of the recording that is running, as the bits of an `f64`.
    hz: Arc<AtomicU64>,
    /// The file name of the recording that is being written.
    live: Arc<Mutex<Option<String>>>,
    /// What the recording that is running has said, for a window loaded anew.
    seen: Arc<Mutex<commands::Seen>>,
}

/// The one line to the car. Whoever reads from the car holds it for as long as it
/// reads, so two readers never ask the car at once.
#[derive(Default)]
struct CarLine {
    taken: Arc<AtomicBool>,
}

/// The line while it is held. Letting go of this frees the line.
struct Held(Arc<AtomicBool>);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl CarLine {
    fn take(&self) -> Option<Held> {
        let free = self
            .taken
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst);
        free.ok().map(|_| Held(self.taken.clone()))
    }

    /// Takes the line as soon as it is free, or gives up after `wait`.
    fn take_within(&self, wait: Duration) -> Option<Held> {
        let started = std::time::Instant::now();
        loop {
            if let Some(held) = self.take() {
                return Some(held);
            }
            if started.elapsed() >= wait {
                return None;
            }
            std::thread::sleep(LINE_STEP);
        }
    }

    /// The line for one read, or the words that say it is in use.
    fn for_read(&self, request: &Request) -> Result<Held, String> {
        self.take()
            .ok_or_else(|| commands::busy_text(&request.lang))
    }
}

/// Values read live for the chart, with no file kept.
#[derive(Default)]
struct Watching {
    stop: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
}

impl Recording {
    fn live(&self) -> Option<String> {
        self.live.lock().ok().and_then(|name| name.clone())
    }
}

/// The figures of recordings already read.
#[derive(Default)]
struct Library {
    figures: Mutex<recordings::Cache>,
}

/// What the last read of each kind could not save, kept for another try. The window
/// never holds these files: it only asks for them to be saved again.
#[derive(Default)]
struct Unsaved {
    files: Mutex<HashMap<String, Value>>,
}

// Takes the unsaved files out of a reply and puts them under the kind of the read.
fn take_unsaved(files: &mut HashMap<String, Value>, kind: &str, mut reply: Value) -> Value {
    let left = reply
        .as_object_mut()
        .and_then(|reply| reply.remove(UNSAVED_KEY));
    let some = left.filter(|left| left.as_array().is_some_and(|files| !files.is_empty()));
    match some {
        Some(left) => files.insert(kind.to_string(), left),
        None => files.remove(kind),
    };
    reply
}

fn keep_unsaved(unsaved: &Unsaved, kind: &str, reply: Value) -> Value {
    match unsaved.files.lock() {
        Ok(mut files) => take_unsaved(&mut files, kind, reply),
        Err(_) => reply,
    }
}

/// Reports and recordings go to `Documents/Sonda`, or the app's own folder.
fn out_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let path = app.path();
    let base = path
        .document_dir()
        .or_else(|_| path.app_data_dir())
        .map_err(|e| e.to_string())?;
    Ok(base.join("Sonda"))
}

/// Sends the steps of a slow read to the window.
// Sends each step to the window and answers whether the read should go on.
fn progress_to<'a>(app: &'a AppHandle, stop: &'a AtomicBool) -> impl FnMut(Value) -> bool + 'a {
    stop.store(false, Ordering::SeqCst);
    move |step| {
        let _ = app.emit(PROGRESS_EVENT, step);
        !stop.load(Ordering::SeqCst)
    }
}

// `async` keeps a read, which can take a minute, off the window's thread.
#[tauri::command(async)]
fn check(request: Request) -> Result<Value, String> {
    commands::check(&request)
}

#[tauri::command(async)]
fn adapters(request: Request) -> Value {
    commands::adapters(request.sim)
}

#[tauri::command(async)]
fn serial_devices(request: Request) -> Value {
    commands::serial_devices(request.sim)
}

#[tauri::command(async)]
fn read_faults(
    app: AppHandle,
    state: State<Reading>,
    unsaved: State<Unsaved>,
    line: State<CarLine>,
    request: Request,
) -> Result<Value, String> {
    let _held = line.for_read(&request)?;
    let mut emit = progress_to(&app, &state.stop);
    let reply = commands::read_faults(&request, &out_dir(&app)?, &mut emit)?;
    Ok(keep_unsaved(&unsaved, "faults", reply))
}

/// Ends the running module read after the step it is on. It sends nothing to the car.
#[tauri::command]
fn stop_read(state: State<Reading>) {
    state.stop.store(true, Ordering::SeqCst);
}

#[tauri::command(async)]
fn read_versions(
    app: AppHandle,
    state: State<Reading>,
    unsaved: State<Unsaved>,
    line: State<CarLine>,
    request: Request,
    all: bool,
) -> Result<Value, String> {
    let _held = line.for_read(&request)?;
    let mut emit = progress_to(&app, &state.stop);
    let reply = commands::read_versions(&request, all, &out_dir(&app)?, &mut emit)?;
    Ok(keep_unsaved(&unsaved, "versions", reply))
}

#[tauri::command(async)]
fn read_pids(
    app: AppHandle,
    unsaved: State<Unsaved>,
    line: State<CarLine>,
    request: Request,
) -> Result<Value, String> {
    let _held = line.for_read(&request)?;
    let out = out_dir(&app);
    let reply = commands::read_pids(&request, out.as_deref().map_err(String::as_str))?;
    Ok(keep_unsaved(&unsaved, "pids", reply))
}

/// Saves what a read could not save into a folder the user picks in the system's
/// dialog, and then shows that folder. The answer is `null` when the dialog was
/// closed without a choice; otherwise it is as for another try, marked `elsewhere`.
#[tauri::command(async)]
fn save_elsewhere(
    app: AppHandle,
    window: tauri::WebviewWindow,
    unsaved: State<Unsaved>,
    request: Request,
    kind: String,
) -> Result<Value, String> {
    use tauri_plugin_dialog::DialogExt;
    let held = |unsaved: &Unsaved| -> Result<Value, String> {
        let files = unsaved.files.lock().map_err(|e| e.to_string())?;
        Ok(files.get(&kind).cloned().unwrap_or(Value::Null))
    };
    // what is to be saved is fixed before the dialog opens: it stays open for as
    // long as the user likes, and a newer read must not be saved in its place
    let left = held(&unsaved)?;
    let dialog = app.dialog().file().set_parent(&window);
    let Some(picked) = dialog.blocking_pick_folder() else {
        return Ok(Value::Null);
    };
    let folder = picked.into_path().map_err(|e| e.to_string())?;
    let mut reply = {
        let mut files = unsaved.files.lock().map_err(|e| e.to_string())?;
        if files.get(&kind) != Some(&left) {
            return Err(commands::busy_text(&request.lang));
        }
        let reply = commands::save_again(&request.lang, Ok(&folder), &left)?;
        take_unsaved(&mut files, &kind, reply)
    };
    let saved = reply["saveError"].is_null();
    reply["elsewhere"] = Value::Bool(saved);
    if saved {
        // the folder is the user's own choice; showing it is a courtesy that may fail
        let _ = shown(&folder, false);
    }
    Ok(reply)
}

/// Saves a chart the window drew as a PNG in Sonda's folder, beside the recording it
/// shows, or named as a live chart when `recording` is none. Nothing is replaced.
#[tauri::command(async)]
fn save_picture(
    app: AppHandle,
    request: Request,
    recording: Option<String>,
    pull: Option<u32>,
    run: Option<String>,
    bytes: Vec<u8>,
) -> Result<Value, String> {
    let folder = out_dir(&app)?;
    let of = (
        recording.as_deref(),
        picture::Part::of(pull, run.as_deref())?,
    );
    picture::save(&request.lang, &folder, of, request.sim, &bytes)
}

/// The same into a folder the user picks in the system's dialog, which is then
/// shown. The answer is `null` when the dialog was closed without a choice.
#[tauri::command(async)]
fn save_picture_elsewhere(
    app: AppHandle,
    window: tauri::WebviewWindow,
    request: Request,
    recording: Option<String>,
    pull: Option<u32>,
    run: Option<String>,
    bytes: Vec<u8>,
) -> Result<Value, String> {
    use tauri_plugin_dialog::DialogExt;
    let dialog = app.dialog().file().set_parent(&window);
    let Some(picked) = dialog.blocking_pick_folder() else {
        return Ok(Value::Null);
    };
    let folder = picked.into_path().map_err(|e| e.to_string())?;
    let of = (
        recording.as_deref(),
        picture::Part::of(pull, run.as_deref())?,
    );
    let mut reply = picture::save(&request.lang, &folder, of, request.sim, &bytes)?;
    reply["elsewhere"] = Value::Bool(true);
    // the folder is the user's own choice; showing it is a courtesy that may fail
    let _ = shown(&folder, false);
    Ok(reply)
}

/// Opens the system's print dialog for the window. The page lays itself out for paper,
/// and the dialog is also what saves a PDF.
#[tauri::command]
fn print_page(window: tauri::WebviewWindow) -> Result<(), String> {
    window.print().map_err(|e| e.to_string())
}

/// Shows a file Sonda saved, by its name, in the system's file manager. The program
/// is fixed and the file is one in Sonda's own folder.
#[tauri::command(async)]
fn show_saved(app: AppHandle, request: Request, name: String) -> Result<(), String> {
    let path = recordings::saved_file(&request.lang, &out_dir(&app)?, &name)?;
    shown(&path, true)
}

/// Said to the window alone when the words of a read cannot be changed yet.
const WORDING_WAITS: &str = "a read is running";

/// What a read returned, worded in the language now asked for. The car is not read.
/// The line is held meanwhile and a running read is not disturbed: the core words
/// in one language at a time, and that read is still using its own.
#[tauri::command(async)]
fn reword(line: State<CarLine>, request: Request, data: Value) -> Result<Value, String> {
    let _held = line.take().ok_or(WORDING_WAITS)?;
    Ok(commands::reword(&request.lang, data))
}

/// Tries again to save what the last read of `kind` could not. Nothing is read from
/// the car. Answers which files are saved now and, if it failed again, why.
#[tauri::command(async)]
fn save_again(
    app: AppHandle,
    unsaved: State<Unsaved>,
    request: Request,
    kind: String,
) -> Result<Value, String> {
    // held to the end, so a read that finishes meanwhile is not overwritten by this try
    let mut files = unsaved.files.lock().map_err(|e| e.to_string())?;
    let left = files.get(&kind).cloned().unwrap_or(Value::Null);
    let out = out_dir(&app);
    let out = out.as_deref().map_err(String::as_str);
    let reply = commands::save_again(&request.lang, out, &left)?;
    Ok(take_unsaved(&mut files, &kind, reply))
}

/// The recordings and the removed ones with their figures, the name of the one
/// being written, and the two folders.
#[tauri::command(async)]
fn list_recordings(
    app: AppHandle,
    state: State<Recording>,
    library: State<Library>,
) -> Result<Value, String> {
    let out = out_dir(&app)?;
    let mut figures = library.figures.lock().map_err(|e| e.to_string())?;
    let mut listed = recordings::list(&out, &mut figures);
    listed["live"] = serde_json::json!(state.live());
    listed["folder"] = serde_json::json!(out.to_string_lossy());
    listed["removedFolder"] =
        serde_json::json!(out.join(recordings::REMOVED_DIR).to_string_lossy());
    Ok(listed)
}

#[tauri::command(async)]
fn analyse_recording(
    app: AppHandle,
    request: Request,
    name: String,
    mass_kg: Option<f64>,
    rated_kw: Option<f64>,
) -> Result<Value, String> {
    let car = Car::new(mass_kg, rated_kw);
    let out = out_dir(&app)?;
    let report = commands::analyse_recording(&request.lang, request.hide_vin, &out, &name, car)?;
    // the list can then say how many pulls the recording has
    if let Some(pulls) = report["pulls"].as_array() {
        let library = app.state::<Library>();
        let mut figures = library.figures.lock().unwrap_or_else(|e| e.into_inner());
        figures.note_pulls(&name, pulls.len() as u64, commands::drops_found(pulls));
    }
    Ok(report)
}

/// Moves recordings to the `Deleted` folder. The one being written stays.
#[tauri::command(async)]
fn remove_recordings(
    app: AppHandle,
    state: State<Recording>,
    request: Request,
    names: Vec<String>,
) -> Result<Value, String> {
    if names.len() > MAX_NAMES {
        return Err("too many recordings in one request".into());
    }
    let live = state.live();
    Ok(recordings::remove(
        &request.lang,
        &out_dir(&app)?,
        &names,
        live.as_deref(),
    ))
}

/// Brings a removed recording back under `name`, or a tagged name when that is taken.
#[tauri::command(async)]
fn restore_recording(
    app: AppHandle,
    request: Request,
    kept: String,
    name: String,
) -> Result<Value, String> {
    recordings::restore(&request.lang, &out_dir(&app)?, &kept, &name)
}

/// Erases one removed recording for good.
#[tauri::command(async)]
fn purge_recording(app: AppHandle, request: Request, kept: String) -> Result<Value, String> {
    recordings::purge(&request.lang, &out_dir(&app)?, &kept)
}

// Opens the file manager at the path, with the file marked when `select` is set.
fn shown(path: &std::path::Path, select: bool) -> Result<(), String> {
    let (program, args) = recordings::shown_with(path, select);
    let shown = std::process::Command::new(program).args(args).status();
    // a file manager's exit code says nothing reliable; only a failed start counts
    shown.map(|_| ()).map_err(|e| format!("{program}: {e}"))
}

/// Shows a recording, the recordings folder or the `Deleted` folder in the system's
/// file manager. The program is fixed and the path is one Sonda itself made.
#[tauri::command(async)]
fn show_recording(
    app: AppHandle,
    request: Request,
    name: Option<String>,
    removed: bool,
) -> Result<(), String> {
    let path = recordings::place(&request.lang, &out_dir(&app)?, name.as_deref(), removed)?;
    shown(&path, name.is_some())
}

/// Starts recording in the background. Progress arrives as `record` events. The answer
/// says whether the computer is kept awake for as long as the recording runs.
#[tauri::command(async)]
fn start_recording(
    app: AppHandle,
    state: State<Recording>,
    watching: State<Watching>,
    line: State<CarLine>,
    request: Request,
    hz: f64,
    dense: bool,
) -> Result<bool, String> {
    let out = out_dir(&app)?;
    if state.active.load(Ordering::SeqCst) {
        return Err("a recording is already running".into());
    }
    // a live reading is told to end, and the recording waits for it to let go
    watching.stop.store(true, Ordering::SeqCst);
    let held = line
        .take_within(LINE_WAIT)
        .ok_or_else(|| commands::busy_text(&request.lang))?;
    state.active.store(true, Ordering::SeqCst);
    state.stop.store(false, Ordering::SeqCst);
    let (stop, active, live) = (state.stop.clone(), state.active.clone(), state.live.clone());
    let seen = state.seen.clone();
    if let Ok(mut seen) = seen.lock() {
        *seen = commands::Seen::starting(request.sim);
    }
    let mut awake = Awake::start();
    let kept_awake = awake.is_on();
    state.awake.store(kept_awake, Ordering::SeqCst);
    state.hz.store(hz.to_bits(), Ordering::SeqCst);
    std::thread::spawn(move || {
        // lives as long as the recording does
        let _awake = awake;
        let name_live = |name: Option<String>| {
            if let Ok(mut live) = live.lock() {
                *live = name;
            }
        };
        let mut emit = |event: Value| {
            if let Some(name) = commands::recording_name(&event) {
                name_live(Some(name));
            }
            if let Ok(mut seen) = seen.lock() {
                seen.take(&event);
            }
            let _ = app.emit(RECORD_EVENT, event);
        };
        let last = commands::record(&request, &out, (hz, dense), &stop, &mut emit);
        name_live(None);
        active.store(false, Ordering::SeqCst);
        drop(held);
        let _ = app.emit(RECORD_EVENT, last);
    });
    Ok(kept_awake)
}

/// Starts reading the engine's values for the live chart. Nothing is saved. Refused
/// while anything else reads from the car, since both would ask it at once.
#[tauri::command]
fn start_watching(
    app: AppHandle,
    state: State<Watching>,
    line: State<CarLine>,
    request: Request,
    hz: f64,
) -> Result<(), String> {
    let held = line.for_read(&request)?;
    state.active.store(true, Ordering::SeqCst);
    state.stop.store(false, Ordering::SeqCst);
    let (stop, active) = (state.stop.clone(), state.active.clone());
    std::thread::spawn(move || {
        let mut emit = |event: Value| {
            let _ = app.emit(WATCH_EVENT, event);
        };
        let last = commands::watch(&request, hz, &stop, &mut emit);
        active.store(false, Ordering::SeqCst);
        drop(held);
        let _ = app.emit(WATCH_EVENT, last);
    });
    Ok(())
}

#[tauri::command]
fn stop_watching(state: State<Watching>) {
    state.stop.store(true, Ordering::SeqCst);
}

#[tauri::command]
fn stop_recording(state: State<Recording>) {
    state.stop.store(true, Ordering::SeqCst);
}

/// Whether a recording runs, whether the computer is kept awake for it, its rate, and
/// what it has said so far: how it opened, its newest row and the number of rows.
#[tauri::command]
fn is_recording(state: State<Recording>) -> Value {
    let active = state.active.load(Ordering::SeqCst);
    let awake = active && state.awake.load(Ordering::SeqCst);
    let hz = f64::from_bits(state.hz.load(Ordering::SeqCst));
    let seen = state.seen.lock().map(|seen| seen.json()).ok();
    let mut told = serde_json::json!({ "active": active, "awake": awake, "hz": hz });
    if let (true, Some(Value::Object(seen))) = (active, seen) {
        told.as_object_mut().expect("an object").extend(seen);
    }
    told
}

// The window's own colour before the page draws, so a dark system shows no white
// flash. The values are the design system's `--bg` for each theme.
fn paint_window(app: &AppHandle) {
    use tauri::window::Color;
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let dark = matches!(window.theme(), Ok(tauri::Theme::Dark));
    let (r, g, b) = if dark {
        (0x0e, 0x10, 0x12)
    } else {
        (0xf1, 0xf2, 0xf4)
    };
    let _ = window.set_background_color(Some(Color(r, g, b, 0xff)));
}

// macOS keeps Settings in the app menu, under the usual shortcut.
#[cfg(target_os = "macos")]
fn app_menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
    let menu = Menu::default(app)?;
    let item = MenuItem::with_id(app, SETTINGS_MENU, "Settings\u{2026}", true, Some("Cmd+,"))?;
    if let Some(first) = menu.items()?.first().and_then(|entry| entry.as_submenu()) {
        first.insert(&item, 2)?;
        first.insert(&PredefinedMenuItem::separator(app)?, 3)?;
    }
    Ok(menu)
}

/// Names the Settings menu item in the window's language. Other systems have no such item.
#[tauri::command]
fn set_settings_label(app: AppHandle, label: String) {
    let label: String = label
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_LABEL_CHARS)
        .collect();
    #[cfg(target_os = "macos")]
    if let Some(menu) = app.menu() {
        let first = menu.items().ok().and_then(|items| items.into_iter().next());
        let item = first
            .as_ref()
            .and_then(|entry| entry.as_submenu()?.get(SETTINGS_MENU));
        if let Some(item) = item.as_ref().and_then(|entry| entry.as_menuitem()) {
            let _ = item.set_text(&label);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, label);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // the dialog plugin is called from this side only, to pick a folder to save into;
    // its commands stay closed to the page because no capability names them
    let builder = tauri::Builder::default().plugin(tauri_plugin_dialog::init());
    #[cfg(target_os = "macos")]
    let builder = builder.menu(app_menu).on_menu_event(|app, event| {
        if event.id() == SETTINGS_MENU {
            let _ = app.emit(SETTINGS_EVENT, ());
        }
    });
    builder
        .setup(|app| {
            paint_window(app.handle());
            // without a cache folder the figures are worked out anew each start
            let file = app.path().app_cache_dir().map(|dir| dir.join(FIGURES_FILE));
            let figures = file.map(recordings::Cache::kept_in).unwrap_or_default();
            app.manage(Library {
                figures: Mutex::new(figures),
            });
            Ok(())
        })
        .manage(Recording::default())
        .manage(Watching::default())
        .manage(CarLine::default())
        .manage(Reading::default())
        .manage(Unsaved::default())
        .invoke_handler(tauri::generate_handler![
            check,
            read_faults,
            read_versions,
            read_pids,
            save_again,
            reword,
            save_elsewhere,
            save_picture,
            save_picture_elsewhere,
            show_saved,
            print_page,
            adapters,
            serial_devices,
            list_recordings,
            remove_recordings,
            restore_recording,
            purge_recording,
            show_recording,
            analyse_recording,
            start_recording,
            stop_recording,
            start_watching,
            stop_watching,
            is_recording,
            stop_read,
            set_settings_label
        ])
        .run(tauri::generate_context!())
        .expect("the Sonda window could not start");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_to_the_car_is_held_by_one_reader_at_a_time() {
        let line = CarLine::default();
        let first = line.take().expect("a free line is given");
        assert!(line.take().is_none());
        assert!(line.take_within(Duration::from_millis(60)).is_none());
        drop(first);
        assert!(line.take_within(Duration::ZERO).is_some());
        // let go of again, it is free for the next reader
        assert!(line.take().is_some());
    }
}
