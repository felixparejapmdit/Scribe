//! Gemini reference transcription ("teacher").
//!
//! Privacy gate: nothing is sent unless cloud transcription is enabled in settings, every letter
//! has approved boundaries, and an authorization naming the exact letters, destination, model
//! and estimated size has been recorded. The raw response is stored exactly as received and is
//! never overwritten; human corrections are separate revisions (see `transcript`).

use crate::error::{request, Error, Result};
use crate::render::{self, RENDER_WIDTHS};
use crate::store::Store;
use crate::transcript::{self, Line, NewTranscript, PageText, Transcript};
use crate::edit::PageRef;
use base64::Engine;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

pub const PROVIDER: &str = "gemini";
pub const PROMPT_VERSION: &str = "tagalog-verbatim-v1";
/// Page width sent to the teacher (one of the cached render widths).
const SEND_WIDTH: u32 = 1600;
const _: () = assert!(SEND_WIDTH == RENDER_WIDTHS[3]);

pub const PROMPT: &str = "You are transcribing a historical handwritten letter, written mostly in Tagalog. \
The images are the letter's pages, in order.\n\
Rules:\n\
- Transcribe exactly what is visible, line by line, preserving the original line breaks and paragraph order.\n\
- Preserve historical Tagalog spelling (for example ng, mg̃a, ñg, cun, at̃), capitalization, punctuation, abbreviations and diacritics exactly as written.\n\
- Preserve Spanish, English and any other language exactly as written. Preserve names, places and dates as written.\n\
- Do not modernize, translate, correct grammar or spelling, paraphrase, or complete words.\n\
- Write [illegible] for any word or passage that cannot be read. Never guess to fill a gap.\n\
- If you can read a word but are not confident, keep your best reading in the text and also list that word in the line's \"uncertain\" array.\n\
- Do not describe the page; output only the transcription in the required JSON structure, one entry per page (page numbers start at 1), one entry per handwritten line.";

fn response_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "properties": {
            "pages": { "type": "array", "items": {
                "type": "object",
                "properties": {
                    "page": { "type": "integer" },
                    "lines": { "type": "array", "items": {
                        "type": "object",
                        "properties": {
                            "text": { "type": "string" },
                            "uncertain": { "type": "array", "items": { "type": "string" } }
                        },
                        "required": ["text"]
                    }}
                },
                "required": ["page", "lines"]
            }},
            "notes": { "type": "string" }
        },
        "required": ["pages"]
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeacherConfig {
    pub base_url: String,
    pub model: String,
    pub timeout_secs: u64,
    pub max_attempts: u32,
    /// First retry delay; doubles each attempt.
    pub backoff_ms: u64,
}

impl Default for TeacherConfig {
    fn default() -> Self {
        TeacherConfig {
            base_url: "https://generativelanguage.googleapis.com".into(),
            // Configurable: the provider's model line-up changes; verify with a live smoke test.
            model: "gemini-3.8-flash".into(),
            timeout_secs: 180,
            max_attempts: 4,
            // Overloaded models (HTTP 503/429) need tens of seconds, not a quick retry.
            backoff_ms: 15_000,
        }
    }
}

impl TeacherConfig {
    pub fn load(store: &Store) -> Result<TeacherConfig> {
        Ok(match store.setting("teacher.config")? {
            Some(json) => serde_json::from_str(&json)?,
            None => TeacherConfig::default(),
        })
    }

    pub fn save(&self, store: &Store) -> Result<()> {
        self.validate()?;
        store.set_setting("teacher.config", &serde_json::to_string(self)?)
    }

    pub fn endpoint(&self) -> String {
        format!("{}/v1beta/models/{}:generateContent", self.base_url.trim_end_matches('/'), self.model)
    }

    pub fn validate(&self) -> Result<()> {
        let local = ["http://127.0.0.1", "http://localhost"].iter().any(|p| self.base_url.starts_with(p));
        if !self.base_url.starts_with("https://") && !local {
            return Err(request("the teacher endpoint must use https"));
        }
        let model_ok = !self.model.is_empty()
            && self.model.chars().all(|c| c.is_ascii_alphanumeric() || "-._".contains(c));
        if !model_ok {
            return Err(request("model ID may contain only letters, digits, '-', '.' and '_'"));
        }
        if self.max_attempts == 0 || self.max_attempts > 6 {
            return Err(request("attempts must be between 1 and 6"));
        }
        if self.backoff_ms > 300_000 {
            return Err(request("the first retry wait must be at most 300 seconds"));
        }
        Ok(())
    }
}

