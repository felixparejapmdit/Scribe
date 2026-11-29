#![cfg(feature = "studio")] // Studio-only tools (directive Amendment 1, M12)
//! Milestone 11 gate tests: the Antigravity Desktop exchange (directive Amendment 1), on synthetic data.
//!
//! Export writes images and a manifest only after a recorded authorization; import accepts only the
//! batch's letters and versions, stores raw teacher drafts with provenance, records failures, and
//! importing the same results again changes nothing.

mod common;

use common::*;
use scribe_core::exchange::{self, RESULT_FORMAT};
use scribe_core::{dataset, edit, teacher, transcript};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

fn result_pages(pages: &[usize]) -> Value {
    json!(pages
        .iter()
        .enumerate()
        .map(|(p, n)| json!({
            "page": p + 1,
            "lines": (1..=*n).map(|i| json!({ "text": format!("Linya {i} pahina {}", p + 1), "uncertain": [] })).collect::<Vec<_>>()
        }))
        .collect::<Vec<_>>())
}

fn write_result(dir: &Path, batch: &str, letters: Vec<Value>) {
    let body = json!({ "format": RESULT_FORMAT, "batch": batch, "tool": "Antigravity Desktop", "model": "test-model", "letters": letters });
    // With a byte-order mark, as some Windows editors write.
    fs::write(dir.join(exchange::RESULT_FILE), format!("\u{feff}{body}")).unwrap();
}

fn approved_letters(env: &mut Env) -> Vec<String> {
    two_letter_pdf(&env.inbox.join("bundle.pdf"));
    import_all(env);
    let ids: Vec<String> = lib(env).letters.iter().map(|l| l.id.clone()).collect();
    for id in &ids {
        edit::set_approval(&mut env.store, id, true).unwrap();
    }
    ids
}

#[test]
fn export_needs_the_cloud_switch_approved_letters_and_a_purpose() {
    let mut env = env();
    two_letter_pdf(&env.inbox.join("bundle.pdf"));
    import_all(&mut env);
    let ids: Vec<String> = lib(&env).letters.iter().map(|l| l.id.clone()).collect();
    let err = exchange::export_batch(&env.store, &ids, "reference drafts", "Ana", false).unwrap_err();
    assert!(err.to_string().contains("disabled"), "{err}");
    teacher::set_enabled(&env.store, true).unwrap();
    let err = exchange::export_batch(&env.store, &ids, "reference drafts", "Ana", false).unwrap_err();
    assert!(err.to_string().contains("not approved"), "{err}");
    edit::set_approval(&mut env.store, &ids[0], true).unwrap();
    assert!(exchange::export_batch(&env.store, &ids[..1], " ", "Ana", false).is_err(), "a purpose is required");
    let exchange_dir = env.store.root().join("exchange");
    assert!(!exchange_dir.exists() || fs::read_dir(&exchange_dir).unwrap().next().is_none(), "nothing is written without authorization");
}

#[test]
fn held_out_test_letters_need_a_separate_approval() {
    let mut env = env();
    let ids = approved_letters(&mut env);
    teacher::set_enabled(&env.store, true).unwrap();
    let group = dataset::group_of(&env.store, &ids[1]).unwrap();
    let db = rusqlite::Connection::open(env.store.root().join("db/scribe.sqlite")).unwrap();
    db.execute("INSERT INTO splits (group_key, split) VALUES (?1, 'test')", [&group]).unwrap();
    let err = exchange::export_batch(&env.store, &ids, "reference drafts", "Ana", false).unwrap_err();
    assert!(err.to_string().contains("test set"), "{err}");
    exchange::export_batch(&env.store, &ids, "blind test references", "Ana", true).unwrap();
    let flagged: bool = db.query_row("SELECT includes_test FROM authorizations", [], |r| r.get(0)).unwrap();
    assert!(flagged, "the authorization records that held-out letters were included");
}

