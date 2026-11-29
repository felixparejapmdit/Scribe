//! Antigravity Desktop dataset exchange (directive Amendment 1, M11; Studio only).
//!
//! Scribe never calls Antigravity. After a recorded authorization, Studio writes an exchange folder
//! for approved letters (page images, line crops, `manifest.json`, `INSTRUCTIONS.md`). The owner runs
//! Antigravity Desktop on that folder, which writes `transcripts.json` back, and Studio imports it as
//! raw teacher drafts. The authorization, not the folder contents, decides what is accepted, and a
//! draft is never a training target until a human verifies it.

use crate::edit::PageRef;
use crate::error::{request, Error, Result};
use crate::store::Store;
use crate::teacher::{self, Blocked, ModelPage};
use crate::transcript::{self, NewTranscript, Transcript};
use crate::{lines, render, storage};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

pub const PROVIDER: &str = "antigravity";
pub const FORMAT: &str = "scribe-exchange/1";
pub const RESULT_FORMAT: &str = "scribe-exchange-result/1";
pub const RESULT_FILE: &str = "transcripts.json";
const PROMPT_VERSION: &str = "exchange-tagalog-verbatim-v1";
const MAX_RESULT_BYTES: u64 = 64 << 20;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Exchange folder name for an authorization.
pub fn batch_name(authorization: i64) -> String {
    format!("ag-{authorization:04}")
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportSummary {
    pub batch: String,
    pub dir: String,
    pub letters: usize,
    pub pages: usize,
    pub lines: usize,
}

/// Records the authorization and writes the exchange folder `<data>/exchange/ag-NNNN`. Needs the
/// cloud-transfer switch, approved boundaries, and a separate approval for held-out test letters.
pub fn export_batch(store: &Store, letters: &[String], purpose: &str, granted_by: &str, include_test: bool) -> Result<ExportSummary> {
    if !teacher::enabled(store)? {
        return Err(request("cloud transfers are disabled in Settings"));
    }
    if purpose.trim().is_empty() || granted_by.trim().is_empty() {
        return Err(request("purpose and the authorizing person are required"));
    }
    let est = teacher::estimate_for_dataset(store, letters, include_test)?;
    if let Some(b) = est.blocked.first() {
        return Err(request(format!("{}: {}", b.letter_id, b.reason)));
    }
    if est.eligible.is_empty() {
        return Err(request("no letters selected"));
    }
    // Rough: one 1600 px page JPEG plus its line crops.
    storage::ensure_job_allowed(store, est.pages as u64 * 1_500_000, "the Antigravity export")?;
    let root = store.root().join("exchange");
    let tmp = root.join(format!(".partial-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let (entries, authorized, pages, line_count) = match write_images(store, &est.eligible, &tmp) {
        Ok(v) => v,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&tmp);
            return Err(e);
        }
    };
    teacher::reserve_splits(store, &est.eligible)?;
    store.conn.execute(
        "INSERT INTO authorizations (letters, provider, model, endpoint, purpose, pages, estimated_input_tokens, includes_test, granted_by)
         VALUES (?1, ?2, 'chosen in Antigravity Desktop', 'Antigravity Desktop (file exchange)', ?3, ?4, 0, ?5, ?6)",
        params![serde_json::to_string(&authorized)?, PROVIDER, purpose, pages as i64, include_test, granted_by],
    )?;
    let auth = store.conn.last_insert_rowid();
    let batch = batch_name(auth);
    let manifest = json!({
        "format": FORMAT,
        "batch": batch,
        "authorization": auth,
        "purpose": purpose,
        "created_at": store.now()?,
        "result_file": RESULT_FILE,
        "result_format": RESULT_FORMAT,
        "rules": teacher::PROMPT,
        "letters": entries,
    });
    std::fs::write(tmp.join("manifest.json"), serde_json::to_string_pretty(&manifest)?)?;
    std::fs::write(tmp.join("INSTRUCTIONS.md"), instructions(&batch, purpose))?;
    let dir = root.join(&batch);
    std::fs::rename(&tmp, &dir)?;
    Ok(ExportSummary { batch, dir: dir.display().to_string(), letters: est.eligible.len(), pages, lines: line_count })
}

type Written = (Vec<Value>, Vec<Value>, usize, usize);

