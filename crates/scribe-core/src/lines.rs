//! Text-line layout per page: horizontal bands in normalized coordinates of the page as it
//! appears in the letter (after rotation and crop).
//!
//! Detection is a classical horizontal projection profile: dependable for reasonably straight
//! lines, weak for steep slant or touching lines. It only proposes; a reviewer saves the layout,
//! and only saved layouts whose band count matches the transcript enter a dataset.

use crate::edit::PageRef;
use crate::error::{request, Error, Result};
use crate::render;
use crate::store::Store;
use image::RgbImage;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;

pub type Band = [f32; 2];

/// Width at which pages are analysed and cropped for datasets and local inference.
pub const LINE_WIDTH: u32 = 1600;

#[derive(Debug, Clone, Serialize)]
pub struct Layout {
    pub bands: Vec<Band>,
    /// "human" when saved by a reviewer, "auto" when freshly detected and unsaved.
    pub source: String,
    pub created_by: Option<String>,
}

pub fn detect(img: &RgbImage) -> Vec<Band> {
    let (w, h) = img.dimensions();
    if w < 10 || h < 10 {
        return Vec::new();
    }
    let luma = |p: &image::Rgb<u8>| (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) as u8;
    let mut hist = [0u64; 256];
    for p in img.pixels() {
        hist[luma(p) as usize] += 1;
    }
    let total: u64 = hist.iter().sum();
    let mut seen = 0;
    let paper = hist.iter().position(|&n| {
        seen += n;
        seen * 2 >= total
    });
    let threshold = paper.unwrap_or(255) as i32 - 50;
    let dark: Vec<bool> = img.pixels().map(|p| (luma(p) as i32) < threshold).collect();
    let is_dark = |x: u32, y: u32| dark[(y * w + x) as usize];
    // Around a photographed page the table or background is dark across most of a column or row;
    // handwriting never is. Left in, it dwarfed short lines (date, greeting) so they went undetected.
    let (x0, x1) = (w / 25, w - w / 25);
    let paper_cols: Vec<u32> = (x0..x1).filter(|&x| (0..h).filter(|&y| is_dark(x, y)).count() * 2 < h as usize).collect();
    let profile: Vec<f32> = (0..h)
        .map(|y| {
            let n = paper_cols.iter().filter(|&&x| is_dark(x, y)).count();
            // Background rows run from edge to edge; text, even a solid ruled bar, stops at the margins.
            let edge_to_edge = matches!((paper_cols.first(), paper_cols.last()), (Some(&a), Some(&b)) if is_dark(a, y) && is_dark(b, y));
            if edge_to_edge && n * 2 >= paper_cols.len() { 0.0 } else { n as f32 }
        })
        .collect();

    let k = (h / 300).max(1) as usize;
    let smooth: Vec<f32> = (0..profile.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(k), (i + k + 1).min(profile.len()));
            profile[a..b].iter().sum::<f32>() / (b - a) as f32
        })
        .collect();
    let peak = smooth.iter().cloned().fold(0.0, f32::max);
    if peak < 1.0 {
        return Vec::new();
    }
    let on = peak * 0.12;

    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut start = None;
    for (y, &v) in smooth.iter().enumerate() {
        match (v > on, start) {
            (true, None) => start = Some(y),
            (false, Some(s)) => {
                runs.push((s, y));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        runs.push((s, smooth.len()));
    }
    let min_gap = (h as f32 * 0.004) as usize;
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for r in runs {
        match merged.last_mut() {
            Some(last) if r.0.saturating_sub(last.1) < min_gap => last.1 = r.1,
            _ => merged.push(r),
        }
    }
    let min_height = (h as f32 * 0.004).max(2.0) as usize;
    merged.retain(|r| r.1 - r.0 >= min_height);
    if merged.is_empty() {
        return Vec::new();
    }

    // Pad each band (ascenders/descenders sit outside the dense core) without crossing neighbours.
    let mut heights: Vec<usize> = merged.iter().map(|r| r.1 - r.0).collect();
    heights.sort_unstable();
    let pad = (heights[heights.len() / 2] as f32 * 0.6) as usize;
    let n = merged.len();
    (0..n)
        .map(|i| {
            let lo_limit = if i == 0 { 0 } else { (merged[i - 1].1 + merged[i].0) / 2 };
            let hi_limit = if i + 1 == n { h as usize } else { (merged[i].1 + merged[i + 1].0) / 2 };
            let y0 = merged[i].0.saturating_sub(pad).max(lo_limit);
            let y1 = (merged[i].1 + pad).min(hi_limit);
            [y0 as f32 / h as f32, y1 as f32 / h as f32]
        })
        .collect()
}

pub fn validate(bands: &[Band]) -> Result<()> {
    for (i, b) in bands.iter().enumerate() {
        if !(0.0..=1.0).contains(&b[0]) || !(0.0..=1.0).contains(&b[1]) || b[1] - b[0] < 0.003 {
            return Err(request(format!("line {} has an invalid extent", i + 1)));
        }
        if i > 0 && b[0] < bands[i - 1][1] - 1e-4 {
            return Err(request(format!("lines {} and {} overlap or are out of order", i, i + 1)));
        }
    }
    Ok(())
}

/// The page as it appears in the current letter version (rotation and crop applied).
pub(crate) fn page_in_letter(store: &Store, letter: &str, page_id: &str) -> Result<(i64, PageRef, RgbImage)> {
    let (version, pages): (i64, String) = store
        .conn
        .query_row(
            "SELECT l.current_version, v.pages FROM letters l
             JOIN letter_versions v ON v.letter_id = l.id AND v.version = l.current_version
             WHERE l.id = ?1 AND l.status = 'active'",
            [letter],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("active letter {letter}")))?;
    let pages: Vec<PageRef> = serde_json::from_str(&pages)?;
    let page = pages.into_iter().find(|p| p.page_id == page_id).ok_or_else(|| request(format!("page {page_id} is not in letter {letter}")))?;
    let loc = store.page_location(page_id)?;
    let img = render::cached_page(&store.cache_dir(), page_id, &loc, LINE_WIDTH)?;
    Ok((version, page.clone(), render::apply_transform(img, page.rotation, page.skew, page.crop, &page.tilt_profile)))
}

