//! Start at login: a desktop entry in the user's autostart folder, which
//! GNOME, MATE, Xfce, LXDE and the others all read.

use std::path::{Path, PathBuf};

use crate::app::application_id;

/// Where the entry of a profile is.
pub fn path(config_dir: &Path, profile: Option<&str>) -> PathBuf {
    config_dir
        .join("autostart")
        .join(format!("{}.desktop", application_id(profile)))
}

/// An argument of `Exec`, quoted as the Desktop Entry Specification says: in
/// double quotes, with a backslash before each of `"`, `` ` ``, `$` and `\`,
/// then every backslash doubled as in any string of a desktop file, and
/// every percent sign doubled, since one begins a field code.
pub fn quoted(argument: &str) -> String {
    let mut out = String::from("\"");
    for c in argument.chars() {
        match c {
            '"' | '`' | '$' => {
                out.push_str("\\\\");
                out.push(c);
            }
            '\\' => out.push_str("\\\\\\\\"),
            '%' => out.push_str("%%"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The entry that starts the program `exe` at login, hidden when `hidden`.
/// None for a path that no entry can hold.
pub fn entry(exe: &Path, profile: Option<&str>, hidden: bool) -> Option<String> {
    let exe = exe.to_str().filter(|exe| !exe.contains(['\n', '\r']))?;
    let mut exec = quoted(exe);
    if let Some(profile) = profile.filter(|p| !p.contains(['\n', '\r'])) {
        exec.push_str(" --profile ");
        exec.push_str(&quoted(profile));
    }
    if hidden {
        exec.push_str(" --minimized");
    }
    Some(format!(
        "[Desktop Entry]\nType=Application\nName=Dodavo\nExec={exec}\nIcon={icon}\n\
         Terminal=false\nX-GNOME-Autostart-enabled=true\n",
        icon = crate::app::APP_ID,
    ))
}

/// Writes the entry, or removes it. Nothing is written when it says the same
/// already.
pub fn set(
    config_dir: &Path,
    exe: &Path,
    profile: Option<&str>,
    on: bool,
    hidden: bool,
) -> std::io::Result<()> {
    let path = path(config_dir, profile);
    if !on {
        return match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    let entry = entry(exe, profile, hidden)
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    if std::fs::read_to_string(&path).is_ok_and(|now| now == entry) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_starts_the_program_where_it_is() {
        let entry = entry(Path::new("/home/a b/.local/bin/dodavo"), None, true).unwrap();
        assert!(entry.contains("\nExec=\"/home/a b/.local/bin/dodavo\" --minimized\n"));
        assert!(entry.starts_with("[Desktop Entry]\nType=Application\n"));
        let shown = super::entry(Path::new("/usr/bin/dodavo"), Some("alice"), false).unwrap();
        assert!(shown.contains("\nExec=\"/usr/bin/dodavo\" --profile \"alice\"\n"));
    }

    #[test]
    fn odd_characters_in_the_path_are_quoted() {
        let entry = entry(Path::new("/opt/a\"b$c`d\\e%f/dodavo"), None, false).unwrap();
        assert!(
            entry.contains(r#"Exec="/opt/a\\"b\\$c\\`d\\\\e%%f/dodavo""#),
            "{entry}"
        );
        // A line break would begin another key of the entry.
        assert_eq!(super::entry(Path::new("/opt/a\nb"), None, false), None);
    }

    #[test]
    fn the_entry_is_written_and_removed() {
        let dir = std::env::temp_dir().join(format!("dodavo-autostart-{}", std::process::id()));
        let exe = Path::new("/usr/bin/dodavo");
        set(&dir, exe, None, true, false).unwrap();
        let file = path(&dir, None);
        assert!(file.ends_with("autostart/com.hrvojekatic.dodavo.desktop"));
        assert!(
            !std::fs::read_to_string(&file)
                .unwrap()
                .contains("--minimized")
        );
        set(&dir, exe, None, true, true).unwrap();
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("--minimized")
        );
        set(&dir, exe, None, false, true).unwrap();
        assert!(!file.exists());
        // Removing what is not there is no error.
        set(&dir, exe, None, false, true).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
