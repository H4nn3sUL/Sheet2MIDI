//! Command line interface. Same executable as the desktop app: no arguments
//! opens the GUI, any argument switches to CLI mode.

use crate::pipeline::{self, JobOutput, Progress};
use crate::settings::Settings;
use crate::{engines, util};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

const HELP: &str = "\
Sheet2MIDI 2.0.0 - Featherweight sheet music to MIDI converter

USAGE:
    Sheet2MIDI                            Open the desktop app
    Sheet2MIDI <input>... [OPTIONS]       Convert files from the command line
    Sheet2MIDI --install-audiveris        Install the OMR engine, then exit

INPUTS:
    PNG, JPG, TIFF, PDF    Optical music recognition (needs Audiveris)
    MusicXML, MXL          Native converter, no external engine needed
    MIDI                   Copied, optionally rendered to WAV

OPTIONS:
    --out <dir>            Output folder (default: current folder)
    --formats <list>       Comma list: wav,musicxml,mxl,mp3,ogg (default: none)
                           MIDI is always written. mp3/ogg need MuseScore.
    --bpm <n>              Tempo for scores without a marking (default: 120)
    --override-bpm <n>     Replace every tempo marking with this BPM
    --transpose <n>        Transpose by semitones (-24..24, default: 0)
    --pages <ranges>       PDF pages, e.g. 1-3,5 (default: all)
    --dpi <n>              PDF render resolution in DPI (default: 300)
    --interline <px>       Target staff spacing for OMR (default: 18)
    --no-crop              Do not crop white margins before OMR
    --timeout <s>          Time limit per external step (default: 600)
    --audiveris <dir>      Audiveris folder containing app/ and runtime/
    --musescore <exe>      MuseScore executable or folder for MP3/OGG
    --install-audiveris    Download and install Audiveris 5.11.0 (85 MB)
    --json                 Print one JSON object per input (NDJSON)
    --quiet                Hide progress messages
    -h, --help             Show this help
    -V, --version          Show the version

EXAMPLES:
    Sheet2MIDI song.musicxml --formats wav
    Sheet2MIDI scan.pdf --pages 1-3 --formats wav,mxl --out C:\\Music
    Sheet2MIDI --install-audiveris
    Sheet2MIDI scan.png --json

EXIT CODES:
    0  all inputs converted
    1  at least one conversion failed
    2  invalid command line
";

#[derive(Default)]
struct Options {
    inputs: Vec<PathBuf>,
    out: Option<PathBuf>,
    formats: Option<Vec<String>>,
    bpm: Option<u32>,
    override_bpm: Option<u32>,
    transpose: Option<i32>,
    pages: Option<String>,
    dpi: Option<u32>,
    interline: Option<u32>,
    no_crop: bool,
    timeout: Option<u64>,
    audiveris: Option<String>,
    musescore: Option<String>,
    install_audiveris: bool,
    json: bool,
    quiet: bool,
    help: bool,
    version: bool,
}

fn parse_number<T: std::str::FromStr>(value: &str, flag: &str) -> Result<T, String> {
    value
        .trim()
        .parse::<T>()
        .map_err(|_| format!("{flag} expects a number, got '{value}'"))
}

