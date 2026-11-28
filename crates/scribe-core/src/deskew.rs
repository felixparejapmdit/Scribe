//! Automatic straightening of tilted pages (phone photos, skewed scans).
//!
//! The tilt is found by projection-profile analysis: ink pixels (found by local contrast, so a
//! dark table around the paper is ignored) are projected onto the vertical axis at candidate
//! angles; the angle whose text lines produce the sharpest profile wins. Ruled lines on the
//! paper run parallel to the writing and reinforce the estimate. Perspective (keystone) distortion
//! is not corrected; the result is the best single average angle.

use image::{imageops::FilterType, Rgb, RgbImage};

/// Largest tilt Scribe will correct automatically, in degrees.
pub const MAX_ANGLE: f32 = 15.0;
/// Smaller corrections are not worth resampling the page.
const MIN_ANGLE: f32 = 0.3;
/// The best angle must beat "no correction" by this factor to count as evidence.
const MIN_GAIN: f64 = 1.04;

fn ink_points(img: &RgbImage) -> (Vec<(f32, f32)>, u32, u32) {
    let small = if img.width() > 800 { image::imageops::resize(img, 800, (img.height() as u64 * 800 / img.width() as u64).max(1) as u32, FilterType::Triangle) } else { img.clone() };
    let (w, h) = small.dimensions();
    let gray: Vec<f32> = small.pixels().map(|p| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32).collect();
    // Integral image for fast local means.
    let (wu, hu) = (w as usize, h as usize);
    let mut integral = vec![0f64; (wu + 1) * (hu + 1)];
    for y in 0..hu {
        let mut row = 0f64;
        for x in 0..wu {
            row += gray[y * wu + x] as f64;
            integral[(y + 1) * (wu + 1) + x + 1] = integral[y * (wu + 1) + x + 1] + row;
        }
    }
    let r = (wu / 40).max(4);
    let (mx, my) = (wu / 50, hu / 50);
    let mut points = Vec::new();
    for y in my..hu.saturating_sub(my) {
        for x in mx..wu.saturating_sub(mx) {
            let (x0, x1, y0, y1) = (x.saturating_sub(r), (x + r + 1).min(wu), y.saturating_sub(r), (y + r + 1).min(hu));
            let sum = integral[y1 * (wu + 1) + x1] - integral[y0 * (wu + 1) + x1] - integral[y1 * (wu + 1) + x0] + integral[y0 * (wu + 1) + x0];
            let mean = sum / ((x1 - x0) * (y1 - y0)) as f64;
            let g = gray[y * wu + x] as f64;
            if g < mean - 18.0 && g < 215.0 {
                points.push((x as f32, y as f32));
            }
        }
    }
    // Enough points for a stable estimate; keeps the search fast on dense pages.
    if points.len() > 80_000 {
        let step = points.len() / 80_000 + 1;
        points = points.into_iter().step_by(step).collect();
    }
    (points, w, h)
}

/// Sharpness of the horizontal projection after rotating clockwise by `degrees`.
fn score(points: &[(f32, f32)], w: u32, h: u32, degrees: f32) -> f64 {
    let (s, c) = degrees.to_radians().sin_cos();
    let offset = (w + h) as f32;
    let mut bins = vec![0u32; 2 * (w + h) as usize + 2];
    for &(x, y) in points {
        let row = x * s + y * c + offset;
        bins[row as usize] += 1;
    }
    bins.iter().map(|&n| (n as f64) * (n as f64)).sum()
}

/// What the tilt search found, for diagnostics.
#[derive(Debug, Clone, Copy)]
pub struct Analysis {
    pub angle: f32,
    /// Sharpness at `angle` divided by sharpness without correction.
    pub gain: f64,
    pub ink_points: usize,
}

pub fn analyse(img: &RgbImage) -> Analysis {
    let (points, w, h) = ink_points(img);
    let (angle, best) = best_angle(&points, w, h);
    let straight = score(&points, w, h, 0.0).max(1.0);
    Analysis { angle, gain: best / straight, ink_points: points.len() }
}

