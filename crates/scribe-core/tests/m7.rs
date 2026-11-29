//! Milestone 7 gate tests: offline Rust inference plumbing.
//!
//! Uses a tiny, randomly initialised TrOCR with the real architecture and file layout, so these
//! tests prove loading, integrity checks, preprocessing, the KV-cache decode loop, line cropping,
//! transcript storage, cancellation and the active-model rule. They say nothing about accuracy;
//! parity with the Python model is checked separately (training/parity.py) with real weights.

mod common;

use common::*;
use scribe_core::{infer, models, transcript};
use std::fs;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

#[test]
fn decodes_byte_level_tokens() {
    let pkgs = tempfile::tempdir().unwrap();
    let dir = tiny_package(pkgs.path(), "tiny");
    let student = infer::Student::load(&dir, "tiny", 6).unwrap();
    assert_eq!(student.decode_tokens(&[0, 4, 5, 6, 5, 7, 8, 9, 10, 11, 2]), "Mahal kong");
}

#[test]
fn built_in_model_works_without_registry_but_only_in_experimental_mode() {
    let mut env = env();
    two_letter_pdf(&env.inbox.join("bundle.pdf"));
    import_all(&mut env);
    let letters: Vec<String> = lib(&env).letters.iter().map(|l| l.id.clone()).collect();
    let pkgs = tempfile::tempdir().unwrap();
    let dir = tiny_package(pkgs.path(), models::BUILTIN_ID);
    std::env::set_var("SCRIBE_BUILTIN_MODEL_DIR", &dir); // only BUILTIN_ID lookups read this variable
    assert_eq!(models::builtin().unwrap().id, models::BUILTIN_ID);

    let mut student = infer::load_model(&env.store, models::BUILTIN_ID).unwrap(); // not registered
    let shared = Mutex::new(env.store);
    let no = AtomicBool::new(false);
    let err = infer::transcribe(&shared, &mut student, &letters, false, &|_, _, _| {}, &no).unwrap_err();
    assert!(err.to_string().contains("active"), "{err}");
    let report = infer::transcribe(&shared, &mut student, &letters, true, &|_, _, _| {}, &no).unwrap();
    assert_eq!(report.transcribed.len(), 2, "{report:?}");
    let store = shared.into_inner().unwrap();
    let t = transcript::history(&store, &letters[0]).unwrap().remove(0);
    assert_eq!(t.model_id.as_deref(), Some(models::BUILTIN_ID));
    assert!(t.note.unwrap().contains("EXPERIMENTAL"));
    #[cfg(feature = "studio")]
    {
        let listed = models::list(&store).unwrap();
        assert!(listed.iter().any(|m| m.id == models::BUILTIN_ID && m.status == "candidate" && !m.active), "recorded as a candidate on first use");
        // The reserved ID cannot be registered.
        assert!(models::register(&store, &dir, "Ana").unwrap_err().to_string().contains("reserved"));
    }

    // A modified built-in file is refused.
    fs::write(dir.join("vocab.json"), "{}").unwrap();
    assert!(infer::load_model(&store, models::BUILTIN_ID).is_err());
    std::env::remove_var("SCRIBE_BUILTIN_MODEL_DIR");
}

#[cfg(feature = "studio")] // registers a candidate
#[test]
fn transcribes_letters_offline_with_integrity_and_active_model_rules() {
    let mut env = env();
    two_letter_pdf(&env.inbox.join("bundle.pdf"));
    import_all(&mut env);
    let letters: Vec<String> = lib(&env).letters.iter().map(|l| l.id.clone()).collect();
    let pkgs = tempfile::tempdir().unwrap();
    models::register(&env.store, &tiny_package(pkgs.path(), "tiny"), "Ana").unwrap();
    let mut student = infer::load_model(&env.store, "tiny").unwrap();
    let shared = Mutex::new(env.store);
    let no = AtomicBool::new(false);

    let err = infer::transcribe(&shared, &mut student, &letters, false, &|_, _, _| {}, &no).unwrap_err();
    assert!(err.to_string().contains("active"), "{err}");

    let report = infer::transcribe(&shared, &mut student, &letters, true, &|_, _, _| {}, &no).unwrap();
    assert_eq!(report.transcribed.len(), 2, "{report:?}");
    assert_eq!((report.pages, report.lines), (5, 60), "15 fixture lines per written page, none on the blank page");
    let store = shared.into_inner().unwrap();
    let t = transcript::history(&store, &letters[0]).unwrap().remove(0);
    assert_eq!((t.origin.as_str(), t.model_id.as_deref(), t.review_status.as_str()), ("student", Some("tiny"), "raw"));
    assert!(t.note.unwrap().contains("EXPERIMENTAL"));
    assert_eq!(t.transcript.pages.iter().map(|p| p.lines.len()).collect::<Vec<_>>(), [15, 15, 0]);
    let runs: i64 = rusqlite::Connection::open(store.root().join("db/scribe.sqlite"))
        .unwrap()
        .query_row("SELECT COUNT(*) FROM inference_runs WHERE experimental = 1", [], |r| r.get(0))
        .unwrap();
    assert_eq!(runs, 1);

    // Cancellation before the first letter transcribes nothing.
    let shared = Mutex::new(store);
    let cancelled = infer::transcribe(&shared, &mut student, &letters, true, &|_, _, _| {}, &AtomicBool::new(true)).unwrap();
    assert_eq!((cancelled.transcribed.len(), cancelled.cancelled), (0, 2));
    let store = shared.into_inner().unwrap();

    // A modified weight file is refused before loading.
    let weights = store.root().join("models/tiny/model.safetensors");
    let mut perms = fs::metadata(&weights).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    fs::set_permissions(&weights, perms).unwrap();
    let mut bytes = fs::read(&weights).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 0xFF;
    fs::write(&weights, bytes).unwrap();
    assert!(infer::load_model(&store, "tiny").is_err());
}