#[test]
fn round_trip_stores_raw_drafts_with_provenance_and_is_idempotent() {
    let mut env = env();
    let ids = approved_letters(&mut env);
    teacher::set_enabled(&env.store, true).unwrap();
    let out = exchange::export_batch(&env.store, &ids, "reference drafts", "Ana", false).unwrap();
    assert_eq!((out.letters, out.pages, out.lines), (2, 5, 60), "15 fixture lines per written page, none on the blank page");

    // The folder holds what the manifest lists, with matching checksums, and the instructions.
    let dir = Path::new(&out.dir);
    assert_eq!(dir.file_name().unwrap().to_str(), Some(out.batch.as_str()));
    let manifest: Value = serde_json::from_str(&fs::read_to_string(dir.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["format"], exchange::FORMAT);
    let mut images = 0;
    for letter in manifest["letters"].as_array().unwrap() {
        for page in letter["pages"].as_array().unwrap() {
            for f in std::iter::once(page).chain(page["lines"].as_array().unwrap()) {
                let path = dir.join(f["image"].as_str().unwrap());
                assert_eq!(scribe_core::ingest::sha256_file(&path).unwrap(), f["sha256"].as_str().unwrap());
                images += 1;
            }
        }
    }
    assert_eq!(images, 5 + 60);
    assert!(fs::read_to_string(dir.join("INSTRUCTIONS.md")).unwrap().contains(RESULT_FORMAT));
    let db = rusqlite::Connection::open(env.store.root().join("db/scribe.sqlite")).unwrap();
    let (provider, purpose): (String, String) = db.query_row("SELECT provider, purpose FROM authorizations", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((provider.as_str(), purpose.as_str()), ("antigravity", "reference drafts"));

    let err = exchange::import_results(&env.store, dir).unwrap_err();
    assert!(err.to_string().contains("not found"), "{err}");

    // Letter 1 is complete, letter 2 lacks a page, and one entry is not part of the batch.
    let version = |i: usize| manifest["letters"][i]["version"].clone();
    write_result(
        dir,
        &out.batch,
        vec![
            json!({ "letter": ids[0], "version": version(0), "pages": result_pages(&[15, 15, 0]), "notes": "page 3 is blank" }),
            json!({ "letter": ids[1], "version": version(1), "pages": result_pages(&[15]) }),
            json!({ "letter": "L-not-in-batch", "version": 1, "pages": result_pages(&[1]) }),
        ],
    );
    let r = exchange::import_results(&env.store, dir).unwrap();
    assert_eq!(r.imported, [ids[0].clone()]);
    assert_eq!(r.failed.len(), 1);
    assert!(r.failed[0].reason.contains("expected 2 page(s)"), "{:?}", r.failed);
    assert_eq!(r.skipped.len(), 1, "{:?}", r.skipped);
    assert_eq!(r.model, "test-model");

    let draft = transcript::history(&env.store, &ids[0]).unwrap().remove(0);
    assert_eq!(
        (draft.origin.as_str(), draft.review_status.as_str(), draft.model_id.as_deref()),
        ("teacher", "raw", Some("antigravity: test-model"))
    );
    assert_eq!(draft.transcript.pages[1].lines[14].text, "Linya 15 pahina 2");
    let note = draft.note.unwrap();
    assert!(note.contains(&r.file_sha256) && note.contains("page 3 is blank"), "{note}");
    let runs = teacher::runs(&env.store, &ids[1]).unwrap();
    assert_eq!((runs.len(), runs[0].status.as_str()), (1, "failed"), "the failure is on record");

    // A corrected result imports letter 2; letter 1 is not duplicated.
    write_result(
        dir,
        &out.batch,
        vec![
            json!({ "letter": ids[0], "version": version(0), "pages": result_pages(&[15, 15, 0]) }),
            json!({ "letter": ids[1], "version": version(1), "pages": result_pages(&[15, 15]) }),
        ],
    );
    let r = exchange::import_results(&env.store, dir).unwrap();
    assert_eq!(r.imported, [ids[1].clone()]);
    assert_eq!(r.skipped[0].reason, "already imported");
    assert!(r.missing.is_empty());
    assert_eq!(transcript::history(&env.store, &ids[0]).unwrap().len(), 1);

    // Results that belong to another batch are refused as a whole.
    write_result(dir, "ag-9999", vec![]);
    let err = exchange::import_results(&env.store, dir).unwrap_err();
    assert!(err.to_string().contains("belongs to batch"), "{err}");
}
