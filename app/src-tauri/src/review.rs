//! Commands for the Gemini teacher (M3) and transcript review.

use crate::{with_store, AppState, Cmd};
use scribe_core::teacher::{self, Estimate, RunReport, RunSummary, TeacherConfig};
use scribe_core::transcript::{self, Transcript, TranscriptRecord};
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

#[derive(serde::Serialize)]
pub struct LetterTranscripts {
    history: Vec<TranscriptRecord>,
    runs: Vec<RunSummary>,
}

fn letter_transcripts_of(state: &AppState, letter: &str) -> Cmd<LetterTranscripts> {
    with_store(state, |s| Ok(LetterTranscripts { history: transcript::history(s, letter)?, runs: teacher::runs(s, letter)? }))
}

#[tauri::command(async)]
pub fn letter_transcripts(state: State<AppState>, letter: String) -> Cmd<LetterTranscripts> {
    letter_transcripts_of(&state, &letter)
}

#[tauri::command(async)]
pub fn review_transcript(
    state: State<AppState>,
    letter: String,
    parent: i64,
    transcript: Transcript,
    status: String,
    reviewer: String,
    note: Option<String>,
) -> Cmd<LetterTranscripts> {
    with_store(&state, |s| transcript::review(s, parent, &transcript, &status, &reviewer, note.as_deref()))?;
    letter_transcripts_of(&state, &letter)
}

// ---- M4: dataset management and human verification ----

use scribe_core::dataset::{self, DatasetStatus, LetterMeta};
use scribe_core::lines::{self, Band, Layout};

#[tauri::command(async)]
pub fn letter_meta(state: State<AppState>, letter: String) -> Cmd<LetterMeta> {
    with_store(&state, |s| dataset::meta(s, &letter))
}

#[tauri::command(async)]
pub fn save_letter_meta(state: State<AppState>, letter: String, meta: LetterMeta, by: String) -> Cmd<LetterMeta> {
    with_store(&state, |s| dataset::set_meta(s, &letter, &meta, &by))
}

#[tauri::command(async)]
pub fn line_layout(state: State<AppState>, letter: String, page: String) -> Cmd<Layout> {
    with_store(&state, |s| lines::layout(s, &letter, &page))
}

/// Fresh detection, ignoring any saved layout (the reviewer still has to save it).
#[tauri::command(async)]
pub fn detect_lines(state: State<AppState>, letter: String, page: String) -> Cmd<Vec<Band>> {
    with_store(&state, |s| lines::redetect(s, &letter, &page))
}

#[tauri::command(async)]
pub fn save_line_layout(state: State<AppState>, letter: String, page: String, bands: Vec<Band>, by: String) -> Cmd<Layout> {
    with_store(&state, |s| {
        lines::save_layout(s, &letter, &page, &bands, &by)?;
        lines::layout(s, &letter, &page)
    })
}

#[tauri::command(async)]
pub fn manual_transcript(state: State<AppState>, letter: String, transcript: Transcript, reviewer: String) -> Cmd<LetterTranscripts> {
    with_store(&state, |s| transcript::manual(s, &letter, &transcript, &reviewer))?;
    letter_transcripts_of(&state, &letter)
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

/// One line of plain text to the configured model (no letter content), to confirm the key,
/// model ID and service availability before any letter is sent.
#[tauri::command(async)]
pub fn check_teacher_connection(config: TeacherConfig) -> Cmd<String> {
    let key = teacher::api_key().ok_or("no Gemini API key is stored: add one below")?;
    teacher::check_connection(&config, &key).map_err(|e| e.to_string())
}
