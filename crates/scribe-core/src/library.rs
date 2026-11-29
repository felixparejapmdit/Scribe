//! Read-only views of the library for the UI.

use crate::edit::{last_undoable, PageRef};
use crate::error::Result;
use crate::render::Crop;
use crate::segment::{PageFeatures, REVIEW_THRESHOLD};
use crate::store::Store;
use rusqlite::OptionalExtension;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize)]
pub struct SourceView {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub pages: i64,
    pub byte_size: i64,
    pub imported_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PageView {
    pub page_id: String,
    pub rotation: u16,
    pub skew: f32,
    pub tilt_profile: Vec<[f32; 2]>,
    pub crop: Option<Crop>,
    pub source_name: String,
    pub page_number: i64,
    pub blank: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct LetterView {
    pub id: String,
    pub origin: String,
    pub split_from: Option<String>,
    pub version: i64,
    pub approved: bool,
    pub confidence: Option<f32>,
    pub needs_attention: bool,
    pub reasons: Vec<String>,
    pub pages: Vec<PageView>,
    /// Latest transcript revision that applies to the current pages, e.g. ("teacher", "raw").
    pub transcript: Option<(String, String)>,
    /// Versions with the same pages as the current one (transcripts of these still apply).
    pub text_versions: Vec<i64>,
    /// No human reference and no cloud draft awaiting review: unverified local drafts do not count.
    pub needs_reference: bool,
    /// Studio: the dataset split the letter has or will get ("test" letters get no AI drafts).
    pub split: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Library {
    pub sources: Vec<SourceView>,
    /// Active letters in source import order, then page order.
    pub letters: Vec<LetterView>,
    /// Kind of the edit that undo would revert.
    pub undo: Option<String>,
}

/// Active letters whose ID, source file name or current transcript text contains `query` (case-insensitive).
pub fn search(store: &Store, query: &str) -> Result<Vec<String>> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let like = format!("%{}%", q.replace('!', "!!").replace('%', "!%").replace('_', "!_"));
    let mut stmt = store.conn.prepare(
        "SELECT l.id FROM letters l JOIN letter_versions v ON v.letter_id = l.id AND v.version = l.current_version
         WHERE l.status = 'active' AND (
           l.id LIKE ?1 ESCAPE '!'
           OR EXISTS (SELECT 1 FROM transcripts t WHERE t.letter_id = l.id AND t.letter_version = l.current_version AND t.body LIKE ?1 ESCAPE '!')
           OR EXISTS (SELECT 1 FROM sources s WHERE s.original_name LIKE ?1 ESCAPE '!' AND instr(v.pages, substr(s.id, 1, 16)) > 0))",
    )?;
    let ids = stmt.query_map([like], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

pub fn library(store: &Store) -> Result<Library> {
    let conn = &store.conn;
    let sources: Vec<SourceView> = conn
        .prepare("SELECT id, original_name, kind, page_count, byte_size, imported_at FROM sources ORDER BY rowid")?
        .query_map([], |r| {
            Ok(SourceView {
                id: r.get(0)?,
                name: r.get(1)?,
                kind: r.get(2)?,
                pages: r.get(3)?,
                byte_size: r.get(4)?,
                imported_at: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;

    // page id -> (sort key, source name, page number, blank)
    let mut pages: HashMap<String, ((i64, i64), String, i64, bool)> = HashMap::new();
    let mut stmt = conn.prepare(
        "SELECT p.id, s.rowid, s.original_name, p.page_index, p.features FROM pages p JOIN sources s ON s.id = p.source_id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?, r.get::<_, String>(4)?))
    })?;
    for row in rows {
        let (id, source_row, name, index, features) = row?;
        let blank = serde_json::from_str::<PageFeatures>(&features)?.blank;
        pages.insert(id, ((source_row, index), name, index + 1, blank));
    }

    let mut stmt = conn.prepare(
        "SELECT l.id, l.origin, l.split_from, l.current_version, l.approved_version, l.confidence, l.reasons, v.pages
         FROM letters l JOIN letter_versions v ON v.letter_id = l.id AND v.version = l.current_version
         WHERE l.status = 'active'",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, Option<i64>>(4)?,
            r.get::<_, Option<f32>>(5)?,
            r.get::<_, String>(6)?,
            r.get::<_, String>(7)?,
        ))
    })?;
    let mut tstmt = conn.prepare(
        "SELECT origin, review_status FROM transcripts WHERE letter_id = ?1
           AND letter_version IN (SELECT value FROM json_each(?2)) ORDER BY id DESC LIMIT 1",
    )?;
    let mut refstmt = conn.prepare(
        "SELECT EXISTS (SELECT 1 FROM transcripts t WHERE t.letter_id = ?1 AND t.letter_version IN (SELECT value FROM json_each(?2))
           AND (t.review_status IN ('verified', 'corrected', 'ambiguous')
             OR (t.origin = 'teacher' AND t.review_status = 'raw' AND NOT EXISTS (SELECT 1 FROM transcripts h WHERE h.parent_id = t.id))))",
    )?;
    let mut letters = Vec::new();
    for row in rows {
        let (id, origin, split_from, version, approved_version, confidence, reasons, refs) = row?;
        let refs: Vec<PageRef> = serde_json::from_str(&refs)?;
        let views = refs
            .into_iter()
            .map(|p| {
                let (_, source_name, page_number, blank) = pages.get(&p.page_id).cloned().unwrap_or_default();
                PageView { page_id: p.page_id, rotation: p.rotation, skew: p.skew, tilt_profile: p.tilt_profile, crop: p.crop, source_name, page_number, blank }
            })
            .collect();
        let approved = approved_version == Some(version);
        let text_versions = crate::transcript::same_pages_versions(conn, &id, version)?;
        let versions_json = serde_json::to_string(&text_versions)?;
        let transcript = tstmt.query_row(rusqlite::params![id, versions_json], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        let has_reference: bool = refstmt.query_row(rusqlite::params![id, versions_json], |r| r.get(0))?;
        #[cfg(feature = "studio")]
        let split = Some(crate::dataset::planned_split(store, &id)?);
        #[cfg(not(feature = "studio"))]
        let split = None;
        letters.push(LetterView {
            transcript,
            text_versions,
            needs_reference: !has_reference,
            split,
            id,
            origin,
            split_from,
            version,
            approved,
            confidence,
            needs_attention: !approved && confidence.is_some_and(|c| c < REVIEW_THRESHOLD),
            reasons: serde_json::from_str(&reasons)?,
            pages: views,
        });
    }
    letters.sort_by_key(|l: &LetterView| l.pages.first().and_then(|p| pages.get(&p.page_id)).map(|v| v.0));

    Ok(Library { sources, letters, undo: last_undoable(store)?.map(|(_, kind)| kind) })
}
