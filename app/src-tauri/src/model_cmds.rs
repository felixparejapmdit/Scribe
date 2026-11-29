//! Commands for the model registry and graduation (M6), local transcription (M7) and the
//! correction-to-retraining loop (M8).

use crate::{with_store, AppState, Cmd};
use scribe_core::models::{self, GraduationConfig, GraduationReport, ModelSummary};
use std::path::Path;
use tauri::State;

#[derive(serde::Serialize)]
pub struct ModelsOverview {
    models: Vec<ModelSummary>,
    active: Option<String>,
    /// ID of the model shipped with Scribe, if installed (runs only in experimental mode).
    builtin: Option<String>,
    config: GraduationConfig,
}

fn overview(state: &AppState) -> Cmd<ModelsOverview> {
    let builtin = models::builtin().map(|p| p.id);
    with_store(state, |s| Ok(ModelsOverview { models: models::list(s)?, active: models::active(s)?, builtin, config: GraduationConfig::load(s)? }))
}

#[tauri::command(async)]
pub fn models_overview(state: State<AppState>) -> Cmd<ModelsOverview> {
    overview(&state)
}

#[tauri::command(async)]
pub fn register_model(state: State<AppState>, dir: String, by: String) -> Cmd<ModelsOverview> {
    with_store(&state, |s| models::register(s, Path::new(&dir), &by).map(|_| ()))?;
    overview(&state)
}

#[tauri::command(async)]
pub fn save_graduation_config(state: State<AppState>, config: GraduationConfig) -> Cmd<ModelsOverview> {
    with_store(&state, |s| config.save(s))?;
    overview(&state)
}

#[tauri::command(async)]
pub fn graduate_model(state: State<AppState>, id: String, by: String) -> Cmd<GraduationReport> {
    with_store(&state, |s| models::graduate(s, &id, &by))
}

#[tauri::command(async)]
pub fn approve_model(state: State<AppState>, id: String, by: String) -> Cmd<ModelsOverview> {
    with_store(&state, |s| models::approve_and_activate(s, &id, &by))?;
    overview(&state)
}

#[tauri::command(async)]
pub fn reject_model(state: State<AppState>, id: String, by: String, note: String) -> Cmd<ModelsOverview> {
    with_store(&state, |s| models::reject(s, &id, &by, &note))?;
    overview(&state)
}

#[tauri::command(async)]
pub fn rollback_model(state: State<AppState>, by: String) -> Cmd<ModelsOverview> {
    with_store(&state, |s| models::rollback(s, &by).map(|_| ()))?;
    overview(&state)
}

// ---- M7: local transcription ----

use scribe_core::infer::{self, InferenceReport};
use scribe_core::storage::{self, Usage};
use scribe_core::training::{self, TrainOptions, TrainingRun};
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, Manager};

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

// ---- M8: controlled retraining ----

#[tauri::command(async)]
pub fn training_runs(state: State<AppState>) -> Cmd<Vec<TrainingRun>> {
    with_store(&state, |s| training::list(s))
}

/// Starts a separate training process; a background thread records how it ends.
#[tauri::command(async)]
pub fn start_training(app: AppHandle, state: State<AppState>, snapshot: i64, options: TrainOptions, by: String) -> Cmd<Vec<TrainingRun>> {
    let (id, child) = with_store(&state, |s| training::start(s, snapshot, &options, &by))?;
    *state.training.lock().map_err(|_| "training lock poisoned")? = Some((id, child));
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let state = app.state::<AppState>();
        let Ok(mut slot) = state.training.lock() else { return };
        let Some((run, child)) = slot.as_mut() else { return };
        if let Ok(Some(status)) = child.try_wait() {
            let run = *run;
            *slot = None;
            drop(slot);
            let _ = with_store(&state, |s| training::finish(s, run, status.code(), false));
            let _ = app.emit("training-finished", run);
            return;
        }
    });
    with_store(&state, |s| training::list(s))
}

#[tauri::command(async)]
pub fn cancel_training(state: State<AppState>) -> Cmd<Vec<TrainingRun>> {
    if let Some((run, mut child)) = state.training.lock().map_err(|_| "training lock poisoned")?.take() {
        let _ = child.kill();
        let _ = child.wait();
        with_store(&state, |s| training::finish(s, run, None, true))?;
    }
    with_store(&state, |s| training::list(s))
}

#[tauri::command(async)]
pub fn export_training_run(state: State<AppState>, run: i64, by: String) -> Cmd<ModelsOverview> {
    with_store(&state, |s| training::export_and_register(s, run, &by).map(|_| ()))?;
    overview(&state)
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

/// Held-out test letters with verified references (what a candidate must transcribe before graduation).
#[tauri::command(async)]
pub fn test_letter_ids(state: State<AppState>) -> Cmd<Vec<String>> {
    with_store(&state, |s| Ok(models::test_letters(s)?.into_iter().map(|t| t.id).collect()))
}

// ---- M9: export, search, backup and restore ----

use scribe_core::backup::{self, BackupSummary};
use scribe_core::{export, library, Store};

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
