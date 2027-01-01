//! Native desktop interface built with egui/eframe.
//!
//! The whole app is one small executable: no WebView, no bundled browser and
//! no bundled recognition engine. Conversions run on a worker thread and the
//! interface repaints whenever a job reports progress.

use crate::engines::{self, InstallEvent, InstallStage};
use crate::pipeline::{self, JobKind, Stage};
use crate::settings::{Settings, EXPORT_CHOICES, THEMES};
use crate::util;
use crate::lang;
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontFamily, FontId, Frame, Layout, Margin, RichText, Stroke,
    Vec2,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Entry point for the desktop UI. Returns an error only when the window
/// backend could not start.
pub fn run() -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Sheet2MIDI")
            .with_app_id("Sheet2MIDI")
            .with_inner_size([1160.0, 790.0])
            .with_min_inner_size([980.0, 660.0])
            .with_icon(Arc::new(make_icon(64))),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Sheet2MIDI",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
    .map_err(|e| format!("Desktop window error: {e}"))
}

// ---------------------------------------------------------------------------
// Palette and styling
// ---------------------------------------------------------------------------

fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

#[derive(Clone, Copy)]
struct Palette {
    dark: bool,
    bg: Color32,
    panel: Color32,
    card: Color32,
    card_hover: Color32,
    input: Color32,
    border: Color32,
    accent: Color32,
    accent_text: Color32,
    text: Color32,
    muted: Color32,
    ok: Color32,
    warn: Color32,
    err: Color32,
}

impl Palette {
    fn for_theme(name: &str) -> Self {
        match name {
            "ivory" => Self {
                dark: false,
                bg: rgb(246, 243, 236),
                panel: rgb(251, 249, 244),
                card: rgb(255, 255, 255),
                card_hover: rgb(252, 247, 238),
                input: rgb(255, 255, 255),
                border: rgb(226, 219, 205),
                accent: rgb(180, 83, 9),
                accent_text: rgb(255, 255, 255),
                text: rgb(43, 38, 33),
                muted: rgb(120, 110, 99),
                ok: rgb(21, 128, 61),
                warn: rgb(161, 98, 7),
                err: rgb(185, 28, 28),
            },
            "ocean" => Self {
                dark: true,
                bg: rgb(6, 22, 31),
                panel: rgb(9, 32, 44),
                card: rgb(13, 44, 59),
                card_hover: rgb(19, 57, 75),
                input: rgb(7, 26, 37),
                border: rgb(28, 66, 87),
                accent: rgb(56, 189, 248),
                accent_text: rgb(4, 23, 33),
                text: rgb(230, 244, 250),
                muted: rgb(140, 177, 194),
                ok: rgb(52, 211, 153),
                warn: rgb(251, 191, 36),
                err: rgb(251, 113, 133),
            },
            "forest" => Self {
                dark: true,
                bg: rgb(10, 19, 16),
                panel: rgb(14, 28, 23),
                card: rgb(19, 37, 30),
                card_hover: rgb(25, 48, 39),
                input: rgb(11, 23, 18),
                border: rgb(34, 65, 53),
                accent: rgb(52, 211, 153),
                accent_text: rgb(5, 25, 18),
                text: rgb(232, 243, 237),
                muted: rgb(142, 174, 158),
                ok: rgb(134, 239, 172),
                warn: rgb(250, 204, 21),
                err: rgb(248, 113, 113),
            },
            "rose" => Self {
                dark: true,
                bg: rgb(25, 14, 21),
                panel: rgb(33, 18, 27),
                card: rgb(42, 23, 35),
                card_hover: rgb(53, 30, 44),
                input: rgb(26, 14, 22),
                border: rgb(63, 34, 51),
                accent: rgb(244, 114, 182),
                accent_text: rgb(34, 9, 24),
                text: rgb(248, 234, 242),
                muted: rgb(184, 144, 168),
                ok: rgb(74, 222, 128),
                warn: rgb(251, 191, 36),
                err: rgb(252, 129, 129),
            },
            _ => Self {
                dark: true,
                bg: rgb(12, 15, 21),
                panel: rgb(16, 20, 28),
                card: rgb(21, 26, 36),
                card_hover: rgb(27, 33, 46),
                input: rgb(11, 14, 20),
                border: rgb(36, 44, 59),
                accent: rgb(124, 156, 255),
                accent_text: rgb(9, 13, 23),
                text: rgb(232, 236, 244),
                muted: rgb(138, 148, 167),
                ok: rgb(74, 222, 128),
                warn: rgb(251, 191, 36),
                err: rgb(248, 113, 113),
            },
        }
    }
}

fn apply_style(ctx: &egui::Context, p: &Palette) {
    ctx.all_styles_mut(|style| {
        use egui::TextStyle::*;
        style.text_styles = [
            (Heading, FontId::new(21.0, FontFamily::Proportional)),
            (Body, FontId::new(14.0, FontFamily::Proportional)),
            (Button, FontId::new(13.5, FontFamily::Proportional)),
            (Small, FontId::new(11.5, FontFamily::Proportional)),
            (Monospace, FontId::new(11.5, FontFamily::Monospace)),
        ]
        .into();
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 6.0);
        style.spacing.window_margin = Margin::same(12);
        style.spacing.menu_margin = Margin::same(8);
        style.spacing.indent = 16.0;
        style.spacing.interact_size = Vec2::new(36.0, 26.0);
        style.spacing.combo_width = 140.0;
        style.spacing.slider_width = 84.0;
        let mut v = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.panel_fill = p.panel;
        v.window_fill = p.panel;
        v.extreme_bg_color = p.input;
        v.faint_bg_color = p.card;
        v.code_bg_color = p.card;
        v.hyperlink_color = p.accent;
        v.warn_fg_color = p.warn;
        v.error_fg_color = p.err;
        v.window_stroke = Stroke::new(1.0_f32, p.border);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(10);
        v.window_shadow = egui::Shadow {
            offset: [0, 6],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(90),
        };
        v.popup_shadow = egui::Shadow {
            offset: [0, 4],
            blur: 16,
            spread: 0,
            color: Color32::from_black_alpha(80),
        };
        v.selection.bg_fill = p.accent.gamma_multiply(if p.dark { 0.35 } else { 0.25 });
        v.selection.stroke = Stroke::new(1.0_f32, p.accent);
        let r = CornerRadius::same(8);
        v.widgets.noninteractive = egui::style::WidgetVisuals {
            bg_fill: p.card,
            weak_bg_fill: p.card,
            bg_stroke: Stroke::new(1.0_f32, p.border),
            corner_radius: r,
            fg_stroke: Stroke::new(1.0_f32, p.text),
            expansion: 0.0,
        };
        v.widgets.inactive = egui::style::WidgetVisuals {
            bg_fill: p.card,
            weak_bg_fill: p.card,
            bg_stroke: Stroke::new(1.0_f32, p.border),
            corner_radius: r,
            fg_stroke: Stroke::new(1.0_f32, p.text),
            expansion: 0.0,
        };
        v.widgets.hovered = egui::style::WidgetVisuals {
            bg_fill: p.card_hover,
            weak_bg_fill: p.card_hover,
            bg_stroke: Stroke::new(1.0_f32, p.accent),
            corner_radius: r,
            fg_stroke: Stroke::new(1.0_f32, p.text),
            expansion: 0.0,
        };
        v.widgets.active = egui::style::WidgetVisuals {
            bg_fill: p.accent,
            weak_bg_fill: p.accent,
            bg_stroke: Stroke::new(1.0_f32, p.accent),
            corner_radius: r,
            fg_stroke: Stroke::new(1.0_f32, p.accent_text),
            expansion: 0.0,
        };
        v.widgets.open = egui::style::WidgetVisuals {
            bg_fill: p.card_hover,
            weak_bg_fill: p.card_hover,
            bg_stroke: Stroke::new(1.0_f32, p.border),
            corner_radius: r,
            fg_stroke: Stroke::new(1.0_f32, p.text),
            expansion: 0.0,
        };
        style.visuals = v;
    });
}

