//! Sounds: the built-in ones, and the files that the user chose in their
//! place. One plays at a time, as on Windows.
//!
//! GTK plays them (through GStreamer, which the desktops have); where it
//! cannot, the sound server's own player does.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use gtk::{glib, prelude::*};

use crate::bridge::{self, Sound};

thread_local! {
    /// The sound that plays now: kept until the next one, or it would stop.
    static PLAYING: RefCell<Option<gtk::MediaFile>> = const { RefCell::new(None) };
}

/// Where the built-in sound of `event` is as a file: written there at its
/// first use, since the players take files.
fn built_in(event: &str) -> Option<PathBuf> {
    let bytes = dodavo_ffi::sound(event)?;
    let dir = glib::user_cache_dir().join("dodavo").join("sounds");
    let path = dir.join(format!("{event}.wav"));
    let current = std::fs::metadata(&path).is_ok_and(|meta| meta.len() == bytes.len() as u64);
    if !current {
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(&path, bytes).ok()?;
    }
    Some(path)
}

/// Plays what the library chose for an event: the user's file, or the
/// built-in sound, which also plays when the file cannot be played.
pub fn play(sound: &Sound) {
    if std::env::var_os("DODAVO_SILENT").is_some() {
        // In a test: what would have played is written down instead.
        println!("sound: {}", sound.event);
        return;
    }
    let fallback = built_in(&sound.event);
    match sound.file.clone().filter(|file| file.is_file()) {
        Some(file) => start(&file, fallback),
        None => {
            if let Some(path) = fallback {
                start(&path, None);
            }
        }
    }
}

fn start(path: &Path, fallback: Option<PathBuf>) {
    let media = gtk::MediaFile::for_filename(path);
    let path = path.to_path_buf();
    media.connect_error_notify(move |media| {
        if media.error().is_none() {
            return;
        }
        match &fallback {
            // The user's file cannot be played: the built-in sound.
            Some(built_in) => start(built_in, None),
            // GTK cannot play here at all.
            None => play_outside(&path),
        }
    });
    media.play();
    PLAYING.with(|playing| playing.replace(Some(media)));
}

/// Plays a file with the first of the sound servers' players that is there.
fn play_outside(path: &Path) {
    for player in ["pw-play", "paplay", "aplay"] {
        let mut command = Command::new(player);
        if player == "aplay" {
            command.arg("-q");
        }
        let started = command
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(mut child) = started {
            // Waited for, so that no finished process is left behind.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            return;
        }
    }
    bridge::log("warn", "a sound could not be played");
}
