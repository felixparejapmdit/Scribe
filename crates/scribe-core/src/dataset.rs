//! Dataset management: letter metadata, grouped train/validation/test splits and immutable
//! snapshots of human-verified line images with their transcriptions.
//!
//! Rules (docs/DATASET.md):
//! - Only human-verified or human-corrected transcripts are targets; raw machine output never is.
//! - Splits are assigned per writer group (or per letter when the writer is unknown) and never change.
//! - Test samples are written to their own manifest; training code never reads it.
//! - Lines containing [illegible] are excluded rather than trained as text.
//! - A page enters only with a reviewer-saved line layout whose line count matches the transcript.

use crate::error::{request, Error, Result};
use crate::lines::{self, LINE_WIDTH};
use crate::store::Store;
use crate::transcript::{Transcript, ILLEGIBLE};
use image::ImageFormat;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::io::Cursor;

pub const SCHEMA: &str = "scribe-dataset/1";

/// The unit that is never divided between splits: the writer group if known, else the letter.
pub fn group_of(store: &Store, letter: &str) -> Result<String> {
    let group: Option<Option<String>> = store
        .conn
        .query_row("SELECT writer_group FROM letter_meta WHERE letter_id = ?1", [letter], |r| r.get(0))
        .optional()?;
    Ok(group.flatten().filter(|g| !g.trim().is_empty()).map(|g| format!("writer:{g}")).unwrap_or_else(|| format!("letter:{letter}")))
}

pub fn split_of_letter(store: &Store, letter: &str) -> Result<Option<String>> {
    let group = group_of(store, letter)?;
    Ok(store.conn.query_row("SELECT split FROM splits WHERE group_key = ?1", [group], |r| r.get(0)).optional()?)
}

/// Deterministic 80/10/10 rule from the group key.
fn bucket(group: &str) -> &'static str {
    let digest = Sha256::digest(group.as_bytes());
    let n = u64::from_be_bytes(digest[..8].try_into().expect("8 bytes")) % 100;
    if n < 80 {
        "train"
    } else if n < 90 {
        "val"
    } else {
        "test"
    }
}

/// The group's split, made permanent on first use.
fn assign_split(store: &Store, group: &str) -> Result<String> {
    if let Some(s) = store.conn.query_row("SELECT split FROM splits WHERE group_key = ?1", [group], |r| r.get(0)).optional()? {
        return Ok(s);
    }
    let split = bucket(group);
    store.conn.execute("INSERT INTO splits (group_key, split) VALUES (?1, ?2)", [group, split])?;
    Ok(split.into())
}

/// The letter's split, or the one it will get. The rule is deterministic, so test letters are
/// known before any machine draft exists and can be kept away from AI (blind references).
pub fn planned_split(store: &Store, letter: &str) -> Result<String> {
    let group = group_of(store, letter)?;
    Ok(split_of_letter(store, letter)?.unwrap_or_else(|| bucket(&group).into()))
}

