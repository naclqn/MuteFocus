#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("MuteFocus is Windows-only.");
    std::process::exit(2);
}

#[cfg(windows)]
include!("windows_main.rs");
