use crate::error::{Error, Result};
use crate::ingest::Kind;
use crate::store::PageLocation;
use image::codecs::jpeg::JpegEncoder;
use image::{imageops, DynamicImage, ImageReader, Limits, RgbImage};
use pdfium_render::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, OnceLock};

/// Decompression-bomb guards for image sources.
pub const MAX_IMAGE_SIDE: u32 = 20_000;
const MAX_IMAGE_ALLOC: u64 = 1 << 30;

/// Widths the UI may request; a fixed set keeps the render cache bounded per page.
pub const RENDER_WIDTHS: [u32; 4] = [200, 400, 1000, 1600];

/// Rectangle in normalized coordinates (0..1) of the page *after* rotation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Crop {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Crop {
    pub fn validate(&self) -> Result<()> {
        let inside = [self.x0, self.y0, self.x1, self.y1].iter().all(|v| (0.0..=1.0).contains(v));
        if !inside || self.x1 - self.x0 < 0.05 || self.y1 - self.y0 < 0.05 {
            return Err(Error::Request("crop must lie inside the page and keep at least 5% of each side".into()));
        }
        Ok(())
    }
}

/// Quarter-turn rotation (clockwise degrees), then crop, then straightening (`skew`, clockwise
/// degrees). Cropping before straightening keeps a crop valid when the angle changes, and lets
/// the tilt be measured on the paper alone. Non-destructive: applied to renders, never to originals.
pub fn apply_transform(img: RgbImage, rotation: u16, skew: f32, crop: Option<Crop>, profile: &[[f32; 2]]) -> RgbImage {
    let img = match rotation {
        90 => imageops::rotate90(&img),
        180 => imageops::rotate180(&img),
        270 => imageops::rotate270(&img),
        _ => img,
    };
    let img = match crop {
        None => img,
        Some(c) => {
            let (w, h) = img.dimensions();
            let x = (c.x0 * w as f32) as u32;
            let y = (c.y0 * h as f32) as u32;
            let cw = (((c.x1 - c.x0) * w as f32) as u32).clamp(1, w - x.min(w - 1));
            let ch = (((c.y1 - c.y0) * h as f32) as u32).clamp(1, h - y.min(h - 1));
            imageops::crop_imm(&img, x.min(w - 1), y.min(h - 1), cw, ch).to_image()
        }
    };
    if skew.abs() >= 0.01 || !profile.is_empty() {
        crate::deskew::straighten(&img, skew, profile)
    } else {
        img
    }
}

/// Decodes an image source with dimension and allocation limits.
pub fn open_image(path: &Path) -> Result<DynamicImage> {
    let mut reader = ImageReader::open(path)?.with_guessed_format()?;
    reader.limits(image_limits());
    Ok(reader.decode()?)
}

fn image_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    limits.max_alloc = Some(MAX_IMAGE_ALLOC);
    limits
}

/// Renders one page of a source at the given pixel width (aspect preserved).
pub fn render_page(loc: &PageLocation, width: u32) -> Result<RgbImage> {
    match loc.kind {
        Kind::Pdf => PdfEngine::get()?.render(&loc.path, loc.index, width),
        Kind::Image => Ok(open_image(&loc.path)?
            .resize(width, u32::MAX, imageops::FilterType::Triangle)
            .into_rgb8()),
    }
}

/// Render cache lookup. `page_id` must come from the database (it is used in a file name).
pub fn cached_page(cache_dir: &Path, page_id: &str, loc: &PageLocation, width: u32) -> Result<RgbImage> {
    if !RENDER_WIDTHS.contains(&width) {
        return Err(Error::Request(format!("unsupported render width {width}")));
    }
    let path = cache_dir.join(format!("{page_id}-w{width}.jpg"));
    if let Ok(img) = image::open(&path) {
        return Ok(img.into_rgb8());
    }
    let img = render_page(loc, width)?;
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let tmp = path.with_extension(format!("{}.{}.tmp", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
    std::fs::write(&tmp, encode_jpeg(&img)?)?;
    if std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp); // another thread cached it first
    }
    if SEQ.load(Ordering::Relaxed) % 64 == 63 {
        trim_cache(cache_dir, CACHE_CAP);
    }
    Ok(img)
}

/// Render cache size limit; the oldest renders are removed first (they are rebuilt on demand).
pub const CACHE_CAP: u64 = 1_500_000_000;

