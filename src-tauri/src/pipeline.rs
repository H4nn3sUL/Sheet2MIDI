use crate::{midi, scale, score};
use serde::{Deserialize, Serialize};
use std::{fs, io::{Read, Write}, path::{Path, PathBuf}, process::{Command, Stdio}, time::{Duration, Instant}};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
type Result<T> = std::result::Result<T, String>;
#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub audiveris_java: String, pub audiveris_app: String, pub musescore: String, pub pdftoppm: String,
    pub output_dir: String, pub render_dpi: u32, pub timeout_seconds: u64,
    pub default_bpm: u32, pub override_bpm: Option<u32>, pub transpose: i32,
    pub pdf_pages: String, pub target_interline: u32, pub crop: bool, pub exports: Vec<String>,
}
impl Default for Settings {
    fn default() -> Self { Self { audiveris_java: String::new(), audiveris_app: String::new(),
        musescore: String::new(), pdftoppm: String::new(), output_dir: String::new(), render_dpi: 450, timeout_seconds: 1200,
        default_bpm: 120, override_bpm: None, transpose: 0, pdf_pages: String::new(), target_interline: 18, crop: true, exports: vec![] } }
}
pub fn home() -> PathBuf {
    std::env::current_exe().unwrap_or_default().parent().unwrap_or(Path::new(".")).to_path_buf()
}
fn resolve(home: &Path, override_path: &str, default: &str) -> PathBuf {
    if override_path.is_empty() { home.join(default) } else {
        let candidate = PathBuf::from(override_path);
        if candidate.is_absolute() { candidate } else { home.join(candidate) }
    }
}
pub fn resolve_musescore(home: &Path, override_path: &str) -> Result<PathBuf> {
    let configured = resolve(home, override_path, "engines/musescore/bin/MuseScore4.exe");
    let mut candidates = Vec::new();
    if configured.is_file() { candidates.push(configured.clone()); }
    let names = ["MuseScore4.exe", "MuseScore Studio.exe", "musescore.exe", "mscore.exe"];
    if configured.is_dir() || configured.extension().is_none() {
        for name in names { candidates.push(configured.join(name)); candidates.push(configured.join("bin").join(name)); }
    }
    #[cfg(windows)] {
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".into());
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
        for base in [PathBuf::from(&pf).join("MuseScore 4"), PathBuf::from(&pf).join("MuseScore Studio"),
            PathBuf::from(&local).join("Programs/MuseScore 4"), PathBuf::from(&local).join("Programs/MuseScore Studio")] {
            for name in names { candidates.push(base.join("bin").join(name)); candidates.push(base.join(name)); }
        }
    }
    candidates.into_iter().find(|p| p.is_file()).ok_or_else(|| {
        format!("MuseScore was not found at '{}'. In Settings, choose MuseScore4.exe or its installation folder. Install MuseScore Studio from https://musescore.org/download.", configured.display())
    })
}
pub fn output_dir(home: &Path, s: &Settings) -> PathBuf { resolve(home, &s.output_dir, "output") }
pub fn hidden(cmd: &mut Command) {
    #[cfg(windows)] { cmd.creation_flags(0x08000000); }
}
pub fn run(cmd: &mut Command, log: &Path, timeout: u64) -> Result<()> {
    let f = fs::OpenOptions::new().create(true).append(true).open(log).map_err(err)?;
    let f2 = f.try_clone().map_err(err)?;
    cmd.stdin(Stdio::null()).stdout(Stdio::from(f)).stderr(Stdio::from(f2));
    hidden(cmd);
    let mut child = cmd.spawn().map_err(|e| format!("Failed to start process: {e}"))?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(err)? {
            return if status.success() { Ok(()) } else { Err(format!("Process code {status}. Log: {}", log.display())) };
        }
        if start.elapsed() > Duration::from_secs(timeout.max(1)) {
            #[cfg(windows)] {
                let mut kill = Command::new("taskkill.exe"); kill.args(["/PID", &child.id().to_string(), "/T", "/F"]);
                hidden(&mut kill); let _ = kill.status();
            }
            let _ = child.kill(); let _ = child.wait();
            return Err("Time limit exceeded".into());
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}
fn err(e: impl std::fmt::Display) -> String { e.to_string() }
pub fn page_numbers(spec: &str) -> Result<Vec<u32>> {
    let mut pages = Vec::new();
    if spec.trim().is_empty() { return Ok(pages); }
    for item in spec.split(',') {
        let pair: Vec<_> = item.trim().split('-').map(str::trim).collect();
        let parse = |s: &str| s.parse::<u32>().ok().filter(|n| *n > 0 && *n <= 10000).ok_or("Invalid page range".to_owned());
        let a = parse(pair[0])?;
        let b = if pair.len() == 2 { parse(pair[1])? } else if pair.len() == 1 { a } else { return Err("Invalid page range".into()); };
        if b < a || b-a > 499 { return Err("Invalid page range or more than 500 pages".into()); }
        for n in a..=b { if !pages.contains(&n) { pages.push(n); } }
        if pages.len() > 500 { return Err("Select at most 500 pages".into()); }
    }
    pages.sort_unstable(); Ok(pages)
}
fn log_tail_from(log: &Path, offset: u64) -> String {
    use std::io::{Seek, SeekFrom};
    let Ok(mut f) = fs::File::open(log) else { return String::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = f.seek(SeekFrom::Start(offset.max(len.saturating_sub(100_000))));
    let mut b = Vec::new(); let _ = f.read_to_end(&mut b); String::from_utf8_lossy(&b).into_owned()
}
fn append(log: &Path, line: &str) {
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(log) { let _ = writeln!(f, "{line}"); }
}
fn collect(dir: &Path, ext: &[&str], out: &mut Vec<PathBuf>) -> Result<()> {
    for e in fs::read_dir(dir).map_err(err)? {
        let p = e.map_err(err)?.path();
        if p.is_dir() { collect(&p, ext, out)?; }
        else if p.extension().and_then(|x| x.to_str()).map(|x| ext.iter().any(|e| x.eq_ignore_ascii_case(e))).unwrap_or(false) { out.push(p); }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolves_musescore_executable_or_install_folder() {
        let root = std::env::temp_dir().join(format!("sheet2midi-path-{}", std::process::id()));
        let bin = root.join("bin"); fs::create_dir_all(&bin).unwrap();
        let exe = bin.join("MuseScore4.exe"); fs::write(&exe, b"test").unwrap();
        assert_eq!(resolve_musescore(&root, &exe.to_string_lossy()).unwrap(), exe);
        assert_eq!(resolve_musescore(&root, &root.to_string_lossy()).unwrap(), bin.join("MuseScore4.exe"));
        let _ = fs::remove_dir_all(root);
    }
}
fn read_score(p: &Path) -> Result<String> {
    if p.extension().and_then(|s| s.to_str()).unwrap_or("").eq_ignore_ascii_case("mxl") {
        let mut zip = zip::ZipArchive::new(fs::File::open(p).map_err(err)?).map_err(err)?;
        let mut container = String::new();
        zip.by_name("META-INF/container.xml").map_err(err)?.take(1024*1024).read_to_string(&mut container).map_err(err)?;
        let doc = roxmltree::Document::parse(&container).map_err(err)?;
        let name = doc.descendants().find(|n| n.has_tag_name("rootfile")).and_then(|n| n.attribute("full-path"))
            .ok_or("Missing MXL root file")?.to_owned();
        let mut xml = String::new();
        zip.by_name(&name).map_err(err)?.take(64*1024*1024).read_to_string(&mut xml).map_err(err)?;
        Ok(xml)
    } else { fs::read_to_string(p).map_err(err) }
}
fn part_names(doc: &roxmltree::Document<'_>) -> Vec<String> {
    doc.descendants().filter(|n| n.has_tag_name("score-part")).map(|n|
        n.children().find(|c| c.has_tag_name("part-name")).and_then(|c| c.text()).unwrap_or("").trim().to_owned()).collect()
}
fn renumber(mut measure: String, number: usize) -> String {
    if let Some(end) = measure.find('>') {
        let opening = &measure[..end];
        if let Some(start) = opening.find("number=") {
            let qpos = start + 7;
            if let Some(q) = opening.as_bytes().get(qpos) {
                if let Some(len) = opening[qpos+1..].find(*q as char) {
                    measure.replace_range(qpos+1..qpos+1+len, &number.to_string());
                }
            }
        }
    }
    measure
}
fn merge(scores: &[String]) -> Result<String> {
    if scores.is_empty() { return Err("No MusicXML generated".into()); }
    let mut groups: Vec<(Vec<String>, usize, Vec<String>)> = Vec::new();
    for xml in scores {
        let doc = roxmltree::Document::parse_with_options(xml,
            roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).map_err(err)?;
        let names = part_names(&doc);
        let count = doc.root_element().children().filter(|n| n.has_tag_name("part")).count();
        if let Some(group) = groups.iter_mut().find(|g| g.0 == names && g.1 == count) { group.2.push(xml.clone()); }
        else { groups.push((names, count, vec![xml.clone()])); }
    }
    let scores = &groups.into_iter().max_by_key(|g| g.2.len()).ok_or("No compatible score pages")?.2;
    let docs: Vec<_> = scores.iter().map(|s| roxmltree::Document::parse_with_options(s,
        roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).map_err(err)).collect::<Result<_>>()?;
    let names = part_names(&docs[0]);
    let parts: Vec<Vec<_>> = docs.iter().map(|d| d.root_element().children().filter(|n| n.has_tag_name("part")).collect()).collect();
    if parts[0].is_empty() || docs.iter().any(|d| part_names(d) != names) || parts.iter().any(|p| p.len() != parts[0].len()) {
        return Err("Instrument parts do not match across pages".into());
    }
    if scores.len() == 1 { return Ok(scores[0].clone()); }
    let mut result = scores[0].clone();
    for pi in (0..parts[0].len()).rev() {
        let first = parts[0][pi];
        let initial: Vec<_> = first.children().filter(|n| n.has_tag_name("measure")).collect();
        if initial.is_empty() { return Err("Missing measures".into()); }
        let mut replacement = scores[0][first.range().start..initial[0].range().start].to_owned();
        let mut count = 0;
        for (di, page) in parts.iter().enumerate() {
            for m in page[pi].children().filter(|n| n.has_tag_name("measure")) {
                count += 1;
                replacement.push_str(&renumber(scores[di][m.range()].to_owned(), count));
                replacement.push('\n');
            }
        }
        replacement.push_str(&scores[0][initial.last().unwrap().range().end..first.range().end]);
        result.replace_range(first.range(), &replacement);
    }
    Ok(result)
}
pub fn convert(input: &Path, home: &Path, settings: &Settings, mut status: impl FnMut(&str)) -> Result<(PathBuf, String)> {
    let ext = input.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    if !["png","jpg","jpeg","tif","tiff","pdf"].contains(&ext.as_str()) || !input.is_file() { return Err("Invalid file or format".into()); }
    let id = format!("{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(err)?.as_nanos());
    let run_dir = home.join("runs").join(id); fs::create_dir_all(&run_dir).map_err(err)?;
    let log = run_dir.join("process.log");
    status(&format!("LOG:{}", log.display()));
    let pages = if ext == "pdf" {
        status("Render");
        let pdf = resolve(home, &settings.pdftoppm, "engines/poppler/Library/bin/pdftoppm.exe");
        let selected = page_numbers(&settings.pdf_pages)?;
        if selected.is_empty() {
            let mut cmd = Command::new(&pdf);
            cmd.args(["-png","-r", &settings.render_dpi.clamp(100,600).to_string()]).arg(input).arg(run_dir.join("page"));
            run(&mut cmd, &log, settings.timeout_seconds)?;
        } else {
            let total = selected.len().max(1);
            for (index, n) in selected.into_iter().enumerate() {
                let mut cmd = Command::new(&pdf);
                cmd.args(["-png","-r", &settings.render_dpi.clamp(100,600).to_string(), "-f", &n.to_string(), "-l", &n.to_string(), "-singlefile"])
                    .arg(input).arg(run_dir.join(format!("page-{n:04}")));
                run(&mut cmd, &log, settings.timeout_seconds)?;
                status(&format!("PROGRESS:{}", 5 + ((index + 1) * 13 / total)));
            }
        }
        let mut pages = Vec::new(); collect(&run_dir, &["png"], &mut pages)?;
        pages.sort_by_key(|p| p.file_stem().and_then(|s| s.to_str()).and_then(|s| s.rsplit('-').next()).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0));
        if pages.is_empty() { return Err("PDF contains no rendered pages".into()); }
        status("PROGRESS:18");
        pages
    } else {
        status("PROGRESS:18");
        let p = run_dir.join(format!("input.{ext}")); fs::copy(input, &p).map_err(err)?; vec![p]
    };
    status("OMR");
    status("PROGRESS:20");
    let java = resolve(home, &settings.audiveris_java, "engines/audiveris/runtime/bin/java.exe");
    let app = resolve(home, &settings.audiveris_app, "engines/audiveris/app");
    let cp = format!("{};{}\\*", app.join("audiveris.jar").display(), app.display());
    let mut scores = Vec::new();
    for (i, page) in pages.iter().enumerate() {
        let out = run_dir.join(format!("omr-{i:04}")); fs::create_dir_all(&out).map_err(err)?;
        let mut found = Vec::new();
        let mut last_error = String::new();
        for attempt in 0..3 {
            let scaled = run_dir.join(format!("scaled-{i:04}-{attempt}.png"));
            let multiplier = [1.0, 1.5, 2.2][attempt];
            let target = [settings.target_interline.clamp(12,40), 24, 30][attempt] as f32;
            let (factor, spacing) = scale::prepare(page, &scaled, target, multiplier, settings.crop)?;
            append(&log, &format!("Page {} attempt {}: staff spacing {:?}, scale {:.2}", i+1, attempt+1, spacing, factor));
            let attempt_out = out.join(format!("attempt-{attempt}")); fs::create_dir_all(&attempt_out).map_err(err)?;
            let offset = fs::metadata(&log).map(|m| m.len()).unwrap_or(0);
            let mut cmd = Command::new(&java);
            cmd.args(["--add-exports=java.desktop/sun.awt.image=ALL-UNNAMED","--enable-native-access=ALL-UNNAMED","-Xmx4G","-cp"])
                .arg(&cp).args(["Audiveris","-batch","-export","-output"]).arg(&attempt_out).arg("--").arg(&scaled);
            let result = run(&mut cmd, &log, settings.timeout_seconds);
            let detail = log_tail_from(&log, offset);
            found.clear(); collect(&attempt_out, &["mxl","musicxml","xml"], &mut found)?; found.sort();
            let notes_found = found.iter().any(|p| read_score(p).map(|s| s.contains("<pitch>") || s.contains("<unpitched>")).unwrap_or(false));
            // Audiveris can report a non-zero exit after writing a usable score
            // (for example, when a later export/cleanup step fails). Keep valid notes.
            if notes_found {
                if let Err(error) = &result { append(&log, &format!("Audiveris produced usable MusicXML despite {error}")); }
                status(&format!("PROGRESS:{}", 20 + ((i + 1) * 58 / pages.len().max(1))));
                break;
            }
            let low = scale::low_resolution(&detail);
            last_error = if low { "Resolution is too low or staff lines were not detected. Try a higher-resolution, straight scan.".into() }
                else if !found.is_empty() { "Audiveris created a score without readable notes. Check the scan and OMR diagnostics.".into() }
                else { result.err().unwrap_or_else(|| "Audiveris did not recognize any notes.".into()) };
            found.clear();
            if !low && (detail.contains("ClassNotFoundException") || detail.contains("OutOfMemoryError")) { break; }
            if attempt < 2 { append(&log, &format!("Retrying with a different scale after: {last_error}")); }
            status(&format!("PROGRESS:{}", 20 + ((i * 58 + (attempt + 1) * 18 / 3) / pages.len().max(1))));
        }
        if found.is_empty() {
            append(&log, &format!("Page {} skipped: {last_error}", i + 1));
            continue;
        }
        for f in found { scores.push(read_score(&f)?); }
    }
    if scores.is_empty() { return Err(format!("No pages produced readable notes. Check scan quality and the OMR diagnostics. Log: {}", log.display())); }
    let xml = score::prepare(&merge(&scores)?, settings.default_bpm.clamp(20,300), settings.override_bpm, settings.transpose.clamp(-24,24))?;
    let xml_path = run_dir.join("score.musicxml"); fs::write(&xml_path, &xml).map_err(err)?;
    status("MIDI");
    status("PROGRESS:82");
    let midi_path = run_dir.join("result.mid");
    let method = match midi::convert(&xml) {
        Ok(bytes) => { fs::write(&midi_path, bytes).map_err(err)?; "Rust".to_owned() },
        Err(reason) => {
            let mut f = fs::OpenOptions::new().create(true).append(true).open(&log).map_err(err)?;
            let _ = writeln!(f, "MuseScore-Fallback: {reason}");
            let muse = resolve_musescore(home, &settings.musescore)?;
            // Factory settings avoid per-user CLI plugin/profile crashes; -f lets
            // MuseScore export imperfect OMR scores instead of aborting on warnings.
            let mut cmd = Command::new(muse); cmd.args(["-F", "-f", "-o"]).arg(&midi_path).arg(&xml_path);
            status("MuseScore");
            run(&mut cmd, &log, settings.timeout_seconds)?;
            if !midi_path.is_file() || fs::metadata(&midi_path).map(|m| m.len()).unwrap_or(0) == 0 {
                return Err("MuseScore ran but did not create a MIDI file. Check the process log and MuseScore version.".into());
            }
            "MuseScore".to_owned()
        }
    };
    let bytes = fs::read(&midi_path).map_err(err)?;
    if bytes.len() < 14 || &bytes[..4] != b"MThd" { return Err("Invalid MIDI output".into()); }
    let out = output_dir(home, settings); fs::create_dir_all(&out).map_err(err)?;
    let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("score");
    for i in 0..10000 {
        let name = if i == 0 { format!("{stem}.mid") } else { format!("{stem}-{i}.mid") };
        let dest = out.join(name);
        match fs::OpenOptions::new().write(true).create_new(true).open(&dest) {
            Ok(mut f) => {
                f.write_all(&bytes).map_err(err)?;
                let mut warnings = Vec::new();
                for format in &settings.exports {
                    if !["musicxml","mxl","wav","mp3","ogg"].contains(&format.as_str()) { continue; }
                    let target = dest.with_extension(format);
                    if target.exists() { warnings.push(format!("{format}: already exists")); continue; }
                    let result = if format == "musicxml" { fs::copy(&xml_path, &target).map(|_| ()).map_err(err) }
                    else {
                        let muse = resolve_musescore(home, &settings.musescore)?;
                        let mut cmd = Command::new(muse); cmd.args(["-F", "-f", "-o"]).arg(&target).arg(&xml_path);
                        run(&mut cmd, &log, settings.timeout_seconds).and_then(|_| {
                            if target.metadata().map(|m| m.len() > 0).unwrap_or(false) { Ok(()) } else { Err("Missing output".into()) }
                        })
                    };
                    if let Err(e) = result { append(&log, &format!("Export {format}: {e}")); warnings.push(format!("{format}: failed")); }
                }
                let method = if warnings.is_empty() { method } else { format!("{method} · {}", warnings.join(", ")) };
                return Ok((dest, method));
            },
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(err(e)),
        }
    }
    Err("Too many files with the same name".into())
}
