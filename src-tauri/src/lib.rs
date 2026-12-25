mod midi;
mod pipeline;
mod score;
mod scale;
use base64::{engine::general_purpose::STANDARD, Engine};
use pipeline::{Settings, home};
use serde::Serialize;
use std::{fs, io::{Read, Seek, SeekFrom}, path::{Path, PathBuf}, process::Command, sync::{Arc, Mutex}};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Job {
    id: u64, name: String, path: String, status: String, output: Option<String>,
    method: Option<String>, error: Option<String>, log_path: Option<String>,
}
struct Inner { settings: Settings, jobs: Vec<Job>, running: bool, next: u64 }
#[derive(Clone)]
struct Shared(Arc<Mutex<Inner>>);
fn settings_path() -> PathBuf { home().join("settings.json") }
fn load_settings() -> Settings {
    fs::read_to_string(settings_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
fn worker(shared: Shared) {
    loop {
        let next = {
            let mut s = shared.0.lock().unwrap();
            let index = s.jobs.iter().position(|j| j.status == "Pending");
            if let Some(i) = index {
                s.jobs[i].status = "Start".into();
                Some((s.jobs[i].id, s.jobs[i].path.clone(), s.settings.clone()))
            } else { s.running = false; None }
        };
        let Some((id, path, settings)) = next else { break };
        let state = shared.clone();
        let result = pipeline::convert(Path::new(&path), &home(), &settings, |stage| {
            let mut s = state.0.lock().unwrap();
            if let Some(j) = s.jobs.iter_mut().find(|j| j.id == id) {
                if let Some(log) = stage.strip_prefix("LOG:") { j.log_path = Some(log.into()); }
                else { j.status = stage.into(); }
            }
        });
        let mut s = shared.0.lock().unwrap();
        if let Some(j) = s.jobs.iter_mut().find(|j| j.id == id) {
            match result {
                Ok((p, m)) => { j.status = "Done".into(); j.output = Some(p.display().to_string()); j.method = Some(m); }
                Err(e) => { j.status = "Error".into(); j.error = Some(e); }
            }
        }
    }
}
#[tauri::command]
fn queue_files(paths: Vec<String>, state: tauri::State<'_, Shared>) -> Result<(), String> {
    let shared = state.inner().clone();
    let start = {
        let mut s = shared.0.lock().unwrap();
        for path in paths {
            let p = Path::new(&path);
            let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
            if !p.is_file() || !["png","jpg","jpeg","tif","tiff","pdf"].contains(&ext.as_str()) { continue; }
            let id = s.next; s.next += 1;
            s.jobs.push(Job { id, name: p.file_name().unwrap_or_default().to_string_lossy().into(),
                path, status: "Pending".into(), output: None, method: None, error: None, log_path: None });
        }
        if !s.running && s.jobs.iter().any(|j| j.status == "Pending") { s.running = true; true } else { false }
    };
    if start { std::thread::spawn(move || worker(shared)); }
    Ok(())
}
#[tauri::command]
fn jobs(state: tauri::State<'_, Shared>) -> Vec<Job> { state.0.lock().unwrap().jobs.clone() }
#[tauri::command]
async fn choose_files() -> Vec<String> {
    tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new().add_filter("Noten", &["png","jpg","jpeg","tif","tiff","pdf"])
            .pick_files().unwrap_or_default().into_iter().map(|p| p.display().to_string()).collect()
    }).await.unwrap_or_default()
}
#[tauri::command]
fn get_settings(state: tauri::State<'_, Shared>) -> Settings { state.0.lock().unwrap().settings.clone() }
#[tauri::command]
fn save_settings(settings: Settings, state: tauri::State<'_, Shared>) -> Result<(), String> {
    if !(100..=600).contains(&settings.render_dpi) || !(1..=86400).contains(&settings.timeout_seconds)
        || !(20..=300).contains(&settings.default_bpm) || settings.override_bpm.is_some_and(|b| !(20..=300).contains(&b))
        || !(-24..=24).contains(&settings.transpose) || !(12..=40).contains(&settings.target_interline) {
        return Err("Ungültige Grenzwerte".into());
    }
    pipeline::page_numbers(&settings.pdf_pages)?;
    fs::write(settings_path(), serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    state.0.lock().unwrap().settings = settings; Ok(())
}
#[derive(Serialize)]
struct Diagnostic { name: String, path: PathBuf, entry: Option<String> }
fn diagnostic_files(log: &Path) -> Vec<Diagnostic> {
    fn walk(dir: &Path, out: &mut Vec<Diagnostic>) {
        let Ok(entries) = fs::read_dir(dir) else { return };
        for item in entries.flatten() {
            let p = item.path();
            if p.is_dir() { walk(&p, out); continue; }
            let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
            if name.starts_with("scaled-") && name.ends_with(".png") {
                out.push(Diagnostic { name, path: p, entry: None });
            } else if p.extension().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case("omr")) {
                if let Ok(file) = fs::File::open(&p) {
                    if let Ok(mut zip) = zip::ZipArchive::new(file) {
                        let names: Vec<_> = (0..zip.len()).filter_map(|i| zip.by_index(i).ok().map(|e| e.name().to_owned()))
                            .filter(|n| n.to_ascii_uppercase().ends_with("/BINARY.PNG")).collect();
                        for entry in names {
                            out.push(Diagnostic { name: format!("{name} · {entry}"), path: p.clone(), entry: Some(entry) });
                        }
                    }
                }
            }
        }
    }
    let mut files = Vec::new();
    if let Some(dir) = log.parent() { walk(dir, &mut files); }
    files.sort_by(|a,b| a.name.cmp(&b.name)); files
}
#[tauri::command]
fn diagnostics(id: u64, state: tauri::State<'_, Shared>) -> Vec<String> {
    let Ok(log) = job_path(&state, id, false) else { return vec![] };
    diagnostic_files(Path::new(&log)).into_iter().map(|d| d.name).collect()
}
#[tauri::command]
async fn diagnostic_image(id: u64, index: usize, state: tauri::State<'_, Shared>) -> Result<String, String> {
    let log = job_path(&state, id, false)?;
    tauri::async_runtime::spawn_blocking(move || {
        let file = diagnostic_files(Path::new(&log)).into_iter().nth(index).ok_or("Diagnosebild fehlt")?;
        let img = if let Some(entry) = file.entry {
            let mut zip = zip::ZipArchive::new(fs::File::open(file.path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            let mut bytes = Vec::new();
            zip.by_name(&entry).map_err(|e| e.to_string())?.take(64*1024*1024).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            image::load_from_memory(&bytes).map_err(|e| e.to_string())?
        } else { image::open(file.path).map_err(|e| e.to_string())? };
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(img.thumbnail(1600,1600).to_rgba8())
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| e.to_string())?;
        Ok(format!("data:image/png;base64,{}", STANDARD.encode(png)))
    }).await.map_err(|e| e.to_string())?
}
#[tauri::command]
fn discover_system() -> Settings {
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".into());
    let a = Path::new(&pf).join("Audiveris");
    let m = Path::new(&pf).join("MuseScore 4/bin/MuseScore4.exe");
    let java = a.join("runtime/bin/java.exe"); let app = a.join("app");
    let mut s = Settings::default();
    if java.is_file() && app.join("audiveris.jar").is_file() { s.audiveris_java = java.display().to_string(); s.audiveris_app = app.display().to_string(); }
    if m.is_file() { s.musescore = m.display().to_string(); } s
}
fn job_path(state: &Shared, id: u64, output: bool) -> Result<String, String> {
    let s = state.0.lock().unwrap(); let j = s.jobs.iter().find(|j| j.id == id).ok_or("Eintrag fehlt")?;
    if output { j.output.clone() } else { j.log_path.clone() }.ok_or_else(|| "Datei noch nicht verfügbar".into())
}
#[tauri::command]
fn log_text(id: u64, state: tauri::State<'_, Shared>) -> String {
    let Ok(p) = job_path(&state, id, false) else { return "Kein Protokoll vorhanden.".into() };
    let Ok(mut f) = fs::File::open(p) else { return "Protokoll noch nicht vorhanden.".into() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = f.seek(SeekFrom::Start(len.saturating_sub(18000)));
    let mut bytes = Vec::new(); let _ = f.read_to_end(&mut bytes); String::from_utf8_lossy(&bytes).into_owned()
}
#[tauri::command]
async fn preview(id: u64, state: tauri::State<'_, Shared>) -> Result<String, String> {
    let (path, settings) = {
        let s = state.0.lock().unwrap(); let j = s.jobs.iter().find(|j| j.id == id).ok_or("Eintrag fehlt")?;
        (j.path.clone(), s.settings.clone())
    };
    tauri::async_runtime::spawn_blocking(move || {
        let p = PathBuf::from(&path);
        let mut image_path = p.clone();
        if p.extension().and_then(|s| s.to_str()).unwrap_or("").eq_ignore_ascii_case("pdf") {
            let dir = home().join("runs").join(format!("preview-{id}"));
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let prefix = dir.join("page");
            let exe = if settings.pdftoppm.is_empty() { home().join("engines/poppler/Library/bin/pdftoppm.exe") } else { PathBuf::from(settings.pdftoppm) };
            let mut cmd = Command::new(exe);
            cmd.args(["-f","1","-l","1","-scale-to","1400","-singlefile","-png"]).arg(&p).arg(&prefix);
            pipeline::run(&mut cmd, &dir.join("preview.log"), 60)?;
            image_path = dir.join("page.png");
        }
        let img = image::open(&image_path).map_err(|e| e.to_string())?.thumbnail(1400, 1400).to_rgba8();
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| e.to_string())?;
        Ok(format!("data:image/png;base64,{}", STANDARD.encode(png)))
    }).await.map_err(|e| e.to_string())?
}
#[tauri::command]
async fn save_midi(id: u64, state: tauri::State<'_, Shared>) -> Result<(), String> {
    let path = job_path(&state, id, true)?;
    tauri::async_runtime::spawn_blocking(move || {
        let p = PathBuf::from(&path);
        let dest = rfd::FileDialog::new().set_file_name(p.file_name().unwrap_or_default().to_string_lossy())
            .add_filter("MIDI", &["mid"]).save_file();
        if let Some(dest) = dest { if dest != p { fs::copy(p, dest).map_err(|e| e.to_string())?; } }
        Ok(())
    }).await.map_err(|e| e.to_string())?
}
#[tauri::command]
fn reveal(id: u64, state: tauri::State<'_, Shared>) -> Result<(), String> {
    let path = job_path(&state, id, true)?;
    Command::new("explorer.exe").arg("/select,").arg(path).spawn().map_err(|e| e.to_string())?; Ok(())
}
pub fn smoke(args: &[String]) -> i32 {
    if args.len() < 2 { return 2; }
    let settings = if let Some(file) = args.get(2) {
        match fs::read_to_string(file).ok().and_then(|s| serde_json::from_str::<Settings>(&s).ok()) {
            Some(s) => s, None => return 2
        }
    } else { Settings::default() };
    let result = pipeline::convert(Path::new(&args[0]), &home(), &settings, |_| {});
    let (code, report) = match result {
        Ok((p, method)) => (0, serde_json::json!({"ok":true,"output":p,"method":method})),
        Err(e) => (1, serde_json::json!({"ok":false,"error":e})),
    };
    let _ = fs::write(&args[1], serde_json::to_vec_pretty(&report).unwrap_or_default()); code
}
pub fn run() {
    // A fixed runtime, when included, takes precedence over the system WebView2.
    let fixed = home().join("engines/webview2");
    if fixed.join("msedgewebview2.exe").is_file() { std::env::set_var("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", fixed); }
    let data = home().join("webview-data");
    if fs::create_dir_all(&data).is_ok() { std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", data); }
    let state = Shared(Arc::new(Mutex::new(Inner { settings: load_settings(), jobs: vec![], running: false, next: 1 })));
    tauri::Builder::default().manage(state).invoke_handler(tauri::generate_handler![
        queue_files, jobs, choose_files, get_settings, save_settings, discover_system, log_text, preview, save_midi, reveal,
        diagnostics, diagnostic_image
    ]).run(tauri::generate_context!()).expect("Tauri runtime failed");
}
