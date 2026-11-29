//! Transcript revisions. Teacher, student and human versions are separate, append-only records;
//! a human review creates a child revision and never overwrites its parent.

use crate::error::{request, Error, Result};
use crate::store::Store;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

/// Versions of a letter with the same pages in the same order as `version`. Rotation, crop and
/// straightening change geometry but not the text, so a transcript made for any of these versions
/// still applies. (Line layouts stay per version because they depend on geometry.)
pub fn same_pages_versions(conn: &Connection, letter: &str, version: i64) -> Result<Vec<i64>> {
    let mut stmt = conn.prepare("SELECT version, pages FROM letter_versions WHERE letter_id = ?1")?;
    let rows: Vec<(i64, String)> = stmt.query_map([letter], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let ids = |json: &str| -> Result<Vec<String>> {
        Ok(serde_json::from_str::<Vec<crate::edit::PageRef>>(json)?.into_iter().map(|p| p.page_id).collect())
    };
    let target = match rows.iter().find(|(v, _)| *v == version) {
        Some((_, p)) => ids(p)?,
        None => return Ok(vec![version]),
    };
    let mut out = Vec::new();
    for (v, p) in &rows {
        if ids(p)? == target {
            out.push(*v);
        }
    }
    Ok(out)
}

/// The same list as JSON, for `letter_version IN (SELECT value FROM json_each(?))`.
#[cfg(feature = "gemini")]
pub(crate) fn same_pages_json(conn: &Connection, letter: &str, version: i64) -> Result<String> {
    Ok(serde_json::to_string(&same_pages_versions(conn, letter, version)?)?)
}

/// Written in place of text that cannot be read. Never used as a training target.
pub const ILLEGIBLE: &str = "[illegible]";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub text: String,
    /// Words the transcriber was unsure of (as they appear in `text`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uncertain: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageText {
    pub page_id: String,
    pub lines: Vec<Line>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    pub pages: Vec<PageText>,
}