/// Makes the letter's split permanent now. Called before a letter's first cloud draft, so a later
/// writer-group change cannot move AI-drafted handwriting into the test set.
pub fn reserve_split(store: &Store, letter: &str) -> Result<String> {
    assign_split(store, &group_of(store, letter)?)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LetterMeta {
    pub writer_group: Option<String>,
    /// Free labels for per-category evaluation, e.g. {"style": "cursive", "language": "mixed"}.
    pub categories: BTreeMap<String, String>,
    pub training_allowed: bool,
    pub split: Option<String>,
}

pub fn meta(store: &Store, letter: &str) -> Result<LetterMeta> {
    let row: Option<(Option<String>, String, bool)> = store
        .conn
        .query_row("SELECT writer_group, categories, training_allowed FROM letter_meta WHERE letter_id = ?1", [letter], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    let mut m = match row {
        Some((writer_group, categories, training_allowed)) => {
            LetterMeta { writer_group, categories: serde_json::from_str(&categories)?, training_allowed, split: None }
        }
        None => LetterMeta::default(),
    };
    m.split = split_of_letter(store, letter)?;
    Ok(m)
}

/// Updates metadata. The writer group cannot change once the letter's group has a split,
/// because that could move its handwriting across the train/test boundary.
pub fn set_meta(store: &Store, letter: &str, m: &LetterMeta, by: &str) -> Result<LetterMeta> {
    let current = meta(store, letter)?;
    let norm = |g: &Option<String>| g.as_ref().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    if norm(&current.writer_group) != norm(&m.writer_group) && current.split.is_some() {
        return Err(request("the writer group is fixed after the letter has been assigned to a dataset split"));
    }
    store.conn.execute(
        "INSERT INTO letter_meta (letter_id, writer_group, categories, training_allowed, updated_by, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, strftime('%Y-%m-%dT%H:%M:%fZ','now'))
         ON CONFLICT(letter_id) DO UPDATE SET writer_group = excluded.writer_group, categories = excluded.categories,
           training_allowed = excluded.training_allowed, updated_by = excluded.updated_by, updated_at = excluded.updated_at",
        params![letter, norm(&m.writer_group), serde_json::to_string(&m.categories)?, m.training_allowed, by],
    )?;
    meta(store, letter)
}

/// A test reference must be typed blind: the latest human revision descends from a manual
/// transcript (not from a review of a machine draft), and no machine draft of the letter existed
/// before that manual transcript. Gemini stays available for every letter (owner clarification,
/// 2026-11-30), so a letter drafted by AI first simply leaves the test set.
pub fn has_blind_reference(store: &Store, letter: &str, version: i64) -> Result<bool> {
    let latest: Option<i64> = store
        .conn
        .query_row(
            "SELECT id FROM transcripts WHERE letter_id = ?1 AND origin = 'human'
               AND letter_version IN (SELECT value FROM json_each(?2)) ORDER BY id DESC LIMIT 1",
            params![letter, crate::transcript::same_pages_json(&store.conn, letter, version)?],
            |r| r.get(0),
        )
        .optional()?;
    let Some(latest) = latest else { return Ok(false) };
    let (root, origin): (i64, String) = store.conn.query_row(
        "WITH RECURSIVE chain(id, parent_id, origin) AS (
             SELECT id, parent_id, origin FROM transcripts WHERE id = ?1
             UNION ALL SELECT t.id, t.parent_id, t.origin FROM transcripts t JOIN chain c ON t.id = c.parent_id)
         SELECT id, origin FROM chain WHERE parent_id IS NULL",
        [latest],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let drafted_before: bool = store.conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM transcripts WHERE letter_id = ?1 AND origin IN ('teacher', 'student') AND id < ?2)",
        params![letter, root],
        |r| r.get(0),
    )?;
    Ok(origin == "human" && !drafted_before)
}