fn parse_formats(raw: &str) -> Result<Vec<String>, String> {
    let mut formats = Vec::new();
    for token in raw.split(',') {
        let name = token.trim().to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }
        let canonical = match name.as_str() {
            "mid" | "midi" => "mid",
            "xml" | "musicxml" => "musicxml",
            "mxl" => "mxl",
            "wav" => "wav",
            "mp3" => "mp3",
            "ogg" => "ogg",
            other => {
                return Err(format!(
                    "Unknown format '{other}'. Valid formats: mid, wav, musicxml, mxl, mp3, ogg."
                ))
            }
        };
        if !formats.contains(&canonical.to_string()) {
            formats.push(canonical.to_string());
        }
    }
    if formats.is_empty() {
        return Err("--formats needs at least one format".into());
    }
    Ok(formats)
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut opts = Options::default();
    let mut i = 0usize;
    // Accept an optional literal "convert" as first argument.
    if args.first().is_some_and(|a| a.eq_ignore_ascii_case("convert")) {
        i = 1;
    }
    let mut only_inputs = false;
    while i < args.len() {
        let arg = args[i].as_str();
        if only_inputs || !arg.starts_with('-') || arg == "-" {
            opts.inputs.push(PathBuf::from(arg));
            i += 1;
            continue;
        }
        let mut next = |flag: &str| -> Result<String, String> {
            i += 1;
            args.get(i)
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match arg {
            "--" => only_inputs = true,
            "-h" | "--help" => opts.help = true,
            "-V" | "--version" => opts.version = true,
            "--json" => opts.json = true,
            "--quiet" => opts.quiet = true,
            "--no-crop" => opts.no_crop = true,
            "--install-audiveris" => opts.install_audiveris = true,
            "--out" => opts.out = Some(PathBuf::from(next("--out")?)),
            "--formats" => opts.formats = Some(parse_formats(&next("--formats")?)?),
            "--bpm" => opts.bpm = Some(parse_number(&next("--bpm")?, "--bpm")?),
            "--override-bpm" => {
                opts.override_bpm = Some(parse_number(&next("--override-bpm")?, "--override-bpm")?)
            }
            "--transpose" => {
                opts.transpose = Some(parse_number(&next("--transpose")?, "--transpose")?)
            }
            "--pages" | "--pdf-pages" => opts.pages = Some(next("--pages")?),
            "--dpi" => opts.dpi = Some(parse_number(&next("--dpi")?, "--dpi")?),
            "--interline" => opts.interline = Some(parse_number(&next("--interline")?, "--interline")?),
            "--timeout" => opts.timeout = Some(parse_number(&next("--timeout")?, "--timeout")?),
            "--audiveris" => opts.audiveris = Some(next("--audiveris")?),
            "--musescore" => opts.musescore = Some(next("--musescore")?),
            other => return Err(format!("Unknown option '{other}'. Use --help for the option list.")),
        }
        i += 1;
    }
    Ok(opts)
}

fn validate(opts: &Options) -> Result<(), String> {
    if let Some(bpm) = opts.bpm {
        if !(20..=400).contains(&bpm) {
            return Err("--bpm must be between 20 and 400".into());
        }
    }
    if let Some(bpm) = opts.override_bpm {
        if !(20..=400).contains(&bpm) {
            return Err("--override-bpm must be between 20 and 400".into());
        }
    }
    if let Some(t) = opts.transpose {
        if !(-24..=24).contains(&t) {
            return Err("--transpose must be between -24 and 24".into());
        }
    }
    if let Some(dpi) = opts.dpi {
        if !(72..=600).contains(&dpi) {
            return Err("--dpi must be between 72 and 600".into());
        }
    }
    if let Some(px) = opts.interline {
        if !(12..=40).contains(&px) {
            return Err("--interline must be between 12 and 40".into());
        }
    }
    if let Some(s) = opts.timeout {
        if !(5..=3600).contains(&s) {
            return Err("--timeout must be between 5 and 3600 seconds".into());
        }
    }
    if let Some(pages) = &opts.pages {
        pipeline::parse_page_range(pages).map_err(|e| format!("--pages: {e}"))?;
    }
    Ok(())
}

fn build_settings(opts: &Options) -> Settings {
    let mut settings = Settings::default();
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    settings.output_dir = match &opts.out {
        Some(p) if p.is_absolute() => p.display().to_string(),
        Some(p) => cwd.join(p).display().to_string(),
        None => cwd.display().to_string(),
    };
    if let Some(formats) = &opts.formats {
        settings.exports = formats
            .iter()
            .filter(|f| f.as_str() != "mid")
            .cloned()
            .collect();
    }
    if let Some(bpm) = opts.bpm {
        settings.default_bpm = bpm;
    }
    if let Some(bpm) = opts.override_bpm {
        settings.override_bpm = Some(bpm);
    }
    if let Some(t) = opts.transpose {
        settings.transpose = t;
    }
    if let Some(pages) = &opts.pages {
        settings.pdf_pages = pages.clone();
    }
    if let Some(dpi) = opts.dpi {
        settings.render_dpi = dpi;
    }
    if let Some(px) = opts.interline {
        settings.target_interline = px;
    }
    if opts.no_crop {
        settings.crop = false;
    }
    if let Some(s) = opts.timeout {
        settings.timeout_seconds = s;
    }
    if let Some(dir) = &opts.audiveris {
        settings.audiveris_dir = dir.clone();
    }
    if let Some(exe) = &opts.musescore {
        settings.musescore_exe = exe.clone();
    }
    settings
}