// ---------------------------------------------------------------------------
// Fonts: Segoe UI for Latin plus system fallbacks for CJK, Devanagari, Arabic
// ---------------------------------------------------------------------------

fn load_font(fonts: &mut egui::FontDefinitions, dir: &Path, key: &str, file: &str) -> bool {
    let path = dir.join(file);
    let Ok(bytes) = std::fs::read(&path) else {
        return false;
    };
    fonts
        .font_data
        .insert(key.to_string(), Arc::new(egui::FontData::from_owned(bytes)));
    true
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let dir = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("Fonts");

    let mut fallbacks: Vec<String> = Vec::new();
    let primary = if load_font(&mut fonts, &dir, "s2m-primary", "segoeui.ttf") {
        Some("s2m-primary".to_string())
    } else {
        None
    };
    for (key, file) in [
        ("s2m-zh", "msyh.ttc"),
        ("s2m-ja", "meiryo.ttc"),
        ("s2m-ko", "malgun.ttf"),
        ("s2m-hi", "nirmala.ttf"),
        ("s2m-ar", "tahoma.ttf"),
    ] {
        if load_font(&mut fonts, &dir, key, file) {
            fallbacks.push(key.to_string());
        }
    }

    let mut prop = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    if let Some(primary) = primary {
        prop.insert(0, primary);
    }
    prop.extend(fallbacks.iter().cloned());
    fonts.families.insert(FontFamily::Proportional, prop);

    let mut mono = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    mono.extend(fallbacks);
    fonts.families.insert(FontFamily::Monospace, mono);

    ctx.set_fonts(fonts);
}

// ---------------------------------------------------------------------------
// Procedural app icon (rounded square, indigo-violet gradient, beamed notes)
// ---------------------------------------------------------------------------

fn inside_rounded(x: f32, y: f32, r: f32) -> bool {
    if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
        return false;
    }
    let cx = x.clamp(r, 1.0 - r);
    let cy = y.clamp(r, 1.0 - r);
    let dx = x - cx;
    let dy = y - cy;
    dx * dx + dy * dy <= r * r + 1e-6
}

fn in_ellipse(x: f32, y: f32, cx: f32, cy: f32, rx: f32, ry: f32, angle: f32) -> bool {
    let (s, c) = angle.sin_cos();
    let dx = x - cx;
    let dy = y - cy;
    let lx = dx * c + dy * s;
    let ly = -dx * s + dy * c;
    (lx / rx).powi(2) + (ly / ry).powi(2) <= 1.0
}

fn in_rect(x: f32, y: f32, cx: f32, cy: f32, hw: f32, hh: f32) -> bool {
    (x - cx).abs() <= hw && (y - cy).abs() <= hh
}

fn in_quad(x: f32, y: f32, pts: [(f32, f32); 4]) -> bool {
    let mut sign = 0i32;
    for i in 0..4 {
        let (x1, y1) = pts[i];
        let (x2, y2) = pts[(i + 1) % 4];
        let cross = (x2 - x1) * (y - y1) - (y2 - y1) * (x - x1);
        if cross.abs() < 1e-7 {
            continue;
        }
        let s = if cross > 0.0 { 1 } else { -1 };
        if sign == 0 {
            sign = s;
        } else if sign != s {
            return false;
        }
    }
    true
}

/// Returns the straight (unmultiplied) RGB colour of the icon at normalized
/// coordinates, or None outside the rounded square.
fn icon_sample(x: f32, y: f32) -> Option<(u8, u8, u8)> {
    if !inside_rounded(x, y, 0.22) {
        return None;
    }
    let notes = in_ellipse(x, y, 0.365, 0.705, 0.118, 0.088, -0.35)
        || in_ellipse(x, y, 0.685, 0.635, 0.118, 0.088, -0.35)
        || in_rect(x, y, 0.465, 0.48, 0.028, 0.23)
        || in_rect(x, y, 0.757, 0.415, 0.028, 0.235)
        || in_quad(
            x,
            y,
            [(0.437, 0.25), (0.785, 0.18), (0.785, 0.27), (0.437, 0.34)],
        );
    if notes {
        return Some((255, 255, 255));
    }
    let t = ((x + y) * 0.5).clamp(0.0, 1.0);
    let lerp = |a: f32, b: f32| (a + (b - a) * t).round() as u8;
    Some((lerp(91.0, 129.0), lerp(124.0, 74.0), lerp(250.0, 255.0)))
}

/// Renders the icon at `size` pixels with 4x4 supersampling. RGB is averaged
/// over covered samples only (straight alpha) and alpha is the coverage.
fn make_icon(size: u32) -> egui::viewport::IconData {
    let ss = 4u32;
    let total = (ss * ss) as f32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for py in 0..size {
        for px in 0..size {
            let mut acc = [0u32; 3];
            let mut covered = 0u32;
            for sy in 0..ss {
                for sx in 0..ss {
                    let x = (px as f32 + (sx as f32 + 0.5) / ss as f32) / size as f32;
                    let y = (py as f32 + (sy as f32 + 0.5) / ss as f32) / size as f32;
                    if let Some((r, g, b)) = icon_sample(x, y) {
                        acc[0] += r as u32;
                        acc[1] += g as u32;
                        acc[2] += b as u32;
                        covered += 1;
                    }
                }
            }
            let idx = ((py * size + px) * 4) as usize;
            if covered > 0 {
                rgba[idx] = (acc[0] / covered) as u8;
                rgba[idx + 1] = (acc[1] / covered) as u8;
                rgba[idx + 2] = (acc[2] / covered) as u8;
                rgba[idx + 3] = (covered as f32 / total * 255.0).round() as u8;
            }
        }
    }
    egui::viewport::IconData {
        rgba,
        width: size,
        height: size,
    }
}

// ---------------------------------------------------------------------------
// Shared state between the UI thread, the conversion worker and installer
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Pending,
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Clone)]
struct Job {
    id: u64,
    input: PathBuf,
    name: String,
    kind: Option<JobKind>,
    status: Status,
    stage: Stage,
    fraction: f32,
    detail: String,
    warnings: Vec<String>,
    outputs: Vec<PathBuf>,
    midi: Option<PathBuf>,
    error: Option<String>,
    started: Option<Instant>,
    elapsed_ms: Option<u64>,
    notes: usize,
    tracks: usize,
    pages: Option<usize>,
    engine_ms: Option<u64>,
}

impl Job {
    fn new(id: u64, input: PathBuf, name: String) -> Self {
        let kind = pipeline::job_kind(&input);
        Job {
            id,
            input,
            name,
            kind,
            status: Status::Pending,
            stage: Stage::Render,
            fraction: 0.0,
            detail: String::new(),
            warnings: Vec::new(),
            outputs: Vec::new(),
            midi: None,
            error: None,
            started: None,
            elapsed_ms: None,
            notes: 0,
            tracks: 0,
            pages: None,
            engine_ms: None,
        }
    }
}

#[derive(Clone)]
enum InstallUi {
    Idle,
    Running {
        stage: InstallStage,
        progress: f32,
        downloaded: u64,
        total: u64,
    },
    Failed(String),
}

impl InstallUi {
    fn is_running(&self) -> bool {
        matches!(self, InstallUi::Running { .. })
    }
}

struct Shared {
    jobs: Vec<Job>,
    running: bool,
    install: InstallUi,
    logs: Vec<String>,
    log_rev: u64,
}

impl Default for Shared {
    fn default() -> Self {
        Shared {
            jobs: Vec::new(),
            running: false,
            install: InstallUi::Idle,
            logs: Vec::new(),
            log_rev: 0,
        }
    }
}

