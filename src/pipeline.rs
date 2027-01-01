//! The conversion pipeline: sheet images/PDFs -> Audiveris (batched) -> MIDI,
//! MusicXML/MXL -> native MIDI in milliseconds, plus WAV synthesis and
//! optional MP3/OGG through MuseScore.

use crate::{engines, midi, pdf, scale, score, settings::Settings, synth, util};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, String>;

/// Scale multipliers tried for pages Audiveris could not recognize.
const RETRY_MULTIPLIERS: [f32; 3] = [1.0, 1.4, 2.0];
const MAX_PAGES: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobKind {
    /// MusicXML or MXL: converted natively.
    Score,
    /// Image or PDF: needs optical music recognition.
    Sheet,
    /// Standard MIDI file: copied and optionally synthesized to WAV.
    Midi,
}

pub fn job_kind(path: &Path) -> Option<JobKind> {
    if util::is_score(path) {
        Some(JobKind::Score)
    } else if util::is_sheet(path) {
        Some(JobKind::Sheet)
    } else if util::is_midi(path) {
        Some(JobKind::Midi)
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Render,
    Omr,
    Midi,
    Export,
}

/// The English labels are also translation keys for the UI.
pub fn stage_label(stage: Stage) -> &'static str {
    match stage {
        Stage::Render => "Render",
        Stage::Omr => "OMR",
        Stage::Midi => "MIDI",
        Stage::Export => "Export",
    }
}

#[derive(Clone, Debug)]
pub struct Progress {
    pub stage: Stage,
    /// Overall job progress 0.0 ..= 1.0.
    pub fraction: f32,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct JobOutput {
    pub midi: PathBuf,
    pub extras: Vec<PathBuf>,
    pub warnings: Vec<String>,
    pub elapsed_ms: u64,
    pub notes: usize,
    pub tracks: usize,
    pub measure_count: usize,
    pub duration_ticks: u32,
    pub pages: Option<usize>,
    pub engine_ms: Option<u64>,
}

/// Parses a page selection like "1-3,5". An empty string means all pages
/// and yields an empty vector. Pages are returned sorted and deduplicated.
pub fn parse_page_range(input: &str) -> Result<Vec<u32>> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let mut pages: Vec<u32> = Vec::new();
    for token in trimmed.split(',') {
        let token = token.trim();
        if token.is_empty() {
            return Err(format!(
                "Invalid page range '{input}'. Use numbers and ranges such as 1-3,5."
            ));
        }
        let parsed: Vec<u32> = if let Some((a, b)) = token.split_once('-') {
            let a: u32 = a
                .trim()
                .parse()
                .map_err(|_| format!("Invalid page range '{input}'. Use numbers and ranges such as 1-3,5."))?;
            let b: u32 = b
                .trim()
                .parse()
                .map_err(|_| format!("Invalid page range '{input}'. Use numbers and ranges such as 1-3,5."))?;
            if a == 0 || b == 0 || a > b {
                return Err(format!(
                    "Invalid page range '{token}': pages start at 1 and the first number must not exceed the second."
                ));
            }
            if b - a > MAX_PAGES as u32 {
                return Err(format!("Page range '{token}' selects too many pages (limit {MAX_PAGES})."));
            }
            (a..=b).collect()
        } else {
            let n: u32 = token
                .parse()
                .map_err(|_| format!("Invalid page range '{input}'. Use numbers and ranges such as 1-3,5."))?;
            if n == 0 {
                return Err("Invalid page range: pages start at 1.".into());
            }
            vec![n]
        };
        pages.extend(parsed);
        if pages.len() > MAX_PAGES {
            return Err(format!("Page selection contains more than {MAX_PAGES} pages."));
        }
    }
    pages.sort_unstable();
    pages.dedup();
    Ok(pages)
}

/// Picks `stem`, or `stem-1`, `stem-2`, ... so that no requested output file
/// already exists in `dir`.
pub fn unique_stem(dir: &Path, stem: &str, exts: &[String]) -> String {
    let stem = if stem.trim().is_empty() { "score" } else { stem };
    for i in 0..10_000 {
        let candidate = if i == 0 { stem.to_string() } else { format!("{stem}-{i}") };
        if exts.iter().all(|ext| !dir.join(format!("{candidate}.{ext}")).exists()) {
            return candidate;
        }
    }
    format!("{stem}-{}", std::process::id())
}

