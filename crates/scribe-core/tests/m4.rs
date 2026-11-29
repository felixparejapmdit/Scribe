#![cfg(feature = "studio")] // Studio-only tools (directive Amendment 1, M12)
//! Milestone 4 gate tests: human verification, line layouts, grouped splits, immutable snapshots.

mod common;

use common::*;
use scribe_core::dataset::{self, LetterMeta};
use scribe_core::lines;
use scribe_core::transcript::{self, Line, PageText, Transcript};
use scribe_core::edit;
use std::collections::BTreeMap;
use std::fs;

/// Letter 1 of the fixture: 2 written pages (15 ink lines each) and a blank page.
fn transcript_for(pages: &[String]) -> Transcript {
    Transcript {
        pages: pages
            .iter()
            .enumerate()
            .map(|(p, id)| PageText {
                page_id: id.clone(),
                lines: if p == 2 { vec![] } else { (1..=15).map(|n| Line { text: format!("Linya {n} ng pahina {}", p + 1), uncertain: vec![] }).collect() },
            })
            .collect(),
    }
}

fn prepared(env: &mut Env) -> (String, Vec<String>) {
    two_letter_pdf(&env.inbox.join("bundle.pdf"));
    import_all(env);
    let l = lib(env).letters[0].clone();
    edit::set_approval(&mut env.store, &l.id, true).unwrap();
    let ids = page_ids(&l);
    (l.id, ids)
}

#[test]
fn detection_finds_the_fixture_lines() {
    let mut env = env();
    let (letter, pages) = prepared(&mut env);
    let layout = lines::layout(&env.store, &letter, &pages[0]).unwrap();
    assert_eq!(layout.source, "auto");
    assert_eq!(layout.bands.len(), 15, "{:?}", layout.bands);
    assert!(lines::layout(&env.store, &letter, &pages[2]).unwrap().bands.is_empty(), "blank page");
}

#[test]
fn layouts_are_saved_per_version_and_validated() {
    let mut env = env();
    let (letter, pages) = prepared(&mut env);
    assert!(lines::save_layout(&env.store, &letter, &pages[0], &[[0.3, 0.2]], "Ana").is_err());
    assert!(lines::save_layout(&env.store, &letter, &pages[0], &[[0.1, 0.2]], "").is_err());
    lines::save_layout(&env.store, &letter, &pages[0], &[[0.1, 0.2], [0.25, 0.3]], "Ana").unwrap();
    let saved = lines::layout(&env.store, &letter, &pages[0]).unwrap();
    assert_eq!((saved.source.as_str(), saved.bands.len()), ("human", 2));
    // Rotating the page creates a new letter version: the old layout no longer applies.
    edit::set_rotation(&mut env.store, &letter, &pages[0], 180).unwrap();
    assert_eq!(lines::layout(&env.store, &letter, &pages[0]).unwrap().source, "auto");
}

#[test]
fn writer_group_is_fixed_once_split() {
    let mut env = env();
    let (letter, pages) = prepared(&mut env);
    let mut m = LetterMeta { writer_group: Some("W-01".into()), training_allowed: true, ..Default::default() };
    m.categories.insert("style".into(), "cursive".into());
    dataset::set_meta(&env.store, &letter, &m, "Ana").unwrap();
    let t = transcript_for(&pages);
    transcript::manual(&env.store, &letter, &t, "Ana").unwrap();
    dataset::create_snapshot(&env.store, "Ana").unwrap();
    assert!(dataset::meta(&env.store, &letter).unwrap().split.is_some());
    m.writer_group = Some("W-02".into());
    assert!(dataset::set_meta(&env.store, &letter, &m, "Ana").is_err());
    m.writer_group = Some("W-01".into());
    m.training_allowed = false;
    assert!(dataset::set_meta(&env.store, &letter, &m, "Ana").is_ok(), "other fields stay editable");
}