fn utc_hms() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let s = secs % 86_400;
    format!("{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}

fn push_log(shared: &mut Shared, line: impl Into<String>) {
    let entry = format!("{}  {}", utc_hms(), line.into());
    shared.logs.push(entry.clone());
    if shared.logs.len() > 600 {
        let excess = shared.logs.len() - 600;
        shared.logs.drain(0..excess);
    }
    shared.log_rev = shared.log_rev.wrapping_add(1);
    let dir = util::logs_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("sheet2midi.log"))
    {
        use std::io::Write;
        let _ = writeln!(f, "{entry}");
    }
}

enum Action {
    Retry(u64),
    Remove(u64),
    Open(PathBuf),
    Reveal(PathBuf),
}

struct App {
    shared: Arc<Mutex<Shared>>,
    settings: Settings,
    last_saved: Settings,
    dirty_since: Option<Instant>,
    cancel: Arc<AtomicBool>,
    install_cancel: Arc<AtomicBool>,
    next_id: u64,
    icon_tex: egui::TextureHandle,
    log_text: String,
    log_seen: u64,
    show_log: bool,
    engine: Option<engines::Audiveris>,
    musescore: Option<PathBuf>,
    engine_checked: Instant,
    install_was_running: bool,
    style_theme: String,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        let mut settings = Settings::load();
        settings.sanitize();
        let palette = Palette::for_theme(&settings.theme);
        apply_style(&cc.egui_ctx, &palette);

