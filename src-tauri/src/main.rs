// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some(bh_capture::guardian::FLAG) => std::process::exit(beholder_lib::run_guardian(args)),
        Some(beholder_lib::profile::FLAG) => {
            if let Err(error) = beholder_lib::profile::run(args) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        _ => beholder_lib::run(),
    }
}
