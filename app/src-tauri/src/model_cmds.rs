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
    config: GraduationConfig,
}

fn overview(state: &AppState) -> Cmd<ModelsOverview> {
    with_store(state, |s| Ok(ModelsOverview { models: models::list(s)?, active: models::active(s)?, config: GraduationConfig::load(s)? }))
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