        let icon = make_icon(64);
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [icon.width as usize, icon.height as usize],
            &icon.rgba,
        );
        let icon_tex = cc
            .egui_ctx
            .load_texture("s2m-icon", image, egui::TextureOptions::LINEAR);

        let engine = engines::find_audiveris(&settings.audiveris_dir);
        let musescore = engines::find_musescore(&settings.musescore_exe);

        let mut app = App {
            shared: Arc::new(Mutex::new(Shared::default())),
            last_saved: settings.clone(),
            settings,
            dirty_since: None,
            cancel: Arc::new(AtomicBool::new(false)),
            install_cancel: Arc::new(AtomicBool::new(false)),
            next_id: 1,
            icon_tex,
            log_text: String::new(),
            log_seen: u64::MAX,
            show_log: false,
            engine,
            musescore,
            engine_checked: Instant::now(),
            install_was_running: false,
            style_theme: palette.dark.to_string(),
        };
        app.style_theme = app.settings.theme.clone();
        app.trim_log_file();
        app.log_startup();
        app
    }

    fn trim_log_file(&self) {
        let path = util::logs_dir().join("sheet2midi.log");
        if let Ok(meta) = std::fs::metadata(&path) {
            if meta.len() > 300_000 {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    let lines: Vec<&str> = text.lines().collect();
                    let start = lines.len().saturating_sub(150);
                    let tail = lines[start..].join("\n");
                    let _ = std::fs::write(&path, format!("{tail}\n"));
                }
            }
        }
    }

    fn log_startup(&mut self) {
        let mut s = self.shared.lock().unwrap();
        push_log(&mut s, format!("Sheet2MIDI {} ready", util::VERSION));
        match &self.engine {
            Some(a) => push_log(
                &mut s,
                format!(
                    "Audiveris {} found at {}",
                    engines::AUDIVERIS_VERSION,
                    a.root.display()
                ),
            ),
            None => push_log(&mut s, "Audiveris is not installed yet."),
        }
        if self.musescore.is_some() {
            push_log(&mut s, "MuseScore found.");
        } else {
            push_log(&mut s, "MuseScore not found (optional, MP3/OGG only).");
        }
    }

    fn refresh_engines(&mut self) {
        self.engine = engines::find_audiveris(&self.settings.audiveris_dir);
        self.musescore = engines::find_musescore(&self.settings.musescore_exe);
        self.engine_checked = Instant::now();
    }

    fn add_paths(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        let mut added = 0usize;
        let mut notes: Vec<String> = Vec::new();
        {
            let mut s = self.shared.lock().unwrap();
            for path in paths {
                if path.is_dir() {
                    let mut entries: Vec<PathBuf> = match std::fs::read_dir(&path) {
                        Ok(rd) => rd
                            .filter_map(|e| e.ok())
                            .map(|e| e.path())
                            .filter(|p| p.is_file() && util::is_supported(p))
                            .collect(),
                        Err(_) => Vec::new(),
                    };
                    entries.sort();
                    if entries.is_empty() {
                        notes.push(format!(
                            "No supported files in folder {}",
                            path.display()
                        ));
                        continue;
                    }
                    for entry in entries {
                        if try_add_job(&mut s.jobs, &mut self.next_id, entry).is_ok() {
                            added += 1;
                        }
                    }
                } else if util::is_supported(&path) {
                    if !path.is_file() {
                        notes.push(format!("Skipped {} (not found)", path.display()));
                    } else {
                        match try_add_job(&mut s.jobs, &mut self.next_id, path.clone()) {
                            Ok(()) => added += 1,
                            Err(reason) => {
                                notes.push(format!("Skipped {} ({reason})", path.display()))
                            }
                        }
                    }
                } else {
                    notes.push(format!("Skipped {} (unsupported)", path.display()));
                }
            }
            if added > 0 {
                push_log(&mut s, format!("Added {added} file(s) to the queue."));
            }
            for note in &notes {
                push_log(&mut s, note.clone());
            }
        }
        ctx.request_repaint();
    }

    fn spawn_worker(&mut self, ctx: &egui::Context) {
        {
            let mut s = self.shared.lock().unwrap();
            if s.running || !s.jobs.iter().any(|j| j.status == Status::Pending) {
                return;
            }
            s.running = true;
        }
        self.cancel.store(false, Ordering::SeqCst);
        let shared = Arc::clone(&self.shared);
        let cancel = Arc::clone(&self.cancel);
        let ctx = ctx.clone();
        let settings = self.settings.clone();
        std::thread::spawn(move || loop {
            let next = {
                let mut s = shared.lock().unwrap();
                if cancel.load(Ordering::SeqCst) {
                    s.running = false;
                    push_log(&mut s, "Stopped.");
                    drop(s);
                    ctx.request_repaint();
                    break;
                }
                let Some(idx) = s.jobs.iter().position(|j| j.status == Status::Pending) else {
                    s.running = false;
                    drop(s);
                    ctx.request_repaint();
                    break;
                };
                let (id, input, name, kind) = {
                    let job = &mut s.jobs[idx];
                    job.status = Status::Running;
                    job.stage = match job.kind {
                        Some(JobKind::Sheet) => Stage::Render,
                        _ => Stage::Midi,
                    };
                    job.fraction = 0.02;
                    job.detail.clear();
                    job.error = None;
                    job.warnings.clear();
                    job.outputs.clear();
                    job.midi = None;
                    job.elapsed_ms = None;
                    job.engine_ms = None;
                    job.started = Some(Instant::now());
                    job.notes = 0;
                    job.tracks = 0;
                    job.pages = None;
                    (job.id, job.input.clone(), job.name.clone(), job.kind)
                };
                let _ = kind;
                push_log(&mut s, format!("Converting {name}..."));
                Some((id, input, name))
            };
            let Some((id, input, name)) = next else { break };

            ctx.request_repaint();
            let started = Instant::now();
            let mut on_progress = |p: pipeline::Progress| {
                if let Ok(mut s) = shared.lock() {
                    if let Some(job) = s.jobs.iter_mut().find(|j| j.id == id) {
                        job.stage = p.stage;
                        job.fraction = p.fraction;
                        job.detail = p.detail;
                    }
                    drop(s);
                    ctx.request_repaint();
                }
            };
            let result = pipeline::convert_job(&input, &settings, &cancel, &mut on_progress);
            let elapsed_ms = started.elapsed().as_millis() as u64;

            {
                let mut s = shared.lock().unwrap();
                let mut lines: Vec<String> = Vec::new();
                if let Some(job) = s.jobs.iter_mut().find(|j| j.id == id) {
                    job.elapsed_ms = Some(elapsed_ms);
                    match result {
                        Ok(out) => {
                            let summary = pipeline::summary_line(&out);
                            job.status = Status::Done;
                            job.fraction = 1.0;
                            job.detail.clear();
                            job.midi = Some(out.midi.clone());
                            let mut outputs = vec![out.midi.clone()];
                            outputs.extend(out.extras.iter().cloned());
                            job.outputs = outputs;
                            job.warnings = out.warnings.clone();
                            job.error = None;
                            job.notes = out.notes;
                            job.tracks = out.tracks;
                            job.pages = out.pages;
                            job.engine_ms = out.engine_ms;
                            lines.push(format!(
                                "Done: {name} -> {} ({summary})",
                                out.midi.display()
                            ));
                            for w in &out.warnings {
                                lines.push(format!("  warning: {w}"));
                            }
                        }
                        Err(e) if e == util::CANCELLED => {
                            job.status = Status::Cancelled;
                            job.detail.clear();
                            lines.push(format!("Cancelled: {name}"));
                        }
                        Err(e) => {
                            job.status = Status::Failed;
                            job.error = Some(e.clone());
                            lines.push(format!("Failed: {name}: {e}"));
                        }
                    }
                }
                for line in lines {
                    push_log(&mut s, line);
                }
            }
            ctx.request_repaint();
        });
    }

    fn start_install(&mut self, ctx: &egui::Context) {
        {
            let mut s = self.shared.lock().unwrap();
            if s.install.is_running() {
                return;
            }
            s.install = InstallUi::Running {
                stage: InstallStage::Downloading,
                progress: 0.02,
                downloaded: 0,
                total: engines::AUDIVERIS_BYTES,
            };
            push_log(
                &mut s,
                format!("Installing Audiveris {}...", engines::AUDIVERIS_VERSION),
            );
        }
        self.install_cancel.store(false, Ordering::SeqCst);
        let shared = Arc::clone(&self.shared);
        let cancel = Arc::clone(&self.install_cancel);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut on_event = |event: InstallEvent| {
                if let Ok(mut s) = shared.lock() {
                    if let InstallUi::Running {
                        stage,
                        progress,
                        downloaded,
                        total,
                    } = &mut s.install
                    {
                        match event {
                            InstallEvent::Stage(st) => {
                                *stage = st;
                                match st {
                                    InstallStage::Downloading => {
                                        *progress = progress.max(0.02)
                                    }
                                    InstallStage::Verifying => *progress = 0.90,
                                    InstallStage::Extracting => *progress = 0.94,
                                    InstallStage::Finishing => *progress = 0.98,
                                }
                            }
                            InstallEvent::Download {
                                downloaded: d,
                                total: t,
                            } => {
                                *downloaded = d;
                                *total = t.max(1);
                                *progress = 0.02
                                    + 0.86 * (d as f32 / t.max(1) as f32).clamp(0.0, 1.0);
                            }
                        }
                    }
                    drop(s);
                    ctx.request_repaint();
                }
            };
            let result = engines::install_audiveris(&mut on_event, &cancel);
            {
                let mut s = shared.lock().unwrap();
                match result {
                    Ok(engine) => {
                        s.install = InstallUi::Idle;
                        push_log(
                            &mut s,
                            format!(
                                "Audiveris {} installed at {}",
                                engines::AUDIVERIS_VERSION,
                                engine.root.display()
                            ),
                        );
                    }
                    Err(e) if e == util::CANCELLED => {
                        s.install = InstallUi::Idle;
                        push_log(&mut s, "Audiveris installation cancelled.");
                    }
                    Err(e) => {
                        s.install = InstallUi::Failed(e.clone());
                        push_log(&mut s, format!("Audiveris installation failed: {e}"));
                    }
                }
            }
            ctx.request_repaint();
        });
    }

    // -----------------------------------------------------------------------
    // UI sections
    // -----------------------------------------------------------------------

    fn top_bar(&mut self, ctx: &egui::Context, p: &Palette) {
        let lang_code = self.settings.language.clone();
        let mut new_lang: Option<String> = None;
        let mut new_theme: Option<String> = None;
        egui::TopBottomPanel::top("topbar")
            .frame(
                Frame::new()
                    .fill(p.panel)
                    .inner_margin(Margin::symmetric(16, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Image::new(egui::load::SizedTexture::new(
                            self.icon_tex.id(),
                            Vec2::new(32.0, 32.0),
                        ))
                        .corner_radius(CornerRadius::same(8)),
                    );
                    ui.add_space(2.0);
                    ui.vertical(|ui| {
                        ui.add_space(1.0);
                        ui.label(RichText::new("Sheet2MIDI").size(17.0).strong().color(p.text));
                        ui.label(
                            RichText::new(format!("Featherweight · v{}", util::VERSION))
                                .size(10.5)
                                .color(p.muted),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        egui::ComboBox::from_id_salt("lang_select")
                            .width(140.0)
                            .selected_text(lang::native_name(&self.settings.language))
                            .show_ui(ui, |ui| {
                                for (code, name) in lang::LANGUAGES {
                                    if ui
                                        .selectable_label(self.settings.language == *code, *name)
                                        .clicked()
                                    {
                                        new_lang = Some((*code).to_string());
                                    }
                                }
                            });
                        ui.label(
                            RichText::new(lang::t(&lang_code, "Language"))
                                .size(11.5)
                                .color(p.muted),
                        );
                        ui.add_space(8.0);
                        egui::ComboBox::from_id_salt("theme_select")
                            .width(118.0)
                            .selected_text(theme_label(&self.settings.theme, &lang_code))
                            .show_ui(ui, |ui| {
                                for theme in THEMES {
                                    if ui
                                        .selectable_label(
                                            self.settings.theme == *theme,
                                            theme_label(theme, &lang_code),
                                        )
                                        .clicked()
                                    {
                                        new_theme = Some((*theme).to_string());
                                    }
                                }
                            });
                        ui.label(
                            RichText::new(lang::t(&lang_code, "Theme"))
                                .size(11.5)
                                .color(p.muted),
                        );
                    });
                });
            });
        if let Some(code) = new_lang {
            self.settings.language = code;
        }
        if let Some(theme) = new_theme {
            self.settings.theme = theme;
        }
    }

    fn sidebar(&mut self, ctx: &egui::Context, p: &Palette) {
        let lang_code = self.settings.language.clone();
        let tr = |k: &'static str| lang::t(&lang_code, k);
        let default_out = util::default_output_dir().display().to_string();
        let install_state = self.shared.lock().unwrap().install.clone();
        let engine = self.engine.clone();
        let musescore = self.musescore.clone();

        let mut start_install = false;
        let mut browse_out = false;
        let mut open_out = false;
        let mut browse_aud = false;
        let mut browse_muse = false;

        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(326.0)
            .frame(
                Frame::new()
                    .fill(p.panel)
                    .inner_margin(Margin::symmetric(14, 14)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("sidebar_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        self.conversion_card(ui, p, &lang_code);
                        ui.add_space(10.0);
                        self.output_card(ui, p, &lang_code, &default_out, &mut browse_out, &mut open_out);
                        ui.add_space(10.0);
                        self.engines_card(
                            ui,
                            p,
                            &lang_code,
                            &install_state,
                            &engine,
                            &musescore,
                            &mut start_install,
                            &mut browse_aud,
                            &mut browse_muse,
                        );
                    });
            });

        if start_install {
            self.start_install(ctx);
        }
        if browse_out {
            if let Some(dir) = rfd::FileDialog::new()
                .set_title(tr("Output folder"))
                .pick_folder()
            {
                self.settings.output_dir = dir.display().to_string();
            }
        }
        if open_out {
            let dir = self.settings.effective_output_dir();
            let _ = std::fs::create_dir_all(&dir);
            if let Err(e) = util::open_path(&dir) {
                push_log(
                    &mut self.shared.lock().unwrap(),
                    format!("Could not open output folder: {e}"),
                );
            }
        }
        if browse_aud {
            if let Some(dir) = rfd::FileDialog::new()
                .set_title(tr("Audiveris folder"))
                .pick_folder()
            {
                self.settings.audiveris_dir = dir.display().to_string();
            }
        }
        if browse_muse {
            if let Some(file) = rfd::FileDialog::new()
                .set_title(tr("MuseScore program"))
                .add_filter("MuseScore", &["exe"])
                .pick_file()
            {
                self.settings.musescore_exe = file.display().to_string();
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn conversion_card(&mut self, ui: &mut egui::Ui, p: &Palette, lang_code: &str) {
        let tr = |k: &'static str| lang::t(lang_code, k);
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, p, tr("CONVERSION"));

            let mut midi_on = true;
            ui.add_enabled(
                false,
                egui::Checkbox::new(&mut midi_on, RichText::new(tr("MIDI included")).size(12.5)),
            );
            ui.add_space(4.0);
            ui.label(RichText::new(tr("Export options")).size(11.5).color(p.muted));
            ui.horizontal_wrapped(|ui| {
                for &format in EXPORT_CHOICES {
                    let label = match format {
                        "wav" => "WAV",
                        "musicxml" => "MusicXML",
                        "mxl" => "MXL",
                        "mp3" => "MP3",
                        "ogg" => "OGG",
                        other => other,
                    };
                    let mut on = self.settings.wants(format);
                    if ui
                        .checkbox(&mut on, RichText::new(label).size(12.5))
                        .changed()
                    {
                        if on {
                            if !self.settings.wants(format) {
                                self.settings.exports.push(format.to_string());
                            }
                        } else {
                            self.settings
                                .exports
                                .retain(|f| !f.eq_ignore_ascii_case(format));
                        }
                    }
                }
            });
            ui.label(
                RichText::new(tr("MuseScore is only needed for MP3/OGG."))
                    .size(11.0)
                    .color(p.muted),
            );

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(4.0);

            ui.columns(2, |cols| {
                cols[0].label(RichText::new(tr("Default BPM")).size(11.5).color(p.muted));
                cols[0].add(
                    egui::DragValue::new(&mut self.settings.default_bpm)
                        .range(20..=400)
                        .speed(1.0),
                );
                cols[1].label(
                    RichText::new(tr("Transpose (semitones)"))
                        .size(11.5)
                        .color(p.muted),
                );
                cols[1].add(egui::Slider::new(&mut self.settings.transpose, -24..=24));
            });

            ui.add_space(4.0);
            let mut override_on = self.settings.override_bpm.is_some();
            if ui
                .checkbox(
                    &mut override_on,
                    RichText::new(tr("BPM override (blank = detected)")).size(12.0),
                )
                .changed()
            {
                self.settings.override_bpm = if override_on {
                    Some(self.settings.default_bpm)
                } else {
                    None
                };
            }
            if let Some(bpm) = self.settings.override_bpm.as_mut() {
                ui.add(egui::DragValue::new(bpm).range(20..=400).speed(1.0));
            } else {
                ui.label(RichText::new(tr("Automatic")).size(11.5).color(p.muted));
            }

            ui.add_space(4.0);
            ui.label(RichText::new(tr("PDF pages")).size(11.5).color(p.muted));
            ui.add(
                egui::TextEdit::singleline(&mut self.settings.pdf_pages)
                    .hint_text(tr("All, e.g. 1-3,5"))
                    .desired_width(ui.available_width()),
            );
            let pages_text = self.settings.pdf_pages.trim().to_string();
            if !pages_text.is_empty() {
                if let Err(e) = pipeline::parse_page_range(&pages_text) {
                    ui.label(RichText::new(e).size(11.0).color(p.err));
                }
            }

            ui.add_space(2.0);
            egui::CollapsingHeader::new(RichText::new(tr("Advanced")).size(12.5).color(p.text))
                .default_open(false)
                .show(ui, |ui| {
                    ui.label(RichText::new(tr("PDF-DPI")).size(11.5).color(p.muted));
                    ui.add(
                        egui::DragValue::new(&mut self.settings.render_dpi)
                            .range(100..=600)
                            .speed(5.0),
                    );
                    ui.label(
                        RichText::new(tr("Target staff spacing (px)"))
                            .size(11.5)
                            .color(p.muted),
                    );
                    ui.add(
                        egui::DragValue::new(&mut self.settings.target_interline)
                            .range(12..=40)
                            .speed(1.0),
                    );
                    ui.label(
                        RichText::new(tr("Timeout per step (s)"))
                            .size(11.5)
                            .color(p.muted),
                    );
                    ui.add(
                        egui::DragValue::new(&mut self.settings.timeout_seconds)
                            .range(30..=3600)
                            .speed(10.0),
                    );
                    ui.add_space(2.0);
                    ui.checkbox(
                        &mut self.settings.crop,
                        RichText::new(tr("Crop white margins")).size(12.0),
                    );
                });
        });
    }

    fn output_card(
        &mut self,
        ui: &mut egui::Ui,
        p: &Palette,
        lang_code: &str,
        default_out: &str,
        browse_out: &mut bool,
        open_out: &mut bool,
    ) {
        let tr = |k: &'static str| lang::t(lang_code, k);
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, p, tr("Output"));
            ui.label(RichText::new(tr("Output folder")).size(11.5).color(p.muted));
            ui.add(
                egui::TextEdit::singleline(&mut self.settings.output_dir)
                    .hint_text(default_out)
                    .desired_width(ui.available_width()),
            );
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                if ui
                    .button(RichText::new(tr("Browse…")).size(12.0))
                    .clicked()
                {
                    *browse_out = true;
                }
                if ui
                    .button(RichText::new(tr("Open output folder")).size(12.0))
                    .clicked()
                {
                    *open_out = true;
                }
            });
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn engines_card(
        &mut self,
        ui: &mut egui::Ui,
        p: &Palette,
        lang_code: &str,
        install_state: &InstallUi,
        engine: &Option<engines::Audiveris>,
        musescore: &Option<PathBuf>,
        start_install: &mut bool,
        browse_aud: &mut bool,
        browse_muse: &mut bool,
    ) {
        let tr = |k: &'static str| lang::t(lang_code, k);
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, p, tr("Local engines"));

            ui.horizontal(|ui| {
                ui.label(RichText::new("Audiveris").strong().size(13.0).color(p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if engine.is_some() {
                        pill(ui, tr("Ready"), p.ok, p);
                    } else {
                        pill(ui, tr("Not installed"), p.muted, p);
                    }
                });
            });

            match install_state {
                InstallUi::Running {
                    stage,
                    progress,
                    downloaded,
                    total,
                } => {
                    ui.add_space(4.0);
                    ui.add(
                        egui::ProgressBar::new(progress.clamp(0.0, 1.0))
                            .desired_width(ui.available_width())
                            .fill(p.accent)
                            .corner_radius(CornerRadius::same(5))
                            .animate(true),
                    );
                    let stage_label = match stage {
                        InstallStage::Downloading => tr("Downloading"),
                        InstallStage::Verifying => tr("Verifying"),
                        InstallStage::Extracting => tr("Extracting"),
                        InstallStage::Finishing => tr("Finishing"),
                    };
                    let detail = match stage {
                        InstallStage::Downloading => format!(
                            "{} / {}",
                            util::human_bytes(*downloaded),
                            util::human_bytes(*total)
                        ),
                        _ => format!("{}%", (progress * 100.0).round() as u32),
                    };
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{stage_label} · {detail}"))
                                .size(11.5)
                                .color(p.muted),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(tr("Cancel")).size(11.5))
                                        .small(),
                                )
                                .clicked()
                            {
                                self.install_cancel.store(true, Ordering::SeqCst);
                            }
                        });
                    });
                }
                InstallUi::Failed(err) => {
                    ui.add_space(4.0);
                    ui.label(RichText::new(err).size(11.5).color(p.err));
                    ui.add_space(2.0);
                    if primary_button(ui, p, tr("Retry"), true).clicked() {
                        *start_install = true;
                    }
                }
                InstallUi::Idle => {
                    if engine.is_none() {
                        ui.add_space(6.0);
                        if primary_button(ui, p, tr("Install Audiveris"), true).clicked() {
                            *start_install = true;
                        }
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(tr(
                                "One-time 85 MB download from the official release, verified by SHA-256. Works fully offline afterwards.",
                            ))
                            .size(11.0)
                            .color(p.muted),
                        );
                    }
                }
            }
            if let Some(a) = engine {
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "v{} · {}",
                                engines::AUDIVERIS_VERSION,
                                util::shorten_path(&a.root, 40)
                            ))
                            .size(11.0)
                            .color(p.muted),
                        )
                        .truncate(),
                    )
                    .on_hover_text(a.root.display().to_string());
                });
            }

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr("MuseScore (optional)"))
                        .strong()
                        .size(13.0)
                        .color(p.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if musescore.is_some() {
                        pill(ui, tr("Ready"), p.ok, p);
                    } else {
                        pill(ui, tr("Not installed"), p.muted, p);
                    }
                });
            });
            match musescore {
                Some(path) => {
                    ui.add(
                        egui::Label::new(
                            RichText::new(util::shorten_path(path, 44))
                                .size(11.0)
                                .color(p.muted),
                        )
                        .truncate(),
                    )
                    .on_hover_text(path.display().to_string());
                }
                None => {
                    ui.label(
                        RichText::new(tr("MuseScore is only needed for MP3/OGG."))
                            .size(11.0)
                            .color(p.muted),
                    );
                }
            }

            ui.add_space(4.0);
            egui::CollapsingHeader::new(
                RichText::new(tr("Engine paths")).size(12.5).color(p.text),
            )
            .default_open(false)
            .show(ui, |ui| {
                ui.label(
                    RichText::new(tr("Audiveris folder"))
                        .size(11.5)
                        .color(p.muted),
                );
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 84.0).max(90.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.audiveris_dir)
                            .hint_text(tr("Optional"))
                            .desired_width(w),
                    );
                    if ui
                        .add(
                            egui::Button::new(RichText::new(tr("Browse…")).size(11.5)).small(),
                        )
                        .clicked()
                    {
                        *browse_aud = true;
                    }
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new(tr("MuseScore program"))
                        .size(11.5)
                        .color(p.muted),
                );
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 84.0).max(90.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.musescore_exe)
                            .hint_text(tr("Optional"))
                            .desired_width(w),
                    );
                    if ui
                        .add(
                            egui::Button::new(RichText::new(tr("Browse…")).size(11.5)).small(),
                        )
                        .clicked()
                    {
                        *browse_muse = true;
                    }
                });
            });

            ui.add_space(6.0);
            ui.label(
                RichText::new(tr("Everything runs locally on this PC."))
                    .size(11.0)
                    .color(p.muted),
            );
        });
    }

    fn log_panel(&mut self, ctx: &egui::Context, p: &Palette) {
        let lang_code = self.settings.language.clone();
        let tr = |k: &'static str| lang::t(&lang_code, k);
        let mut hide = false;
        egui::TopBottomPanel::bottom("log_panel")
            .resizable(false)
            .exact_height(172.0)
            .frame(
                Frame::new()
                    .fill(p.panel)
                    .inner_margin(Margin::symmetric(16, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tr("Log"))
                            .strong()
                            .size(13.0)
                            .color(p.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new(tr("Hide log")).size(11.5))
                                    .small(),
                            )
                            .clicked()
                        {
                            hide = true;
                        }
                    });
                });
                Frame::new()
                    .fill(p.input)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical()
                            .id_salt("log_scroll")
                            .stick_to_bottom(true)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&self.log_text)
                                        .monospace()
                                        .size(11.0)
                                        .color(p.muted),
                                );
                            });
                    });
            });
        if hide {
            self.show_log = false;
        }
    }

    fn central(&mut self, ctx: &egui::Context, p: &Palette) {
        let lang_code = self.settings.language.clone();
        let tr = |k: &'static str| lang::t(&lang_code, k);
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(p.bg)
                    .inner_margin(Margin::symmetric(20, 16)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(tr("From sheet music to MIDI"))
                        .size(23.0)
                        .strong()
                        .color(p.text),
                );
                ui.add_space(1.0);
                ui.label(
                    RichText::new(tr(
                        "Recognize sheet music images and PDFs locally and export them as MIDI.",
                    ))
                    .size(13.0)
                    .color(p.muted),
                );
                ui.add_space(12.0);

                // Drop zone
                let dz_fill = if hovering {
                    p.accent.gamma_multiply(if p.dark { 0.14 } else { 0.08 })
                } else {
                    p.card
                };
                let dz_stroke = Stroke::new(
                    if hovering { 1.6_f32 } else { 1.0_f32 },
                    if hovering { p.accent } else { p.border },
                );
                let mut picked: Option<Vec<PathBuf>> = None;
                Frame::new()
                    .fill(dz_fill)
                    .stroke(dz_stroke)
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::symmetric(18, 14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(tr("Drop files here"))
                                    .size(16.0)
                                    .strong()
                                    .color(p.text),
                            );
                            ui.add_space(1.0);
                            ui.label(
                                RichText::new(tr(
                                    "PNG, JPG, TIFF or PDF · up to 100 MB per file",
                                ))
                                .size(12.0)
                                .color(p.muted),
                            );
                            ui.add_space(4.0);
                            let select_btn = egui::Button::new(
                                RichText::new(tr("Select files"))
                                    .size(12.5)
                                    .color(p.accent_text)
                                    .strong(),
                            )
                            .fill(p.accent)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(0.0, 28.0));
                            if ui.add(select_btn).clicked() {
                                picked = rfd::FileDialog::new()
                                    .set_title(tr("Select files"))
                                    .add_filter(
                                        "Sheet music, MusicXML, MIDI",
                                        &[
                                            "png", "jpg", "jpeg", "tif", "tiff", "pdf", "musicxml",
                                            "xml", "mxl", "mid", "midi",
                                        ],
                                    )
                                    .add_filter(
                                        "Sheet music images & PDF",
                                        &["png", "jpg", "jpeg", "tif", "tiff", "pdf"],
                                    )
                                    .add_filter("MusicXML", &["musicxml", "xml", "mxl"])
                                    .add_filter("MIDI", &["mid", "midi"])
                                    .pick_files();
                            }
                        });
                    });
                if let Some(files) = picked {
                    self.add_paths(files, ctx);
                }
                ui.add_space(12.0);

                // Snapshot the queue once per frame.
                let (jobs_snapshot, running) = {
                    let s = self.shared.lock().unwrap();
                    (s.jobs.clone(), s.running)
                };
                let total = jobs_snapshot.len();
                let pending = jobs_snapshot
                    .iter()
                    .filter(|j| j.status == Status::Pending)
                    .count();
                let finished = jobs_snapshot
                    .iter()
                    .filter(|j| {
                        matches!(j.status, Status::Done | Status::Failed | Status::Cancelled)
                    })
                    .count();
                let active = jobs_snapshot.iter().any(|j| j.status == Status::Running);

                let mut do_start = false;
                let mut do_remove_finished = false;
                let mut actions: Vec<Action> = Vec::new();

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{} ({})", tr("Queue"), total))
                            .size(16.0)
                            .strong()
                            .color(p.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(ui, p, tr("Start"), pending > 0 && !running).clicked() {
                            do_start = true;
                        }
                        if ui
                            .add_enabled(running || active, egui::Button::new(tr("Stop")))
                            .clicked()
                        {
                            self.cancel.store(true, Ordering::SeqCst);
                        }
                        if ui
                            .add_enabled(
                                finished > 0,
                                egui::Button::new(tr("Remove finished")),
                            )
                            .clicked()
                        {
                            do_remove_finished = true;
                        }
                        ui.add_space(4.0);
                        let log_button = if self.show_log {
                            tr("Hide log")
                        } else {
                            tr("Show log")
                        };
                        if ui.add(egui::Button::new(log_button)).clicked() {
                            self.show_log = !self.show_log;
                        }
                    });
                });
                ui.add_space(2.0);

                egui::ScrollArea::vertical()
                    .id_salt("job_list")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if jobs_snapshot.is_empty() {
                            empty_state(ui, p, &lang_code);
                        } else {
                            for job in &jobs_snapshot {
                                job_card(ui, p, job, &lang_code, &mut actions);
                                ui.add_space(8.0);
                            }
                        }
                    });

                for action in actions {
                    match action {
                        Action::Retry(id) => {
                            let mut reset = false;
                            {
                                let mut s = self.shared.lock().unwrap();
                                if let Some(job) = s.jobs.iter_mut().find(|j| j.id == id) {
                                    if matches!(job.status, Status::Failed | Status::Cancelled) {
                                        job.status = Status::Pending;
                                        job.error = None;
                                        job.warnings.clear();
                                        job.outputs.clear();
                                        job.midi = None;
                                        job.elapsed_ms = None;
                                        job.engine_ms = None;
                                        job.detail.clear();
                                        job.fraction = 0.0;
                                        job.started = None;
                                        job.notes = 0;
                                        job.tracks = 0;
                                        job.pages = None;
                                        reset = true;
                                    }
                                }
                            }
                            if reset {
                                self.spawn_worker(ctx);
                            }
                        }
                        Action::Remove(id) => {
                            let mut s = self.shared.lock().unwrap();
                            s.jobs.retain(|j| j.id != id || j.status == Status::Running);
                        }
                        Action::Open(path) => {
                            if let Err(e) = util::open_path(&path) {
                                let mut s = self.shared.lock().unwrap();
                                push_log(&mut s, format!("Could not open {}: {e}", path.display()));
                            }
                        }
                        Action::Reveal(path) => {
                            if let Err(e) = util::reveal_path(&path) {
                                let mut s = self.shared.lock().unwrap();
                                push_log(&mut s, format!("Could not show {}: {e}", path.display()));
                            }
                        }
                    }
                }
                if do_remove_finished {
                    let mut s = self.shared.lock().unwrap();
                    s.jobs.retain(|j| {
                        !matches!(j.status, Status::Done | Status::Failed | Status::Cancelled)
                    });
                }
                if do_start {
                    self.spawn_worker(ctx);
                }
            });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Files dropped onto the window.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.add_paths(dropped, ctx);
        }

        // Engine status refresh (immediately after an install finishes).
        let installing = self.shared.lock().unwrap().install.is_running();
        if self.install_was_running && !installing {
            self.engine_checked = Instant::now() - Duration::from_secs(5);
        }
        self.install_was_running = installing;
        if self.engine_checked.elapsed() >= Duration::from_millis(900) {
            self.refresh_engines();
        }

        // Theme and log text.
        let palette = Palette::for_theme(&self.settings.theme);
        if self.style_theme != self.settings.theme {
            apply_style(ctx, &palette);
            self.style_theme = self.settings.theme.clone();
        }
        let (log_rev, running_now) = {
            let s = self.shared.lock().unwrap();
            (
                s.log_rev,
                s.running || s.jobs.iter().any(|j| j.status == Status::Running),
            )
        };
        if log_rev != self.log_seen {
            let s = self.shared.lock().unwrap();
            self.log_text = s.logs.join("\n");
            self.log_seen = log_rev;
        }

        self.top_bar(ctx, &palette);
        self.sidebar(ctx, &palette);
        if self.show_log {
            self.log_panel(ctx, &palette);
        }
        self.central(ctx, &palette);

        // Autosave settings shortly after the last change.
        if self.settings != self.last_saved {
            let since = *self.dirty_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= Duration::from_millis(650) {
                let mut to_save = self.settings.clone();
                to_save.sanitize();
                to_save.save();
                self.last_saved = to_save;
                self.dirty_since = None;
                self.engine_checked = Instant::now() - Duration::from_secs(5);
            } else {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        } else {
            self.dirty_since = None;
        }

        if running_now || installing {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

// ---------------------------------------------------------------------------
// Widgets
// ---------------------------------------------------------------------------

/// Adds one file to the queue unless the same path is already waiting or
/// running. Re-adding a finished file is allowed.
fn try_add_job(
    jobs: &mut Vec<Job>,
    next_id: &mut u64,
    path: PathBuf,
) -> std::result::Result<(), &'static str> {
    if jobs
        .iter()
        .any(|j| matches!(j.status, Status::Pending | Status::Running) && j.input == path)
    {
        return Err("already queued");
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("score")
        .to_string();
    let id = *next_id;
    *next_id += 1;
    jobs.push(Job::new(id, path, name));
    Ok(())
}

fn card_frame(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(13, 12))
}

fn section_title(ui: &mut egui::Ui, p: &Palette, text: &str) {
    ui.label(
        RichText::new(text)
            .size(10.5)
            .strong()
            .color(p.muted),
    );
    ui.add_space(3.0);
}

fn primary_button(ui: &mut egui::Ui, p: &Palette, text: &str, enabled: bool) -> egui::Response {
    let (fill, fg, stroke) = if enabled {
        (p.accent, p.accent_text, Stroke::NONE)
    } else {
        (p.card, p.muted, Stroke::new(1.0_f32, p.border))
    };
    let button = egui::Button::new(RichText::new(text).strong().color(fg))
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(8))
        .min_size(Vec2::new(0.0, 30.0));
    ui.add_enabled(enabled, button)
}

