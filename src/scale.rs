//! Image preparation before optical music recognition.
//!
//! Audiveris wants dark ink on a white background, a readable staff spacing
//! and no more than about 20 million pixels. This module flattens
//! transparency onto white, estimates the staff spacing, crops empty margins
//! and rescales to a target interline while respecting that pixel budget.

use image::imageops::FilterType;
use image::{DynamicImage, ImageBuffer, Rgb, RgbImage};
use std::path::Path;

type Result<T> = std::result::Result<T, String>;

/// Audiveris rejects larger sheets; stay below the limit with headroom.
pub const MAX_PIXELS: u64 = 18_000_000;

#[derive(Clone, Copy, Debug)]
#[allow(dead_code)] // fields are inspected by tests and useful when debugging
pub struct ScaleReport {
    /// Resize factor that was applied.
    pub factor: f32,
    /// Detected staff spacing in source pixels, if any staff was found.
    pub spacing: Option<f32>,
    pub width: u32,
    pub height: u32,
}

/// Flattens any alpha channel onto white and returns RGB.
fn flatten_on_white(img: DynamicImage) -> RgbImage {
    let rgba = img.to_rgba8();
    ImageBuffer::from_fn(rgba.width(), rgba.height(), |x, y| {
        let p = rgba.get_pixel(x, y);
        let a = p[3] as u32;
        Rgb([0, 1, 2].map(|i| ((p[i] as u32 * a + 255 * (255 - a) + 127) / 255) as u8))
    })
}

/// Estimates staff spacing (interline distance) by projecting dark pixels onto
/// the vertical axis and voting for runs of five evenly spaced staff lines.
pub fn interline(img: &RgbImage) -> Option<f32> {
    let (w, h) = img.dimensions();
    if w < 60 || h < 20 {
        return None;
    }
    let sample = (w / 1200).max(1);
    let sampled = w.div_ceil(sample) as f32;
    let mut peaks: Vec<f32> = Vec::new();
    let mut start: Option<u32> = None;
    for y in 0..h {
        let dark = (0..w)
            .step_by(sample as usize)
            .filter(|&x| {
                let p = img.get_pixel(x, y);
                (p[0] as u16 + p[1] as u16 + p[2] as u16) / 3 < 135
            })
            .count();
        let strong = dark as f32 >= sampled * 0.18;
        if strong && start.is_none() {
            start = Some(y);
        }
        if !strong {
            if let Some(s) = start.take() {
                peaks.push((s + y - 1) as f32 / 2.0);
            }
        }
    }
    if let Some(s) = start {
        peaks.push((s + h - 1) as f32 / 2.0);
    }
    let mut candidates: Vec<f32> = Vec::new();
    for group in peaks.windows(5) {
        let d = (group[4] - group[0]) / 4.0;
        if !(2.5..=80.0).contains(&d) {
            continue;
        }
        if (0..4).all(|i| ((group[i + 1] - group[i]) - d).abs() <= (d * 0.17).max(1.0)) {
            candidates.push(d);
        }
    }
    candidates.sort_by(|a, b| a.total_cmp(b));
    candidates.get(candidates.len() / 2).copied()
}