/// Saved layout for the letter's current version, or a fresh (unsaved) detection.
pub fn layout(store: &Store, letter: &str, page_id: &str) -> Result<Layout> {
    let (version, _, img) = page_in_letter(store, letter, page_id)?;
    if let Some(saved) = saved_layout(store, letter, version, page_id)? {
        return Ok(saved);
    }
    Ok(Layout { bands: detect(&img), source: "auto".into(), created_by: None })
}

/// Fresh detection, ignoring any saved layout.
pub fn redetect(store: &Store, letter: &str, page_id: &str) -> Result<Vec<Band>> {
    Ok(detect(&page_in_letter(store, letter, page_id)?.2))
}

pub fn saved_layout(store: &Store, letter: &str, version: i64, page_id: &str) -> Result<Option<Layout>> {
    let row: Option<(String, String)> = store
        .conn
        .query_row(
            "SELECT bands, created_by FROM line_layouts WHERE letter_id = ?1 AND letter_version = ?2 AND page_id = ?3 ORDER BY id DESC LIMIT 1",
            params![letter, version, page_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    row.map(|(bands, by)| Ok(Layout { bands: serde_json::from_str(&bands)?, source: "human".into(), created_by: Some(by) })).transpose()
}

pub fn save_layout(store: &Store, letter: &str, page_id: &str, bands: &[Band], by: &str) -> Result<()> {
    validate(bands)?;
    if by.trim().is_empty() {
        return Err(request("a reviewer name is required"));
    }
    let (version, _, _) = page_in_letter(store, letter, page_id)?;
    store.conn.execute(
        "INSERT INTO line_layouts (letter_id, letter_version, page_id, bands, created_by) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![letter, version, page_id, serde_json::to_string(bands)?, by],
    )?;
    Ok(())
}

/// Crops one line band out of a transformed page image, trimmed horizontally to the ink with a
/// small margin. The same function produces dataset crops and inference crops, so training and
/// production see identical geometry; long blank stretches otherwise invite the model to invent text.
pub fn crop_band(page: &RgbImage, band: Band) -> RgbImage {
    let (w, h) = page.dimensions();
    let y0 = ((band[0] * h as f32) as u32).min(h - 1);
    let y1 = ((band[1] * h as f32).ceil() as u32).clamp(y0 + 1, h);
    let strip = image::imageops::crop_imm(page, 0, y0, w, y1 - y0).to_image();
    let luma = |p: &image::Rgb<u8>| (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) as i32;
    let mut hist = [0u32; 256];
    for p in strip.pixels() {
        hist[luma(p).clamp(0, 255) as usize] += 1;
    }
    let half = strip.pixels().len() as u32 / 2;
    let mut seen = 0;
    let paper = hist.iter().position(|&n| {
        seen += n;
        seen >= half
    });
    let threshold = paper.unwrap_or(255) as i32 - 50;
    // Ink, not background: a column dark over the whole strip is the table around a photo.
    let inked = |x: u32| {
        let n = (0..strip.height()).filter(|&y| luma(strip.get_pixel(x, y)) < threshold).count();
        n > 0 && n < strip.height() as usize
    };
    let (Some(left), Some(right)) = ((0..w).find(|&x| inked(x)), (0..w).rev().find(|&x| inked(x))) else {
        return strip;
    };
    let pad = (strip.height() / 2).max(8);
    let (x0, x1) = (left.saturating_sub(pad), (right + pad + 1).min(w));
    image::imageops::crop_imm(&strip, x0, 0, x1 - x0, strip.height()).to_image()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Five "lines" of ink 12 px tall on a 1000 px page, spaced 120 px apart starting at y=200.
    fn page() -> RgbImage {
        RgbImage::from_fn(800, 1000, |x, y| {
            let ink = (200..800).contains(&y) && (y - 200) % 120 < 12 && (80..720).contains(&x) && x % 7 != 0;
            image::Rgb(if ink { [30, 30, 70] } else { [240, 235, 220] })
        })
    }

    #[test]
    fn detects_each_line_once_in_order() {
        let bands = detect(&page());
        assert_eq!(bands.len(), 5, "{bands:?}");
        for (i, b) in bands.iter().enumerate() {
            let core = (200 + 120 * i) as f32 / 1000.0;
            assert!(b[0] <= core && b[1] >= core + 0.012, "band {i} {b:?} misses its line");
        }
        validate(&bands).unwrap();
    }

    /// A photographed page: dark table above the paper and along its right edge, two short heading
    /// lines, then five long body lines, all with sparse ink like handwriting. Returns the line centres.
    fn photo() -> (RgbImage, Vec<u32>) {
        let headings = [170u32, 230];
        let body: Vec<u32> = (0..5).map(|i| 330 + 120 * i).collect();
        let img = RgbImage::from_fn(800, 1000, |x, y| {
            if y < 120 || x >= 740 {
                return image::Rgb([58, 52, 46]);
            }
            let ink = headings.iter().any(|&t| (t..t + 12).contains(&y) && (80..300).contains(&x))
                || body.iter().any(|&t| (t..t + 12).contains(&y) && (80..700).contains(&x));
            image::Rgb(if ink && x % 5 == 0 { [30, 30, 70] } else { [240, 235, 220] })
        });
        (img, headings.iter().chain(&body).map(|t| t + 6).collect())
    }

    #[test]
    fn photo_background_does_not_hide_short_lines() {
        let (img, centres) = photo();
        let bands = detect(&img);
        assert_eq!(bands.len(), centres.len(), "one band per line: {bands:?}");
        for (b, c) in bands.iter().zip(&centres) {
            let c = *c as f32 / img.height() as f32;
            assert!(b[0] <= c && c <= b[1], "band {b:?} misses the line at {c}");
        }
        // Line crops stop at the paper: the dark strip on the right is not "ink".
        let crop = crop_band(&img, bands[2]);
        assert!(crop.width() < 700, "crop runs into the background: {} px", crop.width());
    }

    #[test]
    fn blank_page_has_no_lines_and_validation_catches_overlap() {
        assert!(detect(&RgbImage::from_pixel(400, 500, image::Rgb([250, 250, 250]))).is_empty());
        assert!(validate(&[[0.1, 0.3], [0.2, 0.4]]).is_err());
        assert!(validate(&[[0.1, 0.1001]]).is_err());
        assert!(validate(&[[0.1, 0.2], [0.2, 0.3]]).is_ok());
    }
}

#[cfg(test)]
mod crop_tests {
    use super::*;

    #[test]
    fn band_crop_is_trimmed_to_the_ink() {
        // Ink only between x = 100 and 299 on a 1000 px wide page.
        let page = RgbImage::from_fn(1000, 200, |x, y| {
            image::Rgb(if (100..300).contains(&x) && (90..110).contains(&y) { [20, 20, 60] } else { [240, 235, 220] })
        });
        let crop = crop_band(&page, [0.4, 0.6]);
        assert!((40..=41).contains(&crop.height()), "height {}", crop.height());
        assert!(crop.width() < 300 && crop.width() > 200, "width {}", crop.width());
        let blank = crop_band(&RgbImage::from_pixel(500, 100, image::Rgb([250, 250, 250])), [0.2, 0.4]);
        assert_eq!(blank.width(), 500, "no ink: left as is");
    }
}
