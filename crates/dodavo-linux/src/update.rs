//! Updates: the Update Available window, as on Windows (`src/ui/update.rs`),
//! and what comes after the download, which only Linux needs.
//!
//! The library checks for a new version, downloads it and checks the file
//! against the signed manifest. On Linux that file is the source of the new
//! version, with its install script (`linux/install.sh`): Dodavo unpacks
//! it and runs the script with `--update`, which builds the program on this
//! computer and puts it in the place of the one that runs. A program that
//! runs keeps the file it started from, so nothing changes until Dodavo is
//! started again, which the window offers once the new version is in place.
//!
//! Only a copy that the install script put in place can do that: one that
//! was only built says where the new version is.

use std::{
    cell::{Cell, RefCell},
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use adw::prelude::*;
use dodavo_core::i18n::{linux_tr, tr};
use gtk::glib;
use serde_json::Value;

use crate::{
    app::{self, Tell},
    ask::{self, Kind},
    bridge::{self, Notice},
    keys::Keys,
    speech,
    text::name,
};

/// The name of the installed program, and of the script beside it that
/// tells an installed copy from one that was only built (see
/// `linux/install.sh`).
const PROGRAM: &str = "dodavo";
const UNINSTALLER: &str = "dodavo-uninstall";
/// The exit code of the install script after a build that failed, which
/// leaves a log of what the build said.
const BUILD_FAILED: i32 = 4;
/// How long the window says that Dodavo restarts before it does.
const RESTART_AFTER: Duration = Duration::from_secs(4);

/// The copy of the program that runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copy {
    /// The file it was started from, as it was named then: once an update
    /// has replaced it, the system no longer says.
    pub exe: PathBuf,
    /// Where the install script put it (`<prefix>/bin/dodavo`), if it did.
    pub prefix: Option<PathBuf>,
}

impl Copy {
    /// The copy that this process is.
    pub fn current() -> Option<Copy> {
        let exe = std::env::current_exe().ok()?;
        let prefix = installed_prefix(&exe, |path| path.is_file());
        Some(Copy { exe, prefix })
    }
}

/// The prefix that `exe` is installed under, when the install script put it
/// there: it is named `dodavo`, in a folder `bin`, with the uninstaller
/// beside it.
fn installed_prefix(exe: &Path, is_file: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let bin = exe.parent()?;
    let installed =
        exe.file_name()? == PROGRAM && bin.file_name()? == "bin" && is_file(&bin.join(UNINSTALLER));
    installed.then(|| bin.parent().map(Path::to_path_buf))?
}

/// The arguments of the install script for an update of the copy under
/// `prefix`. The script installs under the user's `~/.local` by itself, and
/// follows the user's folders there, so only another prefix is named.
fn script_arguments(
    script: &Path,
    prefix: &Path,
    home: Option<&Path>,
    language: &str,
    report: &Path,
    log: &Path,
) -> Vec<OsString> {
    let mut arguments: Vec<OsString> = vec![
        script.into(),
        "--update".into(),
        "--lang".into(),
        language.into(),
        "--report".into(),
        report.into(),
        "--log".into(),
        log.into(),
    ];
    if home.map(|home| home.join(".local")).as_deref() != Some(prefix) {
        arguments.push("--prefix".into());
        arguments.push(prefix.into());
    }
    arguments
}

/// The install script in the unpacked source: at its top, or in the one
/// folder that the archive holds.
fn find_script(source: &Path) -> Option<PathBuf> {
    let at = |dir: &Path| {
        let script = dir.join("linux").join("install.sh");
        script.is_file().then_some(script)
    };
    at(source).or_else(|| {
        let mut folders = std::fs::read_dir(source)
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir());
        let only = folders.next()?;
        folders.next().is_none().then(|| at(&only))?
    })
}

/// Why an update was not installed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Failure {
    text: String,
    /// What the build said, when it got that far.
    log: Option<PathBuf>,
}