fn best_angle(points: &[(f32, f32)], w: u32, h: u32) -> (f32, f64) {
    let search = |from: f32, to: f32, step: f32| {
        let mut best = (0.0f32, f64::MIN);
        let mut a = from;
        while a <= to + 1e-4 {
            let sc = score(points, w, h, a);
            if sc > best.1 {
                best = (a, sc);
            }
            a += step;
        }
        best
    };
    let coarse = search(-MAX_ANGLE, MAX_ANGLE, 0.25);
    search(coarse.0 - 0.25, coarse.0 + 0.25, 0.05)
}

/// The clockwise correction (degrees) that makes the text lines horizontal, or `None` when the
/// page is already straight or there is too little writing to tell.
pub fn estimate(img: &RgbImage) -> Option<f32> {
    let (points, w, h) = ink_points(img);
    if points.len() < 300 {
        return None;
    }
    let search = |from: f32, to: f32, step: f32| {
        let mut best = (0.0f32, f64::MIN);
        let mut a = from;
        while a <= to + 1e-4 {
            let sc = score(&points, w, h, a);
            if sc > best.1 {
                best = (a, sc);
            }
            a += step;
        }
        best
    };
    let coarse = search(-MAX_ANGLE, MAX_ANGLE, 0.25);
    let (angle, best) = search(coarse.0 - 0.25, coarse.0 + 0.25, 0.05);
    let straight = score(&points, w, h, 0.0);
    if angle.abs() < MIN_ANGLE || best < straight * MIN_GAIN {
        return None;
    }
    Some((angle * 20.0).round() / 20.0)
}

/// How to level a page: one angle, or (for photos with perspective) an angle that varies from
/// top to bottom. `profile` holds (relative height 0..1, extra degrees) points added to `skew`.
#[derive(Debug, Clone, PartialEq)]
pub struct Straightening {
    pub skew: f32,
    pub profile: Vec<[f32; 2]>,
}

/// Measures the tilt in horizontal zones. One consistent angle gives a plain rotation; angles that
/// change down the page (perspective in phone photos) give a per-height profile.
pub fn estimate_profile(img: &RgbImage) -> Option<Straightening> {
    let (points, w, h) = ink_points(img);
    if points.len() < 300 {
        return None;
    }
    const ZONES: usize = 5;
    let mut zones: Vec<[f32; 2]> = Vec::new();
    for z in 0..ZONES {
        let (lo, hi) = (h as f32 * z as f32 / ZONES as f32, h as f32 * (z + 1) as f32 / ZONES as f32);
        let zone: Vec<(f32, f32)> = points.iter().copied().filter(|p| p.1 >= lo && p.1 < hi).collect();
        if zone.len() < 300 {
            continue;
        }
        let (angle, best) = best_angle(&zone, w, h);
        if best >= score(&zone, w, h, 0.0) * 1.02 || angle.abs() < MIN_ANGLE {
            zones.push([(lo + hi) / 2.0 / h as f32, angle]);
        }
    }
    let round = |a: f32| (a * 20.0).round() / 20.0;
    let angles: Vec<f32> = zones.iter().map(|z| z[1]).collect();
    let spread = angles.iter().cloned().fold(f32::MIN, f32::max) - angles.iter().cloned().fold(f32::MAX, f32::min);
    if zones.len() >= 2 && spread >= 0.5 {
        return Some(Straightening { skew: 0.0, profile: zones.into_iter().map(|[y, a]| [y, round(a)]).collect() });
    }
    estimate(img).map(|skew| Straightening { skew, profile: Vec::new() })
}

fn angle_at(profile: &[[f32; 2]], y: f32) -> f32 {
    match profile.iter().position(|p| p[0] >= y) {
        None => profile.last().map_or(0.0, |p| p[1]),
        Some(0) => profile[0][1],
        Some(i) => {
            let (a, b) = (profile[i - 1], profile[i]);
            a[1] + (b[1] - a[1]) * (y - a[0]) / (b[0] - a[0]).max(1e-6)
        }
    }
}

