//! Commands for offline local transcription (M7), storage, exports, search and backup (M9).
//! Both builds; the registry, graduation and training commands are in `studio_cmds`.

use crate::{with_store, AppState, Cmd};
use scribe_core::backup::{self, BackupSummary};
use scribe_core::infer::{self, InferenceReport};
use scribe_core::storage::{self, Usage};
use scribe_core::{export, library, models, Store};
use std::path::Path;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, State};

#[derive(serde::Serialize)]
pub struct LocalModels {
    /// The approved model that transcribes by default (a production build: only its embedded model).
    active: Option<String>,
    /// ID of the model embedded in the installer, if installed.
    builtin: Option<String>,
}

#[tauri::command(async)]
pub fn local_models(state: State<AppState>) -> Cmd<LocalModels> {
    let builtin = models::builtin().map(|p| p.id);
    with_store(&state, |s| Ok(LocalModels { active: models::active(s)?, builtin }))
}

#[derive(Clone, serde::Serialize)]
struct LocalProgress {
    done: usize,
    total: usize,
    current: String,
}

/// Transcribes letters with the active model, or with a chosen candidate in experimental mode.
#[tauri::command(async)]
pub fn local_transcribe(
    app: AppHandle,
    state: State<AppState>,
    letters: Vec<String>,
    model: Option<String>,
    experimental: bool,
) -> Cmd<InferenceReport> {
    let id = match model {
        Some(m) => m,
        None => with_store(&state, |s| models::active(s))?.ok_or("no active model: approve a graduated model, or choose a candidate in experimental mode")?,
    };
    let mut cached = state.student.lock().map_err(|_| "model lock poisoned")?;
    if cached.as_ref().map(|s| s.id.as_str()) != Some(id.as_str()) {
        *cached = None; // free the previous model before loading the next
        *cached = Some(with_store(&state, |s| infer::load_model(s, &id))?);
    }
    state.cancel_local.store(false, Ordering::SeqCst);
    let progress = |done: usize, total: usize, current: &str| {
        let _ = app.emit("local-progress", LocalProgress { done, total, current: current.to_owned() });
    };
    let student = cached.as_mut().expect("loaded above");
    infer::transcribe(&state.store, student, &letters, experimental, &progress, &state.cancel_local).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn cancel_local(state: State<AppState>) {
    state.cancel_local.store(true, Ordering::SeqCst);
}

// ---- M9: storage ----

#[tauri::command(async)]
pub fn storage_usage(state: State<AppState>) -> Cmd<Usage> {
    with_store(&state, |s| storage::usage(s))
}

#[tauri::command(async)]
pub fn clear_cache(state: State<AppState>) -> Cmd<Usage> {
    with_store(&state, |s| {
        storage::clear_cache(s)?;
        storage::usage(s)
    })
}

// ---- M9: export, search, backup and restore ----

/// Format follows the chosen file name: .txt, .json, .docx or .pdf.
#[tauri::command(async)]
pub fn export_letter(state: State<AppState>, letter: String, path: String) -> Cmd<()> {
    with_store(&state, |s| export::export_letter(s, &letter, Path::new(&path)))
}

#[tauri::command(async)]
pub fn export_library_csv(state: State<AppState>, path: String) -> Cmd<()> {
    with_store(&state, |s| export::write_file(Path::new(&path), export::library_csv(s)?.as_bytes()))
}

#[tauri::command(async)]
pub fn search_letters(state: State<AppState>, query: String) -> Cmd<Vec<String>> {
    with_store(&state, |s| library::search(s, &query))
}

#[tauri::command(async)]
pub fn create_backup(state: State<AppState>, dest: String, by: String) -> Cmd<BackupSummary> {
    with_store(&state, |s| backup::create(s, Path::new(&dest), &by))
}

#[derive(serde::Serialize)]
pub struct BackupCheck {
    created_at: String,
    created_by: String,
    files: usize,
}

#[tauri::command(async)]
pub fn verify_backup(dir: String) -> Cmd<BackupCheck> {
    let m = backup::verify(Path::new(&dir)).map_err(|e| e.to_string())?;
    Ok(BackupCheck { created_at: m.created_at, created_by: m.created_by, files: m.files.len() })
}

/// Restores into a new, empty folder and makes it the data folder from the next start.
#[tauri::command(async)]
pub fn restore_backup(dir: String, target: String) -> Cmd<String> {
    let target = Path::new(&target);
    drop(backup::restore(Path::new(&dir), target).map_err(|e| e.to_string())?);
    Store::set_default_root(target).map_err(|e| e.to_string())?;
    Ok(target.display().to_string())
}