#[test]
fn snapshot_contains_only_verified_aligned_lines_and_isolates_test() {
    let mut env = env();
    let (letter, pages) = prepared(&mut env);
    let meta = LetterMeta { training_allowed: true, categories: BTreeMap::new(), ..Default::default() };
    dataset::set_meta(&env.store, &letter, &meta, "Ana").unwrap();

    // No human transcript yet: nothing to export.
    let empty = dataset::create_snapshot(&env.store, "Ana").unwrap();
    assert_eq!(empty.samples.values().sum::<usize>(), 0);

    let mut t = transcript_for(&pages);
    t.pages[0].lines[4].text = "Ang [illegible] dito".into();
    transcript::manual(&env.store, &letter, &t, "Ana").unwrap();
    // Page 1 layout saved from detection (15 bands); page 2 deliberately saved with the wrong count.
    let auto = lines::layout(&env.store, &letter, &pages[0]).unwrap();
    lines::save_layout(&env.store, &letter, &pages[0], &auto.bands, "Ana").unwrap();
    let auto2 = lines::layout(&env.store, &letter, &pages[1]).unwrap();
    lines::save_layout(&env.store, &letter, &pages[1], &auto2.bands[..14], "Ana").unwrap();

    let snap = dataset::create_snapshot(&env.store, "Ana").unwrap();
    assert_eq!(snap.version, 2);
    let split = dataset::split_of_letter(&env.store, &letter).unwrap().unwrap();
    assert_eq!(snap.samples[&split], 14, "15 lines on page 1 minus the [illegible] one: {snap:?}");
    assert!(snap.excluded.iter().any(|e| e.reason.contains("14 line bands but 15")));
    assert!(snap.excluded.iter().any(|e| e.reason.contains("[illegible]")));

    let dir = std::path::PathBuf::from(&snap.dir);
    let rows: Vec<serde_json::Value> =
        fs::read_to_string(dir.join(format!("{split}.jsonl"))).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(rows.len(), 14);
    for r in &rows {
        assert!(dir.join(r["image"].as_str().unwrap()).exists());
        assert_eq!(r["split"], split.as_str());
        assert!(!r["text"].as_str().unwrap().contains("[illegible]"));
    }
    for other in ["train", "val", "test"].into_iter().filter(|s| *s != split) {
        assert_eq!(fs::read_to_string(dir.join(format!("{other}.jsonl"))).unwrap(), "", "{other} must be empty");
    }
    let manifest: serde_json::Value = serde_json::from_str(&fs::read_to_string(dir.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["schema"], dataset::SCHEMA);
    assert_eq!(manifest["summary"]["manifest_sha256"], snap.manifest_sha256.as_str());

    // Snapshots are immutable and versions never reused.
    let again = dataset::create_snapshot(&env.store, "Ana").unwrap();
    assert_eq!(again.version, 3);
    assert_eq!(again.manifest_sha256, snap.manifest_sha256, "same inputs, same content hash");
    assert_eq!(dataset::split_of_letter(&env.store, &letter).unwrap().unwrap(), split, "split is permanent");
    let status = dataset::status(&env.store).unwrap();
    assert_eq!((status.human_verified, status.snapshots.len()), (1, 3));
}

#[test]
fn machine_drafts_and_unpermitted_letters_never_enter_training() {
    let mut env = env();
    let (letter, pages) = prepared(&mut env);
    let t = transcript_for(&pages);
    let id = transcript::manual(&env.store, &letter, &t, "Ana").unwrap();
    let auto = lines::layout(&env.store, &letter, &pages[0]).unwrap();
    lines::save_layout(&env.store, &letter, &pages[0], &auto.bands, "Ana").unwrap();

    // training_allowed is false by default.
    let snap = dataset::create_snapshot(&env.store, "Ana").unwrap();
    let split = dataset::split_of_letter(&env.store, &letter).unwrap().unwrap();
    if split == "test" {
        assert_eq!(snap.samples["test"], 15, "evaluation-only use does not need training permission");
    } else {
        assert_eq!(snap.samples.values().sum::<usize>(), 0);
        assert!(snap.excluded.iter().any(|e| e.reason == "no training permission"));
    }

    // A later rejection removes the letter.
    transcript::review(&env.store, id, &t, "rejected", "Ben", Some("wrong letter")).unwrap();
    let snap = dataset::create_snapshot(&env.store, "Ana").unwrap();
    assert_eq!(snap.samples.values().sum::<usize>(), 0);
    assert!(snap.excluded.iter().any(|e| e.reason.contains("rejected")));
}
