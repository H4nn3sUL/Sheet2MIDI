// Release builds use the Windows GUI subsystem so no console window appears
// when the app is opened from Explorer. CLI invocations attach to the parent
// console (or keep their redirected pipes) instead.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod cli;
mod engines;
mod gui;
mod lang;
mod midi;
mod pdf;
mod pipeline;
mod scale;
mod score;
mod settings;
mod synth;
mod util;

#[cfg(windows)]
fn attach_parent_console() {
    use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    // Fails harmlessly when output is redirected or there is no parent console.
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        #[cfg(windows)]
        attach_parent_console();
        let code = cli::run(&args);
        std::process::exit(code);
    }
    if let Err(e) = gui::run() {
        rfd::MessageDialog::new()
            .set_title("Sheet2MIDI")
            .set_level(rfd::MessageLevel::Error)
            .set_description(format!("Sheet2MIDI could not start:\n{e}"))
            .show();
        std::process::exit(1);
    }
}
