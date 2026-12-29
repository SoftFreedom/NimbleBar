#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(match args.first().map(String::as_str) {
        // Two that say or do something and leave, before there is a bar.
        Some("--self-check") => nimblebar::win::update::answer_self_check(args.get(1).map_or("", |v| v)),
        Some("--close-for-setup") => nimblebar::win::setup::close(),
        _ => nimblebar::win::run(),
    });
}

#[cfg(not(windows))]
fn main() {
    eprintln!("NimbleBar runs on Windows only. `cargo test` checks the platform-independent parts.");
    std::process::exit(1);
}
