#![cfg(feature = "gemini")] // Studio, and the production build until Phase 5 (owner clarification, 2026-11-30)
//! Milestone 3 gate tests: Gemini teacher gate, request format, retries, provenance, review.
//! A local mock server stands in for Gemini; no document leaves the machine.

mod common;

use common::*;
use scribe_core::teacher::{self, TeacherConfig};
use scribe_core::transcript::{self, Line};
use scribe_core::{edit, Store};
use serde_json::json;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

const KEY: &str = "test-key-not-real-123";

/// Imports the two-letter fixture and approves letter 1 (3 pages). Returns its ID.
fn approved_letter(env: &mut Env) -> String {
    two_letter_pdf(&env.inbox.join("bundle.pdf"));
    import_all(env);
    let id = lib(env).letters[0].id.clone();
    edit::set_approval(&mut env.store, &id, true).unwrap();
    id
}

fn point_at(store: &Store, base_url: &str) {
    TeacherConfig { base_url: base_url.into(), backoff_ms: 10, ..TeacherConfig::default() }.save(store).unwrap();
    teacher::set_enabled(store, true).unwrap();
}

fn three_pages() -> serde_json::Value {
    json!({ "pages": [
        { "page": 1, "lines": [{ "text": "Mahal kong Ina," }, { "text": "Sumusulat po ako", "uncertain": ["po"] }] },
        { "page": 2, "lines": [{ "text": "Ang inyong anak," }, { "text": "[illegible]" }] },
        { "page": 3, "lines": [] }
    ]})
}

fn run(store: Store, auth: i64) -> (Store, teacher::RunReport) {
    let shared = Mutex::new(store);
    let report = teacher::run_batch(&shared, auth, KEY, &|_, _, _| {}, &AtomicBool::new(false)).unwrap();
    (shared.into_inner().unwrap(), report)
}

#[test]
fn nothing_is_sent_without_enablement_approval_and_authorization() {
    let mut env = env();
    two_letter_pdf(&env.inbox.join("bundle.pdf"));
    import_all(&mut env);
    let ids: Vec<String> = lib(&env).letters.iter().map(|l| l.id.clone()).collect();

    let err = teacher::authorize(&env.store, &ids, "reference", "tester", false).unwrap_err();
    assert!(err.to_string().contains("disabled"), "{err}");

    teacher::set_enabled(&env.store, true).unwrap();
    let est = teacher::estimate(&env.store, &ids, false).unwrap();
    assert!(est.eligible.is_empty());
    assert!(est.blocked.iter().all(|b| b.reason.contains("not approved")));
    assert!(teacher::authorize(&env.store, &ids, "reference", "tester", false).is_err());

    edit::set_approval(&mut env.store, &ids[0], true).unwrap();
    assert!(teacher::authorize(&env.store, &ids[..1], "", "tester", false).is_err(), "purpose required");
    let est = teacher::estimate(&env.store, &ids[..1], false).unwrap();
    assert_eq!((est.eligible.len(), est.pages), (1, 3));
    assert!(est.estimated_input_tokens > 0);
    assert!(est.endpoint.starts_with("https://"), "default endpoint is TLS: {}", est.endpoint);

    // Plain-HTTP endpoints are refused except on loopback.
    let bad = TeacherConfig { base_url: "http://example.com".into(), ..TeacherConfig::default() };
    assert!(bad.save(&env.store).is_err());
}

