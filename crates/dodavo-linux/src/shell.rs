//! "Send with Dodavo" in the menus of the file managers, as File Explorer
//! has it on Windows (`src/ui/shell.rs`): the selected files and folders
//! are offered for sending, as with `--send`.
//!
//! Each file manager has its own place for such an entry, in the user's
//! folders. An installed copy of the default profile writes them at each
//! start, for the file managers that are installed, so that they follow
//! where the program is and the language; the setting takes them away, and
//! so does the uninstaller (`linux/install.sh`), which knows them by the
//! line `MARK`. Only files with that line are ever replaced or removed.

use std::{
    io,
    path::{Path, PathBuf},
};

use crate::{app::APP_ID, autostart::quoted};

/// The line that says that a file is Dodavo's. The uninstaller looks for
/// it too.
const MARK: &str = "# com.hrvojekatic.dodavo";

/// A file to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub text: String,
    /// Scripts, and KDE's menus, count only when they can be run.
    pub executable: bool,
}

/// `text` inside single quotes for a shell.
fn shell_quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The folders that entries of ours can be in.
fn folders(data: &Path, config: &Path) -> [PathBuf; 6] {
    [
        data.join("nautilus/scripts"),
        config.join("caja/scripts"),
        data.join("nemo/actions"),
        data.join("Thunar/sendto"),
        data.join("kio/servicemenus"),
        data.join("file-manager/actions"),
    ]
}

/// The entries for the file managers that `has` says are installed, for
/// the program `exe`, under the name `title`. None for a path that an entry
/// cannot hold.
pub fn entries(
    data: &Path,
    config: &Path,
    exe: &Path,
    title: &str,
    has: impl Fn(&str) -> bool,
) -> Vec<Entry> {
    let Some(exe) = exe
        .to_str()
        .filter(|exe| !exe.contains(|c: char| c.is_control()))
    else {
        return Vec::new();
    };
    let title: String = title
        .chars()
        .map(|c| if c == '/' || c.is_control() { ' ' } else { c })
        .collect();
    let [nautilus, caja, nemo, thunar, kde, actions] = folders(data, config);
    let mut out = Vec::new();

    // GNOME's Files and MATE's Caja: a script, under Scripts in the menu
    // of the selection. Both give the paths of the selection one a line.
    let script = format!(
        "#!/bin/sh\n{MARK}\n\
         # Written by Dodavo at each start, and removed when its setting is turned off.\n\
         paths=${{NAUTILUS_SCRIPT_SELECTED_FILE_PATHS:-${{CAJA_SCRIPT_SELECTED_FILE_PATHS:-}}}}\n\
         if [ -n \"$paths\" ]; then\n    IFS='\n'\n    set -f\n    exec {exe} --send $paths\nfi\n\
         exec {exe} --send \"$@\"\n",
        exe = shell_quoted(exe),
    );
    for (program, folder) in [("nautilus", nautilus), ("caja", caja)] {
        if has(program) {
            out.push(Entry {
                path: folder.join(&title),
                text: script.clone(),
                executable: true,
            });
        }
    }
    let exec = quoted(exe);
    // Cinnamon's Nemo: an action in the menu of the selection. Its command
    // is split at spaces, so a path with one has no entry.
    if has("nemo") && !exe.contains([' ', '"', '\'', '\\', '%']) {
        out.push(Entry {
            path: nemo.join(format!("{APP_ID}.nemo_action")),
            text: format!(
                "[Nemo Action]\n{MARK}\nName={title}\nExec={exe} --send %F\n\
                 Icon-Name={APP_ID}\nSelection=notnone\nExtensions=any;\nQuote=double\n"
            ),
            executable: false,
        });
    }
    // Xfce's Thunar: under Send To.
    if has("thunar") {
        out.push(Entry {
            path: thunar.join(format!("{APP_ID}.desktop")),
            text: format!(
                "[Desktop Entry]\n{MARK}\nType=Application\nName=Dodavo\nIcon={APP_ID}\n\
                 Exec={exec} --send %F\n"
            ),
            executable: false,
        });
    }
    // KDE's Dolphin: a service menu.
    if has("dolphin") {
        out.push(Entry {
            path: kde.join(format!("{APP_ID}.desktop")),
            text: format!(
                "[Desktop Entry]\n{MARK}\nType=Service\nMimeType=all/all;\nActions=send;\n\
                 X-KDE-ServiceTypes=KonqPopupMenu/Plugin\n\n\
                 [Desktop Action send]\nName={title}\nIcon={APP_ID}\nExec={exec} --send %F\n"
            ),
            executable: true,
        });
    }
    // LXDE's and LXQt's PCManFM: an action.
    if has("pcmanfm") || has("pcmanfm-qt") {
        out.push(Entry {
            path: actions.join(format!("{APP_ID}.desktop")),
            text: format!(
                "[Desktop Entry]\n{MARK}\nType=Action\nName={title}\nIcon={APP_ID}\n\
                 Profiles=send;\n\n[X-Action-Profile send]\nExec={exec} --send %F\n"
            ),
            executable: false,
        });
    }
    out
}

