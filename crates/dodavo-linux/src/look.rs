//! What only the Linux app keeps: light or dark, and what the user was told
//! once. It is in `ui.json` beside
//! the settings, which the library keeps and which know no such choice.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Light or dark, or as the desktop says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub const ALL: [Theme; 3] = [Theme::System, Theme::Light, Theme::Dark];
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Look {
    #[serde(default)]
    pub theme: Theme,
    /// Whether the user was told that Dodavo runs on without its window.
    #[serde(default)]
    pub background_hint_shown: bool,
}

fn file(data_dir: &Path) -> PathBuf {
    data_dir.join("ui.json")
}

/// What the file says; the defaults without one, or with one that cannot be
/// read.
pub fn load(data_dir: &Path) -> Look {
    std::fs::read(file(data_dir))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Writes the file whole, so that a crash leaves the old one or the new.
pub fn save(data_dir: &Path, look: &Look) -> std::io::Result<()> {
    let text = serde_json::to_vec_pretty(look).map_err(std::io::Error::other)?;
    let new = data_dir.join("ui.json.new");
    std::fs::write(&new, text)?;
    std::fs::rename(&new, file(data_dir))
}

/// The theme that holds: `DODAVO_THEME` (dark or light) for a test, or the
/// user's choice.
pub fn theme_now(chosen: Theme) -> Theme {
    match std::env::var("DODAVO_THEME").as_deref() {
        Ok("dark") => Theme::Dark,
        Ok("light") => Theme::Light,
        _ => chosen,
    }
}

/// Makes every window light or dark, or as the desktop says.
#[cfg(target_os = "linux")]
pub fn apply(theme: Theme) {
    let scheme = match theme_now(theme) {
        Theme::System => adw::ColorScheme::Default,
        Theme::Light => adw::ColorScheme::ForceLight,
        Theme::Dark => adw::ColorScheme::ForceDark,
    };
    adw::StyleManager::default().set_color_scheme(scheme);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_is_kept_and_read_again() {
        let dir = std::env::temp_dir().join(format!("dodavo-look-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(load(&dir), Look::default());
        let look = Look {
            theme: Theme::Dark,
            background_hint_shown: true,
        };
        save(&dir, &look).unwrap();
        assert_eq!(load(&dir), look);
        // A file that cannot be read gives the defaults, and is replaced.
        std::fs::write(file(&dir), "{").unwrap();
        assert_eq!(load(&dir), Look::default());
        // One of a later version, with more in it, is read for what is known.
        std::fs::write(file(&dir), r#"{"theme":"light","more":1}"#).unwrap();
        assert_eq!(load(&dir).theme, Theme::Light);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
