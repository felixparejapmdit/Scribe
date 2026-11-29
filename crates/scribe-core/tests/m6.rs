#![cfg(feature = "studio")] // Studio-only tools (directive Amendment 1, M12)
//! Milestone 6 gate tests: model registry integrity, graduation against the Gemini baseline
//! on identical held-out letters, approval-gated promotion and rollback.

mod common;

use common::*;
use scribe_core::models::{self, GraduationConfig};
use scribe_core::transcript::{self, Line, PageText, Transcript};
use scribe_core::{edit, Store};
use std::fs;
use std::path::Path;

fn tr(pages: &[String], lines: &[&[&str]]) -> Transcript {
    Transcript {
        pages: pages
            .iter()
            .zip(lines)
            .map(|(id, ls)| PageText { page_id: id.clone(), lines: ls.iter().map(|t| Line { text: (*t).into(), uncertain: vec![] }).collect() })
            .collect(),
    }
}

fn db(env: &Env) -> rusqlite::Connection {
    rusqlite::Connection::open(env._dir.path().join("data/db/scribe.sqlite")).unwrap()
}

/// Stores a machine transcript directly (the real producers are teacher::run_batch and local inference).
fn machine(env: &Env, letter: &str, origin: &str, model: &str, t: &Transcript) {
    let version: i64 = db(env).query_row("SELECT current_version FROM letters WHERE id = ?1", [letter], |r| r.get(0)).unwrap();
    db(env)
        .execute(
            "INSERT INTO transcripts (letter_id, letter_version, origin, model_id, body, review_status) VALUES (?1, ?2, ?3, ?4, ?5, 'raw')",
            rusqlite::params![letter, version, origin, model, serde_json::to_string(t).unwrap()],
        )
        .unwrap();
}

fn package(dir: &Path, id: &str, synthetic: bool) -> std::path::PathBuf {
    let p = dir.join(id);
    fs::create_dir_all(&p).unwrap();
    fs::write(p.join("weights.bin"), format!("weights of {id}")).unwrap();
    let sha = scribe_core::ingest::sha256_file(&p.join("weights.bin")).unwrap();
    let pkg = serde_json::json!({
        "format": "scribe-model/1", "id": id, "architecture": "test", "base": "microsoft/trocr-base-handwritten",
        "base_revision": "x", "snapshot_sha256": "y", "synthetic_data": synthetic, "files": { "weights.bin": sha }
    });
    fs::write(p.join("model.json"), pkg.to_string()).unwrap();
    p
}

/// Two approved letters in the locked test split, each with a human reference and a Gemini transcript.
fn setup() -> (Env, Vec<(String, Vec<String>)>) {
    let mut env = env();
    two_letter_pdf(&env.inbox.join("bundle.pdf"));
    import_all(&mut env);
    let letters: Vec<(String, Vec<String>)> = lib(&env).letters.iter().map(|l| (l.id.clone(), page_ids(l))).collect();
    for (id, _) in &letters {
        edit::set_approval(&mut env.store, id, true).unwrap();
        db(&env).execute("INSERT INTO splits (group_key, split) VALUES (?1, 'test')", [format!("letter:{id}")]).unwrap();
    }
    let (a, pa) = &letters[0];
    let (b, pb) = &letters[1];
    transcript::manual(&env.store, a, &tr(pa, &[&["Mahal kong Ina,", "Sumusulat po ako"], &["Ang inyong anak,"], &[]]), "Ana").unwrap();
    transcript::manual(&env.store, b, &tr(pb, &[&["Ginoong Santos,"], &["Lubos na gumagalang"]]), "Ana").unwrap();
    machine(&env, a, "teacher", "gemini-3.8-flash", &tr(pa, &[&["Mahal kong Ina", "Sumusulat po aka"], &["Ang inyong anak,"], &[]]));
    machine(&env, b, "teacher", "gemini-3.8-flash", &tr(pb, &[&["Ginoong Santos,"], &["Lubos na gumagalang"]]));
    GraduationConfig { min_test_letters: 2, min_test_lines: 4, ..GraduationConfig::default() }.save(&env.store).unwrap();
    (env, letters)
}

fn student(env: &Env, letters: &[(String, Vec<String>)], model: &str, good: bool) {
    let (a, pa) = &letters[0];
    let (b, pb) = &letters[1];
    let first = if good { "Mahal kong Ina," } else { "Mahal kong ina" };
    machine(env, a, "student", model, &tr(pa, &[&[first, "Sumusulat po ako"], &["Ang inyong anak,"], &[]]));
    machine(env, b, "student", model, &tr(pb, &[&["Ginoong Santos,"], &[if good { "Lubos na gumagalang" } else { "Lubos ng gumagalang" }]]));
}

fn register(store: &Store, root: &Path, id: &str, synthetic: bool) {
    models::register(store, &package(root, id, synthetic), "Ana").unwrap();
}