impl Failure {
    fn new(text: String) -> Failure {
        Failure { text, log: None }
    }
}

/// A build that runs, as the window sees it.
#[derive(Clone, Default)]
struct Running {
    cancelled: Arc<AtomicBool>,
    /// The process that works now, which leads a group of its own.
    process: Arc<Mutex<Option<u32>>>,
}

impl Running {
    /// Stops the build: the script, and what it started.
    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        let process = *self.process.lock().unwrap_or_else(|e| e.into_inner());
        // The whole group: the script's compiler would go on otherwise.
        if let Some(group) = process
            .and_then(|process| i32::try_from(process).ok())
            .and_then(rustix::process::Pid::from_raw)
        {
            let _ = rustix::process::kill_process_group(group, rustix::process::Signal::TERM);
        }
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// Runs `command` to its end, as the process that a cancel stops. The
    /// error says why it could not be started.
    fn run(&self, command: &mut Command) -> std::io::Result<std::process::Output> {
        use std::os::unix::process::CommandExt;
        let child = command
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        *self.process.lock().unwrap_or_else(|e| e.into_inner()) = Some(child.id());
        // A cancel that came just before the process was noted.
        if self.is_cancelled() {
            self.cancel();
        }
        let output = child.wait_with_output();
        *self.process.lock().unwrap_or_else(|e| e.into_inner()) = None;
        output
    }
}

/// The last line that a tool wrote as its error, for the user to read.
fn last_line(output: &[u8]) -> String {
    String::from_utf8_lossy(output)
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .to_string()
}

/// Unpacks `archive` and has its install script build and install the new
/// version, on a thread of its own. Everything it writes is in `work`,
/// which is gone when it ends, except the log of a build that failed.
fn install(
    archive: &Path,
    work: &Path,
    prefix: &Path,
    language: &str,
    running: &Running,
) -> Result<(), Failure> {
    let source = work.join("src");
    let report = work.join("report.txt");
    let log = work
        .parent()
        .map_or_else(|| work.join("build.log"), |dir| dir.join("build.log"));
    let _ = std::fs::remove_dir_all(work);
    let _ = std::fs::remove_file(&log);
    std::fs::create_dir_all(&source).map_err(|error| {
        Failure::new(linux_tr!(
            update_err_unpack,
            detail = dodavo_core::update::Error::io(&error).text()
        ))
    })?;

    let unpacked = running.run(
        Command::new("tar")
            .arg("-xzf")
            .arg(archive)
            .arg("-C")
            .arg(&source),
    );
    let detail = match &unpacked {
        Ok(output) if output.status.success() => None,
        Ok(output) => Some(last_line(&output.stderr)),
        Err(error) => Some(error.to_string()),
    };
    if let Some(detail) = detail {
        return Err(Failure::new(linux_tr!(update_err_unpack, detail = detail)));
    }
    let Some(script) = find_script(&source) else {
        return Err(Failure::new(linux_tr!(
            update_err_unpack,
            detail = "linux/install.sh"
        )));
    };

    let arguments = script_arguments(
        &script,
        prefix,
        std::env::home_dir().as_deref(),
        language,
        &report,
        &log,
    );
    // The build leaves the computer to what the user does meanwhile, where
    // the system has the tool for that.
    let mut gentle = Command::new("nice");
    gentle.args(["-n", "10", "sh"]);
    let mut plain = Command::new("sh");
    let mut output = Err(std::io::ErrorKind::NotFound.into());
    for command in [&mut gentle, &mut plain] {
        command
            .args(&arguments)
            .env("CARGO_TARGET_DIR", work.join("target"));
        output = running.run(command);
        if !matches!(&output, Err(error) if error.kind() == std::io::ErrorKind::NotFound) {
            break;
        }
    }
    match output {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => {
            let code = output.status.code().unwrap_or(-1);
            // The script says why, in the user's language.
            let reason = std::fs::read_to_string(&report)
                .ok()
                .map(|text| text.trim().to_string())
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| linux_tr!(update_err_no_reason, code = code));
            Err(Failure {
                text: reason,
                log: (code == BUILD_FAILED && log.is_file()).then_some(log),
            })
        }
        Err(error) => Err(Failure::new(linux_tr!(
            update_err_script,
            detail = error.to_string()
        ))),
    }
}

