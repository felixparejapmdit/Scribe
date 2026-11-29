//! Commands for transcript review, line layouts and manual transcription (both builds).

use crate::{with_store, AppState, Cmd};
use scribe_core::lines::{self, Band, Layout};
use scribe_core::transcript::{self, Transcript, TranscriptRecord};
use tauri::State;

#[derive(serde::Serialize)]
pub struct LetterTranscripts {
    history: Vec<TranscriptRecord>,
    /// Gemini runs, including failures (builds with Gemini).
    #[cfg(feature = "gemini")]
    runs: Vec<scribe_core::teacher::RunSummary>,
}

fn letter_transcripts_of(state: &AppState, letter: &str) -> Cmd<LetterTranscripts> {
    with_store(state, |s| {
        Ok(LetterTranscripts {
            history: transcript::history(s, letter)?,
            #[cfg(feature = "gemini")]
            runs: scribe_core::teacher::runs(s, letter)?,
        })
    })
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
