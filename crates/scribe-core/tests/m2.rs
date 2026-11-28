//! Milestone 2 gate tests: ingestion, source integrity, stable IDs, segmentation edits, undo.
//! All inputs are synthetic; no real letters are used.

use scribe_core::edit;
use scribe_core::ingest::{self, ScanStatus};
use scribe_core::library::{library, LetterView, Library};
use scribe_core::render::{self, apply_transform, Crop};
use scribe_core::Store;
use std::fs;
use std::path::{Path, PathBuf};

/// A synthetic letter page: paper fill plus optional "handwriting" strokes.
struct Page {
    w: f32,
    h: f32,
    paper: [f32; 3],
    ink: Option<[f32; 3]>,
}

const CREAM: [f32; 3] = [0.94, 0.92, 0.86];
const BLUE_PAPER: [f32; 3] = [0.78, 0.86, 0.94];
const DARK_INK: [f32; 3] = [0.08, 0.08, 0.25];

fn a4(paper: [f32; 3], ink: Option<[f32; 3]>) -> Page {
    Page { w: 595.0, h: 842.0, paper, ink }
}

/// Minimal valid PDF with a correct xref table.
fn write_pdf(path: &Path, pages: &[Page]) {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    let mut obj = |out: &mut Vec<u8>, body: String| {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{body}\nendobj\n", offsets.len()).into_bytes());
    };
    obj(&mut out, "<< /Type /Catalog /Pages 2 0 R >>".into());
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 3 + 2 * i)).collect();
    obj(&mut out, format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len()));
    for (i, p) in pages.iter().enumerate() {
        obj(
            &mut out,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Contents {} 0 R /Resources << >> >>",
                p.w,
                p.h,
                4 + 2 * i
            ),
        );
        let [r, g, b] = p.paper;
        let mut content = format!("{r} {g} {b} rg 0 0 {} {} re f\n", p.w, p.h);
        if let Some([r, g, b]) = p.ink {
            content += &format!("{r} {g} {b} rg\n");
            for line in 0..15 {
                content += &format!("60 {} {} 3 re f\n", p.h - 100.0 - line as f32 * 30.0, p.w - 120.0);
            }
        }
        obj(&mut out, format!("<< /Length {} >>\nstream\n{content}endstream", content.len()));
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).into_bytes());
    for o in &offsets {
        out.extend(format!("{o:010} 00000 n \n").into_bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1).into_bytes());
    fs::write(path, out).unwrap();
}

/// Two letters separated by a blank page: [ink, ink, blank] on cream, then [ink, ink] on blue.
fn two_letter_pdf(path: &Path) {
    write_pdf(
        path,
        &[
            a4(CREAM, Some(DARK_INK)),
            a4(CREAM, Some(DARK_INK)),
            a4(CREAM, None),
            a4(BLUE_PAPER, Some(DARK_INK)),
            a4(BLUE_PAPER, Some(DARK_INK)),
        ],
    );
}

struct Env {
    _dir: tempfile::TempDir,
    inbox: PathBuf,
    store: Store,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let inbox = dir.path().join("inbox");
    fs::create_dir(&inbox).unwrap();
    let store = Store::open(dir.path().join("data")).unwrap();
    Env { _dir: dir, inbox, store }
}

fn import_all(env: &mut Env) -> ingest::ImportReport {
    let preview = ingest::scan_folder(&env.store, &env.inbox).unwrap();
    let files: Vec<PathBuf> =
        preview.files.iter().filter(|f| f.status == ScanStatus::New).map(|f| PathBuf::from(&f.path)).collect();
    ingest::import_files(&mut env.store, &env.inbox, &files).unwrap()
}

fn lib(env: &Env) -> Library {
    library(&env.store).unwrap()
}

fn page_ids(l: &LetterView) -> Vec<String> {
    l.pages.iter().map(|p| p.page_id.clone()).collect()
}

#[test]
fn import_preserves_original_and_proposes_letters() {
    let mut env = env();
    let src = env.inbox.join("Bundle 1.pdf");
    two_letter_pdf(&src);
    let original = fs::read(&src).unwrap();
    let modified = fs::metadata(&src).unwrap().modified().unwrap();

    let preview = ingest::scan_folder(&env.store, &env.inbox).unwrap();
    assert_eq!(preview.new_count, 1);
    assert_eq!(preview.new_bytes, original.len() as u64);

    let report = import_all(&mut env);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    assert_eq!(report.imported[0].pages, 5);

    // The user's file is untouched; the stored copy is byte-identical and read-only.
    assert_eq!(fs::read(&src).unwrap(), original);
    assert_eq!(fs::metadata(&src).unwrap().modified().unwrap(), modified);
    let sha = ingest::sha256_file(&src).unwrap();
    let stored = env.store.originals_dir().join(format!("{sha}.pdf"));
    assert_eq!(fs::read(&stored).unwrap(), original);
    assert!(fs::metadata(&stored).unwrap().permissions().readonly());

    let l = lib(&env);
    assert_eq!(l.sources.len(), 1);
    let p = |n: usize| format!("{}-p{n:04}", &sha[..16]);
    assert_eq!(l.letters.len(), 2);
    assert_eq!(page_ids(&l.letters[0]), [p(1), p(2), p(3)]);
    assert_eq!(page_ids(&l.letters[1]), [p(4), p(5)]);
    assert_eq!(l.letters[0].id, format!("L-{}", p(1)));
    assert!(l.letters[0].pages[2].blank);
    // Image-only grouping is never confident: both multi-page letters are flagged and unapproved.
    assert!(l.letters.iter().all(|x| x.needs_attention && !x.approved));
}