/// Applies a straightening: a rotation when there is no profile, otherwise a vertical shear whose
/// angle follows the profile down the page (each line is levelled at its own height).
pub fn straighten(img: &RgbImage, skew: f32, profile: &[[f32; 2]]) -> RgbImage {
    if profile.is_empty() {
        return rotate(img, skew);
    }
    let (w, h) = img.dimensions();
    let max_tan = profile.iter().map(|p| (skew + p[1]).to_radians().tan().abs()).fold(0.0f32, f32::max);
    let pad = (w as f32 / 2.0 * max_tan).ceil() as u32;
    let fill = border_colour(img);
    let cx = w as f32 / 2.0;
    let nh = h + 2 * pad;
    let tans: Vec<f32> = (0..nh).map(|y| (skew + angle_at(profile, (y as f32 - pad as f32) / h as f32)).to_radians().tan()).collect();
    RgbImage::from_fn(w, nh, |x, y| {
        let sy = y as f32 - pad as f32 - (x as f32 + 0.5 - cx) * tans[y as usize];
        if sy < 0.0 || sy > (h - 1) as f32 {
            return fill;
        }
        let y0 = sy.floor() as u32;
        let y1 = (y0 + 1).min(h - 1);
        let f = sy - y0 as f32;
        let (a, b) = (img.get_pixel(x, y0).0, img.get_pixel(x, y1).0);
        Rgb([0, 1, 2].map(|i| (a[i] as f32 * (1.0 - f) + b[i] as f32 * f).round() as u8))
    })
}

/// Rotates clockwise by `degrees` with bilinear sampling, enlarging the canvas so nothing is cut
/// off. New corners are filled with the page's border colour.
pub fn rotate(img: &RgbImage, degrees: f32) -> RgbImage {
    if degrees.abs() < 0.01 {
        return img.clone();
    }
    let (w, h) = img.dimensions();
    let (s, c) = degrees.to_radians().sin_cos();
    let nw = (w as f32 * c.abs() + h as f32 * s.abs()).ceil() as u32;
    let nh = (w as f32 * s.abs() + h as f32 * c.abs()).ceil() as u32;
    let fill = border_colour(img);
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let (ncx, ncy) = (nw as f32 / 2.0, nh as f32 / 2.0);
    RgbImage::from_fn(nw, nh, |xo, yo| {
        let (dx, dy) = (xo as f32 + 0.5 - ncx, yo as f32 + 0.5 - ncy);
        let sx = dx * c + dy * s + cx - 0.5;
        let sy = -dx * s + dy * c + cy - 0.5;
        if sx < 0.0 || sy < 0.0 || sx > (w - 1) as f32 || sy > (h - 1) as f32 {
            return fill;
        }
        let (x0, y0) = (sx.floor() as u32, sy.floor() as u32);
        let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
        let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
        let px = |x, y| img.get_pixel(x, y).0;
        let (a, b, c2, d) = (px(x0, y0), px(x1, y0), px(x0, y1), px(x1, y1));
        let mut out = [0u8; 3];
        for i in 0..3 {
            let top = a[i] as f32 * (1.0 - fx) + b[i] as f32 * fx;
            let bottom = c2[i] as f32 * (1.0 - fx) + d[i] as f32 * fx;
            out[i] = (top * (1.0 - fy) + bottom * fy).round() as u8;
        }
        Rgb(out)
    })
}