/// The organisation-level switch. Off by default; ordinary transcription never needs it.
pub fn enabled(store: &Store) -> Result<bool> {
    Ok(store.setting("teacher.enabled")?.as_deref() == Some("true"))
}

pub fn set_enabled(store: &Store, on: bool) -> Result<()> {
    store.set_setting("teacher.enabled", if on { "true" } else { "false" })
}

/// API key from `GEMINI_API_KEY`, else the Windows Credential Manager entry saved by the app.
pub fn api_key() -> Option<String> {
    std::env::var("GEMINI_API_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty())
        .or_else(|| keyring::Entry::new("Scribe", "gemini-api-key").ok()?.get_password().ok())
}

/// Where the key would come from, without revealing it.
pub fn key_source() -> Option<&'static str> {
    if std::env::var("GEMINI_API_KEY").is_ok_and(|k| !k.trim().is_empty()) {
        Some("GEMINI_API_KEY environment variable")
    } else if api_key().is_some() {
        Some("Windows Credential Manager")
    } else {
        None
    }
}

pub fn save_api_key(key: &str) -> Result<()> {
    let entry = keyring::Entry::new("Scribe", "gemini-api-key").map_err(|e| request(e.to_string()))?;
    if key.is_empty() {
        let _ = entry.delete_credential();
        Ok(())
    } else {
        entry.set_password(key).map_err(|e| request(format!("could not store the key: {e}")))
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Blocked {
    pub letter_id: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Estimate {
    pub endpoint: String,
    pub model: String,
    pub eligible: Vec<String>,
    pub blocked: Vec<Blocked>,
    pub pages: usize,
    /// Rough: 258 tokens per 768 px tile plus the prompt. Actual usage is recorded per run.
    pub estimated_input_tokens: u64,
}

pub(crate) struct Eligible {
    pub(crate) id: String,
    pub(crate) version: i64,
    pub(crate) pages: Vec<PageRef>,
}

pub(crate) fn approved_letter(store: &Store, id: &str) -> Result<std::result::Result<Eligible, String>> {
    let row: Option<(String, i64, Option<i64>, String)> = store
        .conn
        .query_row(
            "SELECT l.status, l.current_version, l.approved_version, v.pages FROM letters l
             JOIN letter_versions v ON v.letter_id = l.id AND v.version = l.current_version WHERE l.id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((status, version, approved, pages)) = row else { return Ok(Err("letter not found".into())) };
    if status != "active" {
        return Ok(Err("letter is no longer active".into()));
    }
    if approved != Some(version) {
        return Ok(Err("letter boundaries are not approved".into()));
    }
    Ok(Ok(Eligible { id: id.to_owned(), version, pages: serde_json::from_str(&pages)? }))
}

/// The locked test set (M4, letters already assigned "test"): sending one needs a separate approval.
/// With `planned` (Antigravity dataset drafts only), letters whose deterministic split will be "test"
/// count too, so their references are typed blind. Gemini itself stays available for every other
/// letter (owner clarification, 2026-11-30). The production build has no dataset, so nothing is held.
fn is_test_letter(store: &Store, id: &str, planned: bool) -> Result<bool> {
    #[cfg(feature = "studio")]
    {
        let split = if planned { Some(crate::dataset::planned_split(store, id)?) } else { crate::dataset::split_of_letter(store, id)? };
        Ok(split.as_deref() == Some("test"))
    }
    #[cfg(not(feature = "studio"))]
    {
        let _ = (store, id, planned);
        Ok(false)
    }
}

const LOCKED_TEST: &str = "letter is in the locked test set; sending it needs a separate approval";
const TEST_HELD_BACK: &str = "held back for the test set: authorized reviewers type it without AI drafts (sending it needs a separate approval)";

/// Fixes the splits of letters about to get a dataset draft (see dataset::reserve_split).
#[cfg(feature = "studio")]
pub(crate) fn reserve_splits(store: &Store, letters: &[String]) -> Result<()> {
    letters.iter().try_for_each(|id| crate::dataset::reserve_split(store, id).map(drop))
}

/// Gemini batches: every approved letter except the locked test set.
pub fn estimate(store: &Store, letters: &[String], include_test: bool) -> Result<Estimate> {
    estimate_with(store, letters, include_test, false)
}

/// Antigravity dataset drafts: future test letters are held back as well.
#[cfg(feature = "studio")]
pub fn estimate_for_dataset(store: &Store, letters: &[String], include_test: bool) -> Result<Estimate> {
    estimate_with(store, letters, include_test, true)
}

fn estimate_with(store: &Store, letters: &[String], include_test: bool, planned: bool) -> Result<Estimate> {
    let cfg = TeacherConfig::load(store)?;
    let mut est = Estimate {
        endpoint: cfg.endpoint(),
        model: cfg.model.clone(),
        eligible: Vec::new(),
        blocked: Vec::new(),
        pages: 0,
        estimated_input_tokens: 0,
    };
    for id in letters {
        match approved_letter(store, id)? {
            Err(reason) => est.blocked.push(Blocked { letter_id: id.clone(), reason }),
            Ok(_) if !include_test && is_test_letter(store, id, planned)? => {
                est.blocked.push(Blocked { letter_id: id.clone(), reason: (if planned { TEST_HELD_BACK } else { LOCKED_TEST }).into() })
            }
            Ok(l) => {
                for p in &l.pages {
                    let (w, h) = store.page_size(&p.page_id)?;
                    let (w, h) = if p.rotation % 180 == 90 { (h, w) } else { (w, h) };
                    let px_h = SEND_WIDTH as f64 * h / w;
                    let tiles = (SEND_WIDTH as f64 / 768.0).ceil() * (px_h / 768.0).ceil();
                    est.estimated_input_tokens += (tiles * 258.0) as u64;
                }
                est.estimated_input_tokens += 400; // prompt
                est.pages += l.pages.len();
                est.eligible.push(l.id);
            }
        }
    }
    Ok(est)
}

/// Records explicit consent for one batch. Fails if cloud transcription is disabled or any
/// requested letter is not eligible.
pub fn authorize(store: &Store, letters: &[String], purpose: &str, granted_by: &str, include_test: bool) -> Result<i64> {
    if !enabled(store)? {
        return Err(request("cloud transcription is disabled in Settings"));
    }
    if purpose.trim().is_empty() || granted_by.trim().is_empty() {
        return Err(request("purpose and the authorizing person are required"));
    }
    let est = estimate(store, letters, include_test)?;
    if let Some(b) = est.blocked.first() {
        return Err(request(format!("{}: {}", b.letter_id, b.reason)));
    }
    if est.eligible.is_empty() {
        return Err(request("no letters selected"));
    }
    let versions: Vec<serde_json::Value> = est
        .eligible
        .iter()
        .map(|id| -> Result<_> {
            let v: i64 = store.conn.query_row("SELECT current_version FROM letters WHERE id = ?1", [id], |r| r.get(0))?;
            Ok(json!({ "letter": id, "version": v }))
        })
        .collect::<Result<_>>()?;
    store.conn.execute(
        "INSERT INTO authorizations (letters, provider, model, endpoint, purpose, pages, estimated_input_tokens, includes_test, granted_by)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            serde_json::to_string(&versions)?,
            PROVIDER,
            est.model,
            est.endpoint,
            purpose,
            est.pages as i64,
            est.estimated_input_tokens as i64,
            include_test,
            granted_by
        ],
    )?;
    Ok(store.conn.last_insert_rowid())
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct RunReport {
    pub transcribed: Vec<String>,
    pub skipped: Vec<Blocked>,
    pub failed: Vec<Blocked>,
}

struct Prepared {
    letter: String,
    version: i64,
    page_ids: Vec<String>,
    body: String,
    sha256: String,
}

struct Outcome {
    status: Option<u16>,
    attempts: u32,
    raw: Option<String>,
    error: Option<String>,
}

/// Sends every letter of authorization `auth_id`. The store lock is held only between network calls.
pub fn run_batch(
    store: &Mutex<Store>,
    auth_id: i64,
    api_key: &str,
    progress: &dyn Fn(usize, usize, &str),
    cancel: &AtomicBool,
) -> Result<RunReport> {
    let lock = || store.lock().map_err(|_| Error::Integrity("storage lock poisoned".into()));
    let (cfg, letters, model) = {
        let s = lock()?;
        if !enabled(&s)? {
            return Err(request("cloud transcription is disabled in Settings"));
        }
        let (letters, model, endpoint): (String, String, String) = s.conn.query_row(
            "SELECT letters, model, endpoint FROM authorizations WHERE id = ?1",
            [auth_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let cfg = TeacherConfig::load(&s)?;
        if cfg.endpoint() != endpoint {
            return Err(request("teacher settings changed after authorization; authorize again"));
        }
        let letters: Vec<serde_json::Value> = serde_json::from_str(&letters)?;
        (cfg, letters, model)
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(cfg.timeout_secs)))
        .http_status_as_error(false)
        .build()
        .into();

    let mut report = RunReport::default();
    for (i, item) in letters.iter().enumerate() {
        let letter = item["letter"].as_str().unwrap_or_default().to_owned();
        let version = item["version"].as_i64().unwrap_or_default();
        if cancel.load(Ordering::SeqCst) {
            report.skipped.push(Blocked { letter_id: letter, reason: "cancelled".into() });
            continue;
        }
        progress(i, letters.len(), &letter);
        let (started, prepared) = {
            let s = lock()?;
            (s.now()?, prepare(&s, &letter, version, &model))
        };
        let prepared = match prepared {
            Ok(Some(p)) => p,
            Ok(None) => {
                report.skipped.push(Blocked { letter_id: letter, reason: "already transcribed by this model and prompt".into() });
                continue;
            }
            Err(e) => {
                report.failed.push(Blocked { letter_id: letter, reason: e.to_string() });
                continue;
            }
        };
        let notify = |msg: &str| progress(i, letters.len(), &format!("{letter}: {msg}"));
        let outcome = send(&agent, &cfg, api_key, &prepared.body, &notify);
        let s = lock()?;
        match record(&s, auth_id, &model, &prepared, &outcome, &started)? {
            Ok(()) => report.transcribed.push(letter),
            Err(reason) => report.failed.push(Blocked { letter_id: letter, reason }),
        }
    }
    progress(letters.len(), letters.len(), "");
    Ok(report)
}

/// Renders the letter's pages (with rotation/crop) and builds the request. `None` if this
/// letter version already has a successful run with the same model and prompt (idempotency).
fn prepare(store: &Store, letter: &str, version: i64, model: &str) -> Result<Option<Prepared>> {
    let done: Option<i64> = store
        .conn
        .query_row(
            "SELECT id FROM teacher_runs WHERE letter_id = ?1 AND letter_version IN (SELECT value FROM json_each(?2))
               AND model = ?3 AND prompt_version = ?4 AND status = 'ok'",
            params![letter, crate::transcript::same_pages_json(&store.conn, letter, version)?, model, PROMPT_VERSION],
            |r| r.get(0),
        )
        .optional()?;
    if done.is_some() {
        return Ok(None);
    }
    let eligible = approved_letter(store, letter)?.map_err(request)?;
    if eligible.version != version {
        return Err(request("letter changed after authorization; authorize again"));
    }
    let b64 = base64::engine::general_purpose::STANDARD;
    let mut parts = vec![json!({ "text": format!("{PROMPT}\n\nThis letter has {} page(s).", eligible.pages.len()) })];
    let mut hasher = Sha256::new();
    hasher.update(PROMPT.as_bytes());
    let mut page_ids = Vec::new();
    for p in &eligible.pages {
        let loc = store.page_location(&p.page_id)?;
        let img = render::cached_page(&store.cache_dir(), &p.page_id, &loc, SEND_WIDTH)?;
        let jpeg = render::encode_jpeg(&render::apply_transform(img, p.rotation, p.skew, p.crop, &p.tilt_profile))?;
        hasher.update(&jpeg);
        parts.push(json!({ "inlineData": { "mimeType": "image/jpeg", "data": b64.encode(&jpeg) } }));
        page_ids.push(p.page_id.clone());
    }
    let body = json!({
        "contents": [{ "role": "user", "parts": parts }],
        "generationConfig": {
            "temperature": 0,
            "responseMimeType": "application/json",
            "responseJsonSchema": response_schema()
        }
    });
    Ok(Some(Prepared {
        letter: letter.to_owned(),
        version,
        page_ids,
        body: body.to_string(),
        sha256: hasher.finalize().iter().map(|b| format!("{b:02x}")).collect(),
    }))
}

/// Google's own explanation from an error body, e.g. "This model is currently experiencing high demand".
fn provider_message(raw: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(raw).ok()?;
    let e = &v["error"];
    let msg = e["message"].as_str()?;
    Some(format!("{} {}", e["status"].as_str().unwrap_or(""), msg).trim().to_owned())
}

fn send(agent: &ureq::Agent, cfg: &TeacherConfig, key: &str, body: &str, notify: &dyn Fn(&str)) -> Outcome {
    let mut out = Outcome { status: None, attempts: 0, raw: None, error: None };
    for attempt in 1..=cfg.max_attempts {
        out = Outcome { status: None, attempts: attempt, raw: None, error: None };
        if attempt > 1 {
            notify(&format!("attempt {attempt} of {}", cfg.max_attempts));
        }
        let result = agent
            .post(&cfg.endpoint())
            .header("x-goog-api-key", key)
            .header("Content-Type", "application/json")
            .send(body);
        let mut retry_after = 0u64;
        let retryable = match result {
            Ok(mut resp) => {
                let status = resp.status().as_u16();
                out.status = Some(status);
                retry_after = resp
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .unwrap_or(0)
                    .min(300);
                match resp.body_mut().with_config().limit(32 << 20).read_to_string() {
                    Ok(text) => out.raw = Some(text),
                    Err(e) => out.error = Some(format!("could not read response: {e}")),
                }
                if status == 200 && out.error.is_none() {
                    return out;
                }
                let detail = out.raw.as_deref().and_then(provider_message);
                out.error.get_or_insert_with(|| match detail {
                    Some(d) => format!("HTTP {status}: {d}"),
                    None => format!("HTTP {status}"),
                });
                matches!(status, 429 | 500 | 502 | 503 | 504)
            }
            Err(e) => {
                out.error = Some(format!("network error: {e}"));
                true
            }
        };
        if !retryable || attempt == cfg.max_attempts {
            break;
        }
        // Overload needs real patience: honour Retry-After, otherwise back off exponentially.
        let wait = Duration::from_secs(retry_after).max(Duration::from_millis(cfg.backoff_ms.saturating_mul(1 << (attempt - 1))));
        notify(&format!("{}; waiting {} s before retrying", out.error.as_deref().unwrap_or("error"), wait.as_secs()));
        std::thread::sleep(wait);
    }
    out
}

/// Sends one line of plain text (no letter content) to confirm the key, model and service are
/// reachable before any letter is sent. Returns the model's reply and the round-trip time.
pub fn check_connection(cfg: &TeacherConfig, key: &str) -> Result<String> {
    cfg.validate()?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(90)))
        .http_status_as_error(false)
        .build()
        .into();
    let body = json!({ "contents": [{ "role": "user", "parts": [{ "text": "Reply with the single word OK." }] }] }).to_string();
    let started = std::time::Instant::now();
    let mut resp = agent
        .post(&cfg.endpoint())
        .header("x-goog-api-key", key)
        .header("Content-Type", "application/json")
        .send(&body)
        .map_err(|e| request(format!("network error: {e}")))?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string().map_err(|e| request(format!("could not read response: {e}")))?;
    let secs = started.elapsed().as_secs_f32();
    if status != 200 {
        let detail = provider_message(&text).unwrap_or_default();
        return Err(request(format!("{} answered HTTP {status} after {secs:.1} s. {detail}", cfg.model)));
    }
    let v: serde_json::Value = serde_json::from_str(&text)?;
    let reply: String = v["candidates"][0]["content"]["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["thought"].as_bool() != Some(true))
        .filter_map(|p| p["text"].as_str())
        .collect();
    Ok(format!("{} answered in {secs:.1} s: \"{}\"", cfg.model, reply.trim()))
}

#[derive(Deserialize)]
pub(crate) struct ModelPage {
    page: usize,
    lines: Vec<Line>,
}

#[derive(Deserialize)]
struct ModelOutput {
    pages: Vec<ModelPage>,
}

/// Extracts and validates the structured transcription from a generateContent response.
pub fn parse_response(raw: &str, page_ids: &[String]) -> std::result::Result<(Transcript, Option<i64>, Option<i64>), String> {
    let v: serde_json::Value = serde_json::from_str(raw).map_err(|e| format!("response is not JSON: {e}"))?;
    let usage = &v["usageMetadata"];
    let tokens = (usage["promptTokenCount"].as_i64(), usage["candidatesTokenCount"].as_i64());
    let candidate = &v["candidates"][0];
    let text: String = candidate["content"]["parts"]
        .as_array()
        .ok_or_else(|| format!("no content returned (finishReason: {})", candidate["finishReason"]))?
        .iter()
        .filter(|p| p["thought"].as_bool() != Some(true))
        .filter_map(|p| p["text"].as_str())
        .collect();
    let out: ModelOutput = serde_json::from_str(text.trim()).map_err(|e| format!("transcription does not match the schema: {e}"))?;
    Ok((to_transcript(out.pages, page_ids)?, tokens.0, tokens.1))
}

/// Matches a teacher's numbered pages (from 1) to the letter's pages: every page exactly once.
pub(crate) fn to_transcript(model_pages: Vec<ModelPage>, page_ids: &[String]) -> std::result::Result<Transcript, String> {
    if model_pages.len() != page_ids.len() {
        return Err(format!("expected {} page(s), got {}", page_ids.len(), model_pages.len()));
    }
    let mut pages: Vec<Option<PageText>> = vec![None; page_ids.len()];
    for p in model_pages {
        let slot = p.page.checked_sub(1).and_then(|i| pages.get_mut(i)).ok_or(format!("unexpected page number {}", p.page))?;
        if slot.is_some() {
            return Err(format!("page {} returned twice", p.page));
        }
        *slot = Some(PageText { page_id: page_ids[p.page - 1].clone(), lines: p.lines });
    }
    Ok(Transcript { pages: pages.into_iter().map(Option::unwrap).collect() })
}

/// Stores the run (always) and, when valid, the raw teacher transcript. Returns the failure reason, if any.
fn record(
    store: &Store,
    auth_id: i64,
    model: &str,
    p: &Prepared,
    o: &Outcome,
    started: &str,
) -> Result<std::result::Result<(), String>> {
    let parsed = match (&o.error, &o.raw) {
        (None, Some(raw)) => parse_response(raw, &p.page_ids),
        (Some(e), _) => Err(e.clone()),
        (None, None) => Err("empty response".into()),
    };
    let (status, error, tokens) = match &parsed {
        Ok((_, i, o)) => ("ok", None, (*i, *o)),
        Err(e) => ("failed", Some(e.clone()), (None, None)),
    };
    let tx = store.conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO teacher_runs (authorization_id, letter_id, letter_version, provider, model, prompt_version, request_sha256,
           status, attempts, http_status, raw_response, error, input_tokens, output_tokens, started_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            auth_id, p.letter, p.version, PROVIDER, model, PROMPT_VERSION, p.sha256, status, o.attempts,
            o.status, o.raw, error, tokens.0, tokens.1, started
        ],
    )?;
    let run_id = tx.last_insert_rowid();
    if let Ok((t, _, _)) = &parsed {
        transcript::insert(
            &tx,
            &NewTranscript {
                letter_id: &p.letter,
                letter_version: p.version,
                origin: "teacher",
                teacher_run_id: Some(run_id),
                model_id: Some(model),
                parent_id: None,
                transcript: t,
                review_status: "raw",
                reviewer: None,
                note: None,
            },
        )?;
    }
    tx.commit()?;
    Ok(parsed.map(|_| ()))
}

#[derive(Debug, Clone, Serialize)]
pub struct RunSummary {
    pub id: i64,
    pub letter_id: String,
    pub model: String,
    pub status: String,
    pub attempts: i64,
    pub http_status: Option<i64>,
    pub error: Option<String>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub finished_at: String,
}

pub fn runs(store: &Store, letter_id: &str) -> Result<Vec<RunSummary>> {
    let mut stmt = store.conn.prepare(
        "SELECT id, letter_id, model, status, attempts, http_status, error, input_tokens, output_tokens, finished_at
         FROM teacher_runs WHERE letter_id = ?1 ORDER BY id",
    )?;
    let rows = stmt.query_map([letter_id], |r| {
        Ok(RunSummary {
            id: r.get(0)?,
            letter_id: r.get(1)?,
            model: r.get(2)?,
            status: r.get(3)?,
            attempts: r.get(4)?,
            http_status: r.get(5)?,
            error: r.get(6)?,
            input_tokens: r.get(7)?,
            output_tokens: r.get(8)?,
            finished_at: r.get(9)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