#[test]
fn duplicates_are_detected_before_and_during_import() {
    let mut env = env();
    two_letter_pdf(&env.inbox.join("a.pdf"));
    fs::copy(env.inbox.join("a.pdf"), env.inbox.join("b copy.pdf")).unwrap();
    let preview = ingest::scan_folder(&env.store, &env.inbox).unwrap();
    let statuses: Vec<_> = preview.files.iter().map(|f| f.status.clone()).collect();
    assert_eq!(statuses, [ScanStatus::New, ScanStatus::DuplicateInFolder]);

    import_all(&mut env);
    let again = ingest::scan_folder(&env.store, &env.inbox).unwrap();
    assert!(again.files.iter().all(|f| f.status == ScanStatus::AlreadyImported));
    let forced = ingest::import_files(&mut env.store, &env.inbox, &[env.inbox.join("a.pdf")]).unwrap();
    assert_eq!(forced.imported.len(), 0);
    assert!(forced.skipped[0].reason.contains("already imported"));
    assert_eq!(lib(&env).sources.len(), 1);
}

#[test]
fn ids_are_deterministic_across_libraries() {
    let (mut a, mut b) = (env(), env());
    two_letter_pdf(&a.inbox.join("x.pdf"));
    fs::copy(a.inbox.join("x.pdf"), b.inbox.join("renamed.pdf")).unwrap();
    import_all(&mut a);
    import_all(&mut b);
    let ids = |e: &Env| lib(e).letters.iter().map(|l| (l.id.clone(), page_ids(l))).collect::<Vec<_>>();
    assert_eq!(ids(&a), ids(&b));
}