/// Whether the file at `path` is one that Dodavo wrote.
fn is_ours(path: &Path) -> bool {
    path.is_file()
        && std::fs::read_to_string(path)
            .is_ok_and(|text| text.lines().take(4).any(|line| line == MARK))
}

/// Whether `program` is installed: on the path, as something to run.
pub fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

/// Writes `entries` and removes every other entry of ours, so none at all
/// are left when `entries` is empty. A file of the user's own that has the
/// name of an entry stays as it is.
pub fn set(data: &Path, config: &Path, entries: &[Entry]) -> io::Result<()> {
    let mut result = Ok(());
    for folder in folders(data, config) {
        let Ok(files) = std::fs::read_dir(&folder) else {
            continue;
        };
        for file in files.flatten().map(|file| file.path()) {
            if is_ours(&file) && !entries.iter().any(|entry| entry.path == file) {
                result = result.and(std::fs::remove_file(&file));
            }
        }
    }
    for entry in entries {
        result = result.and(write(entry));
    }
    result
}

fn write(entry: &Entry) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if entry.path.exists() {
        if !is_ours(&entry.path) {
            return Ok(());
        }
        if std::fs::read_to_string(&entry.path).is_ok_and(|now| now == entry.text) {
            return Ok(());
        }
    }
    if let Some(folder) = entry.path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(&entry.path, &entry.text)?;
    let mode = if entry.executable { 0o755 } else { 0o644 };
    std::fs::set_permissions(&entry.path, std::fs::Permissions::from_mode(mode))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dodavo-shell-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn each_installed_file_manager_gets_its_entry() {
        let (data, config) = (Path::new("/d"), Path::new("/c"));
        let exe = Path::new("/home/ana/.local/bin/dodavo");
        let all = entries(data, config, exe, "Send with Dodavo", |_| true);
        let paths: Vec<_> = all
            .iter()
            .map(|entry| entry.path.to_str().unwrap())
            .collect();
        assert_eq!(
            paths,
            [
                "/d/nautilus/scripts/Send with Dodavo",
                "/c/caja/scripts/Send with Dodavo",
                "/d/nemo/actions/com.hrvojekatic.dodavo.nemo_action",
                "/d/Thunar/sendto/com.hrvojekatic.dodavo.desktop",
                "/d/kio/servicemenus/com.hrvojekatic.dodavo.desktop",
                "/d/file-manager/actions/com.hrvojekatic.dodavo.desktop",
            ]
        );
        // Each says that it is Dodavo's, in a line of its own, near its top.
        for entry in &all {
            assert!(
                entry.text.lines().take(4).any(|line| line == MARK),
                "{:?}",
                entry.path
            );
            assert!(entry.text.contains("--send"), "{:?}", entry.path);
        }
        let only = entries(data, config, exe, "Send with Dodavo", |program| {
            program == "caja"
        });
        assert_eq!(only.len(), 1);
        assert!(entries(data, config, exe, "x", |_| false).is_empty());
        // A name is one name in its folder.
        let slashed = entries(data, config, exe, "a/b", |program| program == "nautilus");
        assert_eq!(slashed[0].path, Path::new("/d/nautilus/scripts/a b"));
    }

    #[test]
    fn a_path_is_quoted_as_each_place_takes_it() {
        let exe = Path::new("/home/it's ana/bin/dodavo");
        let all = entries(Path::new("/d"), Path::new("/c"), exe, "t", |_| true);
        let script = &all[0].text;
        assert!(
            script.contains("exec '/home/it'\\''s ana/bin/dodavo' --send \"$@\""),
            "{script}"
        );
        // Nemo splits at spaces: no entry rather than a wrong one.
        assert!(
            !all.iter()
                .any(|entry| entry.path.extension().is_some_and(|e| e == "nemo_action"))
        );
        let thunar = all
            .iter()
            .find(|entry| entry.path.starts_with("/d/Thunar"))
            .unwrap();
        assert!(
            thunar
                .text
                .contains("Exec=\"/home/it's ana/bin/dodavo\" --send %F"),
            "{}",
            thunar.text
        );
        assert!(
            entries(
                Path::new("/d"),
                Path::new("/c"),
                Path::new("/a\nb"),
                "t",
                |_| true
            )
            .is_empty()
        );
    }

    #[test]
    fn the_script_passes_the_selection_on() {
        let dir = temp("script");
        // A program that writes down what it was started with.
        let exe = dir.join("fake dodavo");
        let seen = dir.join("seen");
        std::fs::write(
            &exe,
            format!(
                "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\"; done > {}\n",
                shell_quoted(seen.to_str().unwrap())
            ),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let all = entries(&dir.join("d"), &dir.join("c"), &exe, "Send", |program| {
            program == "nautilus"
        });
        set(&dir.join("d"), &dir.join("c"), &all).unwrap();
        let script = &all[0].path;
        assert_eq!(
            script.metadata().unwrap().permissions().mode() & 0o777,
            0o755
        );

        let run = |paths: Option<&str>, arguments: &[&str]| {
            let mut command = std::process::Command::new(script);
            command
                .args(arguments)
                .env_remove("CAJA_SCRIPT_SELECTED_FILE_PATHS");
            match paths {
                Some(paths) => command.env("NAUTILUS_SCRIPT_SELECTED_FILE_PATHS", paths),
                None => command.env_remove("NAUTILUS_SCRIPT_SELECTED_FILE_PATHS"),
            };
            assert!(command.status().unwrap().success());
            std::fs::read_to_string(&seen).unwrap()
        };
        // The paths of the file manager, one a line, with spaces and stars.
        assert_eq!(
            run(Some("/a/one file.txt\n/a/*.jpg\n"), &["one file.txt"]),
            "--send\n/a/one file.txt\n/a/*.jpg\n"
        );
        // Without them, what it was started with.
        assert_eq!(run(None, &["x y", "z"]), "--send\nx y\nz\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_dodavos_own_files_are_replaced_and_removed() {
        let dir = temp("set");
        let (data, config) = (dir.join("d"), dir.join("c"));
        let exe = Path::new("/bin/dodavo");
        let scripts = data.join("nautilus/scripts");
        std::fs::create_dir_all(&scripts).unwrap();
        std::fs::write(scripts.join("My script"), "#!/bin/sh\n").unwrap();
        // The user's own file under the name that the entry would have.
        std::fs::create_dir_all(config.join("caja/scripts")).unwrap();
        std::fs::write(config.join("caja/scripts/Send"), "mine").unwrap();

        let english = entries(&data, &config, exe, "Send", |p| {
            p == "nautilus" || p == "caja"
        });
        set(&data, &config, &english).unwrap();
        assert!(is_ours(&scripts.join("Send")));
        assert_eq!(
            std::fs::read_to_string(config.join("caja/scripts/Send")).unwrap(),
            "mine"
        );

        // Another language: the entry has another name, and the old one goes.
        let croatian = entries(&data, &config, exe, "Slanje", |p| p == "nautilus");
        set(&data, &config, &croatian).unwrap();
        assert!(!scripts.join("Send").exists());
        assert!(is_ours(&scripts.join("Slanje")));

        // Turned off: ours go, the user's stay.
        set(&data, &config, &[]).unwrap();
        assert!(!scripts.join("Slanje").exists());
        assert!(scripts.join("My script").exists());
        assert!(config.join("caja/scripts/Send").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
