//! Scribe Studio commands (directive Amendment 1, M12): Gemini teacher (M3), Antigravity exchange
//! (M11), dataset management (M4), model registry and graduation (M6) and training (M8).
//! Compiled only with the `studio` feature; the production build has none of them.

use crate::{with_store, AppState, Cmd};
use scribe_core::dataset::{self, DatasetStatus, LetterMeta};
use scribe_core::exchange::{self, ExportSummary, ImportReport};
use scribe_core::models::{self, GraduationConfig, GraduationReport, ModelSummary};
use scribe_core::teacher::{self, Estimate, RunReport, TeacherConfig};
use scribe_core::training::{self, TrainOptions, TrainingRun};
use std::path::Path;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, Manager, State};

// ---- M3: Gemini teacher ----

#[derive(serde::Serialize)]
pub struct TeacherSettings {
    enabled: bool,
    config: TeacherConfig,
    endpoint: String,
    key_source: Option<&'static str>,
}

fn settings(state: &AppState) -> Cmd<TeacherSettings> {
    with_store(state, |s| {
        let config = TeacherConfig::load(s)?;
        Ok(TeacherSettings { enabled: teacher::enabled(s)?, endpoint: config.endpoint(), config, key_source: teacher::key_source() })
    })
}

#[tauri::command(async)]
pub fn teacher_settings(state: State<AppState>) -> Cmd<TeacherSettings> {
    settings(&state)
}

#[tauri::command(async)]
pub fn save_teacher_settings(state: State<AppState>, enabled: bool, config: TeacherConfig) -> Cmd<TeacherSettings> {
    with_store(&state, |s| {
        config.save(s)?;
        teacher::set_enabled(s, enabled)
    })?;
    settings(&state)
}

/// Stores the key in Windows Credential Manager; an empty key removes it. The key never reaches the database.
#[tauri::command(async)]
pub fn save_api_key(state: State<AppState>, key: String) -> Cmd<TeacherSettings> {
    teacher::save_api_key(key.trim()).map_err(|e| e.to_string())?;
    settings(&state)
}

#[tauri::command(async)]
pub fn teacher_estimate(state: State<AppState>, letters: Vec<String>, include_test: bool) -> Cmd<Estimate> {
    with_store(&state, |s| teacher::estimate(s, &letters, include_test))
}

#[derive(Clone, serde::Serialize)]
struct TeacherProgress {
    done: usize,
    total: usize,
    current: String,
}

/// Records the authorization, then sends. Requires the user's explicit confirmation in the UI.
#[tauri::command(async)]
pub fn teacher_run(
    app: AppHandle,
    state: State<AppState>,
    letters: Vec<String>,
    purpose: String,
    granted_by: String,
    include_test: bool,
) -> Cmd<RunReport> {
    let key = teacher::api_key().ok_or("no Gemini API key: add one in Settings")?;
    let auth = with_store(&state, |s| teacher::authorize(s, &letters, &purpose, &granted_by, include_test))?;
    state.cancel_teacher.store(false, Ordering::SeqCst);
    let progress = |done: usize, total: usize, current: &str| {
        let _ = app.emit("teacher-progress", TeacherProgress { done, total, current: current.to_owned() });
    };
    teacher::run_batch(&state.store, auth, &key, &progress, &state.cancel_teacher).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn cancel_teacher(state: State<AppState>) {
    state.cancel_teacher.store(true, Ordering::SeqCst);
}

/// One line of plain text to the configured model (no letter content), to confirm the key,
/// model ID and service availability before any letter is sent.
#[tauri::command(async)]
pub fn check_teacher_connection(config: TeacherConfig) -> Cmd<String> {
    let key = teacher::api_key().ok_or("no Gemini API key is stored: add one below")?;
    teacher::check_connection(&config, &key).map_err(|e| e.to_string())
}

// ---- M11: Antigravity Desktop exchange ----

/// Records the authorization and writes the exchange folder. Requires the user's explicit confirmation in the UI.
#[tauri::command(async)]
pub fn exchange_export(state: State<AppState>, letters: Vec<String>, purpose: String, granted_by: String, include_test: bool) -> Cmd<ExportSummary> {
    with_store(&state, |s| exchange::export_batch(s, &letters, &purpose, &granted_by, include_test))
}

#[tauri::command(async)]
pub fn exchange_import(state: State<AppState>, dir: String) -> Cmd<ImportReport> {
    with_store(&state, |s| exchange::import_results(s, Path::new(&dir)))
}

// ---- M4: dataset management ----

#[tauri::command(async)]
pub fn letter_meta(state: State<AppState>, letter: String) -> Cmd<LetterMeta> {
    with_store(&state, |s| dataset::meta(s, &letter))
}

#[tauri::command(async)]
pub fn save_letter_meta(state: State<AppState>, letter: String, meta: LetterMeta, by: String) -> Cmd<LetterMeta> {
    with_store(&state, |s| dataset::set_meta(s, &letter, &meta, &by))
}

#[tauri::command(async)]
pub fn dataset_status(state: State<AppState>) -> Cmd<DatasetStatus> {
    with_store(&state, |s| dataset::status(s))
}

#[tauri::command(async)]
pub fn create_snapshot(state: State<AppState>, by: String) -> Cmd<DatasetStatus> {
    with_store(&state, |s| {
        dataset::create_snapshot(s, &by)?;
        dataset::status(s)
    })
}

// ---- M6: model registry and graduation ----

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

/// Held-out test letters with verified references (what a candidate must transcribe before graduation).
#[tauri::command(async)]
pub fn test_letter_ids(state: State<AppState>) -> Cmd<Vec<String>> {
    with_store(&state, |s| Ok(models::test_letters(s)?.into_iter().map(|t| t.id).collect()))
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
