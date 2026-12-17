#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(windows)]
mod assoc;
#[cfg(windows)]
mod icons;
#[cfg_attr(not(windows), allow(dead_code))]
mod model;
#[cfg(windows)]
mod movie;
#[cfg(windows)]
mod photo;
#[cfg(windows)]
mod render;
#[cfg(windows)]
mod win;
#[cfg(windows)]
fn main() {
    unsafe {
        if !assoc::handle_cli() {
            win::run();
        }
    }
}
#[cfg(not(windows))]
fn main() {
    eprintln!("Lumiv targets Windows 10/11 x64.");
}