fn pill(ui: &mut egui::Ui, text: &str, color: Color32, p: &Palette) {
    Frame::new()
        .fill(color.gamma_multiply(if p.dark { 0.18 } else { 0.14 }))
        .corner_radius(CornerRadius::same(20))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).strong().color(color));
        });
}

fn badge(ui: &mut egui::Ui, text: &str, color: Color32, p: &Palette) {
    Frame::new()
        .fill(color.gamma_multiply(if p.dark { 0.18 } else { 0.13 }))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.0).strong().color(color));
        });
}

fn theme_label(name: &str, lang_code: &str) -> &'static str {
    let key = match name {
        "ivory" => "Ivory",
        "ocean" => "Ocean",
        "forest" => "Forest",
        "rose" => "Rose",
        _ => "Midnight",
    };
    lang::t(lang_code, key)
}

fn kind_badge(job: &Job) -> (String, Color32, bool) {
    match job.kind {
        Some(JobKind::Sheet) => (
            util::ext_lower(&job.input).to_ascii_uppercase(),
            Color32::from_rgb(251, 191, 36),
            false,
        ),
        Some(JobKind::Score) => {
            let ext = util::ext_lower(&job.input);
            let label = if ext == "mxl" { "MXL" } else { "XML" };
            (label.to_string(), Color32::from_rgb(124, 156, 255), true)
        }
        Some(JobKind::Midi) => ("MID".to_string(), Color32::from_rgb(74, 222, 128), false),
        None => ("FILE".to_string(), Color32::from_rgb(138, 148, 167), false),
    }
}

