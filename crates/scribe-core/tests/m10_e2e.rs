#![cfg(feature = "studio")] // Studio-only tools (directive Amendment 1, M12)
//! Milestone 10 end-to-end test: the whole Scribe workflow in one pass, on synthetic data.
//!
//! import -> segmentation review -> authorized Gemini batch (local mock) -> human correction ->
//! line layouts and permissions -> grouped snapshot -> model registration -> OFFLINE local
//! transcription -> graduation -> export -> backup -> verified restore.
//! The model is a tiny random-weight TrOCR, so graduation must (correctly) refuse it.

mod common;

use common::*;
use scribe_core::dataset::{self, LetterMeta};
use scribe_core::ingest::ScanStatus;
use scribe_core::teacher::{self, TeacherConfig};
use scribe_core::transcript::{self, Line, PageText, Transcript};
use scribe_core::{backup, edit, export, infer, ingest, lines, models, Store};
use serde_json::json;
use std::fs;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

fn gemini_lines(pages: &[usize]) -> serde_json::Value {
    json!({ "pages": pages.iter().enumerate().map(|(p, n)| json!({
        "page": p + 1,
        "lines": (1..=*n).map(|i| json!({ "text": format!("Linya {i} pahina {}", p + 1) })).collect::<Vec<_>>()
    })).collect::<Vec<_>>() })
}