#[test]
fn malformed_and_disguised_files_are_rejected_without_trace() {
    let mut env = env();
    fs::write(env.inbox.join("truncated.pdf"), b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog").unwrap();
    fs::write(env.inbox.join("notes.pdf"), b"just some text, not a pdf").unwrap();
    fs::write(env.inbox.join("broken.png"), b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").unwrap();

    let preview = ingest::scan_folder(&env.store, &env.inbox).unwrap();
    let status = |name: &str| preview.files.iter().find(|f| f.name == name).unwrap().status.clone();
    assert_eq!(status("notes.pdf"), ScanStatus::Rejected);
    assert_eq!(status("truncated.pdf"), ScanStatus::Rejected);

    // Import re-validates even files the preview did not offer.
    let all: Vec<PathBuf> = preview.files.iter().map(|f| PathBuf::from(&f.path)).collect();
    let report = ingest::import_files(&mut env.store, &env.inbox, &all).unwrap();
    assert_eq!(report.imported.len(), 0);
    assert_eq!(report.skipped.len(), 3, "{:?}", report.skipped);
    assert!(report.skipped.iter().any(|s| s.reason.contains("PDF cannot be opened")));
    assert!(lib(&env).sources.is_empty());
    assert_eq!(fs::read_dir(env.store.originals_dir()).unwrap().count(), 0);
}

#[test]
fn image_sources_become_single_page_letters() {
    let mut env = env();
    let img = image::RgbImage::from_fn(300, 420, |x, y| {
        if y % 20 < 2 && (30..270).contains(&x) && (30..390).contains(&y) {
            image::Rgb([20, 20, 70])
        } else {
            image::Rgb([240, 236, 224])
        }
    });
    img.save(env.inbox.join("scan-001.png")).unwrap();
    let report = import_all(&mut env);
    assert_eq!(report.imported[0].letters, 1);
    let l = lib(&env);
    assert_eq!(l.letters[0].pages.len(), 1);
    assert!(!l.letters[0].needs_attention);
    assert!(!l.letters[0].pages[0].blank);
}

#[test]
fn edits_are_revisioned_and_undoable() {
    let mut env = env();
    two_letter_pdf(&env.inbox.join("bundle.pdf"));
    import_all(&mut env);
    let start = lib(&env);
    let (a, b) = (start.letters[0].id.clone(), start.letters[1].id.clone());
    let pa = page_ids(&start.letters[0]);
    let pb = page_ids(&start.letters[1]);

    // Approve, then any edit invalidates approval.
    edit::set_approval(&mut env.store, &a, true).unwrap();
    assert!(lib(&env).letters[0].approved);

    // Split A before its blank page: new letter with lineage.
    let c = edit::split(&mut env.store, &a, 2).unwrap();
    let l = lib(&env);
    assert_eq!(l.letters.len(), 3);
    assert!(!l.letters[0].approved, "edit must invalidate approval");
    assert_eq!(page_ids(&l.letters[1]), [pa[2].clone()]);
    assert_eq!(l.letters[1].split_from.as_deref(), Some(a.as_str()));
    assert!(edit::split(&mut env.store, &c, 1).is_err(), "cannot split a one-page letter");

    // Correct a boundary: move the blank page to the start of B, which retires C.
    edit::move_pages(&mut env.store, &c, &[pa[2].clone()], &b, 0).unwrap();
    let l = lib(&env);
    assert_eq!(l.letters.len(), 2);
    assert_eq!(page_ids(&l.letters[1]), [pa[2].clone(), pb[0].clone(), pb[1].clone()]);

    // Reorder, rotate and crop B.
    edit::reorder(&mut env.store, &b, &[pb[1].clone(), pb[0].clone(), pa[2].clone()]).unwrap();
    assert!(edit::reorder(&mut env.store, &b, &[pb[1].clone(), pb[1].clone(), pa[2].clone()]).is_err());
    edit::set_rotation(&mut env.store, &b, &pb[0], 90).unwrap();
    assert!(edit::set_rotation(&mut env.store, &b, &pb[0], 45).is_err());
    let crop = Crop { x0: 0.1, y0: 0.1, x1: 0.9, y1: 0.8 };
    edit::set_crop(&mut env.store, &b, &pb[0], Some(crop)).unwrap();
    let page = lib(&env).letters[1].pages.iter().find(|p| p.page_id == pb[0]).cloned().unwrap();
    assert_eq!((page.rotation, page.crop), (90, Some(crop)));

    // Merge A and B.
    edit::merge(&mut env.store, &[a.clone(), b.clone()]).unwrap();
    assert_eq!(lib(&env).letters.len(), 1);
    assert_eq!(lib(&env).letters[0].pages.len(), 5);

    // Undo step by step back to the imported proposal plus the approval.
    for expected in ["merge", "crop", "rotate", "reorder", "move_pages", "split"] {
        assert_eq!(lib(&env).undo.as_deref(), Some(expected));
        edit::undo(&mut env.store).unwrap();
    }
    let back = lib(&env);
    assert_eq!(back.letters.len(), 2);
    assert_eq!(page_ids(&back.letters[0]), pa);
    assert_eq!(page_ids(&back.letters[1]), pb);
    assert!(back.letters[1].pages.iter().all(|p| p.rotation == 0 && p.crop.is_none()));
    assert!(back.letters[0].approved, "undoing the split restores the approved state");
    assert_eq!(back.letters[0].id, a, "letter IDs never change");
    edit::undo(&mut env.store).unwrap(); // the approval
    assert!(!lib(&env).letters[0].approved);
    assert_eq!(edit::undo(&mut env.store).unwrap(), None);

    // A fresh split at the same place gets a new ID; retired IDs are never reused.
    let again = edit::split(&mut env.store, &a, 2).unwrap();
    assert_eq!(again, format!("{c}-r2"));
}

#[test]
fn history_is_append_only() {
    let mut env = env();
    two_letter_pdf(&env.inbox.join("bundle.pdf"));
    import_all(&mut env);
    let a = lib(&env).letters[0].id.clone();
    edit::split(&mut env.store, &a, 1).unwrap();
    let db = rusqlite::Connection::open(env.store.root().join("db").join("scribe.sqlite")).unwrap();
    for sql in [
        "UPDATE letter_versions SET pages = '[]'",
        "DELETE FROM letter_versions",
        "UPDATE sources SET original_name = 'x'",
        "DELETE FROM pages",
        "DELETE FROM letters",
    ] {
        assert!(db.execute(sql, []).is_err(), "{sql} must be rejected");
    }
}

#[test]
fn renders_pages_and_transforms() {
    let mut env = env();
    two_letter_pdf(&env.inbox.join("bundle.pdf"));
    import_all(&mut env);
    let page = lib(&env).letters[0].pages[0].page_id.clone();
    let loc = env.store.page_location(&page).unwrap();
    let img = render::cached_page(&env.store.cache_dir(), &page, &loc, 400).unwrap();
    assert_eq!(img.width(), 400);
    assert!((img.height() as f32 / 400.0 - 842.0 / 595.0).abs() < 0.01);
    assert!(env.store.cache_dir().join(format!("{page}-w400.jpg")).exists());
    assert!(render::cached_page(&env.store.cache_dir(), &page, &loc, 333).is_err());
    let rotated = apply_transform(img.clone(), 90, None);
    assert_eq!(rotated.dimensions(), (img.height(), img.width()));
    assert!(env.store.page_location("../../etc").is_err());
}
