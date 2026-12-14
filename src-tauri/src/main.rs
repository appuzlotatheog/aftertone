#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod companion;
mod http_audio;
mod library;
mod media;
mod online;
mod providers;
mod soulseek;
mod storage;
mod transition;

#[cfg(feature = "desktop")]
mod desktop;

fn main() {
    #[cfg(feature = "desktop")]
    desktop::run();
}
