//! Milestone 9 gate tests: exports, backup and verified restore, search, storage guardrails.

mod common;

use common::*;
use scribe_core::render::PdfEngine;
use scribe_core::transcript::{self, Line, PageText, Transcript};
use scribe_core::{backup, edit, export, library, storage, Store};
use std::fs;
use std::io::Read;

const HISTORICAL: &str = "Mahal kong Niño, ang mg\u{303}a liham";

/// Letter 1 of the fixture with a verified manual transcript using historical spelling.
fn verified(env: &mut Env) -> String {
    two_letter_pdf(&env.inbox.join("Bundle, 1952.pdf"));
    import_all(env);
    let l = lib(env).letters[0].clone();
    edit::set_approval(&mut env.store, &l.id, true).unwrap();
    let t = Transcript {
        pages: page_ids(&l)
            .into_iter()
            .enumerate()
            .map(|(i, id)| PageText {
                page_id: id,
                lines: if i == 0 { vec![Line { text: HISTORICAL.into(), uncertain: vec![] }, Line { text: "\"Salamat\" & <paalam>".into(), uncertain: vec![] }] } else { vec![] },
            })
            .collect(),
    };
    transcript::manual(&env.store, &l.id, &t, "Ana").unwrap();
    l.id
}

#[test]
fn exports_preserve_text_and_provenance_in_every_format() {
    let mut env = env();
    let letter = verified(&mut env);
    let out = tempfile::tempdir().unwrap();

    let txt = export::letter_txt(&env.store, &letter).unwrap();
    assert!(txt.contains(HISTORICAL) && txt.contains("verified by Ana") && txt.contains("Bundle, 1952.pdf p.1"));

    let json = export::letter_json(&env.store, &letter).unwrap();
    assert_eq!(json["schema"], "scribe-letter-export/1");
    assert_eq!(json["transcript"]["transcript"]["pages"][0]["lines"][0]["text"], HISTORICAL);

    let docx_path = out.path().join("letter.docx");
    export::export_letter(&env.store, &letter, &docx_path).unwrap();
    let mut zip = zip::ZipArchive::new(fs::File::open(&docx_path).unwrap()).unwrap();
    let mut xml = String::new();
    zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
    assert!(xml.contains(HISTORICAL));
    assert!(xml.contains("&quot;Salamat&quot; &amp; &lt;paalam&gt;"), "XML-escaped");
    assert!(zip.by_name("[Content_Types].xml").is_ok());

    let pdf_path = out.path().join("letter.pdf");
    export::export_letter(&env.store, &letter, &pdf_path).unwrap();
    assert!(fs::read(&pdf_path).unwrap().starts_with(b"%PDF"));
    assert_eq!(PdfEngine::get().unwrap().page_sizes(&pdf_path).unwrap().len(), 1, "PDFium reopens the export");

    assert!(export::export_letter(&env.store, &letter, &out.path().join("letter.exe")).is_err());
    assert!(!out.path().join("letter.scribe-partial").exists());

    let csv = export::library_csv(&env.store).unwrap();
    let mut rows = csv.lines();
    assert!(rows.next().unwrap().contains("letter_id,version,source"));
    assert!(csv.contains("\"Bundle, 1952.pdf p.1"), "fields with commas are quoted");
    assert!(csv.contains(",none,"), "letter 2 has no transcript");
}

#[test]
fn unverified_drafts_are_labelled() {
    let mut env = env();
    two_letter_pdf(&env.inbox.join("b.pdf"));
    import_all(&mut env);
    let l = lib(&env).letters[1].clone();
    let db = rusqlite::Connection::open(env.store.root().join("db/scribe.sqlite")).unwrap();
    let t = Transcript { pages: page_ids(&l).into_iter().map(|id| PageText { page_id: id, lines: vec![Line { text: "machine".into(), uncertain: vec![] }] }).collect() };
    db.execute(
        "INSERT INTO transcripts (letter_id, letter_version, origin, model_id, body, review_status) VALUES (?1, 1, 'teacher', 'g', ?2, 'raw')",
        rusqlite::params![l.id, serde_json::to_string(&t).unwrap()],
    )
    .unwrap();
    assert!(export::letter_txt(&env.store, &l.id).unwrap().contains("UNVERIFIED Gemini (cloud) draft"));
}