#[test]
fn run_sends_pages_retries_and_preserves_raw_output() {
    let mut env = env();
    let letter = approved_letter(&mut env);
    let reply = gemini_reply(&three_pages());
    let (url, seen) = mock_gemini(vec![(503, "{\"error\":\"busy\"}".into()), (200, reply.clone())]);
    point_at(&env.store, &url);
    let auth = teacher::authorize(&env.store, std::slice::from_ref(&letter), "reference transcription", "tester", false).unwrap();

    let (store, report) = run(env.store, auth);
    assert_eq!(report.transcribed, std::slice::from_ref(&letter), "{report:?}");

    let requests = seen.lock().unwrap().clone();
    assert_eq!(requests.len(), 2, "one retry after 503");
    let req = &requests[1];
    assert!(req.head.starts_with("POST /v1beta/models/gemini-3.8-flash:generateContent"), "{}", req.head);
    assert!(req.head.to_ascii_lowercase().contains(&format!("x-goog-api-key: {KEY}")));
    let body: serde_json::Value = serde_json::from_str(&req.body).unwrap();
    let parts = body["contents"][0]["parts"].as_array().unwrap();
    assert_eq!(parts.iter().filter(|p| p.get("inlineData").is_some()).count(), 3);
    let prompt = parts[0]["text"].as_str().unwrap();
    assert!(prompt.contains("Do not modernize") && prompt.contains("[illegible]"));
    assert_eq!(body["generationConfig"]["responseMimeType"], "application/json");

    let runs = teacher::runs(&store, &letter).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!((runs[0].status.as_str(), runs[0].attempts, runs[0].input_tokens), ("ok", 2, Some(1234)));

    let history = transcript::history(&store, &letter).unwrap();
    assert_eq!(history.len(), 1);
    let t = &history[0];
    assert_eq!((t.origin.as_str(), t.review_status.as_str()), ("teacher", "raw"));
    assert_eq!(t.transcript.pages.len(), 3);
    assert_eq!(t.transcript.pages[0].lines[1].uncertain, ["po"]);

    // The API key is never persisted.
    drop(store);
    let db = std::fs::read(env._dir.path().join("data/db/scribe.sqlite")).unwrap();
    let wal = std::fs::read(env._dir.path().join("data/db/scribe.sqlite-wal")).unwrap_or_default();
    for bytes in [db, wal] {
        assert!(!bytes.windows(KEY.len()).any(|w| w == KEY.as_bytes()), "API key found in database files");
    }
}

#[test]
fn repeated_runs_are_idempotent_and_bad_output_is_recorded_not_used() {
    let mut env = env();
    let letter = approved_letter(&mut env);
    let wrong_pages = gemini_reply(&json!({ "pages": [{ "page": 1, "lines": [] }] }));
    let (url, seen) = mock_gemini(vec![(200, wrong_pages), (200, gemini_reply(&three_pages()))]);
    point_at(&env.store, &url);
    let auth = teacher::authorize(&env.store, std::slice::from_ref(&letter), "reference", "tester", false).unwrap();

    let (store, report) = run(env.store, auth);
    assert!(report.failed[0].reason.contains("expected 3 page(s)"), "{report:?}");
    assert!(transcript::history(&store, &letter).unwrap().is_empty(), "invalid output must not become a transcript");
    let failed = &teacher::runs(&store, &letter).unwrap()[0];
    assert_eq!(failed.status, "failed");

    let (store, report) = run(store, auth);
    assert_eq!(report.transcribed.len(), 1);
    let (store, report) = run(store, auth);
    assert!(report.skipped[0].reason.contains("already transcribed"), "{report:?}");
    assert_eq!(seen.lock().unwrap().len(), 2, "no request for an already transcribed letter");
    assert_eq!(teacher::runs(&store, &letter).unwrap().len(), 2);
}

#[test]
fn editing_after_authorization_blocks_the_send() {
    let mut env = env();
    let letter = approved_letter(&mut env);
    let (url, seen) = mock_gemini(vec![]);
    point_at(&env.store, &url);
    let auth = teacher::authorize(&env.store, std::slice::from_ref(&letter), "reference", "tester", false).unwrap();
    let page = lib(&env).letters[0].pages[0].page_id.clone();
    edit::set_rotation(&mut env.store, &letter, &page, 90).unwrap();
    let (_, report) = run(env.store, auth);
    assert_eq!(report.failed.len(), 1, "{report:?}");
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn human_review_never_overwrites_the_teacher_output() {
    let mut env = env();
    let letter = approved_letter(&mut env);
    let (url, _) = mock_gemini(vec![(200, gemini_reply(&three_pages()))]);
    point_at(&env.store, &url);
    let auth = teacher::authorize(&env.store, std::slice::from_ref(&letter), "reference", "tester", false).unwrap();
    let (store, _) = run(env.store, auth);
    let raw = transcript::history(&store, &letter).unwrap().remove(0);

    let mut fixed = raw.transcript.clone();
    fixed.pages[0].lines[1] = Line { text: "Sumusulat po ako upang".into(), uncertain: vec![] };
    assert!(transcript::review(&store, raw.id, &fixed, "verified", "Ana", None).is_err(), "changed text is not 'verified'");
    assert!(transcript::review(&store, raw.id, &raw.transcript, "corrected", "Ana", None).is_err());
    assert!(transcript::review(&store, raw.id, &fixed, "corrected", "", None).is_err(), "reviewer required");
    let id = transcript::review(&store, raw.id, &fixed, "corrected", "Ana", Some("line 2 completed")).unwrap();

    let history = transcript::history(&store, &letter).unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].transcript, raw.transcript, "teacher output unchanged");
    assert_eq!((history[1].id, history[1].parent_id, history[1].review_status.as_str()), (id, Some(raw.id), "corrected"));
}