fn border_colour(img: &RgbImage) -> Rgb<u8> {
    let (w, h) = img.dimensions();
    let mut samples: Vec<[u8; 3]> = (0..w).step_by(8).flat_map(|x| [img.get_pixel(x, 0).0, img.get_pixel(x, h - 1).0]).collect();
    samples.extend((0..h).step_by(8).flat_map(|y| [img.get_pixel(0, y).0, img.get_pixel(w - 1, y).0]));
    let mut out = [0u8; 3];
    for (i, v) in out.iter_mut().enumerate() {
        let mut ch: Vec<u8> = samples.iter().map(|p| p[i]).collect();
        ch.sort_unstable();
        *v = ch[ch.len() / 2];
    }
    Rgb(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page of handwriting-like strokes, tilted by `tilt` degrees (rotated counter-clockwise).
    fn tilted_page(tilt: f32) -> RgbImage {
        let page = RgbImage::from_fn(900, 1200, |x, y| {
            let line = (150..1050).contains(&y) && (y - 150) % 45 < 4 && (100..800).contains(&x) && (x / 7) % 5 != 0;
            Rgb(if line { [30, 30, 80] } else { [235, 230, 215] })
        });
        rotate(&page, -tilt)
    }

    #[test]
    fn finds_and_corrects_the_tilt() {
        for tilt in [3.0f32, -5.5, 9.0] {
            let img = tilted_page(tilt);
            let fix = estimate(&img).expect("tilt detected");
            assert!((fix - tilt).abs() <= 0.3, "tilt {tilt}: estimated correction {fix}");
            assert_eq!(estimate(&rotate(&img, fix)), None, "straight after correction");
        }
    }

    #[test]
    fn straight_or_blank_pages_are_left_alone() {
        assert_eq!(estimate(&tilted_page(0.0)), None);
        assert_eq!(estimate(&RgbImage::from_pixel(600, 800, Rgb([250, 250, 250]))), None);
    }

    #[test]
    fn rotation_keeps_the_whole_page() {
        let img = RgbImage::from_pixel(400, 600, Rgb([200, 200, 200]));
        let r = rotate(&img, 10.0);
        assert!(r.width() > 400 && r.height() > 600);
        assert_eq!(rotate(&img, 0.0).dimensions(), (400, 600));
    }
}

#[cfg(test)]
mod perspective_tests {
    use super::*;

    /// Lines whose slope changes from 4° at the top to 1° at the bottom, as in a photo taken at an angle.
    fn keystone_page() -> RgbImage {
        RgbImage::from_fn(900, 1200, |x, y| {
            let mut ink = false;
            for i in 0..20 {
                let base = 150.0 + i as f32 * 45.0;
                let angle = 4.0 - 3.0 * i as f32 / 19.0;
                let yl = base - (x as f32 - 450.0) * angle.to_radians().tan();
                ink |= (100..800).contains(&x) && (x / 7) % 5 != 0 && (y as f32 - yl).abs() < 2.0;
            }
            Rgb(if ink { [30, 30, 80] } else { [235, 230, 215] })
        })
    }

    #[test]
    fn varying_tilt_gets_a_profile_that_levels_every_zone() {
        let img = keystone_page();
        let s = estimate_profile(&img).expect("tilt found");
        assert!(s.profile.len() >= 3, "{s:?}");
        let first = s.profile.first().unwrap()[1];
        let last = s.profile.last().unwrap()[1];
        assert!(first > last + 1.5, "steeper correction at the top: {s:?}");
        let fixed = straighten(&img, s.skew, &s.profile);
        let after = estimate_profile(&fixed);
        assert!(after.is_none() || after.as_ref().unwrap().profile.iter().all(|p| p[1].abs() <= 0.6), "{after:?}");
    }

    #[test]
    fn uniform_tilt_stays_a_plain_rotation() {
        let page = RgbImage::from_fn(900, 1200, |x, y| {
            let line = (150..1050).contains(&y) && (y - 150) % 45 < 4 && (100..800).contains(&x) && (x / 7) % 5 != 0;
            Rgb(if line { [30, 30, 80] } else { [235, 230, 215] })
        });
        let s = estimate_profile(&rotate(&page, -5.0)).expect("tilt found");
        assert!(s.profile.is_empty() && (s.skew - 5.0).abs() <= 0.3, "{s:?}");
    }
}
