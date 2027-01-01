//! Locating and installing the external tools.
//!
//! Sheet2MIDI ships no third-party binaries. The only mandatory engine is
//! Audiveris (AGPLv3), fetched on demand from its official GitHub release,
//! verified against a pinned SHA-256 and unpacked with the Windows Installer
//! administrative mode (works without administrator rights).
//! MuseScore is optional and only used for MP3/OGG exports.

use crate::util::{self, CANCELLED};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const AUDIVERIS_VERSION: &str = "5.11.0";
pub const AUDIVERIS_MSI_NAME: &str = "Audiveris-5.11.0-windows-x86_64.msi";
pub const AUDIVERIS_URL: &str =
    "https://github.com/Audiveris/audiveris/releases/download/5.11.0/Audiveris-5.11.0-windows-x86_64.msi";
/// SHA-256 of the official MSI above. Downloads that do not match are deleted.
pub const AUDIVERIS_SHA256: &str =
    "ac221b0d39a90e32b7f43dbf9f5d5a45ff8b5424076af21b65278955688dac71";
pub const AUDIVERIS_BYTES: u64 = 85_062_430;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Audiveris {
    /// Folder containing `app/` and `runtime/`.
    pub root: PathBuf,
    /// Folder containing audiveris.jar and its libraries.
    pub app: PathBuf,
    /// Zulu runtime java.exe.
    pub java: PathBuf,
}

impl Audiveris {
    pub fn jar(&self) -> PathBuf {
        self.app.join("audiveris.jar")
    }
    /// Classpath understood by the Windows Java launcher.
    pub fn classpath(&self) -> String {
        format!("{};{}", self.jar().display(), self.app.join("*").display())
    }
}

/// Checks whether `dir` holds an unpacked Audiveris layout. Accepts the root
/// folder, a parent containing an `Audiveris` folder, or the `app` folder.
pub fn validate_audiveris_dir(dir: &Path) -> Option<Audiveris> {
    let mut candidates: Vec<PathBuf> = vec![
        dir.to_path_buf(),
        dir.join("Audiveris"),
        dir.join("audiveris"),
    ];
    if let Some(parent) = dir.parent() {
        if dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("app") || n.eq_ignore_ascii_case("runtime"))
        {
            candidates.push(parent.to_path_buf());
        }
    }
    for root in candidates {
        let app = root.join("app");
        let java = root.join("runtime").join("bin").join("java.exe");
        if app.join("audiveris.jar").is_file() && java.is_file() {
            return Some(Audiveris { root, app, java });
        }
    }
    None
}

fn env_nonempty(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

fn program_files() -> PathBuf {
    PathBuf::from(env_nonempty("ProgramFiles").unwrap_or_else(|| "C:\\Program Files".into()))
}

fn local_appdata() -> Option<PathBuf> {
    env_nonempty("LOCALAPPDATA").map(PathBuf::from)
}

fn search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(env) = env_nonempty("SHEET2MIDI_ENGINE") {
        dirs.push(PathBuf::from(env));
    }
    dirs.push(util::engines_dir().join("audiveris"));
    if let Some(local) = local_appdata() {
        dirs.push(local.join("Programs").join("Audiveris"));
    }
    dirs.push(program_files().join("Audiveris"));
    dirs.push(PathBuf::from("C:\\Program Files (x86)").join("Audiveris"));
    dirs
}

/// Finds Audiveris. A non-empty `override_dir` is authoritative: when it does
/// not point to a valid layout, no other location is tried.
pub fn find_audiveris(override_dir: &str) -> Option<Audiveris> {
    let trimmed = override_dir.trim();
    if !trimmed.is_empty() {
        return validate_audiveris_dir(Path::new(trimmed));
    }
    search_dirs().into_iter().find_map(|d| validate_audiveris_dir(&d))
}

pub fn msi_cache_path() -> PathBuf {
    util::cache_dir().join(AUDIVERIS_MSI_NAME)
}

const MUSESCORE_NAMES: &[&str] = &["MuseScore4.exe", "MuseScore Studio.exe", "musescore.exe", "mscore.exe"];