fn install_engine(quiet: bool) -> Result<engines::Audiveris, String> {
    if !quiet {
        eprintln!(
            "Installing Audiveris {} ({} download, verified by SHA-256)...",
            engines::AUDIVERIS_VERSION,
            util::human_bytes(engines::AUDIVERIS_BYTES)
        );
    }
    let cancel = AtomicBool::new(false);
    let mut last_bucket = u64::MAX;
    engines::install_audiveris(
        &mut |event| match event {
            engines::InstallEvent::Stage(stage) => {
                if !quiet {
                    match stage {
                        engines::InstallStage::Downloading => {}
                        engines::InstallStage::Verifying => eprintln!("  Verifying SHA-256..."),
                        engines::InstallStage::Extracting => eprintln!("  Unpacking with Windows Installer..."),
                        engines::InstallStage::Finishing => eprintln!("  Finishing..."),
                    }
                }
            }
            engines::InstallEvent::Download { downloaded, total } => {
                let bucket = downloaded.saturating_mul(10) / total.max(1);
                if !quiet && bucket != last_bucket {
                    last_bucket = bucket;
                    eprintln!("  Downloading... {}%", (downloaded * 100 / total.max(1)).min(100));
                }
            }
        },
        &cancel,
    )
}

struct JsonRecord {
    input: String,
    ok: bool,
    error: Option<String>,
    outputs: Vec<String>,
    warnings: Vec<String>,
    notes: usize,
    tracks: usize,
    measures: usize,
    duration_ticks: u32,
    pages: Option<usize>,
    elapsed_ms: u64,
    engine_ms: Option<u64>,
}

impl JsonRecord {
    fn from_output(input: &Path, out: &JobOutput) -> Self {
        let mut outputs = vec![out.midi.display().to_string()];
        outputs.extend(out.extras.iter().map(|p| p.display().to_string()));
        JsonRecord {
            input: input.display().to_string(),
            ok: true,
            error: None,
            outputs,
            warnings: out.warnings.clone(),
            notes: out.notes,
            tracks: out.tracks,
            measures: out.measure_count,
            duration_ticks: out.duration_ticks,
            pages: out.pages,
            elapsed_ms: out.elapsed_ms,
            engine_ms: out.engine_ms,
        }
    }

    fn print(&self) {
        let value = json!({
            "input": self.input,
            "ok": self.ok,
            "error": self.error,
            "outputs": self.outputs,
            "warnings": self.warnings,
            "notes": self.notes,
            "tracks": self.tracks,
            "measures": self.measures,
            "durationTicks": self.duration_ticks,
            "pages": self.pages,
            "elapsedMs": self.elapsed_ms,
            "engineMs": self.engine_ms,
        });
        println!("{value}");
    }
}