#[test]
fn parse_rejects_unexpected_shapes() {
    let ids = vec!["a".to_string(), "b".to_string()];
    let dup = gemini_reply(&json!({ "pages": [{ "page": 1, "lines": [] }, { "page": 1, "lines": [] }] }));
    assert!(teacher::parse_response(&dup, &ids).unwrap_err().contains("twice"));
    let out_of_range = gemini_reply(&json!({ "pages": [{ "page": 1, "lines": [] }, { "page": 3, "lines": [] }] }));
    assert!(teacher::parse_response(&out_of_range, &ids).is_err());
    let blocked = json!({ "candidates": [{ "finishReason": "SAFETY" }] }).to_string();
    assert!(teacher::parse_response(&blocked, &ids).unwrap_err().contains("SAFETY"));
    let prose = json!({ "candidates": [{ "content": { "parts": [{ "text": "Here is the letter: ..." }] } }] }).to_string();
    assert!(teacher::parse_response(&prose, &ids).unwrap_err().contains("schema"));
}

const OVERLOADED: &str = r#"{"error":{"code":503,"message":"This model is currently experiencing high demand. Spikes in demand are usually temporary. Please try again later.","status":"UNAVAILABLE"}}"#;

#[test]
fn overload_reports_googles_message_after_all_attempts() {
    let mut env = env();
    let letter = approved_letter(&mut env);
    let (url, seen) = mock_gemini(vec![(503, OVERLOADED.into()), (503, OVERLOADED.into())]);
    TeacherConfig { base_url: url, backoff_ms: 10, max_attempts: 2, ..TeacherConfig::default() }.save(&env.store).unwrap();
    teacher::set_enabled(&env.store, true).unwrap();
    let auth = teacher::authorize(&env.store, std::slice::from_ref(&letter), "reference", "tester", false).unwrap();
    let notes = Mutex::new(Vec::new());
    let shared = Mutex::new(env.store);
    let report = teacher::run_batch(&shared, auth, KEY, &|_, _, msg| notes.lock().unwrap().push(msg.to_owned()), &AtomicBool::new(false)).unwrap();
    assert_eq!(seen.lock().unwrap().len(), 2);
    assert!(report.failed[0].reason.contains("high demand"), "{report:?}");
    assert!(notes.lock().unwrap().iter().any(|n| n.contains("waiting")), "progress shows the retry wait");
    let runs = teacher::runs(&shared.into_inner().unwrap(), &letter).unwrap();
    assert!(runs[0].error.as_deref().unwrap().contains("UNAVAILABLE"));
}

#[test]
fn connection_check_sends_no_letter_content() {
    let ok = serde_json::json!({ "candidates": [{ "content": { "parts": [{ "text": "OK" }] } }] }).to_string();
    let (url, seen) = mock_gemini(vec![(200, ok), (503, OVERLOADED.into())]);
    let cfg = TeacherConfig { base_url: url, ..TeacherConfig::default() };
    assert!(teacher::check_connection(&cfg, KEY).unwrap().contains("\"OK\""));
    let err = teacher::check_connection(&cfg, KEY).unwrap_err().to_string();
    assert!(err.contains("503") && err.contains("high demand"), "{err}");
    let body = &seen.lock().unwrap()[0].body;
    assert!(!body.contains("inlineData"), "text only");
}
