//! Exports: TXT, JSON, DOCX and PDF per letter; CSV for the whole library.
//!
//! The exported text is the newest human-verified or human-corrected transcript of the letter's
//! current version. If none exists, the newest machine draft is used and labelled UNVERIFIED.
//! Every export carries its provenance: letter ID and version, source files and pages, revision.

use crate::edit::PageRef;
use crate::error::{request, Error, Result};
use crate::library;
use crate::render::PdfEngine;
use crate::store::Store;
use crate::transcript::{self, TranscriptRecord};
use rusqlite::OptionalExtension;
use serde_json::json;
use std::io::Write;
use std::path::{Path, PathBuf};

fn current(store: &Store, letter: &str) -> Result<(i64, Vec<PageRef>)> {
    let (version, pages): (i64, String) = store
        .conn
        .query_row(
            "SELECT l.current_version, v.pages FROM letters l JOIN letter_versions v ON v.letter_id = l.id AND v.version = l.current_version
             WHERE l.id = ?1 AND l.status = 'active'",
            [letter],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("active letter {letter}")))?;
    Ok((version, serde_json::from_str(&pages)?))
}

/// The transcript to export and how to describe it.
pub fn chosen(store: &Store, letter: &str) -> Result<Option<(TranscriptRecord, String)>> {
    let (version, _) = current(store, letter)?;
    let versions = transcript::same_pages_versions(&store.conn, letter, version)?;
    let history: Vec<TranscriptRecord> = transcript::history(store, letter)?.into_iter().filter(|r| versions.contains(&r.letter_version)).collect();
    let verified = history.iter().rev().find(|r| r.origin == "human" && (r.review_status == "verified" || r.review_status == "corrected"));
    Ok(match verified {
        Some(r) => Some((r.clone(), format!("{} by {} on {}", r.review_status, r.reviewer.as_deref().unwrap_or("?"), &r.created_at[..10]))),
        None => history.last().map(|r| {
            let who = match r.origin.as_str() {
                "teacher" => "Gemini (cloud) draft",
                "student" => "local model draft",
                _ => "human draft",
            };
            (r.clone(), format!("UNVERIFIED {who}, {}", r.review_status))
        }),
    })
}

fn source_line(store: &Store, pages: &[PageRef]) -> Result<String> {
    let mut parts = Vec::new();
    for p in pages {
        let (name, index): (String, i64) = store.conn.query_row(
            "SELECT s.original_name, p.page_index FROM pages p JOIN sources s ON s.id = p.source_id WHERE p.id = ?1",
            [&p.page_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        parts.push(format!("{name} p.{}", index + 1));
    }
    Ok(parts.join(", "))
}

/// Header lines (true = heading) followed by the transcript, page by page.
fn document_lines(store: &Store, letter: &str) -> Result<Vec<(String, bool)>> {
    let (version, pages) = current(store, letter)?;
    let (record, label) = chosen(store, letter)?.ok_or_else(|| request("this letter has no transcript to export"))?;
    let mut out = vec![
        (format!("Letter {letter} (version {version})"), true),
        (format!("Source: {}", source_line(store, &pages)?), false),
        (format!("Transcript #{}: {label}", record.id), false),
        (format!("Exported from Scribe {} on {}", env!("CARGO_PKG_VERSION"), &store.now()?[..10]), false),
        (String::new(), false),
    ];
    for (i, page) in record.transcript.pages.iter().enumerate() {
        out.push((format!("Page {}", i + 1), true));
        out.extend(page.lines.iter().map(|l| (l.text.clone(), false)));
        out.push((String::new(), false));
    }
    Ok(out)
}

pub fn letter_txt(store: &Store, letter: &str) -> Result<String> {
    Ok(document_lines(store, letter)?.into_iter().map(|(t, _)| t).collect::<Vec<_>>().join("\r\n"))
}

pub fn letter_json(store: &Store, letter: &str) -> Result<serde_json::Value> {
    let (version, pages) = current(store, letter)?;
    let lib = library::library(store)?;
    let view = lib.letters.iter().find(|l| l.id == letter);
    let chosen = chosen(store, letter)?;
    let revisions: Vec<serde_json::Value> = transcript::history(store, letter)?
        .iter()
        .map(|r| json!({ "id": r.id, "letter_version": r.letter_version, "origin": r.origin, "model": r.model_id,
                         "status": r.review_status, "reviewer": r.reviewer, "parent": r.parent_id, "created_at": r.created_at }))
        .collect();
    Ok(json!({
        "schema": "scribe-letter-export/1",
        "letter_id": letter,
        "letter_version": version,
        "pages": view.map(|v| json!(v.pages)).unwrap_or_else(|| json!(pages)),
        "transcript": chosen.as_ref().map(|(r, _)| json!(r)),
        "transcript_label": chosen.as_ref().map(|(_, l)| l.clone()),
        "revisions": revisions,
        "exported_at": store.now()?,
    }))
}

fn xml_escape(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || *c == '\t')
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            _ => c.to_string(),
        })
        .collect()
}