/// Runs CLI mode. Returns the process exit code.
pub fn run(args: &[String]) -> i32 {
    let opts = match parse_args(args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("error: {e}");
            return 2;
        }
    };
    if opts.help {
        print!("{HELP}");
        return 0;
    }
    if opts.version {
        println!("Sheet2MIDI {}", util::VERSION);
        return 0;
    }
    if let Err(e) = validate(&opts) {
        eprintln!("error: {e}");
        return 2;
    }
    let mut settings = build_settings(&opts);
    if opts.install_audiveris {
        match install_engine(opts.quiet) {
            Ok(engine) => {
                if !opts.quiet {
                    eprintln!("Audiveris is ready at {}", engine.root.display());
                }
                settings.audiveris_dir = engine.root.display().to_string();
                if opts.inputs.is_empty() {
                    return 0;
                }
            }
            Err(e) => {
                eprintln!("error: {e}");
                return 1;
            }
        }
    }
    if opts.inputs.is_empty() {
        eprintln!("error: no input files. Use --help for usage.");
        return 2;
    }
    let cancel = AtomicBool::new(false);
    let mut failed = 0usize;
    for input in &opts.inputs {
        let started = Instant::now();
        if !opts.json && !opts.quiet {
            eprintln!("Converting {} ...", input.display());
        }
        let mut last_stage: Option<(pipeline::Stage, String)> = None;
        let result = pipeline::convert_job(input, &settings, &cancel, &mut |p: Progress| {
            if opts.json || opts.quiet {
                return;
            }
            // Print a line whenever the conversion enters a new stage.
            let detail = p.detail.clone();
            if last_stage.as_ref().map(|(s, _)| *s) != Some(p.stage) {
                eprintln!("  [{}] {detail}", pipeline::stage_label(p.stage));
                last_stage = Some((p.stage, detail));
            }
        });
        match result {
            Ok(out) => {
                if opts.json {
                    JsonRecord::from_output(input, &out).print();
                } else if !opts.quiet {
                    println!(
                        "OK  {} -> {}  ({})",
                        input.display(),
                        out.midi.display(),
                        pipeline::summary_line(&out)
                    );
                    for extra in &out.extras {
                        println!("    + {}", extra.display());
                    }
                    for warning in &out.warnings {
                        eprintln!("    warning: {warning}");
                    }
                }
            }
            Err(e) => {
                failed += 1;
                if opts.json {
                    JsonRecord {
                        input: input.display().to_string(),
                        ok: false,
                        error: Some(e.clone()),
                        outputs: Vec::new(),
                        warnings: Vec::new(),
                        notes: 0,
                        tracks: 0,
                        measures: 0,
                        duration_ticks: 0,
                        pages: None,
                        elapsed_ms: started.elapsed().as_millis() as u64,
                        engine_ms: None,
                    }
                    .print();
                } else {
                    eprintln!("FAILED  {}: {e}", input.display());
                }
            }
        }
    }
    if failed > 0 {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_inputs_and_options() {
        let a = args(&[
            "convert",
            "a.musicxml",
            "b.pdf",
            "--out",
            "dist",
            "--formats",
            "wav,musicxml,xml,mid",
            "--bpm",
            "96",
            "--override-bpm",
            "144",
            "--transpose",
            "-3",
            "--pages",
            "1-3,5",
            "--dpi",
            "200",
            "--interline",
            "20",
            "--no-crop",
            "--timeout",
            "90",
            "--json",
        ]);
        let opts = parse_args(&a).unwrap();
        validate(&opts).unwrap();
        assert_eq!(opts.inputs, vec![PathBuf::from("a.musicxml"), PathBuf::from("b.pdf")]);
        assert!(opts.json);
        assert!(opts.no_crop);
        assert_eq!(opts.bpm, Some(96));
        assert_eq!(opts.override_bpm, Some(144));
        assert_eq!(opts.transpose, Some(-3));
        assert_eq!(opts.out, Some(PathBuf::from("dist")));
        let settings = build_settings(&opts);
        assert_eq!(settings.exports, vec!["wav".to_string(), "musicxml".to_string()]);
        assert_eq!(settings.default_bpm, 96);
        assert_eq!(settings.override_bpm, Some(144));
        assert_eq!(settings.transpose, -3);
        assert_eq!(settings.pdf_pages, "1-3,5");
        assert_eq!(settings.render_dpi, 200);
        assert_eq!(settings.target_interline, 20);
        assert!(!settings.crop);
        assert_eq!(settings.timeout_seconds, 90);
    }

    #[test]
    fn defaults_are_cli_friendly() {
        let opts = parse_args(&args(&["song.musicxml"])).unwrap();
        validate(&opts).unwrap();
        let settings = build_settings(&opts);
        assert!(Path::new(&settings.output_dir).is_absolute());
        assert!(settings.exports.is_empty());
        assert_eq!(settings.default_bpm, 120);
        assert_eq!(settings.override_bpm, None);
        assert_eq!(settings.render_dpi, 300);
    }

    #[test]
    fn rejects_bad_arguments() {
        assert!(parse_args(&args(&["--nope"])).is_err());
        assert!(parse_args(&args(&["--bpm"])).is_err());
        assert!(parse_args(&args(&["--bpm", "abc", "x.mid"])).is_err());
        let too_fast = parse_args(&args(&["--bpm", "900", "x.mid"])).unwrap();
        assert!(validate(&too_fast).is_err());
        let transpose = parse_args(&args(&["--transpose", "40", "x.mid"])).unwrap();
        assert!(validate(&transpose).is_err());
        let formats = parse_args(&args(&["--formats", "wav,pdf", "x.mid"]));
        assert!(formats.is_err());
        let pages = parse_args(&args(&["--pages", "5-2", "x.pdf"])).unwrap();
        assert!(validate(&pages).is_err());
    }

    #[test]
    fn help_and_version_flags() {
        assert!(parse_args(&args(&["--help"])).unwrap().help);
        assert!(parse_args(&args(&["-h"])).unwrap().help);
        assert!(parse_args(&args(&["--version"])).unwrap().version);
        assert!(parse_args(&args(&["-V"])).unwrap().version);
        assert!(HELP.contains("--install-audiveris"));
        assert!(HELP.contains("--formats"));
    }

    #[test]
    fn install_flag_without_inputs_is_accepted() {
        let opts = parse_args(&args(&["--install-audiveris"])).unwrap();
        assert!(opts.install_audiveris);
        assert!(opts.inputs.is_empty());
        validate(&opts).unwrap();
    }
}
