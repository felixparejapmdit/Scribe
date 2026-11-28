//! Image-only letter boundary proposals.
//!
//! Without text (salutations, signatures, page numbers) these heuristics cannot confirm that two
//! pages belong to the same letter, so grouping decisions are capped at low confidence and every
//! proposal still requires human approval. The thresholds below are unvalidated starting points;
//! they must be measured against an owner-labelled boundary benchmark before being trusted.

use image::RgbImage;
use serde::{Deserialize, Serialize};

/// Ink: pixels this much darker than the paper level (0–255 luma).
const INK_DELTA: f32 = 50.0;
/// Below this share of ink pixels a page counts as blank.
const BLANK_INK_RATIO: f32 = 0.002;
/// A score at or above this starts a new letter.
const BOUNDARY_SCORE: f32 = 0.5;
/// Letters below this confidence are flagged for priority review.
pub const REVIEW_THRESHOLD: f32 = 0.7;
/// Files are separate letters by default, but a letter may continue in the next file.
const FILE_EDGE_CONFIDENCE: f32 = 0.75;
/// Absence of a separating signal is not evidence of continuity.
const CONTINUITY_CAP: f32 = 0.6;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageFeatures {
    pub blank: bool,
    pub ink_ratio: f32,
    pub paper_rgb: [f32; 3],
    pub ink_rgb: Option<[f32; 3]>,
}

/// Computed from a low-resolution render (~400 px wide), ignoring a 4% margin where scanner
/// edges and binding shadows sit.
pub fn page_features(img: &RgbImage) -> PageFeatures {
    let (w, h) = img.dimensions();
    let (mx, my) = (w / 25, h / 25);
    let inner = || {
        (my..h.saturating_sub(my))
            .flat_map(move |y| (mx..w.saturating_sub(mx)).map(move |x| (x, y)))
            .map(|(x, y)| img.get_pixel(x, y).0)
    };
    let luma = |p: [u8; 3]| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;

    let mut hist = [0u64; 256];
    let mut total = 0u64;
    for p in inner() {
        hist[luma(p) as usize] += 1;
        total += 1;
    }
    if total == 0 {
        return PageFeatures { blank: true, ink_ratio: 0.0, paper_rgb: [255.0; 3], ink_rgb: None };
    }
    // Paper level = median luma: most of a letter page is paper.
    let mut seen = 0;
    let paper_luma = hist
        .iter()
        .position(|&n| {
            seen += n;
            seen * 2 >= total
        })
        .unwrap_or(255) as f32;
    let threshold = paper_luma - INK_DELTA;

    let (mut ink, mut ink_sum, mut paper_sum) = (0u64, [0f64; 3], [0f64; 3]);
    for p in inner() {
        let sum = if luma(p) < threshold {
            ink += 1;
            &mut ink_sum
        } else {
            &mut paper_sum
        };
        for c in 0..3 {
            sum[c] += p[c] as f64;
        }
    }
    let mean = |s: [f64; 3], n: u64| s.map(|v| (v / n as f64) as f32);
    let ink_ratio = ink as f32 / total as f32;
    PageFeatures {
        blank: ink_ratio < BLANK_INK_RATIO,
        ink_ratio,
        paper_rgb: mean(paper_sum, (total - ink).max(1)),
        ink_rgb: (ink > 0).then(|| mean(ink_sum, ink)),
    }
}

pub struct PageInput<'a> {
    pub id: &'a str,
    pub width: f32,
    pub height: f32,
    pub features: &'a PageFeatures,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    pub pages: Vec<String>,
    pub confidence: f32,
    pub reasons: Vec<String>,
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f32>().sqrt()
}

/// Evidence that `b` starts a new letter after `a`, in 0..=1, with the signals found.
pub fn boundary_score(a: &PageInput, b: &PageInput) -> (f32, Vec<&'static str>) {
    let (fa, fb) = (a.features, b.features);
    let mut score = 0.0;
    let mut why = Vec::new();
    if fa.blank && !fb.blank {
        score += 0.6;
        why.push("follows a blank page");
    }
    // Compare sorted dimensions so a rotated scan of the same paper is not a size change.
    let dims = |p: &PageInput| if p.width <= p.height { (p.width, p.height) } else { (p.height, p.width) };
    let ((aw, ah), (bw, bh)) = (dims(a), dims(b));
    if (aw - bw).abs() / aw.max(bw) > 0.05 || (ah - bh).abs() / ah.max(bh) > 0.05 {
        score += 0.35;
        why.push("page size changes");
    }
    if distance(fa.paper_rgb, fb.paper_rgb) > 25.0 {
        score += 0.3;
        why.push("paper tone changes");
    }
    if let (Some(x), Some(y)) = (fa.ink_rgb, fb.ink_rgb) {
        if distance(x, y) > 40.0 {
            score += 0.2;
            why.push("ink colour changes");
        }
    }
    (f32::min(score, 1.0), why)
}