/// Resolves an explicit executable or installation folder to MuseScore.
pub fn validate_musescore_path(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    if path.is_dir() {
        for name in MUSESCORE_NAMES {
            for candidate in [path.join(name), path.join("bin").join(name)] {
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

/// Finds MuseScore (optional). A non-empty override is authoritative.
pub fn find_musescore(override_path: &str) -> Option<PathBuf> {
    let trimmed = override_path.trim();
    if !trimmed.is_empty() {
        return validate_musescore_path(Path::new(trimmed));
    }
    if let Some(env) = env_nonempty("SHEET2MIDI_MUSESCORE") {
        if let Some(found) = validate_musescore_path(Path::new(&env)) {
            return Some(found);
        }
    }
    let mut roots = vec![
        program_files().join("MuseScore 4"),
        program_files().join("MuseScore Studio"),
    ];
    if let Some(local) = local_appdata() {
        roots.push(local.join("Programs").join("MuseScore 4"));
        roots.push(local.join("Programs").join("MuseScore Studio"));
    }
    for root in roots {
        if let Some(found) = validate_musescore_path(&root) {
            return Some(found);
        }
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallStage {
    Downloading,
    Verifying,
    Extracting,
    Finishing,
}

#[derive(Clone, Debug)]
pub enum InstallEvent {
    Stage(InstallStage),
    Download { downloaded: u64, total: u64 },
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| format!("Cannot open '{}': {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Cannot read '{}': {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

fn tail_of(path: &Path, max_chars: usize) -> String {
    let text = fs::read_to_string(path).unwrap_or_default();
    let text = text.trim();
    let count = text.chars().count();
    if count <= max_chars {
        text.to_string()
    } else {
        text.chars().skip(count - max_chars).collect()
    }
}

fn curl_exe() -> String {
    let bundled = PathBuf::from(r"C:\Windows\System32\curl.exe");
    if bundled.is_file() {
        bundled.display().to_string()
    } else {
        "curl.exe".to_string()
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

fn find_layout_root(dir: &Path, depth: usize) -> Option<PathBuf> {
    if let Some(engine) = validate_audiveris_dir(dir) {
        return Some(engine.root);
    }
    if depth == 0 {
        return None;
    }
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if let Some(found) = find_layout_root(&p, depth - 1) {
                return Some(found);
            }
        }
    }
    None
}

fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

/// Downloads, verifies and unpacks Audiveris 5.11.0 into the app data folder.
/// Blocking; call from a worker thread. Reports progress through `progress`
/// and aborts cleanly when `cancel` becomes true.
pub fn install_audiveris(
    progress: &mut dyn FnMut(InstallEvent),
    cancel: &AtomicBool,
) -> Result<Audiveris, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err(CANCELLED.into());
    }
    let cache = util::cache_dir();
    fs::create_dir_all(&cache).map_err(|e| format!("Cannot create cache folder: {e}"))?;
    let msi = msi_cache_path();
    let part = cache.join(format!("{AUDIVERIS_MSI_NAME}.part"));

    // 1. Download unless a verified MSI is already cached.
    let mut cached = false;
    if msi.is_file() {
        cached = sha256_file(&msi)
            .map(|h| h.eq_ignore_ascii_case(AUDIVERIS_SHA256))
            .unwrap_or(false);
        if !cached {
            let _ = fs::remove_file(&msi);
        }
    }
    if !cached {
        let _ = fs::remove_file(&part);
        progress(InstallEvent::Stage(InstallStage::Downloading));
        progress(InstallEvent::Download { downloaded: 0, total: AUDIVERIS_BYTES });
        let mut cmd = Command::new(curl_exe());
        cmd.args([
            "-L",
            "--fail",
            "--silent",
            "--show-error",
            "--retry",
            "3",
            "--retry-delay",
            "2",
            "-o",
        ])
        .arg(&part)
        .arg(AUDIVERIS_URL)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        util::hidden(&mut cmd);
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Could not start curl to download Audiveris: {e}"))?;
        let start = Instant::now();
        let mut last_emit: Option<Instant> = None;
        loop {
            if cancel.load(Ordering::Relaxed) {
                kill_tree(&mut child);
                let _ = fs::remove_file(&part);
                return Err(CANCELLED.into());
            }
            if last_emit.map(|t| t.elapsed() >= Duration::from_millis(150)).unwrap_or(true) {
                if let Ok(meta) = fs::metadata(&part) {
                    let downloaded = meta.len().min(AUDIVERIS_BYTES);
                    progress(InstallEvent::Download { downloaded, total: AUDIVERIS_BYTES });
                    last_emit = Some(Instant::now());
                }
            }
            match child.try_wait() {
                Ok(Some(status)) => {
                    if status.success() && part.is_file() {
                        let _ = fs::remove_file(&msi);
                        fs::rename(&part, &msi)
                            .map_err(|e| format!("Could not finish the download: {e}"))?;
                        break;
                    }
                    let _ = fs::remove_file(&part);
                    return Err(format!(
                        "Downloading Audiveris failed (curl {status}). Check your internet connection and try again."
                    ));
                }
                Ok(None) => {}
                Err(e) => {
                    kill_tree(&mut child);
                    return Err(format!("Download failed: {e}"));
                }
            }
            if start.elapsed() > Duration::from_secs(900) {
                kill_tree(&mut child);
                let _ = fs::remove_file(&part);
                return Err("Download timed out after 15 minutes".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(CANCELLED.into());
    }

    // 2. Verify the pinned checksum.
    progress(InstallEvent::Stage(InstallStage::Verifying));
    let hash = sha256_file(&msi)?;
    if !hash.eq_ignore_ascii_case(AUDIVERIS_SHA256) {
        let _ = fs::remove_file(&msi);
        return Err(
            "The downloaded Audiveris file failed its SHA-256 check and was deleted. Please try again."
                .into(),
        );
    }

    // 3. Unpack with the Windows Installer administrative mode (no admin rights).
    progress(InstallEvent::Stage(InstallStage::Extracting));
    let engines = util::engines_dir();
    fs::create_dir_all(&engines).map_err(|e| format!("Cannot create engines folder: {e}"))?;
    let staging = engines.join(format!("staging-{}", std::process::id()));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|e| format!("Cannot create staging folder: {e}"))?;
    let msi_log = staging.join("msi.log");
    let mut cmd = Command::new("msiexec.exe");
    cmd.arg("/a")
        .arg(&msi)
        .arg("/qn")
        .arg(format!("TARGETDIR={}", staging.display()))
        .arg("/L*v")
        .arg(&msi_log)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    util::hidden(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not start Windows Installer (msiexec): {e}"))?;
    let start = Instant::now();
    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            kill_tree(&mut child);
            let _ = fs::remove_dir_all(&staging);
            return Err(CANCELLED.into());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(e) => {
                kill_tree(&mut child);
                let _ = fs::remove_dir_all(&staging);
                return Err(format!("Unpacking Audiveris failed: {e}"));
            }
        }
        if start.elapsed() > Duration::from_secs(900) {
            kill_tree(&mut child);
            let _ = fs::remove_dir_all(&staging);
            return Err("Unpacking Audiveris timed out".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    if !status.success() {
        let tail = tail_of(&msi_log, 500);
        let _ = fs::remove_dir_all(&staging);
        return Err(format!(
            "Windows Installer could not unpack Audiveris ({status}). {tail}"
        ));
    }
    let Some(found) = find_layout_root(&staging, 4) else {
        let tail = tail_of(&msi_log, 500);
        let _ = fs::remove_dir_all(&staging);
        return Err(format!(
            "Audiveris was unpacked but app/audiveris.jar and runtime/bin/java.exe were not found. {tail}"
        ));
    };
    let dest = engines.join("audiveris");
    if dest.exists() {
        fs::remove_dir_all(&dest).map_err(|e| {
            format!(
                "Could not replace the existing engine at '{}': {e}. Is Sheet2MIDI still using it?",
                dest.display()
            )
        })?;
    }
    if fs::rename(&found, &dest).is_err() {
        copy_dir_all(&found, &dest).map_err(|e| format!("Could not install Audiveris: {e}"))?;
    }
    let _ = fs::remove_dir_all(&staging);
    let engine = validate_audiveris_dir(&dest).ok_or_else(|| {
        "Audiveris was unpacked but the engine files are incomplete. Please try installing again."
            .to_string()
    })?;
    // The MSI is no longer needed once unpacked (saves 85 MB).
    let _ = fs::remove_file(&msi);
    progress(InstallEvent::Stage(InstallStage::Finishing));
    Ok(engine)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_engine_layout() {
        let dir = std::env::temp_dir().join(format!("s2m-engine-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let root = dir.join("Audiveris");
        fs::create_dir_all(root.join("app")).unwrap();
        fs::create_dir_all(root.join("runtime/bin")).unwrap();
        fs::write(root.join("app/audiveris.jar"), b"x").unwrap();
        fs::write(root.join("runtime/bin/java.exe"), b"x").unwrap();
        let engine = validate_audiveris_dir(&dir).expect("parent containing Audiveris is accepted");
        assert_eq!(engine.root, root);
        assert_eq!(engine.app, root.join("app"));
        assert!(engine.classpath().ends_with("\\*"));
        assert!(validate_audiveris_dir(&root.join("app")).is_some());
        assert!(validate_audiveris_dir(&dir.join("missing")).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn validates_musescore_override() {
        let dir = std::env::temp_dir().join(format!("s2m-muse-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("bin")).unwrap();
        let exe = dir.join("bin/MuseScore4.exe");
        fs::write(&exe, b"x").unwrap();
        assert_eq!(validate_musescore_path(&exe), Some(exe.clone()));
        assert_eq!(validate_musescore_path(&dir), Some(exe));
        assert_eq!(validate_musescore_path(&dir.join("nope")), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pinned_constants_are_consistent() {
        assert_eq!(AUDIVERIS_SHA256.len(), 64);
        assert!(AUDIVERIS_URL.contains(AUDIVERIS_VERSION));
        assert!(AUDIVERIS_MSI_NAME.contains(AUDIVERIS_VERSION));
        assert_eq!(AUDIVERIS_SHA256.to_ascii_lowercase(), AUDIVERIS_SHA256);
    }
}