/// Deletes what an update that did not end left in the folder of the
/// updates: its build takes a lot of room.
pub fn clear_leftovers() {
    std::thread::spawn(|| {
        if let Ok(dir) = dodavo_core::update::update_dir() {
            let _ = std::fs::remove_dir_all(dir.join(WORK));
        }
    });
}

/// The folder of a build, in the folder that the update was downloaded to.
const WORK: &str = "build";

/// Where the window is with its update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// It offers the update.
    Offered,
    Downloading,
    Building,
    /// The new version is in place, and runs after a restart.
    Installed,
}

struct Inner {
    window: adw::Window,
    version: String,
    stage: Cell<Stage>,
    status: gtk::Label,
    bar: gtk::ProgressBar,
    /// Moves the bar while nothing says how far the work is.
    pulse: RefCell<Option<glib::SourceId>>,
    /// Install Update, or Restart Dodavo once it is installed; Open Website
    /// in a copy that cannot update itself.
    install: gtk::Button,
    later: gtk::Button,
    cancel: gtk::Button,
    show_log: gtk::Button,
    log: RefCell<Option<PathBuf>>,
    running: RefCell<Option<Running>>,
    /// The last text of the status that was said aloud.
    said: RefCell<String>,
    /// The window closes whatever it is doing.
    closing: Cell<bool>,
}

/// The Update Available window.
#[derive(Clone)]
pub struct Update(Rc<Inner>);

