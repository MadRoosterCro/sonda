//! Sonda app: a window on top of `sonda-core`. It adds no way to change the car.

pub mod commands;
mod history;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use commands::Request;
use serde_json::Value;
use sonda_core::power::Awake;
use sonda_core::wheel::Car;
use tauri::{AppHandle, Emitter, Manager, State};

const RECORD_EVENT: &str = "record";
const PROGRESS_EVENT: &str = "progress";
#[cfg(target_os = "macos")]
const SETTINGS_EVENT: &str = "open-settings";
#[cfg(target_os = "macos")]
const SETTINGS_MENU: &str = "settings";
const MAX_LABEL_CHARS: usize = 40;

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
fn read_faults(app: AppHandle, state: State<Reading>, request: Request) -> Result<Value, String> {
    let mut emit = progress_to(&app, &state.stop);
    commands::read_faults(&request, &out_dir(&app)?, &mut emit)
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
    request: Request,
    all: bool,
) -> Result<Value, String> {
    let mut emit = progress_to(&app, &state.stop);
    commands::read_versions(&request, all, &out_dir(&app)?, &mut emit)
}

#[tauri::command(async)]
fn read_pids(request: Request) -> Result<Value, String> {
    commands::read_pids(&request)
}

#[tauri::command(async)]
fn list_recordings(app: AppHandle) -> Result<Value, String> {
    Ok(commands::list_recordings(&out_dir(&app)?))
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
    commands::analyse_recording(&request.lang, &out_dir(&app)?, &name, car)
}

/// Moves a recording to the `Deleted` folder. Refused while a recording runs, so the
/// file being written is never the one moved.
#[tauri::command(async)]
fn remove_recording(
    app: AppHandle,
    state: State<Recording>,
    request: Request,
    name: String,
) -> Result<Value, String> {
    if state.active.load(Ordering::SeqCst) {
        return Err("a recording is running".into());
    }
    commands::remove_recording(&request.lang, &out_dir(&app)?, &name)
}

/// Starts recording in the background. Progress arrives as `record` events. The answer
/// says whether the computer is kept awake for as long as the recording runs.
#[tauri::command]
fn start_recording(
    app: AppHandle,
    state: State<Recording>,
    request: Request,
    hz: f64,
    dense: bool,
) -> Result<bool, String> {
    let out = out_dir(&app)?;
    if state.active.swap(true, Ordering::SeqCst) {
        return Err("a recording is already running".into());
    }
    state.stop.store(false, Ordering::SeqCst);
    let (stop, active) = (state.stop.clone(), state.active.clone());
    let mut awake = Awake::start();
    let kept_awake = awake.is_on();
    state.awake.store(kept_awake, Ordering::SeqCst);
    state.hz.store(hz.to_bits(), Ordering::SeqCst);
    std::thread::spawn(move || {
        // lives as long as the recording does
        let _awake = awake;
        let mut emit = |event: Value| {
            let _ = app.emit(RECORD_EVENT, event);
        };
        let last = commands::record(&request, &out, (hz, dense), &stop, &mut emit);
        active.store(false, Ordering::SeqCst);
        let _ = app.emit(RECORD_EVENT, last);
    });
    Ok(kept_awake)
}

#[tauri::command]
fn stop_recording(state: State<Recording>) {
    state.stop.store(true, Ordering::SeqCst);
}

/// Whether a recording runs, whether the computer is kept awake for it, and its rate.
#[tauri::command]
fn is_recording(state: State<Recording>) -> Value {
    let active = state.active.load(Ordering::SeqCst);
    let awake = active && state.awake.load(Ordering::SeqCst);
    let hz = f64::from_bits(state.hz.load(Ordering::SeqCst));
    serde_json::json!({ "active": active, "awake": awake, "hz": hz })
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
    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder.menu(app_menu).on_menu_event(|app, event| {
        if event.id() == SETTINGS_MENU {
            let _ = app.emit(SETTINGS_EVENT, ());
        }
    });
    builder
        .setup(|app| {
            paint_window(app.handle());
            Ok(())
        })
        .manage(Recording::default())
        .manage(Reading::default())
        .invoke_handler(tauri::generate_handler![
            check,
            read_faults,
            read_versions,
            read_pids,
            adapters,
            list_recordings,
            remove_recording,
            analyse_recording,
            start_recording,
            stop_recording,
            is_recording,
            stop_read,
            set_settings_label
        ])
        .run(tauri::generate_context!())
        .expect("the Sonda window could not start");
}