impl Transcript {
    /// Text only, for comparison: pages joined by a blank line, lines by newlines.
    pub fn plain_text(&self) -> String {
        self.pages
            .iter()
            .map(|p| p.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n"))
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    fn same_text(&self, other: &Transcript) -> bool {
        self.pages.len() == other.pages.len()
            && self.pages.iter().zip(&other.pages).all(|(a, b)| {
                a.page_id == b.page_id
                    && a.lines.len() == b.lines.len()
                    && a.lines.iter().zip(&b.lines).all(|(x, y)| x.text == y.text)
            })
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TranscriptRecord {
    pub id: i64,
    pub letter_id: String,
    pub letter_version: i64,
    pub origin: String,
    pub teacher_run_id: Option<i64>,
    pub model_id: Option<String>,
    pub parent_id: Option<i64>,
    pub transcript: Transcript,
    pub review_status: String,
    pub reviewer: Option<String>,
    pub note: Option<String>,
    pub created_at: String,
}

pub struct NewTranscript<'a> {
    pub letter_id: &'a str,
    pub letter_version: i64,
    pub origin: &'a str,
    pub teacher_run_id: Option<i64>,
    pub model_id: Option<&'a str>,
    pub parent_id: Option<i64>,
    pub transcript: &'a Transcript,
    pub review_status: &'a str,
    pub reviewer: Option<&'a str>,
    pub note: Option<&'a str>,
}

pub(crate) fn insert(conn: &Connection, t: &NewTranscript) -> Result<i64> {
    conn.execute(
        "INSERT INTO transcripts (letter_id, letter_version, origin, teacher_run_id, model_id, parent_id, body, review_status, reviewer, note)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            t.letter_id,
            t.letter_version,
            t.origin,
            t.teacher_run_id,
            t.model_id,
            t.parent_id,
            serde_json::to_string(t.transcript)?,
            t.review_status,
            t.reviewer,
            t.note
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

const COLUMNS: &str =
    "id, letter_id, letter_version, origin, teacher_run_id, model_id, parent_id, body, review_status, reviewer, note, created_at";

fn from_row(r: &rusqlite::Row) -> rusqlite::Result<(TranscriptRecord, String)> {
    Ok((
        TranscriptRecord {
            id: r.get(0)?,
            letter_id: r.get(1)?,
            letter_version: r.get(2)?,
            origin: r.get(3)?,
            teacher_run_id: r.get(4)?,
            model_id: r.get(5)?,
            parent_id: r.get(6)?,
            transcript: Transcript { pages: Vec::new() },
            review_status: r.get(8)?,
            reviewer: r.get(9)?,
            note: r.get(10)?,
            created_at: r.get(11)?,
        },
        r.get(7)?,
    ))
}

fn finish((mut rec, body): (TranscriptRecord, String)) -> Result<TranscriptRecord> {
    rec.transcript = serde_json::from_str(&body)?;
    Ok(rec)
}

pub fn get(conn: &Connection, id: i64) -> Result<TranscriptRecord> {
    let row = conn
        .query_row(&format!("SELECT {COLUMNS} FROM transcripts WHERE id = ?1"), [id], from_row)
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("transcript {id}")))?;
    finish(row)
}

/// All revisions of a letter, oldest first.
pub fn history(store: &Store, letter_id: &str) -> Result<Vec<TranscriptRecord>> {
    let mut stmt = store.conn.prepare(&format!("SELECT {COLUMNS} FROM transcripts WHERE letter_id = ?1 ORDER BY id"))?;
    let rows = stmt.query_map([letter_id], from_row)?;
    rows.map(|r| finish(r?)).collect()
}

/// A transcript typed by a person from the handwriting (no machine draft). Used for the local-only
/// route and for blind test references that must not be anchored on Gemini's reading.
pub fn manual(store: &Store, letter: &str, transcript: &Transcript, reviewer: &str) -> Result<i64> {
    let (version, pages): (i64, String) = store
        .conn
        .query_row(
            "SELECT l.current_version, v.pages FROM letters l
             JOIN letter_versions v ON v.letter_id = l.id AND v.version = l.current_version
             WHERE l.id = ?1 AND l.status = 'active'",
            [letter],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| request("the letter is no longer active"))?;
    let pages: Vec<crate::edit::PageRef> = serde_json::from_str(&pages)?;
    if transcript.pages.iter().map(|p| &p.page_id).ne(pages.iter().map(|p| &p.page_id)) {
        return Err(request("the transcript must cover the letter's pages in order"));
    }
    if reviewer.trim().is_empty() {
        return Err(request("a reviewer name is required"));
    }
    insert(
        &store.conn,
        &NewTranscript {
            letter_id: letter,
            letter_version: version,
            origin: "human",
            teacher_run_id: None,
            model_id: None,
            parent_id: None,
            transcript,
            review_status: "verified",
            reviewer: Some(reviewer),
            note: Some("typed manually"),
        },
    )
}

/// Records a human review of revision `parent_id`.
/// `verified` = text unchanged; `corrected` = text changed; `rejected` / `ambiguous` = unusable.
pub fn review(
    store: &Store,
    parent_id: i64,
    transcript: &Transcript,
    status: &str,
    reviewer: &str,
    note: Option<&str>,
) -> Result<i64> {
    let parent = get(&store.conn, parent_id)?;
    let current: i64 = store
        .conn
        .query_row("SELECT current_version FROM letters WHERE id = ?1 AND status = 'active'", [&parent.letter_id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| request("the letter is no longer active"))?;
    if !same_pages_versions(&store.conn, &parent.letter_id, current)?.contains(&parent.letter_version) {
        return Err(request("the letter's pages changed after this transcript was made; transcribe the current version"));
    }
    if transcript.pages.iter().map(|p| &p.page_id).ne(parent.transcript.pages.iter().map(|p| &p.page_id)) {
        return Err(request("a review must keep the same pages in the same order"));
    }
    let unchanged = transcript.same_text(&parent.transcript);
    match status {
        "verified" if !unchanged => return Err(request("text was changed: save it as corrected, not verified")),
        "corrected" if unchanged => return Err(request("text is unchanged: mark it verified instead")),
        "verified" | "corrected" | "rejected" | "ambiguous" => {}
        _ => return Err(request(format!("unknown review status {status}"))),
    }
    if reviewer.trim().is_empty() {
        return Err(request("a reviewer name is required"));
    }
    insert(
        &store.conn,
        &NewTranscript {
            letter_id: &parent.letter_id,
            letter_version: current,
            origin: "human",
            teacher_run_id: parent.teacher_run_id,
            model_id: parent.model_id.as_deref(),
            parent_id: Some(parent_id),
            transcript,
            review_status: status,
            reviewer: Some(reviewer),
            note,
        },
    )
}
