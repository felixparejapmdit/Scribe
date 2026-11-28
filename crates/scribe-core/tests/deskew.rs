//! Automatic straightening of tilted pages, end to end: import, line detection, editing, undo,
//! and transcripts that stay valid across geometry-only edits.

mod common;

use common::*;
use scribe_core::transcript::{self, Line, PageText, Transcript};
use scribe_core::{edit, export, lines};

const LINES: usize = 20;

/// A lined "handwritten" page photographed at a 4° tilt.
fn tilted_scan(path: &std::path::Path) {
    let page = image::RgbImage::from_fn(1000, 1400, |x, y| {
        let ink = (200..1200).contains(&y) && (y - 200) % 50 < 6 && (90..910).contains(&x) && (x / 9) % 4 != 0;
        image::Rgb(if ink { [25, 25, 70] } else { [238, 232, 218] })
    });
    scribe_core::deskew::rotate(&page, -4.0).save(path).unwrap();
}

#[test]
fn tilted_pages_are_straightened_on_import_and_lines_are_found() {
    let mut env = env();
    tilted_scan(&env.inbox.join("photo.png"));
    import_all(&mut env);
    let l = lib(&env).letters[0].clone();
    let page = &l.pages[0];
    assert!((page.skew - 4.0).abs() <= 0.5, "automatic correction {}", page.skew);
    let straight = lines::layout(&env.store, &l.id, &page.page_id).unwrap().bands.len();
    assert_eq!(straight, LINES, "every line found once the page is straight");

    // Without straightening, the tilted lines blur together.
    edit::set_skew(&mut env.store, &l.id, &page.page_id, 0.0).unwrap();
    let tilted = lines::layout(&env.store, &l.id, &page.page_id).unwrap().bands.len();
    assert_ne!(tilted, LINES, "projection fails on a 4° tilt ({tilted} bands)");

    // "Straighten" measures again and is a single undoable edit.
    let changed = edit::straighten(&mut env.store, &l.id, None).unwrap();
    assert_eq!(changed.len(), 1);
    assert!((changed[0].1 - 4.0).abs() <= 0.3, "{changed:?}");
    assert_eq!(lib(&env).undo.as_deref(), Some("straighten"));
    edit::undo(&mut env.store).unwrap();
    assert_eq!(lib(&env).letters[0].pages[0].skew, 0.0);
    assert!(edit::straighten(&mut env.store, &l.id, None).unwrap().len() == 1);
    assert!(edit::straighten(&mut env.store, &l.id, None).unwrap().is_empty(), "already straight");
    assert!(edit::set_skew(&mut env.store, &l.id, &page.page_id, 25.0).is_err(), "limited to ±15°");
}

#[test]
fn transcripts_survive_rotation_crop_and_straightening() {
    let mut env = env();
    tilted_scan(&env.inbox.join("photo.png"));
    import_all(&mut env);
    let l = lib(&env).letters[0].clone();
    let page = l.pages[0].page_id.clone();
    let t = Transcript { pages: vec![PageText { page_id: page.clone(), lines: vec![Line { text: "Mahal kong Ina,".into(), uncertain: vec![] }] }] };
    let id = transcript::manual(&env.store, &l.id, &t, "Ana").unwrap();

    edit::set_skew(&mut env.store, &l.id, &page, 2.0).unwrap();
    edit::set_rotation(&mut env.store, &l.id, &page, 180).unwrap();
    let now = lib(&env).letters[0].clone();
    assert!(now.version > l.version);
    assert!(now.text_versions.contains(&l.version), "same pages: the earlier transcript still applies");
    assert_eq!(now.transcript.as_ref().map(|t| t.1.as_str()), Some("verified"));

    // It can still be reviewed, and the review is stamped with the current version.
    let mut fixed = t.clone();
    fixed.pages[0].lines[0].text = "Mahal kong Ina at Ama,".into();
    let rid = transcript::review(&env.store, id, &fixed, "corrected", "Ben", None).unwrap();
    let rec = transcript::history(&env.store, &l.id).unwrap().into_iter().find(|r| r.id == rid).unwrap();
    assert_eq!(rec.letter_version, now.version);
    assert!(export::letter_txt(&env.store, &l.id).unwrap().contains("Mahal kong Ina at Ama,"));
}