#[test]
fn backup_restores_exactly_and_detects_tampering() {
    let mut env = env();
    let letter = verified(&mut env);
    let dest = tempfile::tempdir().unwrap();
    assert!(backup::create(&env.store, dest.path(), "").is_err(), "who made it is recorded");
    assert!(backup::create(&env.store, &env.store.root().join("inside"), "Ana").is_err(), "not inside the data folder");
    let b = backup::create(&env.store, dest.path(), "Ana").unwrap();
    assert!(b.warning.is_some(), "temp dir is on the same drive: warn that it is not disaster recovery");
    let dir = std::path::PathBuf::from(&b.dir);
    backup::verify(&dir).unwrap();

    let target = tempfile::tempdir().unwrap();
    let restored_root = target.path().join("restored");
    let restored = backup::restore(&dir, &restored_root).unwrap();
    let (a, r) = (library::library(&env.store).unwrap(), library::library(&restored).unwrap());
    assert_eq!(a.letters.iter().map(|l| &l.id).collect::<Vec<_>>(), r.letters.iter().map(|l| &l.id).collect::<Vec<_>>());
    assert_eq!(transcript::history(&restored, &letter).unwrap()[0].transcript.pages[0].lines[0].text, HISTORICAL);
    assert_eq!(fs::read_dir(restored.originals_dir()).unwrap().count(), 1);
    assert!(backup::restore(&dir, &restored_root).is_err(), "never overwrites existing data");

    let original = fs::read_dir(dir.join("originals")).unwrap().next().unwrap().unwrap().path();
    let mut perms = fs::metadata(&original).unwrap().permissions();
    assert!(perms.readonly(), "backed-up originals stay read-only");
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    fs::set_permissions(&original, perms).unwrap();
    fs::write(&original, b"tampered").unwrap();
    assert!(backup::verify(&dir).is_err());
    assert!(backup::restore(&dir, &target.path().join("again")).is_err());
}

#[test]
fn search_finds_text_sources_and_ids_literally() {
    let mut env = env();
    let letter = verified(&mut env);
    assert_eq!(library::search(&env.store, "niño").unwrap(), std::slice::from_ref(&letter), "case-insensitive for ASCII, exact for ñ");
    assert_eq!(library::search(&env.store, "Bundle, 1952").unwrap().len(), 2, "both letters come from that file");
    assert_eq!(library::search(&env.store, &letter[..12]).unwrap().len(), 2);
    assert!(library::search(&env.store, "%").unwrap().is_empty(), "wildcards are literal");
    assert!(library::search(&env.store, "   ").unwrap().is_empty());
}

#[test]
fn storage_guardrails_and_cache_trimming() {
    let env = env();
    let usage = storage::usage(&env.store).unwrap();
    assert_eq!(usage.categories.len(), storage::CATEGORIES.len());
    assert!(storage::ensure_headroom(env.store.root(), u64::MAX / 4, "test").is_err());
    let cache = env.store.cache_dir();
    for i in 0..10 {
        fs::write(cache.join(format!("p{i}.jpg")), vec![0u8; 1000]).unwrap();
    }
    scribe_core::render::trim_cache(&cache, 5000);
    let left: u64 = fs::read_dir(&cache).unwrap().map(|e| e.unwrap().metadata().unwrap().len()).sum();
    assert!(left <= 4000, "trimmed to 80% of the cap, got {left}");
    storage::clear_cache(&env.store).unwrap();
    assert_eq!(fs::read_dir(&cache).unwrap().count(), 0);
    assert!(Store::open(env.store.root()).is_ok());
}