fn job_summary(job: &Job) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(pages) = job.pages {
        parts.push(format!("{pages} page{}", if pages == 1 { "" } else { "s" }));
    }
    if job.notes > 0 {
        parts.push(format!("{} notes", job.notes));
    }
    if job.tracks > 0 {
        parts.push(format!(
            "{} track{}",
            job.tracks,
            if job.tracks == 1 { "" } else { "s" }
        ));
    }
    if let Some(ms) = job.engine_ms {
        parts.push(format!("OMR {}", util::human_duration_ms(ms)));
    }
    parts.join(" · ")
}

fn empty_state(ui: &mut egui::Ui, p: &Palette, lang_code: &str) {
    Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::symmetric(18, 30))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(lang::t(lang_code, "No files added yet."))
                        .size(15.0)
                        .strong()
                        .color(p.text),
                );
                ui.label(
                    RichText::new(lang::t(lang_code, "Select files or drop them here"))
                        .size(12.5)
                        .color(p.muted),
                );
            });
        });
}

fn job_card(
    ui: &mut egui::Ui,
    p: &Palette,
    job: &Job,
    lang_code: &str,
    actions: &mut Vec<Action>,
) {
    let tr = |k: &'static str| lang::t(lang_code, k);
    let border = match job.status {
        Status::Running => p.accent.gamma_multiply(0.65),
        Status::Failed => p.err.gamma_multiply(0.60),
        _ => p.border,
    };
    Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (label, hard_color, is_accent) = kind_badge(job);
                let badge_color = if is_accent {
                    p.accent
                } else if label == "MID" {
                    p.ok
                } else if label == "FILE" {
                    p.muted
                } else {
                    hard_color
                };
                badge(ui, &label, badge_color, p);
                ui.add_space(2.0);
                let avail = ui.available_width();
                let max_chars = (((avail - 190.0) / 7.0).clamp(14.0, 64.0)) as usize;
                let name = util::shorten_middle(&job.name, max_chars);
                ui.add(egui::Label::new(RichText::new(name).strong().size(14.0).color(p.text)).truncate())
                    .on_hover_text(job.input.display().to_string());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let time_text = match (job.status, job.started, job.elapsed_ms) {
                        (Status::Running, Some(t), _) => {
                            util::human_duration_ms(t.elapsed().as_millis() as u64)
                        }
                        (_, _, Some(ms)) => util::human_duration_ms(ms),
                        _ => String::new(),
                    };
                    if !time_text.is_empty() {
                        ui.label(RichText::new(time_text).size(11.5).color(p.muted));
                    }
                    let (status_text, status_color): (String, Color32) = match job.status {
                        Status::Pending => (tr("Pending").to_string(), p.muted),
                        Status::Running => {
                            (tr(pipeline::stage_label(job.stage)).to_string(), p.accent)
                        }
                        Status::Done => (tr("Done").to_string(), p.ok),
                        Status::Failed => (tr("Error").to_string(), p.err),
                        Status::Cancelled => (tr("Cancelled").to_string(), p.warn),
                    };
                    pill(ui, &status_text, status_color, p);
                });
            });

            match job.status {
                Status::Running => {
                    ui.add_space(4.0);
                    let frac = job.fraction.clamp(0.0, 1.0);
                    ui.add(
                        egui::ProgressBar::new(frac)
                            .desired_width(ui.available_width())
                            .fill(p.accent)
                            .corner_radius(CornerRadius::same(5))
                            .animate(true),
                    );
                    ui.add_space(2.0);
                    let stage = tr(pipeline::stage_label(job.stage));
                    let detail = if job.detail.is_empty() {
                        String::new()
                    } else {
                        format!(" · {}", job.detail)
                    };
                    ui.label(
                        RichText::new(format!(
                            "{stage}{detail} · {}%",
                            (frac * 100.0).round() as u32
                        ))
                        .size(11.5)
                        .color(p.muted),
                    );
                }
                Status::Done => {
                    ui.add_space(4.0);
                    let summary = job_summary(job);
                    if !summary.is_empty() {
                        ui.label(RichText::new(summary).size(11.5).color(p.muted));
                    }
                    if !job.outputs.is_empty() {
                        ui.add_space(2.0);
                        ui.horizontal_wrapped(|ui| {
                            for out in &job.outputs {
                                let fname = out
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("file");
                                let short = util::shorten_middle(fname, 34);
                                let primary = job.midi.as_ref().is_some_and(|m| m == out);
                                let color = if primary { p.accent } else { p.text };
                                let fill = if primary {
                                    p.accent.gamma_multiply(if p.dark { 0.20 } else { 0.14 })
                                } else {
                                    p.panel
                                };
                                let stroke = if primary {
                                    p.accent.gamma_multiply(0.55)
                                } else {
                                    p.border
                                };
                                let chip = egui::Button::new(
                                    RichText::new(short).size(11.5).color(color),
                                )
                                .fill(fill)
                                .stroke(Stroke::new(1.0_f32, stroke))
                                .corner_radius(CornerRadius::same(7))
                                .min_size(Vec2::new(0.0, 24.0));
                                if ui
                                    .add(chip)
                                    .on_hover_text(out.display().to_string())
                                    .clicked()
                                {
                                    actions.push(Action::Open(out.clone()));
                                }
                            }
                            if let Some(midi) = &job.midi {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(tr("Show in folder")).size(11.5),
                                        )
                                        .small(),
                                    )
                                    .clicked()
                                {
                                    actions.push(Action::Reveal(midi.clone()));
                                }
                            }
                        });
                    }
                    for w in &job.warnings {
                        ui.label(
                            RichText::new(format!("Warning: {w}"))
                                .size(11.5)
                                .color(p.warn),
                        );
                    }
                }
                Status::Failed => {
                    ui.add_space(4.0);
                    let err = job.error.as_deref().unwrap_or("Conversion failed");
                    ui.label(RichText::new(err).size(12.0).color(p.err));
                    ui.add_space(2.0);
                    if ui
                        .add(egui::Button::new(RichText::new(tr("Retry")).size(11.5)).small())
                        .clicked()
                    {
                        actions.push(Action::Retry(job.id));
                    }
                }
                Status::Cancelled => {
                    ui.add_space(4.0);
                    if ui
                        .add(egui::Button::new(RichText::new(tr("Retry")).size(11.5)).small())
                        .clicked()
                    {
                        actions.push(Action::Retry(job.id));
                    }
                }
                Status::Pending => {}
            }

            if !matches!(job.status, Status::Running) {
                ui.add_space(2.0);
                if ui
                    .add(
                        egui::Button::new(RichText::new(tr("Remove")).size(11.5))
                            .small()
                            .frame(false),
                    )
                    .clicked()
                {
                    actions.push(Action::Remove(job.id));
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_is_round_with_notes() {
        let icon = make_icon(64);
        assert_eq!(icon.width, 64);
        assert_eq!(icon.height, 64);
        assert_eq!(icon.rgba.len(), 64 * 64 * 4);
        let alpha = |x: u32, y: u32| icon.rgba[((y * 64 + x) * 4 + 3) as usize];
        assert_eq!(alpha(32, 32), 255, "centre must be opaque");
        assert_eq!(alpha(0, 0), 0, "top-left corner must be transparent");
        assert_eq!(alpha(63, 63), 0, "bottom-right corner must be transparent");
        let white = icon
            .rgba
            .chunks_exact(4)
            .any(|px| px == [255, 255, 255, 255]);
        assert!(white, "note heads/stems should be white");
        if let Ok(path) = std::env::var("SHEET2MIDI_ICON_PREVIEW") {
            let _ = image::save_buffer_with_format(
                &path,
                &icon.rgba,
                64,
                64,
                image::ColorType::Rgba8,
                image::ImageFormat::Png,
            );
        }
    }

    #[test]
    fn palettes_cover_every_theme() {
        for theme in THEMES {
            let p = Palette::for_theme(theme);
            assert_ne!(p.accent, p.bg);
            assert_ne!(p.text, p.bg);
        }
        assert!(!Palette::for_theme("ivory").dark);
        assert!(Palette::for_theme("midnight").dark);
    }
}
