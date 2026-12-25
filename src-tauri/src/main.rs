#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--smoke") {
        std::process::exit(sheet2midi::smoke(&args[1..]));
    }
    sheet2midi::run();
}