/// Loads `input`, flattens/crops/resizes it and writes a PNG to `output`.
pub fn prepare(
    input: &Path,
    output: &Path,
    target_interline: f32,
    multiplier: f32,
    crop: bool,
) -> Result<ScaleReport> {
    let img = image::ImageReader::open(input)
        .map_err(|e| format!("Unable to open image '{}': {e}", input.display()))?
        .with_guessed_format()
        .map_err(|e| format!("Unable to read image '{}': {e}", input.display()))?
        .decode()
        .map_err(|e| format!("Unable to decode image '{}': {e}", input.display()))?;
    let mut img = flatten_on_white(img);
    let spacing = interline(&img);
    if crop {
        let (w, h) = img.dimensions();
        let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
        for (x, y, p) in img.enumerate_pixels() {
            if p[0].min(p[1]).min(p[2]) < 180 {
                l = l.min(x);
                t = t.min(y);
                r = r.max(x);
                b = b.max(y);
            }
        }
        if l <= r && t <= b {
            let pad = (spacing.unwrap_or(10.0) * 3.0).ceil() as u32;
            l = l.saturating_sub(pad);
            t = t.saturating_sub(pad);
            r = (r + pad).min(w - 1);
            b = (b + pad).min(h - 1);
            img = image::imageops::crop_imm(&img, l, t, r - l + 1, b - t + 1).to_image();
        }
    }
    let (w, h) = img.dimensions();
    // Normalise the staff spacing to the target: small scans are enlarged,
    // oversized scans are shrunk (fewer pixels = faster recognition).
    let base = spacing
        .map(|s| target_interline / s)
        .unwrap_or(if w < 1200 || h < 900 { 1.8 } else { 1.0 });
    let cap = (MAX_PIXELS as f64 / (w as f64 * h as f64)).sqrt().min(7500.0 / w.max(h) as f64) as f32;
    let factor = (base * multiplier.max(0.05)).min(cap).max(0.1);
    let nw = ((w as f32 * factor).round() as u32).max(1);
    let nh = ((h as f32 * factor).round() as u32).max(1);
    let resized = if nw != w || nh != h {
        image::imageops::resize(&img, nw, nh, FilterType::Lanczos3)
    } else {
        img
    };
    resized
        .save_with_format(output, image::ImageFormat::Png)
        .map_err(|e| format!("Failed to write prepared image '{}': {e}", output.display()))?;
    Ok(ScaleReport { factor, spacing, width: nw, height: nh })
}

/// Recognizes Audiveris' "resolution too low" diagnostics in a log tail.
pub fn low_resolution(log: &str) -> bool {
    let s = log.to_ascii_lowercase();
    if s.contains("too low interline") || s.contains("resolution is too low") {
        return true;
    }
    s.lines().any(|line| {
        if !line.contains("sheet ignored") && !line.contains("interline value of") {
            return false;
        }
        let Some((_, rest)) = line.split_once("interline value of") else {
            return false;
        };
        let digits: String = rest
            .trim_start()
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        digits.parse::<f32>().is_ok_and(|value| value < 12.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_staff_spacing() {
        let mut img = RgbImage::from_pixel(800, 300, Rgb([255, 255, 255]));
        for y in [100, 107, 114, 121, 128] {
            for x in 40..760 {
                img.put_pixel(x, y, Rgb([0, 0, 0]));
            }
        }
        assert_eq!(interline(&img), Some(7.0));
    }

    #[test]
    fn blank_image_has_no_staff() {
        let img = RgbImage::from_pixel(800, 300, Rgb([255, 255, 255]));
        assert_eq!(interline(&img), None);
    }

    #[test]
    fn recognizes_audiveris_low_resolution_log() {
        assert!(low_resolution(
            "Sheet ignored: interline value of 7 pixels at ScaleBuilder.checkResolution"
        ));
        assert!(!low_resolution(
            "ScaleBuilder.checkResolution completed at interline value of 18 pixels"
        ));
        assert!(!low_resolution("Java not found"));
    }

    #[test]
    fn prepare_detects_and_rescales_staff_fixture() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/staff.png");
        let out_dir = std::env::temp_dir().join(format!("s2m-scale-{}", std::process::id()));
        std::fs::create_dir_all(&out_dir).unwrap();
        let out = out_dir.join("prepared.png");
        let report = prepare(&fixture, &out, 18.0, 1.0, true).unwrap();
        assert!(report.spacing.is_some(), "fixture has a detectable staff");
        assert!(report.factor > 0.1, "{report:?}");
        assert!(out.is_file());
        let meta = image::image_dimensions(&out).unwrap();
        assert_eq!(meta, (report.width, report.height));
        assert!((meta.0 as u64 * meta.1 as u64) <= MAX_PIXELS);
        let _ = std::fs::remove_dir_all(&out_dir);
    }

    #[test]
    fn prepare_respects_pixel_budget() {
        // 3000x7000 = 21M pixels would exceed the limit; factor must shrink it.
        let dir = std::env::temp_dir().join(format!("s2m-budget-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("big.png");
        let mut img = RgbImage::from_pixel(1500, 2400, Rgb([255, 255, 255]));
        for y in (100..2300).step_by(100) {
            for x in 100..1400 {
                img.put_pixel(x, y, Rgb([0, 0, 0]));
            }
        }
        img.save(&src).unwrap();
        let out = dir.join("out.png");
        let report = prepare(&src, &out, 18.0, 1.0, false).unwrap();
        assert!((report.width as u64 * report.height as u64) <= MAX_PIXELS);
        assert!(report.factor < 2.5);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