/// Groups the pages of one source file (in order) into proposed letters.
pub fn propose(pages: &[PageInput]) -> Vec<Proposal> {
    let Some(first) = pages.first() else { return Vec::new() };
    let mut out = Vec::new();
    let mut cur = Proposal {
        pages: vec![first.id.to_owned()],
        confidence: FILE_EDGE_CONFIDENCE,
        reasons: vec!["p1: start of file (a letter may continue from another file)".into()],
    };
    for (i, pair) in pages.windows(2).enumerate() {
        let n = i + 2;
        let (score, why) = boundary_score(&pair[0], &pair[1]);
        if score >= BOUNDARY_SCORE {
            cur.confidence = cur.confidence.min(score);
            out.push(cur);
            cur = Proposal {
                pages: vec![pair[1].id.to_owned()],
                confidence: score,
                reasons: vec![format!("p{n}: new letter, {} (score {score:.2})", why.join(", "))],
            };
        } else {
            cur.confidence = cur.confidence.min((1.0 - score).min(CONTINUITY_CAP));
            cur.pages.push(pair[1].id.to_owned());
            let signal = if why.is_empty() {
                "no separating signal".to_owned()
            } else {
                format!("weak signals: {} (score {score:.2})", why.join(", "))
            };
            cur.reasons.push(format!("p{n}: kept with previous page, {signal}; continuity unconfirmed"));
        }
    }
    cur.confidence = cur.confidence.min(FILE_EDGE_CONFIDENCE);
    out.push(cur);

    let blank: std::collections::HashSet<&str> =
        pages.iter().filter(|p| p.features.blank).map(|p| p.id).collect();
    for p in &mut out {
        if p.pages.iter().all(|id| blank.contains(id.as_str())) {
            p.confidence = p.confidence.min(0.3);
            p.reasons.push("all pages appear blank".into());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(paper: [u8; 3], ink: Option<[u8; 3]>) -> RgbImage {
        RgbImage::from_fn(400, 560, |x, y| {
            let line = y % 30 < 3 && (60..340).contains(&x) && (60..500).contains(&y);
            image::Rgb(match ink {
                Some(c) if line => c,
                _ => paper,
            })
        })
    }

    #[test]
    fn features_detect_ink_and_blank() {
        let written = page_features(&page([240, 235, 220], Some([20, 20, 60])));
        assert!(!written.blank);
        assert!(written.ink_ratio > 0.02, "ink ratio {}", written.ink_ratio);
        assert!(written.ink_rgb.is_some());
        let empty = page_features(&page([240, 235, 220], None));
        assert!(empty.blank);
        assert_eq!(empty.ink_rgb, None);
    }

    #[test]
    fn blank_separator_starts_new_letter_and_grouping_stays_unconfirmed() {
        let w = page_features(&page([240, 235, 220], Some([20, 20, 60])));
        let b = page_features(&page([240, 235, 220], None));
        let other = page_features(&page([200, 220, 240], Some([20, 20, 60])));
        let feats = [&w, &w, &b, &other, &other];
        let ids = ["a", "b", "c", "d", "e"];
        let input: Vec<_> = ids
            .iter()
            .zip(feats)
            .map(|(id, f)| PageInput { id, width: 595.0, height: 842.0, features: f })
            .collect();
        let letters = propose(&input);
        assert_eq!(letters.len(), 2);
        assert_eq!(letters[0].pages, ["a", "b", "c"]);
        assert_eq!(letters[1].pages, ["d", "e"]);
        assert!(letters.iter().all(|l| l.confidence < REVIEW_THRESHOLD));
    }

    #[test]
    fn single_page_file_is_not_flagged() {
        let w = page_features(&page([240, 235, 220], Some([20, 20, 60])));
        let letters = propose(&[PageInput { id: "a", width: 10.0, height: 14.0, features: &w }]);
        assert_eq!(letters.len(), 1);
        assert!(letters[0].confidence >= REVIEW_THRESHOLD);
    }
}