pub fn trim_cache(dir: &Path, cap: u64) {
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            m.is_file().then(|| (m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total <= cap {
        return;
    }
    files.sort();
    for (_, len, path) in files {
        if total <= cap / 10 * 8 {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total -= len;
        }
    }
}

pub fn encode_jpeg(img: &RgbImage) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 88).encode_image(img)?;
    Ok(out)
}

enum Job {
    Sizes { path: PathBuf, reply: mpsc::Sender<Result<Vec<(f32, f32)>>> },
    Render { path: PathBuf, index: u32, width: u32, reply: mpsc::Sender<Result<RgbImage>> },
    Write { lines: Vec<(String, bool)>, font: PathBuf, reply: mpsc::Sender<Result<Vec<u8>>> },
}

/// PDFium binds once per process and its handle is not thread-safe, so one worker thread owns it.
pub struct PdfEngine {
    jobs: mpsc::Sender<Job>,
}

static ENGINE: OnceLock<std::result::Result<PdfEngine, String>> = OnceLock::new();

impl PdfEngine {
    pub fn get() -> Result<&'static PdfEngine> {
        ENGINE
            .get_or_init(|| PdfEngine::start(&locate_pdfium()))
            .as_ref()
            .map_err(|e| Error::Pdf(e.clone()))
    }

    fn start(dir: &Path) -> std::result::Result<PdfEngine, String> {
        let lib = Pdfium::pdfium_platform_library_name_at_path(dir);
        let (jobs, rx) = mpsc::channel::<Job>();
        let (ready_tx, ready_rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("pdfium".into())
            .spawn(move || {
                let pdfium = match Pdfium::bind_to_library(&lib) {
                    Ok(bindings) => Pdfium::new(bindings),
                    Err(e) => {
                        let _ = ready_tx.send(Err(format!(
                            "cannot load PDFium from {} ({e}); run scripts/fetch-pdfium.ps1",
                            lib.display()
                        )));
                        return;
                    }
                };
                let _ = ready_tx.send(Ok(()));
                for job in rx {
                    match job {
                        Job::Sizes { path, reply } => {
                            let _ = reply.send(page_sizes(&pdfium, &path));
                        }
                        Job::Render { path, index, width, reply } => {
                            let _ = reply.send(render_pdf_page(&pdfium, &path, index, width));
                        }
                        Job::Write { lines, font, reply } => {
                            let _ = reply.send(write_text_pdf(&pdfium, &lines, &font));
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        ready_rx.recv().map_err(|e| e.to_string())??;
        Ok(PdfEngine { jobs })
    }

    /// Page sizes in PDF points. Fails for malformed, encrypted or unreadable PDFs.
    pub fn page_sizes(&self, path: &Path) -> Result<Vec<(f32, f32)>> {
        let (reply, rx) = mpsc::channel();
        self.send(Job::Sizes { path: path.to_owned(), reply })?;
        rx.recv().map_err(|_| worker_stopped())?
    }

    pub fn render(&self, path: &Path, index: u32, width: u32) -> Result<RgbImage> {
        let (reply, rx) = mpsc::channel();
        self.send(Job::Render { path: path.to_owned(), index, width, reply })?;
        rx.recv().map_err(|_| worker_stopped())?
    }

    /// Creates an A4 text PDF. Each entry is one line; `true` marks a heading. The font is embedded.
    pub fn text_pdf(&self, lines: Vec<(String, bool)>, font: &Path) -> Result<Vec<u8>> {
        let (reply, rx) = mpsc::channel();
        self.send(Job::Write { lines, font: font.to_owned(), reply })?;
        rx.recv().map_err(|_| worker_stopped())?
    }

    fn send(&self, job: Job) -> Result<()> {
        self.jobs.send(job).map_err(|_| worker_stopped())
    }
}

fn worker_stopped() -> Error {
    Error::Pdf("PDF worker stopped".into())
}

fn pdf_err(e: PdfiumError) -> Error {
    Error::Pdf(e.to_string())
}

fn page_sizes(pdfium: &Pdfium, path: &Path) -> Result<Vec<(f32, f32)>> {
    let doc = pdfium.load_pdf_from_file(path, None).map_err(pdf_err)?;
    Ok(doc.pages().iter().map(|p| (p.width().value, p.height().value)).collect())
}

fn render_pdf_page(pdfium: &Pdfium, path: &Path, index: u32, width: u32) -> Result<RgbImage> {
    let doc = pdfium.load_pdf_from_file(path, None).map_err(pdf_err)?;
    let page = doc.pages().get(index as PdfPageIndex).map_err(pdf_err)?;
    let config = PdfRenderConfig::new()
        .set_target_width(width as Pixels)
        .set_maximum_height((width * 4) as Pixels);
    let bitmap = page.render_with_config(&config).map_err(pdf_err)?;
    Ok(bitmap.as_image().map_err(pdf_err)?.into_rgb8())
}

fn write_text_pdf(pdfium: &Pdfium, lines: &[(String, bool)], font: &Path) -> Result<Vec<u8>> {
    const MARGIN: f32 = 64.0;
    const SIZE: f32 = 11.0;
    const LEADING: f32 = 15.5;
    // shortcut: wraps by character count (~0.5 em per glyph at 11 pt); handwritten lines are short. Measure glyph widths if long prose appears.
    const WRAP: usize = 88;
    let mut doc = pdfium.create_new_pdf().map_err(pdf_err)?;
    let font = doc.fonts_mut().load_true_type_from_file(font, true).map_err(pdf_err)?;
    let a4 = PdfPagePaperSize::a4();
    let h = a4.height().value;
    let mut wrapped: Vec<(String, bool)> = Vec::new();
    for (text, heading) in lines {
        let chars: Vec<char> = text.chars().collect();
        if chars.is_empty() {
            wrapped.push((String::new(), *heading));
        }
        for chunk in chars.chunks(WRAP) {
            wrapped.push((chunk.iter().collect(), *heading));
        }
    }
    let per_page = ((h - 2.0 * MARGIN) / LEADING) as usize;
    for chunk in wrapped.chunks(per_page.max(1)) {
        let mut page = doc.pages_mut().create_page_at_end(a4).map_err(pdf_err)?;
        for (i, (text, heading)) in chunk.iter().enumerate() {
            if text.is_empty() {
                continue;
            }
            let y = h - MARGIN - (i as f32 + 1.0) * LEADING;
            let size = if *heading { SIZE + 1.5 } else { SIZE };
            page.objects_mut()
                .create_text_object(PdfPoints::new(MARGIN), PdfPoints::new(y), text, font, PdfPoints::new(size))
                .map_err(pdf_err)?;
        }
    }
    doc.save_to_bytes().map_err(pdf_err)
}

/// `SCRIBE_PDFIUM_DIR`, else next to the executable (packaged app), else (debug builds only) the dev checkout.
fn locate_pdfium() -> PathBuf {
    if let Some(dir) = std::env::var_os("SCRIBE_PDFIUM_DIR") {
        return dir.into();
    }
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    if cfg!(debug_assertions) && !Pdfium::pdfium_platform_library_name_at_path(&exe_dir).exists() {
        return dev_path("../../third_party/pdfium");
    }
    exe_dir
}

/// Paths inside the source checkout, for development and tests only (absent from release builds).
pub(crate) fn dev_path(rel: &str) -> PathBuf {
    #[cfg(debug_assertions)]
    return Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    #[cfg(not(debug_assertions))]
    return PathBuf::from(rel);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_then_crop() {
        let img = RgbImage::from_fn(40, 20, |x, _| image::Rgb([x as u8, 0, 0]));
        let rotated = apply_transform(img.clone(), 90, 0.0, None, &[]);
        assert_eq!(rotated.dimensions(), (20, 40));
        let crop = Crop { x0: 0.0, y0: 0.0, x1: 0.5, y1: 0.5 };
        assert_eq!(apply_transform(img.clone(), 0, 0.0, Some(crop), &[]).dimensions(), (20, 10));
        assert!(apply_transform(img, 0, 5.0, None, &[]).height() > 20, "straightening enlarges the canvas");
    }

    #[test]
    fn crop_validation() {
        assert!(Crop { x0: 0.1, y0: 0.1, x1: 0.9, y1: 0.9 }.validate().is_ok());
        assert!(Crop { x0: 0.5, y0: 0.1, x1: 0.52, y1: 0.9 }.validate().is_err());
        assert!(Crop { x0: -0.1, y0: 0.1, x1: 0.9, y1: 0.9 }.validate().is_err());
    }
}