/// Writes each letter's pages and line crops (the same geometry as datasets and local inference).
/// Returns the manifest entries, the authorization's letter list with one SHA-256 over all of a
/// letter's images, and the page and line counts.
fn write_images(store: &Store, letters: &[String], dir: &Path) -> Result<Written> {
    let (mut entries, mut authorized, mut n_pages, mut n_lines) = (Vec::new(), Vec::new(), 0, 0);
    for id in letters {
        let letter = teacher::approved_letter(store, id)?.map_err(request)?;
        std::fs::create_dir_all(dir.join(id))?;
        let mut letter_hash = Sha256::new();
        let mut pages = Vec::new();
        for (p, page) in letter.pages.iter().enumerate() {
            let (_, _, img) = lines::page_in_letter(store, id, &page.page_id)?;
            let (bands, layout) = match lines::saved_layout(store, id, letter.version, &page.page_id)? {
                Some(l) => (l.bands, "reviewer"),
                None => (lines::detect(&img), "automatic"),
            };
            let mut write = |name: String, jpeg: Vec<u8>| -> Result<Value> {
                letter_hash.update(&jpeg);
                std::fs::write(dir.join(&name), &jpeg)?;
                Ok(json!({ "image": name, "sha256": hex(&Sha256::digest(&jpeg)) }))
            };
            let mut entry = write(format!("{id}/p{}.jpg", p + 1), render::encode_jpeg(&img)?)?;
            let mut line_entries = Vec::new();
            for (i, band) in bands.iter().enumerate() {
                let mut l = write(format!("{id}/p{}-line{:02}.jpg", p + 1, i + 1), render::encode_jpeg(&lines::crop_band(&img, *band))?)?;
                l["line"] = json!(i + 1);
                line_entries.push(l);
            }
            n_lines += line_entries.len();
            entry["page"] = json!(p + 1);
            entry["page_id"] = json!(page.page_id);
            entry["line_layout"] = json!(layout);
            entry["lines"] = json!(line_entries);
            pages.push(entry);
        }
        n_pages += pages.len();
        authorized.push(json!({ "letter": id, "version": letter.version, "sha256": hex(&letter_hash.finalize()) }));
        entries.push(json!({ "letter": id, "version": letter.version, "pages": pages }));
    }
    Ok((entries, authorized, n_pages, n_lines))
}

