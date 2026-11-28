//! Folder scan preview and validated, non-destructive import.
//!
//! Order per file: hash -> duplicate check -> validate (PDFium / bounded image decode) on the
//! user's file, opened read-only -> copy to `originals/` while re-hashing -> features from the
//! stored copy -> one transaction for source, pages and proposed letters.

use crate::edit::{check_integrity, insert_letter, PageRef};
use crate::error::{invalid, Error, Result};
use crate::render::{self, PdfEngine};
use crate::segment::{self, PageInput};
use crate::store::{PageLocation, Store};
use rusqlite::params;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const MAX_FILE_BYTES: u64 = 1 << 30;
pub const MAX_PDF_PAGES: usize = 2000;
const FEATURE_WIDTH: u32 = 400;
const EXTENSIONS: [&str; 6] = ["pdf", "png", "jpg", "jpeg", "tif", "tiff"];
const UNREADABLE_PDF: &str = "PDF cannot be opened (damaged, password-protected or incomplete)";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Pdf,
    Image,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanStatus {
    New,
    AlreadyImported,
    DuplicateInFolder,
    Rejected,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanFile {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub status: ScanStatus,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanPreview {
    pub folder: String,
    pub files: Vec<ScanFile>,
    pub new_count: usize,
    pub new_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportedSource {
    pub source_id: String,
    pub name: String,
    pub pages: usize,
    pub letters: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Skipped {
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ImportReport {
    pub imported: Vec<ImportedSource>,
    pub skipped: Vec<Skipped>,
}

/// Identifies supported content by magic bytes, never by extension alone.
fn detect_kind(path: &Path) -> Result<Option<(Kind, &'static str)>> {
    let mut head = [0u8; 1024];
    let n = File::open(path)?.read(&mut head)?;
    let head = &head[..n];
    Ok(if head.windows(5).any(|w| w == b"%PDF-") {
        Some((Kind::Pdf, "pdf"))
    } else if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some((Kind::Image, "png"))
    } else if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some((Kind::Image, "jpg"))
    } else if head.starts_with(b"II*\0") || head.starts_with(b"MM\0*") {
        Some((Kind::Image, "tif"))
    } else {
        None
    })
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Lists supported files directly inside `folder` (not recursive) with what importing would do.
/// Nothing is copied or written.
pub fn scan_folder(store: &Store, folder: &Path) -> Result<ScanPreview> {
    let mut files = Vec::new();
    let mut seen: std::collections::HashMap<String, String> = Default::default();
    let mut entries: Vec<PathBuf> = fs::read_dir(folder)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        })
        .collect();
    entries.sort_by_key(|p| file_name(p).to_lowercase());

    for path in entries {
        let name = file_name(&path);
        let size = fs::metadata(&path)?.len();
        let kind = if size > MAX_FILE_BYTES { None } else { detect_kind(&path)?.map(|(k, _)| k) };
        let (status, note) = if size > MAX_FILE_BYTES {
            (ScanStatus::Rejected, Some("larger than 1 GiB".to_owned()))
        } else if kind.is_none() {
            (ScanStatus::Rejected, Some("content is not a PDF, PNG, JPEG or TIFF".to_owned()))
        } else if kind == Some(Kind::Pdf) && PdfEngine::get()?.page_sizes(&path).is_err() {
            (ScanStatus::Rejected, Some(UNREADABLE_PDF.to_owned()))
        } else {
            let sha = sha256_file(&path)?;
            if let Some(existing) = store.has_source(&sha)? {
                (ScanStatus::AlreadyImported, Some(format!("same content as imported {existing}")))
            } else if let Some(other) = seen.get(&sha) {
                (ScanStatus::DuplicateInFolder, Some(format!("same content as {other}")))
            } else {
                seen.insert(sha, name.clone());
                (ScanStatus::New, None)
            }
        };
        files.push(ScanFile { path: path.display().to_string(), name, size, status, note });
    }
    let new: Vec<&ScanFile> = files.iter().filter(|f| f.status == ScanStatus::New).collect();
    Ok(ScanPreview {
        folder: folder.display().to_string(),
        new_count: new.len(),
        new_bytes: new.iter().map(|f| f.size).sum(),
        files,
    })
}

pub fn begin_batch(store: &Store, folder: &Path) -> Result<i64> {
    store.conn.execute("INSERT INTO import_batches (folder) VALUES (?1)", [folder.display().to_string()])?;
    Ok(store.conn.last_insert_rowid())
}

/// Imports files one by one; a failing file is reported and does not stop the others.
pub fn import_files(store: &mut Store, folder: &Path, files: &[PathBuf]) -> Result<ImportReport> {
    let batch = begin_batch(store, folder)?;
    let mut report = ImportReport::default();
    for path in files {
        match import_file(store, batch, path) {
            Ok(source) => report.imported.push(source),
            Err(e) => report.skipped.push(Skipped { name: file_name(path), reason: e.to_string() }),
        }
    }
    Ok(report)
}

pub fn import_file(store: &mut Store, batch: i64, path: &Path) -> Result<ImportedSource> {
    let meta = fs::metadata(path)?;
    if !meta.is_file() {
        return Err(invalid(path, "not a regular file"));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(invalid(path, "larger than 1 GiB"));
    }
    let (kind, ext) = detect_kind(path)?.ok_or_else(|| invalid(path, "content is not a PDF, PNG, JPEG or TIFF"))?;
    let sha = sha256_file(path)?;
    if let Some(existing) = store.has_source(&sha)? {
        return Err(invalid(path, format!("already imported (same content as {existing})")));
    }

    // Validate before anything is copied, so rejected files leave no trace in originals/.
    let sizes: Vec<(f32, f32)> = match kind {
        Kind::Pdf => {
            let sizes = PdfEngine::get()?.page_sizes(path).map_err(|_| invalid(path, UNREADABLE_PDF))?;
            if sizes.is_empty() || sizes.len() > MAX_PDF_PAGES {
                return Err(invalid(path, format!("PDF has {} pages (allowed 1–{MAX_PDF_PAGES})", sizes.len())));
            }
            sizes
        }
        Kind::Image => {
            // Full bounded decode: a truncated body would otherwise only fail after copying.
            let img = render::open_image(path).map_err(|e| invalid(path, format!("unreadable image ({e})")))?;
            vec![(img.width() as f32, img.height() as f32)]
        }
    };

    let stored_name = copy_original(store, path, &sha, ext)?;
    let stored = store.originals_dir().join(&stored_name);
    let page_ids: Vec<String> = (1..=sizes.len()).map(|n| format!("{}-p{n:04}", &sha[..16])).collect();
    let mut features = Vec::with_capacity(sizes.len());
    // Tilted photos and scans are straightened automatically; the angle is an editable page setting.
    let mut skews = std::collections::HashMap::new();
    for (index, id) in page_ids.iter().enumerate() {
        let loc = PageLocation { path: stored.clone(), kind, index: index as u32 };
        let img = render::render_page(&loc, FEATURE_WIDTH).map_err(|e| invalid(path, format!("page {} failed to render ({e})", index + 1)))?;
        features.push(segment::page_features(&img));
        if let Some(fix) = crate::deskew::estimate_profile(&img) {
            skews.insert(id.clone(), fix);
        }
    }
    let inputs: Vec<PageInput> = page_ids
        .iter()
        .zip(&sizes)
        .zip(&features)
        .map(|((id, &(width, height)), features)| PageInput { id, width, height, features })
        .collect();
    let proposals = segment::propose(&inputs);

    let tx = store.conn.transaction()?;
    tx.execute(
        "INSERT INTO sources (id, original_name, original_path, stored_name, kind, byte_size, page_count, batch_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            sha,
            file_name(path),
            path.display().to_string(),
            stored_name,
            if kind == Kind::Pdf { "pdf" } else { "image" },
            meta.len() as i64,
            sizes.len() as i64,
            batch
        ],
    )?;
    for (index, ((id, (w, h)), f)) in page_ids.iter().zip(&sizes).zip(&features).enumerate() {
        tx.execute(
            "INSERT INTO pages (id, source_id, page_index, width, height, features) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, sha, index as i64, *w as f64, *h as f64, serde_json::to_string(f)?],
        )?;
    }
    for p in &proposals {
        let pages: Vec<PageRef> = p
            .pages
            .iter()
            .map(|id| match skews.get(id) {
                Some(f) => PageRef { skew: f.skew, tilt_profile: f.profile.clone(), ..PageRef::new(id) },
                None => PageRef::new(id),
            })
            .collect();
        insert_letter(&tx, "auto", None, &pages, Some(p.confidence), &p.reasons, None)?;
    }
    check_integrity(&tx)?;
    tx.commit()?;
    Ok(ImportedSource { source_id: sha, name: file_name(path), pages: sizes.len(), letters: proposals.len() })
}

/// Copies the original into `originals/<sha256>.<ext>` (read-only) and verifies the copy.
/// The user's file is only read. A leftover copy from an interrupted import is verified and reused.
fn copy_original(store: &Store, src: &Path, sha: &str, ext: &str) -> Result<String> {
    let name = format!("{sha}.{ext}");
    let dest = store.originals_dir().join(&name);
    if dest.exists() {
        return if sha256_file(&dest)? == sha {
            Ok(name)
        } else {
            Err(Error::Integrity(format!("stored original {name} does not match its hash")))
        };
    }
    let tmp = store.originals_dir().join(format!(".{sha}.partial"));
    let copied = (|| -> Result<String> {
        let mut reader = File::open(src)?;
        let mut writer = File::create(&tmp)?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            writer.write_all(&buf[..n])?;
        }
        writer.sync_all()?;
        Ok(hex(&hasher.finalize()))
    })();
    match copied {
        Ok(got) if got == sha => {}
        Ok(_) => {
            let _ = fs::remove_file(&tmp);
            return Err(invalid(src, "file changed while it was being imported"));
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
    }
    fs::rename(&tmp, &dest)?;
    let mut perms = fs::metadata(&dest)?.permissions();
    perms.set_readonly(true);
    fs::set_permissions(&dest, perms)?;
    Ok(name)
}