/// Latest human verdict for the letter's current version.
pub(crate) fn human_reference(store: &Store, letter: &str, version: i64) -> Result<Option<(String, Transcript)>> {
    let row: Option<(String, String)> = store
        .conn
        .query_row(
            "SELECT review_status, body FROM transcripts WHERE letter_id = ?1 AND origin = 'human'
               AND letter_version IN (SELECT value FROM json_each(?2))
             ORDER BY id DESC LIMIT 1",
            params![letter, crate::transcript::same_pages_json(&store.conn, letter, version)?],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    row.map(|(s, b)| Ok((s, serde_json::from_str(&b)?))).transpose()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Exclusion {
    pub letter_id: String,
    pub page_id: Option<String>,
    pub line: Option<usize>,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotSummary {
    pub version: i64,
    pub dir: String,
    pub manifest_sha256: String,
    pub letters: BTreeMap<String, usize>,
    pub samples: BTreeMap<String, usize>,
    pub duplicates_skipped: usize,
    pub excluded: Vec<Exclusion>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DatasetStatus {
    pub letters: usize,
    pub approved: usize,
    pub no_transcript: usize,
    pub machine_draft_only: usize,
    pub human_verified: usize,
    pub rejected_or_ambiguous: usize,
    pub training_allowed: usize,
    pub splits: BTreeMap<String, usize>,
    pub snapshots: Vec<SnapshotSummary>,
}

pub fn status(store: &Store) -> Result<DatasetStatus> {
    let mut st = DatasetStatus {
        letters: 0,
        approved: 0,
        no_transcript: 0,
        machine_draft_only: 0,
        human_verified: 0,
        rejected_or_ambiguous: 0,
        training_allowed: 0,
        splits: BTreeMap::new(),
        snapshots: Vec::new(),
    };
    let mut stmt = store.conn.prepare("SELECT id, current_version, approved_version FROM letters WHERE status = 'active'")?;
    let rows: Vec<(String, i64, Option<i64>)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
    for (id, version, approved) in rows {
        st.letters += 1;
        st.approved += usize::from(approved == Some(version));
        let any: bool = store.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM transcripts WHERE letter_id = ?1 AND letter_version IN (SELECT value FROM json_each(?2)))",
            params![id, crate::transcript::same_pages_json(&store.conn, &id, version)?],
            |r| r.get(0),
        )?;
        match human_reference(store, &id, version)? {
            Some((s, _)) if s == "verified" || s == "corrected" => st.human_verified += 1,
            Some(_) => st.rejected_or_ambiguous += 1,
            None if any => st.machine_draft_only += 1,
            None => st.no_transcript += 1,
        }
        let m = meta(store, &id)?;
        st.training_allowed += usize::from(m.training_allowed);
        if let Some(s) = m.split {
            *st.splits.entry(s).or_default() += 1;
        }
    }
    let mut stmt = store.conn.prepare("SELECT summary FROM dataset_snapshots ORDER BY version")?;
    for s in stmt.query_map([], |r| r.get::<_, String>(0))? {
        st.snapshots.push(serde_json::from_str(&s?)?);
    }
    Ok(st)
}

/// Writes a new immutable snapshot under `datasets/v####/`:
/// `train.jsonl`, `val.jsonl`, `test.jsonl`, `crops/*.png` and `manifest.json`.
pub fn create_snapshot(store: &Store, by: &str) -> Result<SnapshotSummary> {
    if by.trim().is_empty() {
        return Err(request("the person creating the snapshot is required"));
    }
    let version: i64 = store.conn.query_row("SELECT COALESCE(MAX(version), 0) + 1 FROM dataset_snapshots", [], |r| r.get(0))?;
    let name = format!("v{version:04}");
    let root = store.root().join("datasets");
    let dir = root.join(&name);
    let tmp = root.join(format!(".{name}.partial"));
    if dir.exists() {
        return Err(Error::Integrity(format!("{} already exists; snapshots are never overwritten", dir.display())));
    }
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("crops"))?;

    let mut excluded = Vec::new();
    let mut rows: BTreeMap<String, Vec<serde_json::Value>> = ["train", "val", "test"].iter().map(|s| (s.to_string(), Vec::new())).collect();
    let mut letters_in: BTreeMap<String, usize> = BTreeMap::new();
    let mut seen_crops = HashSet::new();
    let mut duplicates = 0;
    let exclude = |excluded: &mut Vec<Exclusion>, letter: &str, page: Option<&str>, line: Option<usize>, reason: &str| {
        excluded.push(Exclusion { letter_id: letter.into(), page_id: page.map(Into::into), line, reason: reason.into() })
    };

    let mut stmt = store.conn.prepare("SELECT id, current_version, approved_version FROM letters WHERE status = 'active' ORDER BY id")?;
    let letters: Vec<(String, i64, Option<i64>)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
    let tx = store.conn.unchecked_transaction()?;
    for (letter, version, approved) in letters {
        let Some((verdict, reference)) = human_reference(store, &letter, version)? else { continue };
        if verdict != "verified" && verdict != "corrected" {
            exclude(&mut excluded, &letter, None, None, &format!("latest review is {verdict}"));
            continue;
        }
        if approved != Some(version) {
            exclude(&mut excluded, &letter, None, None, "letter boundaries are not approved");
            continue;
        }
        let m = meta(store, &letter)?;
        let group = group_of(store, &letter)?;
        let split = assign_split(store, &group)?;
        if split == "test" && !has_blind_reference(store, &letter, version)? {
            exclude(&mut excluded, &letter, None, None, "test letter without a blind reference: a machine draft existed before it was typed, or it was corrected from one");
            continue;
        }
        if split != "test" && !m.training_allowed {
            exclude(&mut excluded, &letter, None, None, "no training permission");
            continue;
        }
        let before = rows[&split].len();
        for page in &reference.pages {
            let Some(layout) = lines::saved_layout(store, &letter, version, &page.page_id)? else {
                if !page.lines.is_empty() {
                    exclude(&mut excluded, &letter, Some(&page.page_id), None, "line layout not saved by a reviewer");
                }
                continue;
            };
            if layout.bands.len() != page.lines.len() {
                exclude(
                    &mut excluded,
                    &letter,
                    Some(&page.page_id),
                    None,
                    &format!("{} line bands but {} transcript lines", layout.bands.len(), page.lines.len()),
                );
                continue;
            }
            let (_, page_ref, img) = lines::page_in_letter(store, &letter, &page.page_id)?;
            for (i, (band, line)) in layout.bands.iter().zip(&page.lines).enumerate() {
                if line.text.trim().is_empty() || line.text.contains(ILLEGIBLE) {
                    exclude(&mut excluded, &letter, Some(&page.page_id), Some(i + 1), "empty or contains [illegible]");
                    continue;
                }
                let mut png = Vec::new();
                lines::crop_band(&img, *band).write_to(&mut Cursor::new(&mut png), ImageFormat::Png)?;
                let sha: String = Sha256::digest(&png).iter().map(|b| format!("{b:02x}")).collect();
                // A duplicate is the same image with the same text; the image file itself is shared.
                if !seen_crops.insert((sha.clone(), line.text.clone())) {
                    duplicates += 1;
                    continue;
                }
                let file = format!("crops/{}.png", &sha[..24]);
                if !tmp.join(&file).exists() {
                    std::fs::write(tmp.join(&file), &png)?;
                }
                rows.get_mut(&split).expect("split").push(json!({
                    "id": format!("{letter}/{}/{}", page.page_id, i + 1),
                    "image": file,
                    "image_sha256": sha,
                    "text": line.text,
                    "uncertain": line.uncertain,
                    "review": verdict,
                    "letter_id": letter,
                    "letter_version": version,
                    "page_id": page.page_id,
                    "line": i + 1,
                    "band": band,
                    "transform": { "rotation": page_ref.rotation, "crop": page_ref.crop, "render_width": LINE_WIDTH },
                    "group": group,
                    "categories": m.categories,
                    "split": split,
                }));
            }
        }
        if rows[&split].len() > before {
            *letters_in.entry(split).or_default() += 1;
        }
    }

    let mut hasher = Sha256::new();
    let mut samples = BTreeMap::new();
    for (split, items) in &rows {
        let body: String = items.iter().map(|r| format!("{r}\n")).collect();
        hasher.update(split.as_bytes());
        hasher.update(body.as_bytes());
        std::fs::write(tmp.join(format!("{split}.jsonl")), body)?;
        samples.insert(split.clone(), items.len());
    }
    let manifest_sha256: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    let summary = SnapshotSummary {
        version,
        dir: dir.display().to_string(),
        manifest_sha256,
        letters: letters_in,
        samples,
        duplicates_skipped: duplicates,
        excluded,
        created_at: store.now()?,
    };
    let manifest = json!({
        "schema": SCHEMA,
        "scribe_version": env!("CARGO_PKG_VERSION"),
        "pdfium": "chromium/8125",
        "created_by": by,
        "summary": summary,
        "rules": "human-verified/corrected targets only; grouped permanent splits; [illegible] lines excluded; test.jsonl is evaluation-only",
    });
    std::fs::write(tmp.join("manifest.json"), serde_json::to_string_pretty(&manifest)?)?;
    std::fs::rename(&tmp, &dir)?;
    tx.execute(
        "INSERT INTO dataset_snapshots (version, dir, manifest_sha256, summary, created_by) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![version, summary.dir, summary.manifest_sha256, serde_json::to_string(&summary)?, by],
    )?;
    tx.commit()?;
    Ok(summary)
}