#[test]
fn graduation_compares_with_gemini_on_identical_letters() {
    let (env, letters) = setup();
    let pkgs = tempfile::tempdir().unwrap();
    register(&env.store, pkgs.path(), "student-good", false);
    student(&env, &letters, "student-good", true);
    let report = models::graduate(&env.store, "student-good", "Ana").unwrap();
    assert!(report.passed, "{:#?}", report.checks);
    assert_eq!(report.test_letters, 2);
    assert_eq!(report.teacher_coverage, (2, 2));
    let (s, t) = (report.strict.student.unwrap(), report.strict.teacher.unwrap());
    assert_eq!(s.cer, 0.0);
    assert!(t.cer > 0.0, "Gemini made 2 character errors in the fixture");

    register(&env.store, pkgs.path(), "student-weak", false);
    student(&env, &letters, "student-weak", false);
    let weak = models::graduate(&env.store, "student-weak", "Ana").unwrap();
    assert!(!weak.passed);
    assert!(weak.checks.iter().any(|c| c.name == "versus Gemini" && !c.passed), "{:#?}", weak.checks);
    assert!(models::approve_and_activate(&env.store, "student-weak", "Ana").is_err(), "failing report blocks promotion");
}

#[test]
fn promotion_needs_a_passing_report_and_approver_and_can_roll_back() {
    let (env, letters) = setup();
    let pkgs = tempfile::tempdir().unwrap();
    register(&env.store, pkgs.path(), "m1", false);
    assert!(models::approve_and_activate(&env.store, "m1", "Ana").is_err(), "no report yet");
    student(&env, &letters, "m1", true);
    assert!(models::graduate(&env.store, "m1", "Ana").unwrap().passed);
    assert!(models::approve_and_activate(&env.store, "m1", "").is_err(), "approver required");
    models::approve_and_activate(&env.store, "m1", "Ana").unwrap();
    assert_eq!(models::active(&env.store).unwrap().as_deref(), Some("m1"));

    register(&env.store, pkgs.path(), "m2", false);
    student(&env, &letters, "m2", true);
    let r2 = models::graduate(&env.store, "m2", "Ana").unwrap();
    assert_eq!(r2.previous_model.as_deref(), Some("m1"), "compared with the active model");
    models::approve_and_activate(&env.store, "m2", "Ana").unwrap();
    assert_eq!(models::rollback(&env.store, "Ana").unwrap().as_deref(), Some("m1"));
    assert_eq!(models::active(&env.store).unwrap().as_deref(), Some("m1"));
    assert!(models::reject(&env.store, "m1", "Ana", "test").is_err(), "cannot reject the active model");
    let listed = models::list(&env.store).unwrap();
    assert_eq!(listed.iter().filter(|m| m.active).count(), 1);
}

#[test]
fn synthetic_tampered_or_incomplete_candidates_never_pass() {
    let (env, letters) = setup();
    let pkgs = tempfile::tempdir().unwrap();
    register(&env.store, pkgs.path(), "synthetic", true);
    student(&env, &letters, "synthetic", true);
    let r = models::graduate(&env.store, "synthetic", "Ana").unwrap();
    assert!(!r.passed && r.checks.iter().any(|c| c.name == "real data" && !c.passed));

    register(&env.store, pkgs.path(), "untested", false);
    let r = models::graduate(&env.store, "untested", "Ana").unwrap();
    assert!(r.checks.iter().any(|c| c.name == "local transcriptions" && !c.passed));

    register(&env.store, pkgs.path(), "tampered", false);
    student(&env, &letters, "tampered", true);
    let weights = env.store.root().join("models/tampered/weights.bin");
    let mut perms = fs::metadata(&weights).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    fs::set_permissions(&weights, perms).unwrap();
    fs::write(&weights, "altered").unwrap();
    assert!(models::verify(&env.store, "tampered").is_err());
    let r = models::graduate(&env.store, "tampered", "Ana").unwrap();
    assert!(r.checks.iter().any(|c| c.name == "integrity" && !c.passed));

    // A package whose file does not match its manifest is refused at registration.
    let bad = package(pkgs.path(), "bad", false);
    fs::write(bad.join("weights.bin"), "different").unwrap();
    assert!(models::register(&env.store, &bad, "Ana").is_err());
}

#[test]
fn missing_gemini_baseline_blocks_graduation() {
    let (env, letters) = setup();
    // Remove the baseline for one letter by changing its pages (a split): the teacher transcript
    // covered two pages and no longer applies. (Rotation, crop and straightening would not do
    // this: they change geometry, not text, so earlier transcripts stay valid.)
    let mut store = Store::open(env.store.root()).unwrap();
    let (b, pb) = &letters[1];
    edit::split(&mut store, b, 1).unwrap();
    edit::set_approval(&mut store, b, true).unwrap();
    transcript::manual(&store, b, &tr(&pb[..1], &[&["Ginoong Santos,"]]), "Ana").unwrap();
    let pkgs = tempfile::tempdir().unwrap();
    register(&store, pkgs.path(), "m", false);
    student(&env, &letters, "m", true);
    let r = models::graduate(&store, "m", "Ana").unwrap();
    assert!(r.checks.iter().any(|c| c.name == "Gemini baseline" && !c.passed), "{:#?}", r.checks);
    assert!(!r.passed);
}
