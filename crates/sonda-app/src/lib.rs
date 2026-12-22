//! Sonda app: a window on top of `sonda-core`. It adds no way to change the car.

pub mod commands;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use commands::Request;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State};

const RECORD_EVENT: &str = "record";
const PROGRESS_EVENT: &str = "progress";

#[derive(Default)]
struct Recording {
    stop: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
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
fn progress_to(app: &AppHandle) -> impl FnMut(Value) + '_ {
    move |step| {
        let _ = app.emit(PROGRESS_EVENT, step);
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
fn read_faults(app: AppHandle, request: Request) -> Result<Value, String> {
    commands::read_faults(&request, &out_dir(&app)?, &mut progress_to(&app))
}

#[tauri::command(async)]
fn read_versions(app: AppHandle, request: Request, all: bool) -> Result<Value, String> {
    commands::read_versions(&request, all, &out_dir(&app)?, &mut progress_to(&app))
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
fn analyse_recording(app: AppHandle, request: Request, name: String) -> Result<Value, String> {
    commands::analyse_recording(&request.lang, &out_dir(&app)?, &name)
}

/// Starts recording in the background. Progress arrives as `record` events.
#[tauri::command]
fn start_recording(
    app: AppHandle,
    state: State<Recording>,
    request: Request,
    hz: f64,
) -> Result<(), String> {
    let out = out_dir(&app)?;
    if state.active.swap(true, Ordering::SeqCst) {
        return Err("a recording is already running".into());
    }
    state.stop.store(false, Ordering::SeqCst);
    let (stop, active) = (state.stop.clone(), state.active.clone());
    std::thread::spawn(move || {
        let mut emit = |event: Value| {
            let _ = app.emit(RECORD_EVENT, event);
        };
        let last = commands::record(&request, &out, hz, &stop, &mut emit);
        active.store(false, Ordering::SeqCst);
        let _ = app.emit(RECORD_EVENT, last);
    });
    Ok(())
}

#[tauri::command]
fn stop_recording(state: State<Recording>) {
    state.stop.store(true, Ordering::SeqCst);
}

#[tauri::command]
fn is_recording(state: State<Recording>) -> bool {
    state.active.load(Ordering::SeqCst)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(Recording::default())
        .invoke_handler(tauri::generate_handler![
            check,
            read_faults,
            read_versions,
            read_pids,
            adapters,
            list_recordings,
            analyse_recording,
            start_recording,
            stop_recording,
            is_recording
        ])
        .run(tauri::generate_context!())
        .expect("the Sonda window could not start");
}