fn instructions(batch: &str, purpose: &str) -> String {
    format!(
        "# Scribe exchange batch {batch}\n\n\
These are private handwritten letters, exported by Scribe Studio for one authorized purpose: {purpose}.\n\
Do not copy, upload or share these files anywhere else.\n\n\
## Task\n\n\
`manifest.json` lists every letter, its pages in order, and for each page the line images Scribe detected, in reading order.\n\
For every letter, transcribe every page image. Give one line entry per line image, in the same order. If a line image holds two\n\
handwritten lines or cuts one in half, follow the page image instead and explain it in the letter's \"notes\".\n\n\
## Transcription rules\n\n{rules}\n\n\
## Result\n\n\
Write `{RESULT_FILE}` in this folder as UTF-8 JSON in exactly this shape. Do not change any other file.\n\n\
```json\n\
{{\n  \"format\": \"{RESULT_FORMAT}\",\n  \"batch\": \"{batch}\",\n  \"tool\": \"Antigravity Desktop\",\n  \"model\": \"<the model that wrote the transcription>\",\n  \"letters\": [\n    {{\n      \"letter\": \"<letter id from manifest.json>\",\n      \"version\": 0,\n      \"pages\": [{{ \"page\": 1, \"lines\": [{{ \"text\": \"<line text>\", \"uncertain\": [\"<word>\"] }}] }}],\n      \"notes\": \"\"\n    }}\n  ]\n}}\n\
```\n\n\
Use each letter's `version` from `manifest.json`. Include every page of every letter, numbered from 1; a page without writing has\n\
`\"lines\": []`. Scribe imports the result as unverified drafts: a person checks every line before anything is used.\n",
        rules = teacher::PROMPT.replace("in the required JSON structure", "in the result format below"),
    )
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ImportReport {
    pub batch: String,
    pub file_sha256: String,
    /// The model as reported in the result file.
    pub model: String,
    pub imported: Vec<String>,
    pub skipped: Vec<Blocked>,
    pub failed: Vec<Blocked>,
    /// Letters of the batch with no entry in the result file (they can be imported later).
    pub missing: Vec<String>,
}

#[derive(Deserialize)]
struct ResultFile {
    format: String,
    batch: String,
    #[serde(default)]
    model: String,
    letters: Vec<Value>,
}

#[derive(Deserialize)]
struct ResultLetter {
    version: i64,
    pages: Vec<ModelPage>,
    #[serde(default)]
    notes: String,
}

/// Imports `transcripts.json` from an exchange folder as raw teacher drafts (one teacher run per
/// letter, failures included). Importing the same results again changes nothing.
pub fn import_results(store: &Store, dir: &Path) -> Result<ImportReport> {
    let batch = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
    let auth: i64 = batch
        .strip_prefix("ag-")
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| request("choose an Antigravity exchange folder (ag-NNNN) from the data folder's exchange folder"))?;
    let (provider, letters): (String, String) = store
        .conn
        .query_row("SELECT provider, letters FROM authorizations WHERE id = ?1", [auth], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("authorization for {batch}")))?;
    if provider != PROVIDER {
        return Err(request(format!("{batch} is not an Antigravity exchange batch")));
    }
    let path = dir.join(RESULT_FILE);
    let size = std::fs::metadata(&path).map_err(|_| request(format!("{RESULT_FILE} was not found in {}", dir.display())))?.len();
    if size > MAX_RESULT_BYTES {
        return Err(request(format!("{RESULT_FILE} is larger than {} MB", MAX_RESULT_BYTES >> 20)));
    }
    let bytes = std::fs::read(&path)?;
    let file_sha256 = hex(&Sha256::digest(&bytes));
    let text = String::from_utf8(bytes).map_err(|_| request(format!("{RESULT_FILE} is not UTF-8 text")))?;
    let file: ResultFile = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| request(format!("{RESULT_FILE} is not valid: {e}")))?;
    if file.format != RESULT_FORMAT {
        return Err(request(format!("{RESULT_FILE} has format {:?}, expected {RESULT_FORMAT}", file.format)));
    }
    if file.batch != batch {
        return Err(request(format!("{RESULT_FILE} belongs to batch {:?}, not {batch}", file.batch)));
    }
    let model: String = file.model.trim().chars().filter(|c| !c.is_control()).take(120).collect();
    let model = if model.is_empty() { "unreported".to_owned() } else { model };
    let authorized: Vec<Value> = serde_json::from_str(&letters)?;
    let mut report = ImportReport { batch, file_sha256, model, ..Default::default() };
    let mut seen = Vec::new();
    for entry in &file.letters {
        let id = entry["letter"].as_str().unwrap_or_default().to_owned();
        let Some(a) = authorized.iter().find(|a| a["letter"].as_str() == Some(id.as_str())) else {
            report.skipped.push(Blocked { letter_id: id, reason: "not part of this batch; ignored".into() });
            continue;
        };
        seen.push(id.clone());
        let version = a["version"].as_i64().unwrap_or_default();
        let done: bool = store.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM teacher_runs WHERE authorization_id = ?1 AND letter_id = ?2 AND status = 'ok')",
            params![auth, id],
            |r| r.get(0),
        )?;
        if done {
            report.skipped.push(Blocked { letter_id: id, reason: "already imported".into() });
            continue;
        }
        let parsed = parse_letter(store, &id, entry, version)?;
        let tx = store.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO teacher_runs (authorization_id, letter_id, letter_version, provider, model, prompt_version, request_sha256,
               status, attempts, raw_response, error, started_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, ?9, ?10, ?11)",
            params![
                auth,
                id,
                version,
                PROVIDER,
                report.model,
                PROMPT_VERSION,
                a["sha256"].as_str().unwrap_or_default(),
                if parsed.is_ok() { "ok" } else { "failed" },
                entry.to_string(),
                parsed.as_ref().err(),
                store.now()?
            ],
        )?;
        let run = tx.last_insert_rowid();
        match &parsed {
            Ok((t, notes)) => {
                let mut note = format!("Antigravity Desktop draft (results file SHA-256 {})", report.file_sha256);
                if !notes.trim().is_empty() {
                    note += &format!("; notes: {}", notes.trim());
                }
                transcript::insert(
                    &tx,
                    &NewTranscript {
                        letter_id: &id,
                        letter_version: version,
                        origin: "teacher",
                        teacher_run_id: Some(run),
                        model_id: Some(&format!("{PROVIDER}: {}", report.model)),
                        parent_id: None,
                        transcript: t,
                        review_status: "raw",
                        reviewer: None,
                        note: Some(&note),
                    },
                )?;
                report.imported.push(id);
            }
            Err(reason) => report.failed.push(Blocked { letter_id: id, reason: reason.clone() }),
        }
        tx.commit()?;
    }
    report.missing = authorized
        .iter()
        .filter_map(|a| a["letter"].as_str())
        .filter(|id| !seen.iter().any(|s| s == id))
        .map(str::to_owned)
        .collect();
    Ok(report)
}

/// Validates one letter's entry against the exported version's pages. Err(reason) is recorded as a failed run.
fn parse_letter(store: &Store, id: &str, entry: &Value, version: i64) -> Result<std::result::Result<(Transcript, String), String>> {
    let l: ResultLetter = match serde_json::from_value(entry.clone()) {
        Ok(l) => l,
        Err(e) => return Ok(Err(format!("entry does not match {RESULT_FORMAT}: {e}"))),
    };
    if l.version != version {
        return Ok(Err(format!("version {} does not match the exported version {version}", l.version)));
    }
    let pages: String =
        store.conn.query_row("SELECT pages FROM letter_versions WHERE letter_id = ?1 AND version = ?2", params![id, version], |r| r.get(0))?;
    let page_ids: Vec<String> = serde_json::from_str::<Vec<PageRef>>(&pages)?.into_iter().map(|p| p.page_id).collect();
    Ok(teacher::to_transcript(l.pages, &page_ids).and_then(|t| {
        if t.pages.iter().all(|p| p.lines.iter().all(|l| l.text.trim().is_empty())) {
            Err("no text was transcribed".to_owned())
        } else {
            Ok((t, l.notes))
        }
    }))
}
