use image::{DynamicImage, ImageBuffer, Rgb, RgbImage, imageops::FilterType};
use std::path::Path;
type Result<T> = std::result::Result<T, String>;
// Audiveris rejects sheets above 20 million pixels. Leave headroom for rounding
// and keep every retry below that hard limit.
const MAX_PIXELS: u64 = 18_000_000;
fn white(img: DynamicImage) -> RgbImage {
    let rgba = img.to_rgba8();
    ImageBuffer::from_fn(rgba.width(), rgba.height(), |x,y| {
        let p = rgba.get_pixel(x,y); let a = p[3] as u32;
        Rgb([0,1,2].map(|i| ((p[i] as u32*a + 255*(255-a)+127)/255) as u8))
    })
}
// Horizontal dark-line projection, voting for groups of five evenly spaced staff lines.
pub fn interline(img: &RgbImage) -> Option<f32> {
    let (w,h) = img.dimensions(); if w < 60 || h < 20 { return None; }
    let sample = (w/1200).max(1);
    let mut peaks = Vec::new(); let mut start = None;
    for y in 0..h {
        let dark = (0..w).step_by(sample as usize).filter(|&x| {
            let p = img.get_pixel(x,y); (p[0] as u16+p[1] as u16+p[2] as u16)/3 < 135
        }).count();
        let strong = dark as f32 >= (w.div_ceil(sample) as f32 * 0.18);
        if strong && start.is_none() { start = Some(y); }
        if !strong { if let Some(s) = start.take() { peaks.push((s+y-1) as f32/2.0); } }
    }
    if let Some(s) = start { peaks.push((s+h-1) as f32/2.0); }
    let mut candidates = Vec::new();
    for group in peaks.windows(5) {
        let d = (group[4]-group[0])/4.0;
        if !(2.5..=80.0).contains(&d) { continue; }
        if (0..4).all(|i| ((group[i+1]-group[i])-d).abs() <= (d*0.17).max(1.0)) { candidates.push(d); }
    }
    candidates.sort_by(|a,b| a.total_cmp(b));
    candidates.get(candidates.len()/2).copied()
}
pub fn prepare(input: &Path, output: &Path, target: f32, multiplier: f32, crop: bool) -> Result<(f32, Option<f32>)> {
    let reader = image::ImageReader::open(input).map_err(|e| e.to_string())?;
    let img = reader.decode().map_err(|e| format!("Unable to read image: {e}"))?;
    let mut img = white(img);
    let spacing = interline(&img);
    if crop {
        let (w,h) = img.dimensions(); let (mut l,mut t,mut r,mut b) = (w,h,0,0);
        for (x,y,p) in img.enumerate_pixels() {
            if p[0].min(p[1]).min(p[2]) < 180 { l=l.min(x); t=t.min(y); r=r.max(x); b=b.max(y); }
        }
        if l <= r && t <= b {
            let pad = (spacing.unwrap_or(10.0)*3.0).ceil() as u32;
            l=l.saturating_sub(pad); t=t.saturating_sub(pad); r=(r+pad).min(w-1); b=(b+pad).min(h-1);
            img = image::imageops::crop_imm(&img,l,t,r-l+1,b-t+1).to_image();
        }
    }
    let (w,h) = img.dimensions();
    let base = spacing.map(|s| (target/s).max(1.0)).unwrap_or(if w < 1200 || h < 900 { 1.8 } else { 1.0 });
    let cap = (MAX_PIXELS as f64 / (w as f64*h as f64)).sqrt().min(7500.0 / w.max(h) as f64) as f32;
    let factor = (base*multiplier).min(cap).max(0.1);
    let nw = ((w as f32*factor).round() as u32).max(1); let nh = ((h as f32*factor).round() as u32).max(1);
    let resized = if nw != w || nh != h { image::imageops::resize(&img,nw,nh,FilterType::Lanczos3) } else { img };
    resized.save(output).map_err(|e| format!("Failed to save image: {e}"))?;
    Ok((factor, spacing))
}
pub fn low_resolution(log: &str) -> bool {
    let s = log.to_ascii_lowercase();
    if s.contains("too low interline") || s.contains("resolution is too low") { return true; }
    s.lines().any(|line| {
        if !line.contains("sheet ignored") && !line.contains("interline value of") { return false; }
        let Some((_, rest)) = line.split_once("interline value of") else { return false; };
        let digits: String = rest.trim_start().chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        digits.parse::<f32>().is_ok_and(|value| value < 12.0)
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn detects_staff() {
        let mut img = RgbImage::from_pixel(800,300,Rgb([255,255,255]));
        for y in [100,107,114,121,128] { for x in 40..760 { img.put_pixel(x,y,Rgb([0,0,0])); } }
        assert_eq!(interline(&img),Some(7.0));
    }
    #[test] fn recognizes_audiveris_error() {
        assert!(low_resolution("Sheet ignored: interline value of 7 pixels at ScaleBuilder.checkResolution"));
        assert!(!low_resolution("ScaleBuilder.checkResolution completed at interline value of 18 pixels"));
        assert!(!low_resolution("Java not found"));
    }
}