/// Removes the work folder when the conversion ends, also on errors.
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn kill_tree(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        let mut kill = Command::new("taskkill.exe");
        kill.args(["/PID", &child.id().to_string(), "/T", "/F"]);
        util::hidden(&mut kill);
        let _ = kill.output();
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn log_tail(path: &Path, max_chars: usize) -> String {
    let text = fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let mut picked: Vec<&str> = Vec::new();
    let mut len = 0usize;
    for line in lines.iter().rev() {
        if picked.len() >= 4 || len + line.chars().count() > max_chars {
            break;
        }
        len += line.chars().count() + 1;
        picked.push(line);
    }
    picked.reverse();
    picked.join(" | ")
}

struct BatchOutcome {
    timed_out: bool,
    cancelled: bool,
}

fn run_audiveris_batch(
    engine: &engines::Audiveris,
    pages: &[PathBuf],
    out_dir: &Path,
    log_path: &Path,
    timeout: Duration,
    cancel: &AtomicBool,
    elapsed: &mut Duration,
    on_tick: &mut dyn FnMut(Duration),
) -> Result<BatchOutcome> {
    fs::create_dir_all(out_dir).map_err(|e| format!("Cannot create OMR output folder: {e}"))?;
    let log = fs::File::create(log_path).map_err(|e| format!("Cannot create OMR log: {e}"))?;
    let log_err = log.try_clone().map_err(|e| format!("Cannot create OMR log: {e}"))?;
    let mut cmd = Command::new(&engine.java);
    cmd.args([
        "--add-exports=java.desktop/sun.awt.image=ALL-UNNAMED",
        "--enable-native-access=ALL-UNNAMED",
        "-Xmx2G",
        "-Djava.awt.headless=true",
        "-cp",
    ])
    .arg(engine.classpath())
    .arg("Audiveris")
    .args(["-batch", "-export", "-output"])
    .arg(out_dir)
    .arg("--")
    .args(pages)
    .stdin(Stdio::null())
    .stdout(Stdio::from(log))
    .stderr(Stdio::from(log_err));
    util::hidden(&mut cmd);
    let started = Instant::now();
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not start Audiveris ({}): {e}", engine.java.display()))?;
    loop {
        if cancel.load(Ordering::Relaxed) {
            kill_tree(&mut child);
            return Ok(BatchOutcome { timed_out: false, cancelled: true });
        }
        match child.try_wait() {
            Ok(Some(_status)) => {
                *elapsed += started.elapsed();
                return Ok(BatchOutcome { timed_out: false, cancelled: false });
            }
            Ok(None) => {}
            Err(e) => {
                kill_tree(&mut child);
                return Err(format!("Audiveris failed: {e}"));
            }
        }
        let elapsed_now = started.elapsed();
        if elapsed_now >= timeout {
            kill_tree(&mut child);
            *elapsed += elapsed_now;
            return Ok(BatchOutcome { timed_out: true, cancelled: false });
        }
        on_tick(elapsed_now);
        std::thread::sleep(Duration::from_millis(80));
    }
}

type PreparedPage = (usize, Result<PathBuf>);

fn prepare_pages(
    sources: &[(usize, PathBuf)],
    out_dir: &Path,
    target_interline: f32,
    multiplier: f32,
    crop: bool,
) -> Vec<PreparedPage> {
    let _ = fs::create_dir_all(out_dir);
    std::thread::scope(|scope| {
        let handles: Vec<_> = sources
            .iter()
            .map(|(idx, src)| {
                let src = src.clone();
                let output = out_dir.join(format!("page-{:04}.png", idx + 1));
                let handle = scope.spawn(move || {
                    scale::prepare(&src, &output, target_interline, multiplier, crop).map(|_| output.clone())
                });
                (*idx, handle)
            })
            .collect();
        handles
            .into_iter()
            .map(|(idx, handle)| {
                let res = match handle.join() {
                    Ok(r) => r,
                    Err(_) => Err("Image preparation failed unexpectedly".to_string()),
                };
                (idx, res)
            })
            .collect()
    })
}

/// Converts one file. Reports progress and returns all written outputs.
/// Returns `util::CANCELLED` when the caller stopped the job.
pub fn convert_job(
    input: &Path,
    settings: &Settings,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<JobOutput> {
    let started = Instant::now();
    if !input.is_file() {
        return Err(format!("File not found: '{}'", input.display()));
    }
    let kind = job_kind(input).ok_or_else(|| {
        format!(
            "Unsupported file type '.{}'. Supported: PNG, JPG, TIFF, PDF, MusicXML, MXL and MIDI.",
            util::ext_lower(input)
        )
    })?;
    if cancel.load(Ordering::Relaxed) {
        return Err(util::CANCELLED.into());
    }
    let file_stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("score")
        .to_string();
    let work = TempDir(util::job_temp_dir(&file_stem));
    let mut warnings: Vec<String> = Vec::new();
    let emit = |progress: &mut dyn FnMut(Progress), stage: Stage, fraction: f32, detail: String| {
        progress(Progress { stage, fraction: fraction.clamp(0.0, 1.0), detail });
    };

    let mut source_xml: Option<String> = None;
    let mut sheet_pages: Option<usize> = None;
    let mut engine_ms: Option<u64> = None;

    let (midi_bytes, midi_stats) = match kind {
        JobKind::Score => {
            emit(progress, Stage::Midi, 0.05, "Reading score".into());
            let xml = score::read_score(input)?;
            let prepared = score::prepare(&xml, settings.default_bpm, settings.override_bpm, settings.transpose)?;
            emit(progress, Stage::Midi, 0.2, "Converting to MIDI".into());
            let converted = midi::convert(&prepared)?;
            let stats = (converted.notes, converted.tracks, converted.measure_count, converted.duration_ticks);
            for w in &converted.warnings {
                warnings.push(w.clone());
            }
            source_xml = Some(prepared);
            (converted.bytes, stats)
        }
        JobKind::Midi => {
            emit(progress, Stage::Midi, 0.05, "Reading MIDI".into());
            let bytes = fs::read(input).map_err(|e| format!("Cannot read '{}': {e}", input.display()))?;
            if bytes.len() < 14 || &bytes[..4] != b"MThd" {
                return Err("Not a valid Standard MIDI File (missing MThd header)".into());
            }
            if settings.override_bpm.is_some() || settings.transpose != 0 {
                warnings.push(
                    "Tempo and transpose options only apply to scores and sheet music; MIDI input is copied unchanged."
                        .to_string(),
                );
            }
            (bytes, (0usize, 0usize, 0usize, 0u32))
        }
        JobKind::Sheet => {
            // Fail fast when no OMR engine is available.
            let engine = engines::find_audiveris(&settings.audiveris_dir).ok_or_else(|| {
                if settings.audiveris_dir.trim().is_empty() {
                    "Audiveris is not installed yet. Click \"Install Audiveris\" in the Engine panel (one-time 85 MB download), or set the Audiveris folder in the settings. From the command line use: Sheet2MIDI --install-audiveris".to_string()
                } else {
                    format!(
                        "Audiveris was not found in '{}'. Point the Audiveris folder setting at the folder containing app/ and runtime/, or clear it to search automatically.",
                        settings.audiveris_dir.trim()
                    )
                }
            })?;
            let is_pdf = util::ext_lower(input) == "pdf";
            let sources: Vec<PathBuf> = if is_pdf {
                let selected = parse_page_range(&settings.pdf_pages)?;
                emit(progress, Stage::Render, 0.01, "Rendering PDF pages".into());
                let render_dir = work.0.join("render");
                let mut rendered = pdf::render_pages(
                    input,
                    &selected,
                    settings.render_dpi,
                    &render_dir,
                    &mut |done, total| {
                        let f = 0.02 + 0.10 * (done as f32 / total.max(1) as f32);
                        emit(progress, Stage::Render, f, format!("PDF page {done}/{total}"));
                    },
                )?;
                rendered.sort();
                rendered
            } else {
                vec![input.to_path_buf()]
            };
            if cancel.load(Ordering::Relaxed) {
                return Err(util::CANCELLED.into());
            }
            let total_pages = sources.len();

            // Attempt 0: preprocess every page in parallel.
            emit(progress, Stage::Omr, 0.13, format!("Preparing {total_pages} page(s)"));
            let all_indexed: Vec<(usize, PathBuf)> = sources.iter().cloned().enumerate().collect();
            let first = prepare_pages(
                &all_indexed,
                &work.0.join("prep-0"),
                settings.target_interline as f32,
                RETRY_MULTIPLIERS[0],
                settings.crop,
            );
            let mut pending_pages: Vec<usize> = Vec::new();
            let mut prepared: BTreeMap<usize, PathBuf> = BTreeMap::new();
            let mut failed_pages: BTreeMap<usize, String> = BTreeMap::new();
            for (idx, res) in first {
                match res {
                    Ok(path) => {
                        pending_pages.push(idx);
                        prepared.insert(idx, path);
                    }
                    Err(e) => {
                        warnings.push(format!("Page {}: {e}", idx + 1));
                        failed_pages.insert(idx, e);
                    }
                }
            }
            if pending_pages.is_empty() {
                let first_err = failed_pages
                    .values()
                    .next()
                    .cloned()
                    .unwrap_or_else(|| "No readable pages".into());
                return Err(format!("No page could be prepared for recognition: {first_err}"));
            }
            let mut recognized: BTreeMap<usize, String> = BTreeMap::new();
            let mut total_engine = Duration::ZERO;
            let mut last_log = work.0.join("attempt-0.log");
            let timeout = Duration::from_secs(settings.timeout_seconds.max(5));
            let mut attempt = 0usize;
            let mut timed_out_last = false;
            while !pending_pages.is_empty() && attempt < RETRY_MULTIPLIERS.len() {
                if cancel.load(Ordering::Relaxed) {
                    return Err(util::CANCELLED.into());
                }
                if attempt > 0 {
                    emit(
                        progress,
                        Stage::Omr,
                        0.22,
                        format!("Retrying {} page(s) at higher resolution (attempt {})", pending_pages.len(), attempt + 1),
                    );
                    let subset: Vec<(usize, PathBuf)> = pending_pages
                        .iter()
                        .map(|idx| (*idx, sources[*idx].clone()))
                        .collect();
                    let retry_dir = work.0.join(format!("prep-{attempt}"));
                    let results = prepare_pages(
                        &subset,
                        &retry_dir,
                        settings.target_interline as f32,
                        RETRY_MULTIPLIERS[attempt],
                        settings.crop,
                    );
                    let mut ok = Vec::new();
                    for (idx, res) in results {
                        match res {
                            Ok(path) => {
                                prepared.insert(idx, path);
                                ok.push(idx);
                            }
                            Err(e) => {
                                warnings.push(format!("Page {}: {e}", idx + 1));
                                failed_pages.insert(idx, e);
                            }
                        }
                    }
                    pending_pages = ok;
                    if pending_pages.is_empty() {
                        break;
                    }
                }
                let attempt_tag = format!("attempt-{attempt}");
                let out_dir = work.0.join(format!("omr-{attempt}"));
                let log_path = work.0.join(format!("audiveris-{attempt_tag}.log"));
                let inputs: Vec<PathBuf> = pending_pages
                    .iter()
                    .filter_map(|idx| prepared.get(idx).cloned())
                    .collect();
                let attempt_index = attempt;
                let recognized_before = recognized.len();
                let outcome = run_audiveris_batch(
                    &engine,
                    &inputs,
                    &out_dir,
                    &log_path,
                    timeout,
                    cancel,
                    &mut total_engine,
                    &mut |elapsed| {
                        // Engine progress is unknown; ease towards the end of this attempt's band.
                        let base = 0.22 + 0.58 * (attempt_index as f32 / RETRY_MULTIPLIERS.len() as f32);
                        let span = 0.58 / RETRY_MULTIPLIERS.len() as f32;
                        let eased = 1.0 - (-elapsed.as_secs_f32() / 18.0).exp();
                        let f = base + span * 0.9 * eased;
                        emit(progress, Stage::Omr, f, format!("Audiveris · {:.1} s", elapsed.as_secs_f32()));
                    },
                )?;
                if outcome.cancelled {
                    return Err(util::CANCELLED.into());
                }
                timed_out_last = outcome.timed_out;
                last_log = log_path;
                let mut still_missing: Vec<usize> = Vec::new();
                for &idx in &pending_pages {
                    let Some(prep) = prepared.get(&idx) else {
                        still_missing.push(idx);
                        continue;
                    };
                    let stem = prep.file_stem().and_then(|s| s.to_str()).unwrap_or("page");
                    let mxl = out_dir.join(format!("{stem}.mxl"));
                    if mxl.is_file() {
                        match score::read_score(&mxl) {
                            Ok(xml) if !xml.trim().is_empty() => {
                                recognized.insert(idx, xml);
                                continue;
                            }
                            _ => {}
                        }
                    }
                    still_missing.push(idx);
                }
                let any_new = recognized.len() > recognized_before;
                pending_pages = still_missing;
                if timed_out_last && !any_new && !pending_pages.is_empty() {
                    // Timed out without any result: retrying at a larger scale
                    // would only take longer.
                    break;
                }
                attempt += 1;
            }
            engine_ms = Some(total_engine.as_millis() as u64);
            if recognized.is_empty() {
                let tail = log_tail(&last_log, 500);
                let reason = if timed_out_last {
                    format!("Audiveris timed out after {} s without producing a score.", settings.timeout_seconds)
                } else if scale::low_resolution(&fs::read_to_string(&last_log).unwrap_or_default()) {
                    "Audiveris did not recognize any notes because the scan resolution is too low. Scan at 300 DPI or higher.".to_string()
                } else {
                    "Audiveris did not recognize any notes. Use a straight, high-resolution scan.".to_string()
                };
                return Err(if tail.is_empty() { reason } else { format!("{reason} Engine log: {tail}") });
            }
            if !pending_pages.is_empty() || !failed_pages.is_empty() {
                let mut missing: Vec<String> = pending_pages
                    .iter()
                    .chain(failed_pages.keys())
                    .map(|i| (i + 1).to_string())
                    .collect();
                missing.sort_by_key(|s| s.parse::<u32>().unwrap_or(0));
                missing.dedup();
                warnings.push(format!(
                    "Page(s) {} could not be recognized and were skipped.",
                    missing.join(", ")
                ));
            }
            let xmls: Vec<String> = recognized.values().cloned().collect();
            sheet_pages = Some(xmls.len());
            let (merged, used) = score::merge(&xmls)?;
            if used < xmls.len() {
                warnings.push(format!(
                    "{} recognized page(s) had a different part layout and were left out.",
                    xmls.len() - used
                ));
            }
            emit(progress, Stage::Midi, 0.82, "Converting recognized score to MIDI".into());
            let prepared = score::prepare(&merged, settings.default_bpm, settings.override_bpm, settings.transpose)?;
            let converted = midi::convert(&prepared)?;
            let stats = (converted.notes, converted.tracks, converted.measure_count, converted.duration_ticks);
            for w in &converted.warnings {
                warnings.push(w.clone());
            }
            source_xml = Some(prepared);
            (converted.bytes, stats)
        }
    };

    if cancel.load(Ordering::Relaxed) {
        return Err(util::CANCELLED.into());
    }

    let out_dir = settings.effective_output_dir();
    fs::create_dir_all(&out_dir)
        .map_err(|e| format!("Cannot create output folder '{}': {e}", out_dir.display()))?;

    // Decide which files to write and check the optional MuseScore engine.
    let wants_wav = settings.wants("wav");
    let wants_musicxml = settings.wants("musicxml");
    let wants_mxl = settings.wants("mxl");
    let wants_mp3 = settings.wants("mp3");
    let wants_ogg = settings.wants("ogg");
    let mut musescore: Option<PathBuf> = None;
    let wants_audio = wants_mp3 || wants_ogg;
    if wants_audio {
        musescore = engines::find_musescore(&settings.musescore_exe);
        if musescore.is_none() {
            warnings.push(
                "MP3/OGG export was skipped: MuseScore was not found. Install MuseScore Studio or set its path under Engine paths; WAV export works without it."
                    .to_string(),
            );
        }
    }
    let wants_score_export = wants_musicxml || wants_mxl;
    if source_xml.is_none() && wants_score_export {
        warnings.push("MusicXML/MXL export is not available for MIDI input.".to_string());
    }
    let mut exts: Vec<String> = vec!["mid".into()];
    if wants_wav {
        exts.push("wav".into());
    }
    if source_xml.is_some() && wants_musicxml {
        exts.push("musicxml".into());
    }
    if source_xml.is_some() && wants_mxl {
        exts.push("mxl".into());
    }
    let stem = unique_stem(&out_dir, &file_stem, &exts);

    // Always: MIDI.
    let midi_path = out_dir.join(format!("{stem}.mid"));
    fs::write(&midi_path, &midi_bytes).map_err(|e| format!("Cannot write '{}': {e}", midi_path.display()))?;
    let mut extras: Vec<PathBuf> = Vec::new();
    emit(
        progress,
        Stage::Export,
        0.86,
        if kind == JobKind::Midi { "Saved MIDI".into() } else { format!("{} notes", midi_stats.0) },
    );

    // Score exports: MusicXML and/or MXL (already includes tempo/transpose).
    if let Some(xml) = &source_xml {
        if wants_musicxml {
            let path = out_dir.join(format!("{stem}.musicxml"));
            match fs::write(&path, xml.as_bytes()) {
                Ok(()) => extras.push(path),
                Err(e) => warnings.push(format!("Could not write MusicXML export: {e}")),
            }
        }
        if wants_mxl {
            let path = out_dir.join(format!("{stem}.mxl"));
            match score::write_mxl(xml, &path) {
                Ok(()) => extras.push(path),
                Err(e) => warnings.push(format!("Could not write MXL export: {e}")),
            }
        }
    }

    // WAV: built-in synthesizer, no external tool.
    if wants_wav {
        emit(progress, Stage::Export, 0.9, "Rendering WAV".into());
        if cancel.load(Ordering::Relaxed) {
            return Err(util::CANCELLED.into());
        }
        match synth::render_wav(&midi_bytes) {
            Ok(wav) => {
                let path = out_dir.join(format!("{stem}.wav"));
                match fs::write(&path, wav) {
                    Ok(()) => extras.push(path),
                    Err(e) => warnings.push(format!("Could not write WAV export: {e}")),
                }
            }
            Err(e) => warnings.push(format!("WAV export failed: {e}")),
        }
    }

    // MP3/OGG: optional MuseScore conversion of a MusicXML temporary file.
    if wants_audio {
        if let Some(exe) = &musescore {
            let xml_for_audio = if let Some(xml) = &source_xml {
                Ok(xml.clone())
            } else {
                // MIDI input: let MuseScore convert the MIDI to audio directly.
                Err(())
            };
            for (wanted, ext) in [(wants_mp3, "mp3"), (wants_ogg, "ogg")] {
                if !wanted {
                    continue;
                }
                if cancel.load(Ordering::Relaxed) {
                    return Err(util::CANCELLED.into());
                }
                emit(progress, Stage::Export, 0.95, format!("MuseScore · {ext}"));
                let target = out_dir.join(format!("{stem}.{ext}"));
                let result = match &xml_for_audio {
                    Ok(xml) => {
                        let xml_path = work.0.join("audio-source.musicxml");
                        let res = fs::write(&xml_path, xml)
                            .map_err(|e| format!("Cannot write temporary score: {e}"))
                            .and_then(|_| {
                                run_musescore(
                                    exe,
                                    &xml_path,
                                    &target,
                                    Duration::from_secs(settings.timeout_seconds.max(5)),
                                    cancel,
                                )
                            });
                        res
                    }
                    Err(()) => {
                        let midi_for_audio = work.0.join("audio-source.mid");
                        fs::write(&midi_for_audio, &midi_bytes)
                            .map_err(|e| format!("Cannot write temporary MIDI: {e}"))
                            .and_then(|_| {
                                run_musescore(
                                    exe,
                                    &midi_for_audio,
                                    &target,
                                    Duration::from_secs(settings.timeout_seconds.max(5)),
                                    cancel,
                                )
                            })
                    }
                };
                match result {
                    Ok(()) => extras.push(target),
                    Err(e) if e == util::CANCELLED => return Err(e),
                    Err(e) => {
                        let _ = fs::remove_file(&target);
                        warnings.push(format!("{ext} export failed: {e}"));
                    }
                }
            }
        }
    }

    emit(progress, Stage::Export, 1.0, "Done".into());
    Ok(JobOutput {
        midi: midi_path,
        extras,
        warnings,
        elapsed_ms: started.elapsed().as_millis() as u64,
        notes: midi_stats.0,
        tracks: midi_stats.1,
        measure_count: midi_stats.2,
        duration_ticks: midi_stats.3,
        pages: sheet_pages,
        engine_ms,
    })
}

fn run_musescore(exe: &Path, input: &Path, target: &Path, timeout: Duration, cancel: &AtomicBool) -> Result<()> {
    let mut cmd = Command::new(exe);
    cmd.args(["-F", "-f", "-o"]).arg(target).arg(input);
    util::hidden(&mut cmd);
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not start MuseScore '{}': {e}", exe.display()))?;
    let started = Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) {
            kill_tree(&mut child);
            return Err(util::CANCELLED.into());
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let ok = target.is_file() && fs::metadata(target).map(|m| m.len() > 0).unwrap_or(false);
                if ok {
                    return Ok(());
                }
                return Err(format!("MuseScore exited with {status} and created no file"));
            }
            Ok(None) => {}
            Err(e) => {
                kill_tree(&mut child);
                return Err(format!("MuseScore failed: {e}"));
            }
        }
        if started.elapsed() >= timeout {
            kill_tree(&mut child);
            return Err(format!("MuseScore timed out after {} s", timeout.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(80));
    }
}

/// Formats a one-line summary for logs and the CLI.
pub fn summary_line(output: &JobOutput) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(pages) = output.pages {
        parts.push(format!("{pages} page(s)"));
    }
    if output.notes > 0 {
        parts.push(format!("{} notes", output.notes));
        parts.push(format!("{} track(s)", output.tracks));
    }
    parts.push(util::human_duration_ms(output.elapsed_ms));
    if let Some(ms) = output.engine_ms {
        parts.push(format!("OMR {}", util::human_duration_ms(ms)));
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_range_parsing() {
        assert_eq!(parse_page_range("").unwrap(), Vec::<u32>::new());
        assert_eq!(parse_page_range("  ").unwrap(), Vec::<u32>::new());
        assert_eq!(parse_page_range("1").unwrap(), vec![1]);
        assert_eq!(parse_page_range("1-3,5").unwrap(), vec![1, 2, 3, 5]);
        assert_eq!(parse_page_range("5, 1-2, 2").unwrap(), vec![1, 2, 5]);
        assert_eq!(parse_page_range("2-2").unwrap(), vec![2]);
        assert!(parse_page_range("0").is_err());
        assert!(parse_page_range("3-1").is_err());
        assert!(parse_page_range("1-").is_err());
        assert!(parse_page_range("-2").is_err());
        assert!(parse_page_range("1,,2").is_err());
        assert!(parse_page_range("a-b").is_err());
        assert!(parse_page_range("1-5000").is_err());
    }

    #[test]
    fn unique_stem_avoids_existing_outputs() {
        let dir = std::env::temp_dir().join(format!("s2m-stem-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let exts = vec!["mid".to_string(), "wav".to_string()];
        assert_eq!(unique_stem(&dir, "song", &exts), "song");
        fs::write(dir.join("song.mid"), b"x").unwrap();
        assert_eq!(unique_stem(&dir, "song", &exts), "song-1");
        // Only the WAV exists, so the pair still must not collide.
        fs::write(dir.join("song-1.wav"), b"x").unwrap();
        assert_eq!(unique_stem(&dir, "song", &exts), "song-2");
        assert_eq!(unique_stem(&dir, "", &exts), "score");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn job_kinds_by_extension() {
        assert_eq!(job_kind(Path::new("a.musicxml")), Some(JobKind::Score));
        assert_eq!(job_kind(Path::new("a.MXL")), Some(JobKind::Score));
        assert_eq!(job_kind(Path::new("a.pdf")), Some(JobKind::Sheet));
        assert_eq!(job_kind(Path::new("a.PNG")), Some(JobKind::Sheet));
        assert_eq!(job_kind(Path::new("a.mid")), Some(JobKind::Midi));
        assert_eq!(job_kind(Path::new("a.txt")), None);
    }

    fn temp_settings(dir: &Path) -> Settings {
        Settings { output_dir: dir.display().to_string(), ..Default::default() }
    }

    const XML: &str = r#"<score-partwise><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration></note></measure></part></score-partwise>"#;

    #[test]
    fn score_job_native_exports_midi_and_wav() {
        let dir = std::env::temp_dir().join(format!("s2m-score-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let input = dir.join("song.musicxml");
        fs::write(&input, XML).unwrap();
        let out = dir.join("out");
        let mut settings = temp_settings(&out);
        settings.exports = vec!["wav".into(), "musicxml".into(), "mxl".into()];
        settings.default_bpm = 100;
        let cancel = AtomicBool::new(false);
        let mut events: Vec<Progress> = Vec::new();
        let result = convert_job(&input, &settings, &cancel, &mut |p| events.push(p)).unwrap();
        assert!(result.midi.is_file());
        assert_eq!(result.midi.file_name().unwrap(), "song.mid");
        assert_eq!(result.notes, 1);
        assert_eq!(result.measure_count, 1);
        // wav + musicxml + mxl
        assert_eq!(result.extras.len(), 3);
        assert!(out.join("song.wav").is_file());
        assert!(out.join("song.musicxml").is_file());
        assert!(out.join("song.mxl").is_file());
        let midi = fs::read(&result.midi).unwrap();
        assert_eq!(&midi[..4], b"MThd");
        // Default BPM 100 injected: 600000 us per quarter = 0x0927C0.
        assert!(midi.windows(6).any(|w| w == [0xFF, 0x51, 0x03, 0x09, 0x27, 0xC0]));
        assert!(events.windows(2).all(|w| w[1].fraction >= w[0].fraction || w[1].stage != w[0].stage));
        assert!(events.last().unwrap().fraction >= 0.99);
        // Second run picks non-colliding names for every format together.
        let again = convert_job(&input, &settings, &cancel, &mut |_| {}).unwrap();
        assert_eq!(again.midi.file_name().unwrap(), "song-1.mid");
        assert!(out.join("song-1.wav").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn midi_job_copies_and_synthesizes() {
        let dir = std::env::temp_dir().join(format!("s2m-midijob-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src_out = dir.join("src");
        let mut settings = temp_settings(&src_out);
        settings.exports = vec!["wav".into(), "musicxml".into()];
        let xml = dir.join("in.musicxml");
        fs::write(&xml, XML).unwrap();
        let cancel = AtomicBool::new(false);
        let first = convert_job(&xml, &settings, &cancel, &mut |_| {}).unwrap();
        assert!(first.midi.is_file());
        // Convert the produced MIDI as a MIDI job.
        let out2 = dir.join("out2");
        settings.output_dir = out2.display().to_string();
        settings.exports = vec!["wav".into(), "musicxml".into()];
        let midi_out = convert_job(&first.midi, &settings, &cancel, &mut |_| {}).unwrap();
        assert!(midi_out.midi.is_file());
        assert!(out2.join("in.wav").is_file());
        // MusicXML export was skipped with a warning for MIDI input.
        assert!(midi_out.warnings.iter().any(|w| w.contains("MusicXML/MXL")));
        assert!(!out2.join("in.musicxml").exists());
        // Invalid MIDI input is rejected.
        let bad = dir.join("bad.mid");
        fs::write(&bad, b"not a midi file at all").unwrap();
        let err = convert_job(&bad, &settings, &cancel, &mut |_| {}).unwrap_err();
        assert!(err.contains("MThd"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unsupported_and_missing_inputs_fail_clearly() {
        let dir = std::env::temp_dir().join(format!("s2m-bad-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut settings = temp_settings(&dir);
        settings.output_dir = dir.join("out").display().to_string();
        let cancel = AtomicBool::new(false);
        let missing = convert_job(&dir.join("nope.mid"), &settings, &cancel, &mut |_| {}).unwrap_err();
        assert!(missing.contains("not found") || missing.contains("File not found"), "{missing}");
        let txt = dir.join("notes.txt");
        fs::write(&txt, "hello").unwrap();
        let unsupported = convert_job(&txt, &settings, &cancel, &mut |_| {}).unwrap_err();
        assert!(unsupported.contains("Unsupported"), "{unsupported}");
        // A cancelled job stops immediately.
        let xml = dir.join("x.musicxml");
        fs::write(&xml, XML).unwrap();
        let cancelled = AtomicBool::new(true);
        let err = convert_job(&xml, &settings, &cancelled, &mut |_| {}).unwrap_err();
        assert_eq!(err, util::CANCELLED);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sheet_job_without_engine_explains_install() {
        let dir = std::env::temp_dir().join(format!("s2m-noengine-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let png = dir.join("page.png");
        fs::write(&png, b"not really a png").unwrap();
        let out = dir.join("out");
        let mut settings = temp_settings(&out);
        // Point at an empty folder so no system engine can be picked up.
        settings.audiveris_dir = dir.join("empty-engine").display().to_string();
        let cancel = AtomicBool::new(false);
        let err = convert_job(&png, &settings, &cancel, &mut |_| {}).unwrap_err();
        assert!(err.contains("Audiveris was not found"), "{err}");
        settings.audiveris_dir = String::new();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn full_omr_smoke_when_engine_is_configured() {
        // Runs only when SHEET2MIDI_OMR_SMOKE points at an extracted Audiveris folder.
        let Ok(engine_dir) = std::env::var("SHEET2MIDI_OMR_SMOKE") else {
            return;
        };
        if engine_dir.trim().is_empty() {
            return;
        }
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/staff.png");
        let dir = std::env::temp_dir().join(format!("s2m-omr-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let out = dir.join("out");
        let mut settings = temp_settings(&out);
        settings.audiveris_dir = engine_dir;
        settings.exports = vec!["wav".into(), "musicxml".into(), "mxl".into()];
        let cancel = AtomicBool::new(false);
        let result = convert_job(&fixture, &settings, &cancel, &mut |_| {}).expect("OMR conversion");
        assert!(result.midi.is_file());
        assert_eq!(result.pages, Some(1));
        assert!(result.notes >= 4, "expected at least 4 recognized notes, got {}", result.notes);
        assert!(result.extras.iter().any(|p| p.extension().unwrap() == "wav"));
        assert!(result.extras.iter().any(|p| p.extension().unwrap() == "musicxml"));
        assert!(result.engine_ms.is_some());
        let _ = fs::remove_dir_all(&dir);
    }
}
