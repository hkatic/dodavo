//! Dodavo for Linux: a GTK 4 and libadwaita interface over the library that
//! the Mac's interface uses too (`dodavo-ffi`), which holds the state of the
//! program. This draws what it says and passes on what the user does.
//!
//! The windows and their order follow the Windows program (`src/ui`), in
//! GNOME's style. Only standard widgets, each with a name, and what changes
//! without moving the focus is sent to the screen reader as a message (see
//! `speech`).

#[cfg(target_os = "linux")]
mod about;
#[cfg(target_os = "linux")]
mod app;
#[cfg(target_os = "linux")]
mod ask;
#[cfg(target_os = "linux")]
mod autostart;
#[cfg(target_os = "linux")]
mod bridge;
#[cfg(target_os = "linux")]
mod chat;
#[cfg(target_os = "linux")]
mod help;
#[cfg(target_os = "linux")]
mod icon;
#[cfg(target_os = "linux")]
mod incoming;
#[cfg(target_os = "linux")]
mod keys;
#[cfg(target_os = "linux")]
mod look;
#[cfg(target_os = "linux")]
mod main_window;
#[cfg(target_os = "linux")]
mod notify;
#[cfg(target_os = "linux")]
mod prefs;
#[cfg(target_os = "linux")]
mod progress;
#[cfg(target_os = "linux")]
mod recipient;
#[cfg(target_os = "linux")]
mod send_to;
#[cfg(target_os = "linux")]
mod shell;
#[cfg(target_os = "linux")]
mod sound;
#[cfg(target_os = "linux")]
mod speech;
#[cfg(target_os = "linux")]
mod text;
#[cfg(target_os = "linux")]
mod tray;
#[cfg(target_os = "linux")]
mod update;

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    app::run()
}

/// Only Linux has this program; the workspace is built on the other systems
/// too.
#[cfg(not(target_os = "linux"))]
fn main() {}
