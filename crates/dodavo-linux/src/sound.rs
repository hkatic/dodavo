//! Sounds: the built-in ones, and the files that the user chose in their
//! place. One plays at a time, as on Windows.
//!
//! GTK plays them (through GStreamer, which the desktops have); where it
//! cannot, the sound server's own player does.

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    rc::Rc,
    time::Duration,
};

use gtk::{glib, prelude::*};

use crate::bridge::{self, Sound};

thread_local! {
    /// The sound that plays now: kept until the next one, or it would stop.
    static PLAYING: RefCell<Option<gtk::MediaFile>> = const { RefCell::new(None) };
    /// A file that is being looked at, kept until GTK has said what it is.
    static CHECKED: RefCell<Option<gtk::MediaFile>> = const { RefCell::new(None) };
    /// Whether GTK plays sounds here: not known before the first one, and
    /// false where it has nothing to play them with.
    static GTK_PLAYS: Cell<Option<bool>> = const { Cell::new(None) };
}

fn silent() -> bool {
    std::env::var_os("DODAVO_SILENT").is_some()
}

/// Whether a file begins as a WAV, Ogg or FLAC file does: the kinds that the
/// sound servers' own players take.
pub fn looks_like_sound(head: &[u8]) -> bool {
    (head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WAVE")
        || head.starts_with(b"OggS")
        || head.starts_with(b"fLaC")
}

fn file_looks_like_sound(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 12];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut head))
        .is_ok()
        && looks_like_sound(&head)
}

/// Finds out whether the sound file `path` can be played here, without
/// playing it, and tells `then`.
pub fn check(path: &Path, then: impl FnOnce(bool) + 'static) {
    // Where GTK plays nothing, the players of the sound server do, and they
    // take the kinds of file that are told by how they begin.
    if silent() || GTK_PLAYS.get() == Some(false) {
        then(file_looks_like_sound(path));
        return;
    }
    let then = Rc::new(Cell::new(Some(then)));
    let answer = {
        let then = then.clone();
        move |plays: bool| {
            if let Some(then) = then.take() {
                CHECKED.with(|checked| checked.take());
                then(plays);
            }
        }
    };
    let media = gtk::MediaFile::for_filename(path);
    {
        let answer = answer.clone();
        media.connect_prepared_notify(move |media| {
            if media.is_prepared() {
                answer(media.has_audio());
            }
        });
    }
    {
        let (answer, path) = (answer.clone(), path.to_path_buf());
        media.connect_error_notify(move |media| {
            if media.error().is_some() {
                // GTK may have nothing to play with at all: then the file
                // is told by how it begins.
                answer(GTK_PLAYS.get() != Some(true) && file_looks_like_sound(&path));
            }
        });
    }
    if media.is_prepared() {
        answer(media.has_audio());
    } else if media.error().is_some() {
        answer(file_looks_like_sound(path));
    } else {
        CHECKED.with(|checked| checked.replace(Some(media)));
        // A file that GTK says nothing about.
        let path = path.to_path_buf();
        glib::timeout_add_local_once(Duration::from_secs(3), move || {
            answer(file_looks_like_sound(&path));
        });
    }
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
    if silent() {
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
    media.connect_prepared_notify(|media| {
        if media.is_prepared() {
            GTK_PLAYS.set(Some(true));
        }
    });
    media.connect_error_notify(move |media| {
        if media.error().is_none() {
            return;
        }
        if fallback.is_none() && GTK_PLAYS.get().is_none() {
            // A built-in sound that GTK cannot play: it plays none.
            GTK_PLAYS.set(Some(false));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_sounds_are_told_by_how_they_begin() {
        for event in ["message_received", "incoming", "completed"] {
            let bytes = dodavo_ffi::sound(event).expect("a built-in sound");
            assert!(looks_like_sound(bytes), "{event}");
        }
        assert!(looks_like_sound(b"OggS\0\0\0\0\0\0\0\0"));
        assert!(looks_like_sound(b"fLaC\0\0\0\"\0\0\0\0"));
        assert!(!looks_like_sound(b"RIFF\0\0\0\0AVI LIST"));
        assert!(!looks_like_sound(b"hello"));
        assert!(!looks_like_sound(b""));
    }
}