impl Update {
    /// The window for `version`, with `headline` and the release `notes`.
    /// `installed` is for a version that is in place already and waits for
    /// a restart.
    pub fn new(
        application: &adw::Application,
        headline: &str,
        version: &str,
        notes: &str,
        installed: bool,
    ) -> Update {
        let window = adw::Window::builder()
            .application(application)
            .title(linux_tr!(update_title))
            .default_width(560)
            .default_height(520)
            .build();
        let mut keys = Keys::default();

        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .margin_top(6)
            .margin_bottom(18)
            .margin_start(18)
            .margin_end(18)
            .build();
        let heading = wrapped(headline);
        heading.add_css_class("title-4");
        content.append(&heading);

        let notes_view = gtk::TextView::builder()
            .editable(false)
            .cursor_visible(true)
            .wrap_mode(gtk::WrapMode::WordChar)
            .top_margin(8)
            .bottom_margin(8)
            .left_margin(8)
            .right_margin(8)
            .build();
        notes_view.buffer().set_text(notes);
        let buffer = notes_view.buffer();
        buffer.place_cursor(&buffer.start_iter());
        let notes_label = gtk::Label::builder()
            .label(keys.label(linux_tr!(release_notes_label)))
            .use_underline(true)
            .xalign(0.0)
            .build();
        speech::labelled(&notes_label, &notes_view);
        let scroller = gtk::ScrolledWindow::builder()
            .child(&notes_view)
            .vexpand(true)
            .has_frame(true)
            .focusable(false)
            .min_content_height(160)
            .build();
        content.append(&notes_label);
        content.append(&scroller);

        let status = wrapped("");
        status.set_visible(false);
        content.append(&status);
        let bar = gtk::ProgressBar::builder()
            .margin_top(4)
            .margin_bottom(4)
            .visible(false)
            .build();
        speech::named(&bar, &name(tr!(progress_bar)));
        content.append(&bar);

        let button = ask::button;
        let show_log = button(&mut keys, linux_tr!(show_build_log));
        show_log.set_visible(false);
        let cancel = button(&mut keys, linux_tr!(cancel_update));
        cancel.set_visible(false);
        let later = button(&mut keys, linux_tr!(remind_later));
        let install = button(&mut keys, linux_tr!(install_update));
        install.add_css_class("suggested-action");
        let buttons = gtk::Box::builder().spacing(8).margin_top(6).build();
        buttons.append(&show_log);
        let end = gtk::Box::builder()
            .spacing(8)
            .hexpand(true)
            .halign(gtk::Align::End)
            .build();
        end.append(&cancel);
        end.append(&later);
        end.append(&install);
        buttons.append(&end);
        content.append(&buttons);

        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&content));
        window.set_content(Some(&view));
        window.set_default_widget(Some(&install));
        ask::focus(&window, &install);

        let this = Update(Rc::new(Inner {
            window,
            version: version.to_string(),
            stage: Cell::new(Stage::Offered),
            status,
            bar,
            pulse: RefCell::new(None),
            install: install.clone(),
            later: later.clone(),
            cancel: cancel.clone(),
            show_log: show_log.clone(),
            log: RefCell::new(None),
            running: RefCell::new(None),
            said: RefCell::new(String::new()),
            closing: Cell::new(false),
        }));
        if installed {
            this.show_installed();
        } else if !can_install() {
            this.0.status.set_label(linux_tr!(update_not_self));
            this.0.status.set_visible(true);
            this.0
                .install
                .set_label(&Keys::default().label(linux_tr!(open_website)));
        }

        let that = this.clone();
        install.connect_clicked(move |_| that.install_clicked());
        let that = this.clone();
        later.connect_clicked(move |_| {
            bridge::call("remind_later", Value::Null);
            that.0.window.close();
        });
        let that = this.clone();
        cancel.connect_clicked(move |_| that.cancel_clicked(false));
        let that = this.clone();
        show_log.connect_clicked(move |_| {
            if let Some(log) = that.0.log.borrow().clone() {
                ask::open(Some(that.0.window.upcast_ref()), &log, true);
            }
        });

        let shortcuts = gtk::ShortcutController::new();
        let that = this.clone();
        shortcuts.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string("Escape"),
            Some(gtk::CallbackAction::new(move |_, _| {
                that.0.window.close();
                glib::Propagation::Stop
            })),
        ));
        this.0.window.add_controller(shortcuts);

        let that = this.clone();
        this.0.window.connect_close_request(move |_| {
            if that.0.closing.get() {
                return that.closed();
            }
            match that.0.stage.get() {
                Stage::Offered | Stage::Installed => that.closed(),
                Stage::Downloading => {
                    bridge::call("cancel_update", Value::Null);
                    that.closed()
                }
                // Minutes of work: not lost to a key that was pressed by
                // mistake.
                Stage::Building => {
                    that.cancel_clicked(true);
                    glib::Propagation::Stop
                }
            }
        });
        // What the window offers is said once the user is in it: a screen
        // reader reads only its title and the button with the focus.
        let that = this.clone();
        let said = Cell::new(false);
        let headline = headline.to_string();
        this.0.window.connect_is_active_notify(move |window| {
            if window.is_active() && !said.replace(true) {
                let that = that.clone();
                let headline = headline.clone();
                glib::timeout_add_local_once(Duration::from_millis(600), move || {
                    if that.0.window.is_active() {
                        let status = that.0.status.label();
                        speech::say(&that.0.window, format!("{headline} {status}").trim());
                    }
                });
            }
        });
        this
    }

    pub fn window(&self) -> &adw::Window {
        &self.0.window
    }

    /// The version that the window is about.
    pub fn version(&self) -> &str {
        &self.0.version
    }

    fn closed(&self) -> glib::Propagation {
        self.stop_pulse();
        bridge::call("update_closed", Value::Null);
        app::app().update_window_closed();
        glib::Propagation::Proceed
    }

    fn install_clicked(&self) {
        match self.0.stage.get() {
            Stage::Offered if !can_install() => {
                let website = app::app().started.borrow().website.clone();
                ask::open_url(Some(self.0.window.upcast_ref()), &website);
            }
            Stage::Offered => {
                self.0.stage.set(Stage::Downloading);
                self.0.log.replace(None);
                self.0.show_log.set_visible(false);
                self.0.cancel.set_visible(true);
                ask::focus(&self.0.window, &self.0.cancel);
                self.0.install.set_visible(false);
                self.0.later.set_visible(false);
                self.0.bar.set_fraction(0.0);
                self.0.bar.set_visible(true);
                self.set_status("", false);
                bridge::call("download_update", Value::Null);
            }
            Stage::Installed => app::app().restart(),
            Stage::Downloading | Stage::Building => {}
        }
    }

    /// Shows `text` as what the window is doing, and says it when `aloud`
    /// and the user is in the window.
    fn set_status(&self, text: &str, aloud: bool) {
        self.0.status.set_label(text);
        self.0.status.set_visible(!text.is_empty());
        if aloud && self.0.window.is_active() && *self.0.said.borrow() != text {
            self.0.said.replace(text.to_string());
            speech::say(&self.0.window, &text.replace('\n', " "));
        }
    }

    fn start_pulse(&self) {
        if self.0.pulse.borrow().is_some() {
            return;
        }
        let bar = self.0.bar.clone();
        let source = glib::timeout_add_local(Duration::from_millis(150), move || {
            bar.pulse();
            glib::ControlFlow::Continue
        });
        self.0.pulse.replace(Some(source));
    }

    fn stop_pulse(&self) {
        if let Some(source) = self.0.pulse.take() {
            source.remove();
        }
    }

    /// The download as the library tells of it. The numbers of a download
    /// change all the time and are said once; each other step is said.
    pub fn progress(&self, text: &str, fraction: Option<f64>) {
        if self.0.stage.get() != Stage::Downloading {
            return;
        }
        match fraction {
            Some(fraction) => {
                self.stop_pulse();
                self.0.bar.set_fraction(fraction.clamp(0.0, 1.0));
                let first = self.0.said.borrow().is_empty();
                self.set_status(text, first);
            }
            None => {
                self.start_pulse();
                self.set_status(text, true);
            }
        }
    }

    /// The download is here and is what the manifest says: builds it.
    pub fn ready(&self, archive: PathBuf) {
        if self.0.stage.get() != Stage::Downloading {
            return;
        }
        let app = app::app();
        let Some(prefix) = app.copy.as_ref().and_then(|copy| copy.prefix.clone()) else {
            self.fail(linux_tr!(update_not_self), None);
            return;
        };
        self.0.stage.set(Stage::Building);
        self.start_pulse();
        self.set_status(linux_tr!(update_building), true);
        bridge::log("info", "update: building the new version");

        let running = Running::default();
        self.0.running.replace(Some(running.clone()));
        let language = app.started.borrow().language.clone();
        let (done, result) = async_channel::bounded(1);
        std::thread::Builder::new()
            .name("update".into())
            .spawn(move || {
                let work = archive
                    .parent()
                    .map_or_else(|| PathBuf::from(WORK), |dir| dir.join(WORK));
                let result = install(&archive, &work, &prefix, &language, &running);
                let _ = std::fs::remove_dir_all(&work);
                if result.is_ok() || running.is_cancelled() {
                    let _ = std::fs::remove_file(&archive);
                }
                let _ = done.send_blocking((result, running.is_cancelled()));
            })
            .ok();
        let that = self.clone();
        glib::spawn_future_local(async move {
            let Ok((result, cancelled)) = result.recv().await else {
                that.fail(&linux_tr!(update_err_script, detail = "thread"), None);
                return;
            };
            that.0.running.replace(None);
            if that.0.stage.get() != Stage::Building {
                return;
            }
            match result {
                _ if cancelled => {
                    bridge::log("info", "update: the build was cancelled");
                    that.back_to_offer(linux_tr!(cancelled_text));
                }
                Ok(()) => {
                    bridge::log("info", "update: the new version is in place");
                    that.installed();
                }
                Err(failure) => {
                    bridge::log("error", "update: the install script failed");
                    that.fail(&failure.text, failure.log);
                }
            }
        });
    }

    /// The new version is in place: a restart starts it.
    fn installed(&self) {
        let app = app::app();
        app.update_installed(&self.0.version);
        if app.restart_disturbs_nothing() {
            self.restart_by_itself();
            return;
        }
        self.show_installed();
        ask::focus(&self.0.window, &self.0.install);
        let text = linux_tr!(update_installed, version = self.0.version);
        if self.0.window.is_active() {
            speech::say(&self.0.window, &text);
        } else {
            app.notify(
                &Notice {
                    title: linux_tr!(update_installed_title).to_string(),
                    text,
                },
                Tell::Update,
            );
        }
    }

    /// The new version starts by itself, since nothing is open that a
    /// restart would take from the user. It waits a moment, in which a
    /// screen reader says what happens, and asks instead if something was
    /// opened in that moment.
    fn restart_by_itself(&self) {
        self.stop_pulse();
        self.0.stage.set(Stage::Installed);
        self.0.bar.set_visible(false);
        self.0.cancel.set_visible(false);
        self.0.show_log.set_visible(false);
        let text = linux_tr!(update_restarting, version = self.0.version);
        self.0.status.set_label(&text);
        self.0.status.set_visible(true);
        if self.0.window.is_active() {
            speech::say(&self.0.window, &text);
        }
        let this = self.clone();
        glib::timeout_add_local_once(RESTART_AFTER, move || {
            let app = app::app();
            if app.restart_disturbs_nothing() {
                app.restart_after_update();
            } else {
                this.show_installed();
                ask::focus(&this.0.window, &this.0.install);
            }
        });
    }

    fn show_installed(&self) {
        self.stop_pulse();
        self.0.stage.set(Stage::Installed);
        self.0.bar.set_visible(false);
        self.0.cancel.set_visible(false);
        self.0.show_log.set_visible(false);
        let mut keys = Keys::default();
        self.0
            .install
            .set_label(&keys.label(linux_tr!(restart_dodavo)));
        self.0.later.set_label(&keys.label(linux_tr!(reopen_later)));
        self.0.install.set_visible(true);
        self.0.later.set_visible(true);
        self.0
            .status
            .set_label(&linux_tr!(update_installed, version = self.0.version));
        self.0.status.set_visible(true);
    }

    /// Back to the offer, with `text` as what became of the try.
    fn back_to_offer(&self, text: &str) {
        self.stop_pulse();
        self.0.stage.set(Stage::Offered);
        self.0.bar.set_visible(false);
        self.0.install.set_visible(true);
        self.0.later.set_visible(true);
        ask::focus(&self.0.window, &self.0.install);
        self.0.cancel.set_visible(false);
        self.0.cancel.set_sensitive(true);
        self.0.said.replace(String::new());
        self.set_status(text, true);
        if self.0.closing.get() {
            self.0.window.close();
        }
    }

    /// The update was not installed, for the reason `error`.
    pub fn fail(&self, error: &str, log: Option<PathBuf>) {
        if !matches!(self.0.stage.get(), Stage::Downloading | Stage::Building) {
            return;
        }
        self.0.show_log.set_visible(log.is_some());
        self.0.log.replace(log);
        self.back_to_offer(&linux_tr!(update_failed, error = error));
        // Minutes may have passed since the user was here.
        if !self.0.window.is_active() {
            app::app().notify(
                &Notice {
                    title: linux_tr!(update_title).to_string(),
                    text: linux_tr!(update_failed, error = error).replace("\n\n", " "),
                },
                Tell::Update,
            );
        }
    }

    /// Cancel Update, or the window is closing (`close`): a download ends
    /// at once, and a build after a question.
    fn cancel_clicked(&self, close: bool) {
        match self.0.stage.get() {
            Stage::Downloading => {
                bridge::call("cancel_update", Value::Null);
                self.back_to_offer(linux_tr!(cancelled_text));
            }
            Stage::Building => {
                let that = self.clone();
                ask::choose(
                    Some(self.0.window.upcast_ref()),
                    linux_tr!(update_cancel_confirm),
                    &[
                        ("continue", linux_tr!(update_continue), Kind::Plain),
                        ("cancel", linux_tr!(cancel_update), Kind::Destructive),
                    ],
                    move |answer| {
                        if answer != "cancel" || that.0.stage.get() != Stage::Building {
                            return;
                        }
                        that.0.closing.set(close);
                        that.0.cancel.set_sensitive(false);
                        let running = that.0.running.borrow().clone();
                        match running {
                            // Its thread says when everything has stopped.
                            Some(running) => running.cancel(),
                            None => that.back_to_offer(linux_tr!(cancelled_text)),
                        }
                    },
                );
            }
            Stage::Offered | Stage::Installed => {}
        }
    }

    /// The program ends: a build that runs ends with it.
    pub fn stop(&self) {
        if let Some(running) = self.0.running.take() {
            running.cancel();
        }
    }
}