#[test]
fn full_workflow_from_import_to_restore() {
    let mut env = env();

    // 1. Import: one good bundle, a duplicate copy and a damaged file.
    two_letter_pdf(&env.inbox.join("Bundle A.pdf"));
    fs::copy(env.inbox.join("Bundle A.pdf"), env.inbox.join("Bundle A (copy).pdf")).unwrap();
    fs::write(env.inbox.join("damaged.pdf"), b"%PDF-1.4\ntruncated").unwrap();
    let preview = ingest::scan_folder(&env.store, &env.inbox).unwrap();
    assert_eq!(preview.new_count, 1);
    assert!(preview.files.iter().any(|f| f.status == ScanStatus::DuplicateInFolder));
    assert!(preview.files.iter().any(|f| f.status == ScanStatus::Rejected));
    import_all(&mut env);
    let letters: Vec<(String, Vec<String>)> = lib(&env).letters.iter().map(|l| (l.id.clone(), page_ids(l))).collect();
    assert_eq!(letters.len(), 2);

    // 2. Segmentation review: approve both proposed letters.
    for (id, _) in &letters {
        edit::set_approval(&mut env.store, id, true).unwrap();
    }

    // 3. Writer groups, permissions and grouped splits first: letter 2 is held out for testing.
    let db = rusqlite::Connection::open(env.store.root().join("db/scribe.sqlite")).unwrap();
    for (n, (id, _)) in letters.iter().enumerate() {
        let meta = LetterMeta { writer_group: Some(format!("W-{n}")), training_allowed: true, ..Default::default() };
        dataset::set_meta(&env.store, id, &meta, "Ana").unwrap();
        db.execute("INSERT INTO splits (group_key, split) VALUES (?1, ?2)", [format!("writer:W-{n}"), (if n == 0 { "train" } else { "test" }).into()]).unwrap();
    }

    // 4. Authorized Gemini batch against a local stand-in. The test letter is held back from AI drafts.
    let (url, seen) = mock_gemini(vec![(200, gemini_reply(&gemini_lines(&[15, 15, 0]))), (200, gemini_reply(&gemini_lines(&[15, 15])))]);
    TeacherConfig { base_url: url, backoff_ms: 10, ..TeacherConfig::default() }.save(&env.store).unwrap();
    teacher::set_enabled(&env.store, true).unwrap();
    let ids: Vec<String> = letters.iter().map(|l| l.0.clone()).collect();
    assert!(teacher::authorize(&env.store, &ids, "reference transcription", "Ana", false).is_err(), "the test letter is held back");
    let batch = |store: Store, letters: &[String], purpose: &str, include_test: bool| -> Store {
        let auth = teacher::authorize(&store, letters, purpose, "Ana", include_test).unwrap();
        let shared = Mutex::new(store);
        let report = teacher::run_batch(&shared, auth, "local-test-key", &|_, _, _| {}, &AtomicBool::new(false)).unwrap();
        assert_eq!(report.transcribed.len(), 1, "{report:?}");
        shared.into_inner().unwrap()
    };
    env.store = batch(env.store, &ids[..1], "reference transcription", false);

    // 5. The test letter's reference is typed blind; only then, under a separate approval, Gemini reads it
    //    as the graduation baseline. Human correction of the training draft; line layouts for both.
    let blind = Transcript {
        pages: (1..=2)
            .zip(&letters[1].1)
            .map(|(p, id)| PageText { page_id: id.clone(), lines: (1..=15).map(|i| Line { text: format!("Linya {i} pahina {p}"), uncertain: vec![] }).collect() })
            .collect(),
    };
    transcript::manual(&env.store, &letters[1].0, &blind, "Ana").unwrap();
    env.store = batch(env.store, &ids[1..], "Gemini baseline for graduation, after the blind reference", true);
    teacher::set_enabled(&env.store, false).unwrap(); // from here on, everything is offline
    let draft = transcript::history(&env.store, &letters[0].0).unwrap().remove(0);
    let mut fixed = draft.transcript.clone();
    fixed.pages[0].lines[0] = Line { text: "Mahal kong Ina,".into(), uncertain: vec![] };
    transcript::review(&env.store, draft.id, &fixed, "corrected", "Ana", None).unwrap();
    for (id, pages) in &letters {
        for p in pages {
            let bands = lines::layout(&env.store, id, p).unwrap().bands;
            lines::save_layout(&env.store, id, p, &bands, "Ana").unwrap();
        }
    }
    let snap = dataset::create_snapshot(&env.store, "Ana").unwrap();
    assert_eq!((snap.samples["train"], snap.samples["test"]), (30, 30), "{snap:?}");
    let train = fs::read_to_string(std::path::Path::new(&snap.dir).join("train.jsonl")).unwrap();
    assert!(train.contains("Mahal kong Ina,") && !train.contains("Linya 1 pahina 1\""), "corrected text is the target");

    // 6. A model package is registered as a candidate (training itself is exercised in m8).
    let pkgs = tempfile::tempdir().unwrap();
    models::register(&env.store, &tiny_package(pkgs.path(), "e2e-tiny"), "Ana").unwrap();
    models::GraduationConfig { min_test_letters: 1, min_test_lines: 1, ..Default::default() }.save(&env.store).unwrap();

    // 7. Offline local transcription of the held-out test letters.
    let test_ids: Vec<String> = models::test_letters(&env.store).unwrap().into_iter().map(|t| t.id).collect();
    assert_eq!(test_ids, [letters[1].0.clone()]);
    let mut student = infer::load_model(&env.store, "e2e-tiny").unwrap();
    let shared = Mutex::new(env.store);
    let local = infer::transcribe(&shared, &mut student, &test_ids, true, &|_, _, _| {}, &AtomicBool::new(false)).unwrap();
    env.store = shared.into_inner().unwrap();
    assert_eq!((local.transcribed.len(), local.lines), (1, 30));
    assert_eq!(seen.lock().unwrap().len(), 2, "no network request after the authorized Gemini batch");

    // 8. Graduation compares against Gemini on the same letter and refuses this model.
    let grad = models::graduate(&env.store, "e2e-tiny", "Ana").unwrap();
    assert!(!grad.passed);
    assert_eq!(grad.teacher_coverage, (1, 1));
    assert!(grad.checks.iter().any(|c| c.name == "CER target" && !c.passed), "{:#?}", grad.checks);
    assert!(models::approve_and_activate(&env.store, "e2e-tiny", "Ana").is_err());
    assert_eq!(models::active(&env.store).unwrap(), None);

    // 9. Exports of the verified letter.
    let out = tempfile::tempdir().unwrap();
    for ext in ["txt", "json", "docx", "pdf"] {
        export::export_letter(&env.store, &letters[0].0, &out.path().join(format!("letter.{ext}"))).unwrap();
    }
    assert!(fs::read_to_string(out.path().join("letter.txt")).unwrap().contains("corrected by Ana"));

    // 10. Backup and verified restore reproduce the library, transcripts and model registry.
    let bdir = tempfile::tempdir().unwrap();
    let b = backup::create(&env.store, bdir.path(), "Ana").unwrap();
    let rdir = tempfile::tempdir().unwrap();
    let restored: Store = backup::restore(std::path::Path::new(&b.dir), &rdir.path().join("lib")).unwrap();
    assert_eq!(transcript::history(&restored, &letters[1].0).unwrap().len(), transcript::history(&env.store, &letters[1].0).unwrap().len());
    assert!(models::verify(&restored, "e2e-tiny").is_ok(), "restored model files still match their checksums");
    let restored_transcript: Transcript = transcript::history(&restored, &letters[0].0).unwrap().last().unwrap().transcript.clone();
    assert_eq!(restored_transcript.pages[0].lines[0].text, "Mahal kong Ina,");
}