pub fn letter_docx(store: &Store, letter: &str) -> Result<Vec<u8>> {
    let mut body = String::new();
    for (text, heading) in document_lines(store, letter)? {
        let props = if heading { "<w:rPr><w:b/></w:rPr>" } else { "" };
        body.push_str(&format!("<w:p><w:r>{props}<w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>", xml_escape(&text)));
    }
    let document = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{body}<w:sectPr/></w:body></w:document>"
    );
    let parts = [
        (
            "[Content_Types].xml",
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
             <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
             <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
             <Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/></Types>"
                .to_string(),
        ),
        (
            "_rels/.rels",
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
             <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>"
                .to_string(),
        ),
        ("word/document.xml", document),
    ];
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, content) in parts {
        zip.start_file(name, opts).map_err(|e| request(format!("docx: {e}")))?;
        zip.write_all(content.as_bytes())?;
    }
    Ok(zip.finish().map_err(|e| request(format!("docx: {e}")))?.into_inner())
}

/// A system font with the Latin Extended glyphs and combining marks historical Tagalog needs.
fn unicode_font() -> Result<PathBuf> {
    let windir = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    ["times.ttf", "arial.ttf", "segoeui.ttf"]
        .iter()
        .map(|f| windir.join("Fonts").join(f))
        .find(|p| p.exists())
        .ok_or_else(|| request("no suitable system font found for PDF export"))
}

pub fn letter_pdf(store: &Store, letter: &str) -> Result<Vec<u8>> {
    PdfEngine::get()?.text_pdf(document_lines(store, letter)?, &unicode_font()?)
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_owned()
    }
}

/// One row per active letter, with the exported transcript text and its status.
pub fn library_csv(store: &Store) -> Result<String> {
    let lib = library::library(store)?;
    let mut out = String::from("\u{feff}letter_id,version,source,pages,boundaries_approved,transcript_id,transcript_status,text\r\n");
    for l in &lib.letters {
        let (_, pages) = current(store, &l.id)?;
        let chosen = chosen(store, &l.id)?;
        let row = [
            l.id.clone(),
            l.version.to_string(),
            source_line(store, &pages)?,
            l.pages.len().to_string(),
            l.approved.to_string(),
            chosen.as_ref().map(|(r, _)| r.id.to_string()).unwrap_or_default(),
            chosen.as_ref().map(|(_, s)| s.clone()).unwrap_or_else(|| "none".into()),
            chosen.as_ref().map(|(r, _)| r.transcript.plain_text()).unwrap_or_default(),
        ];
        out.push_str(&row.iter().map(|f| csv_field(f)).collect::<Vec<_>>().join(","));
        out.push_str("\r\n");
    }
    Ok(out)
}

/// Writes atomically next to the destination, so a failed export never leaves a half file.
pub fn write_file(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("scribe-partial");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        Error::Io(e)
    })
}

/// Exports one letter in the format given by the file extension (.txt, .json, .docx, .pdf).
pub fn export_letter(store: &Store, letter: &str, path: &Path) -> Result<()> {
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    let bytes = match ext.as_str() {
        "txt" => letter_txt(store, letter)?.into_bytes(),
        "json" => serde_json::to_vec_pretty(&letter_json(store, letter)?)?,
        "docx" => letter_docx(store, letter)?,
        "pdf" => letter_pdf(store, letter)?,
        _ => return Err(request("choose a .txt, .json, .docx or .pdf file name")),
    };
    write_file(path, &bytes)
}
