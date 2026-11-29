//! Gemini transcription commands (M3). The working transcription engine until a custom-trained model
//! passes independent evaluation (owner clarification, 2026-11-30): compiled into Scribe Studio and,
//! for now, the production build (`gemini` feature). Phase 5 removes them from production.

use crate::{with_store, AppState, Cmd};
use scribe_core::teacher::{self, Estimate, RunReport, TeacherConfig};
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, State};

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
