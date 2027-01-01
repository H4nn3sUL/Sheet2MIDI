//! Small shared helpers: paths, process flags, file utilities.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

pub const APP_NAME: &str = "Sheet2MIDI";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Error sentinel used when the user cancels an operation.
pub const CANCELLED: &str = "__cancelled__";

pub const SHEET_EXTS: &[&str] = &["png", "jpg", "jpeg", "tif", "tiff", "pdf"];
pub const SCORE_EXTS: &[&str] = &["musicxml", "xml", "mxl"];
pub const MIDI_EXTS: &[&str] = &["mid", "midi"];

/// One folder for everything the app writes outside the output folder.
pub fn data_dir() -> PathBuf {
    if let Ok(v) = std::env::var("SHEET2MIDI_DATA_DIR") {
        if !v.trim().is_empty() {
            return PathBuf::from(v);
        }
    }
    dirs::data_local_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| std::env::temp_dir())
        .join(APP_NAME)
}

pub fn engines_dir() -> PathBuf {
    data_dir().join("engines")
}

pub fn cache_dir() -> PathBuf {
    data_dir().join("cache")
}

pub fn logs_dir() -> PathBuf {
    data_dir().join("logs")
}

pub fn config_path() -> PathBuf {
    dirs::config_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| std::env::temp_dir())
        .join(APP_NAME)
        .join("settings.json")
}

pub fn default_output_dir() -> PathBuf {
    dirs::document_dir()
        .or_else(|| dirs::home_dir())
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Sheet2MIDI")
}

pub fn ext_lower(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

pub fn is_sheet(path: &Path) -> bool {
    SHEET_EXTS.contains(&ext_lower(path).as_str())
}
pub fn is_score(path: &Path) -> bool {
    SCORE_EXTS.contains(&ext_lower(path).as_str())
}
pub fn is_midi(path: &Path) -> bool {
    MIDI_EXTS.contains(&ext_lower(path).as_str())
}
pub fn is_supported(path: &Path) -> bool {
    is_sheet(path) || is_score(path) || is_midi(path)
}

/// Hide console windows of child processes (java, msiexec, curl, MuseScore).
pub fn hidden(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Creates a fresh working directory for one job (removed by the caller).
pub fn job_temp_dir(tag: &str) -> PathBuf {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let sanitized: String = tag
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .take(24)
        .collect();
    let dir = data_dir()
        .join("tmp")
        .join(format!("{}-{}-{}-{}", std::process::id(), millis, n, sanitized));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Opens a file or folder with the Windows shell.
pub fn open_path(path: &Path) -> Result<(), String> {
    open::that(path).map_err(|e| format!("Could not open '{}': {e}", path.display()))
}

/// Shows a file in Explorer with it selected.
pub fn reveal_path(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("explorer.exe");
        cmd.arg(format!("/select,{}", path.display()));
        // Explorer returns a non-zero exit code on success; do not wait for it.
        cmd.spawn()
            .map(|_| ())
            .map_err(|e| format!("Could not open Explorer: {e}"))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("Reveal is only supported on Windows".into())
    }
}

/// Human-readable byte size (decimal, e.g. "85.1 MB").
pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1000.0 && i < UNITS.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if i == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

/// Formats milliseconds compactly: "812 ms", "1.24 s", "2 min 03 s".
pub fn human_duration_ms(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else if ms < 60_000 {
        format!("{:.2} s", ms as f64 / 1000.0)
    } else {
        let total = ms / 1000;
        format!("{} min {:02} s", total / 60, total % 60)
    }
}

/// Shortens a long path from the left for compact UI labels.
pub fn shorten_path(path: &Path, max_chars: usize) -> String {
    let s = path.display().to_string();
    let count = s.chars().count();
    if count <= max_chars {
        return s;
    }
    let keep = max_chars.saturating_sub(1);
    let tail: String = s.chars().skip(count - keep).collect();
    format!("…{tail}")
}

/// Shortens a file name in the middle, keeping the extension visible.
pub fn shorten_middle(name: &str, max_chars: usize) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= max_chars || max_chars < 8 {
        return name.to_string();
    }
    let head = max_chars / 2 - 1;
    let tail = max_chars - head - 1;
    let a: String = chars[..head].iter().collect();
    let b: String = chars[chars.len() - tail..].iter().collect();
    format!("{a}…{b}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_checks() {
        assert!(is_supported(Path::new("C:\\x\\Scan.PDF")));
        assert!(is_supported(Path::new("a.musicxml")));
        assert!(is_supported(Path::new("a.MID")));
        assert!(!is_supported(Path::new("a.txt")));
        assert!(!is_supported(Path::new("noext")));
    }

    #[test]
    fn byte_formatting() {
        assert_eq!(human_bytes(85_062_430), "85.1 MB");
        assert_eq!(human_bytes(728_000_000), "728.0 MB");
        assert_eq!(human_bytes(999), "999 B");
    }

    #[test]
    fn duration_formatting() {
        assert_eq!(human_duration_ms(812), "812 ms");
        assert_eq!(human_duration_ms(1240), "1.24 s");
        assert_eq!(human_duration_ms(123_000), "2 min 03 s");
    }

    #[test]
    fn shorten_keeps_extension() {
        let s = shorten_middle("a-very-long-sheet-music-file-name.pdf", 16);
        assert!(s.ends_with(".pdf"));
        assert!(s.chars().count() <= 16);
        assert_eq!(shorten_middle("short.pdf", 16), "short.pdf");
    }
}