/// Whether this copy can put a new version in its own place.
fn can_install() -> bool {
    app::app()
        .copy
        .as_ref()
        .is_some_and(|copy| copy.prefix.is_some())
}

fn wrapped(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_installed_copy_has_the_uninstaller_beside_it() {
        let there = |path: &Path| path == Path::new("/home/ana/.local/bin/dodavo-uninstall");
        assert_eq!(
            installed_prefix(Path::new("/home/ana/.local/bin/dodavo"), there),
            Some(PathBuf::from("/home/ana/.local"))
        );
        // A copy that was only built, or one under another name.
        assert_eq!(
            installed_prefix(Path::new("/src/target/release/dodavo-linux"), |_| true),
            None
        );
        assert_eq!(
            installed_prefix(Path::new("/opt/x/bin/dodavo"), there),
            None
        );
        assert_eq!(
            installed_prefix(Path::new("/opt/x/sbin/dodavo"), |_| true),
            None
        );
    }

    #[test]
    fn the_script_is_told_where_the_copy_is_only_outside_the_home_folder() {
        let arguments = |prefix: &str| {
            script_arguments(
                Path::new("/w/src/linux/install.sh"),
                Path::new(prefix),
                Some(Path::new("/home/ana")),
                "sr-Latn",
                Path::new("/w/report.txt"),
                Path::new("/u/build.log"),
            )
            .into_iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ")
        };
        let usual = "/w/src/linux/install.sh --update --lang sr-Latn \
            --report /w/report.txt --log /u/build.log";
        assert_eq!(arguments("/home/ana/.local"), usual);
        assert_eq!(
            arguments("/opt/dodavo"),
            format!("{usual} --prefix /opt/dodavo")
        );
    }

    #[test]
    fn the_script_is_found_in_the_folder_of_the_archive() {
        let dir = std::env::temp_dir().join(format!("dodavo-update-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(find_script(&dir), None);
        let inside = dir.join("Dodavo-9.9.9").join("linux");
        std::fs::create_dir_all(&inside).unwrap();
        assert_eq!(find_script(&dir), None);
        std::fs::write(inside.join("install.sh"), "").unwrap();
        assert_eq!(find_script(&dir), Some(inside.join("install.sh")));
        // Two folders: which one is the source is not for this to guess.
        std::fs::create_dir_all(dir.join("other")).unwrap();
        assert_eq!(find_script(&dir), None);
        let top = dir.join("linux");
        std::fs::create_dir_all(&top).unwrap();
        std::fs::write(top.join("install.sh"), "").unwrap();
        assert_eq!(find_script(&dir), Some(top.join("install.sh")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_last_line_of_an_error_is_what_the_user_reads() {
        assert_eq!(
            last_line(b"tar: a\ntar: Error is not recoverable\n\n"),
            "tar: Error is not recoverable"
        );
        assert_eq!(last_line(b""), "");
    }
}
