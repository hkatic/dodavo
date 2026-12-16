//! The program as GNOME sees it: one application per profile, its actions,
//! and where what the library tells goes.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    ffi::OsString,
    path::PathBuf,
    process::ExitCode,
    rc::Rc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use dodavo_core::i18n::{linux_tr, tr, trn};
use gtk::{gio, glib};
use serde_json::{Value, json};

use crate::{
    ask::{self, Kind},
    bridge::{self, Message, Notice, Row, Started},
    chat::Chat,
    help,
    incoming::Incoming,
    look::{self, Look, Theme},
    main_window::MainWindow,
    notify,
    prefs::Prefs,
    progress::Progress,
    send_to::SendTo,
    shell, speech,
    tray::{self, Tray},
    update::{self, Copy, Update},
};

pub use crate::notify::Tell;

/// The name that the desktop knows the program by: its desktop file, its
/// icon and its notifications carry it.
pub const APP_ID: &str = "com.hrvojekatic.dodavo";

/// What the command line asks for.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Arguments {
    pub profile: Option<String>,
    /// Start without showing the window (a start at login).
    pub minimized: bool,
    /// The start after an update.
    pub updated: bool,
    /// Items to send, when `--send` is there: everything after it is a path.
    pub send: Option<Vec<PathBuf>>,
}

impl Arguments {
    /// Reads the arguments after the program's name.
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Arguments {
        let mut out = Arguments::default();
        let mut arguments = arguments.into_iter();
        while let Some(argument) = arguments.next() {
            match argument.to_str() {
                Some("--profile") => {
                    out.profile = arguments
                        .next()
                        .and_then(|name| name.into_string().ok())
                        .filter(|name| !name.is_empty());
                }
                Some("--minimized") => out.minimized = true,
                Some("--updated") => out.updated = true,
                Some("--send") => {
                    out.send = Some(arguments.by_ref().map(PathBuf::from).collect());
                }
                _ => {}
            }
        }
        out
    }
}

/// The application's name on the session bus: one for each profile, so that
/// two profiles run side by side and each is started only once.
pub fn application_id(profile: Option<&str>) -> String {
    match profile {
        None => APP_ID.to_string(),
        Some(profile) => {
            let name: String = profile
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            format!("{APP_ID}.profile_{name}")
        }
    }
}

/// The state of the user interface. The state of the program is the
/// library's.
pub struct App {
    pub gtk: adw::Application,
    pub profile: Option<String>,
    pub started: RefCell<Started>,
    /// The Contact ID that holds now (Change My Contact ID replaces it).
    pub my_id: RefCell<String>,
    pub main: RefCell<Option<MainWindow>>,
    /// Each transfer as it was last shown.
    pub rows: RefCell<BTreeMap<u64, Row>>,
    pub status: RefCell<String>,
    /// The window of each transfer that has one.
    pub progress: RefCell<BTreeMap<u64, Progress>>,
    /// The chat windows that are open, by the Contact ID in lower case.
    pub chats: RefCell<BTreeMap<String, Chat>>,
    /// The Incoming Transfer windows that wait for an answer.
    pub offers: RefCell<Vec<Incoming>>,
    /// Preferences, while they are open.
    pub prefs: RefCell<Option<Prefs>>,
    /// What only this app keeps: light or dark.
    pub look: RefCell<Look>,
    /// Whether closing the main window leaves the program running.
    pub keep_running: Cell<bool>,
    /// Whether a progress window closes when its transfer ends.
    pub close_when_ended: Cell<bool>,
    /// The transfer whose change was just said aloud: its notice, which
    /// follows, says the same.
    said_for: Cell<Option<u64>>,
    /// The transfer whose notice, which follows, goes out as a notification
    /// also while the user is in one of the windows: it offers to open what
    /// was received, which no window does.
    notify_for: Cell<Option<u64>>,
    /// Until when a transfer that starts is one that the user just started
    /// here, whose window comes to the front.
    expected: Cell<Option<Instant>>,
    /// Keeps the computer awake while data moves.
    awake: Cell<Option<u32>>,
    /// Keeps the application alive while it has no window.
    hold: RefCell<Option<gio::ApplicationHoldGuard>>,
    /// Whether the desktop finds the icon of the program by its name: it
    /// is installed. A copy that was only built shows a drawing of its own.
    icon_installed: Cell<bool>,
    /// The icon on the panel, while Dodavo keeps running in the background.
    tray: RefCell<Option<Tray>>,
    /// Where the icon says what the user chose at it.
    tray_actions: async_channel::Sender<tray::Action>,
    /// Set for a second after the icon was told what runs: it is told at
    /// most that often.
    tray_told: Cell<bool>,
    /// The copy of the program that runs, as it was at the start.
    pub copy: Option<Copy>,
    /// The Update Available window, while it is open.
    update: RefCell<Option<Update>>,
    /// The Send with Dodavo window, while it is open.
    send_to: RefCell<Option<SendTo>>,
    /// The version that an update put in place, which runs after a restart.
    update_installed: RefCell<Option<String>>,
    /// The start that follows shows no window, as none shows now.
    restart_hidden: Cell<bool>,
    /// The program ends to start again, as the new version.
    restart: Cell<bool>,
}

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

/// The application, on the main thread, once it has started.
pub fn app() -> Rc<App> {
    APP.with(|app| app.borrow().clone())
        .expect("the application has started")
}

pub fn run() -> ExitCode {
    let arguments = Arguments::parse(std::env::args_os().skip(1));
    glib::set_prgname(Some("dodavo"));
    let gtk = adw::Application::builder()
        .application_id(application_id(arguments.profile.as_deref()))
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();
    let profile = arguments.profile.clone();
    gtk.connect_startup(move |gtk| start(gtk, profile.clone()));
    gtk.connect_command_line(|gtk, command_line| {
        let mut arguments = Arguments::parse(command_line.arguments().into_iter().skip(1));
        // A path is meant from the folder that the start came from, which
        // is not the folder of the copy that runs and takes it over.
        if let (Some(paths), Some(folder)) = (&mut arguments.send, command_line.cwd()) {
            for path in paths {
                *path = folder.join(&*path);
            }
        }
        let first = !FIRST_SEEN.replace(true);
        command(gtk, &arguments, first);
        glib::ExitCode::SUCCESS
    });
    let code = gtk.run();
    if let Some(app) = APP.with(|app| app.borrow().clone())
        && app.restart.get()
    {
        return app.start_again();
    }
    if code == glib::ExitCode::SUCCESS {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

thread_local! {
    static FIRST_SEEN: Cell<bool> = const { Cell::new(false) };
}

/// The first start of this profile in this session: the library starts, and
/// the windows are made.
fn start(gtk: &adw::Application, profile: Option<String>) {
    let started = bridge::start(profile.as_deref());
    glib::set_application_name("Dodavo");
    let (tray_actions, tray_chosen) = async_channel::unbounded();
    gtk::Window::set_default_icon_name(APP_ID);
    let app = Rc::new(App {
        gtk: gtk.clone(),
        profile,
        my_id: RefCell::new(started.my_id.clone()),
        status: RefCell::new(started.status.clone()),
        keep_running: Cell::new(started.show_in_menu_bar),
        started: RefCell::new(started),
        main: RefCell::new(None),
        rows: RefCell::new(BTreeMap::new()),
        progress: RefCell::new(BTreeMap::new()),
        offers: RefCell::new(Vec::new()),
        chats: RefCell::new(BTreeMap::new()),
        prefs: RefCell::new(None),
        look: RefCell::new(Look::default()),
        close_when_ended: Cell::new(false),
        said_for: Cell::new(None),
        notify_for: Cell::new(None),
        expected: Cell::new(None),
        awake: Cell::new(None),
        hold: RefCell::new(None),
        icon_installed: Cell::new(false),
        tray: RefCell::new(None),
        tray_actions,
        tray_told: Cell::new(false),
        copy: Copy::current(),
        update: RefCell::new(None),
        send_to: RefCell::new(None),
        update_installed: RefCell::new(None),
        restart_hidden: Cell::new(false),
        restart: Cell::new(false),
    });
    APP.with(|slot| *slot.borrow_mut() = Some(app.clone()));
    // The windows come and go; the program ends when the user quits it.
    *app.hold.borrow_mut() = Some(gtk.hold());

    let started = app.started.borrow().clone();
    if let Some(text) = started.fatal.clone() {
        app.fatal(&text);
        return;
    }
    if started.already_running {
        // Another copy holds this profile without being this application
        // (one started as another user's session, say): nothing to do here.
        app.quit_now();
        return;
    }
    app.find_icon();
    app.look.replace(look::load(&app.data_dir()));
    look::apply(app.look.borrow().theme);
    // The entry that starts Dodavo at login follows where the program is.
    app.settings_changed(&bridge::call("settings", Value::Null), false);
    app.add_actions();
    let main = MainWindow::new(&app);
    *app.main.borrow_mut() = Some(main);
    bridge::listen(|message| self::app().handle(message));
    glib::spawn_future_local(async move {
        while let Ok(action) = tray_chosen.recv().await {
            self::app().tray_chose(action);
        }
    });
    app.set_tray();
    update::clear_leftovers();
    if let Some(warning) = started.warning {
        app.alert(&warning);
    }
}

/// What a start asks for: the first one of the session, or a later one that
/// was handed over to the copy that runs.
fn command(_gtk: &adw::Application, arguments: &Arguments, first: bool) {
    let Some(app) = APP.with(|app| app.borrow().clone()) else {
        return;
    };
    if app.main.borrow().is_none() {
        return;
    }
    // Without items it is a plain start: the entry in the applications
    // menu starts Dodavo so, with the items that were dropped on it.
    if let Some(paths) = arguments.send.as_ref().filter(|paths| !paths.is_empty()) {
        // A copy that ends with its window has to show it: it would go on
        // unseen otherwise, once the transfers are over.
        if first && !app.keep_running.get() {
            app.main().present();
        }
        app.send_with(paths.clone());
        return;
    }
    // A hidden start is for a program that goes on without its window.
    let hidden = first && arguments.minimized && app.keep_running.get();
    if !hidden {
        app.main().present();
    }
    // The start that follows an update says so, as a screen reader reads
    // the window that opens and not the version in About.
    if first && arguments.updated {
        let version = app.started.borrow().version.clone();
        app.notify(
            &Notice {
                title: linux_tr!(updated_balloon_title).to_string(),
                text: linux_tr!(updated_balloon, version = version),
            },
            Tell::None,
        );
    }
}

impl App {
    pub fn main(&self) -> MainWindow {
        self.main.borrow().clone().expect("the main window exists")
    }

    /// The folder of this profile's settings, log and conversations.
    pub fn data_dir(&self) -> PathBuf {
        let log = PathBuf::from(&self.started.borrow().log_path);
        log.parent().map(PathBuf::from).unwrap_or_default()
    }

    /// The settings as they hold now: what of them the windows go by, and
    /// the entry that starts Dodavo at login. `told` is whether the user
    /// just changed them, and is told of what could not be done.
    pub fn settings_changed(&self, settings: &Value, told: bool) {
        let flag = |key: &str| settings[key].as_bool().unwrap_or(false);
        self.keep_running.set(flag("show_in_menu_bar"));
        self.set_tray();
        if self.close_when_ended.replace(flag("close_when_ended")) != flag("close_when_ended") {
            // The check box of every progress window is this setting.
            let windows: Vec<Progress> = self.progress.borrow().values().cloned().collect();
            for window in windows {
                window.set_close_at_end(flag("close_when_ended"));
            }
        }
        let hidden = flag("hide_at_login") && flag("show_in_menu_bar");
        // The program as it was named at the start: an update that has
        // replaced it leaves the system without a name for it.
        let exe = self
            .copy
            .as_ref()
            .map(|copy| copy.exe.clone())
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound));
        let written = exe.and_then(|exe| {
            crate::autostart::set(
                &glib::user_config_dir(),
                &exe,
                self.profile.as_deref(),
                flag("open_at_login"),
                hidden,
            )
        });
        if let Err(error) = written {
            bridge::log("warn", "the autostart entry could not be written");
            if told {
                self.alert(&linux_tr!(login_item_failed, error = error));
            }
        }
        if let Some(exe) = self.file_manager_menu() {
            let (data, config) = (glib::user_data_dir(), glib::user_config_dir());
            let entries = if flag("explorer_menu") {
                shell::entries(&data, &config, &exe, linux_tr!(send_with), shell::on_path)
            } else {
                Vec::new()
            };
            if let Err(error) = shell::set(&data, &config, &entries) {
                bridge::log("warn", "an entry of a file manager could not be written");
                if told {
                    self.alert(&linux_tr!(file_manager_menu_failed, error = error));
                }
            }
        }
    }

    /// The program that the file managers' menus start, in a copy that has
    /// such entries: an installed one, in its default profile, as on
    /// Windows. A copy that was only built may be gone tomorrow, and a
    /// second profile is started by hand.
    pub fn file_manager_menu(&self) -> Option<PathBuf> {
        let copy = self.copy.as_ref()?;
        (copy.prefix.is_some() && self.profile.is_none()).then(|| copy.exe.clone())
    }

    /// Notes whether the icon of the program is installed. For a copy that
    /// was built and not installed, the windows take the drawing from the
    /// source folder that the program was built in, when that is there.
    fn find_icon(&self) {
        let Some(display) = gtk::gdk::Display::default() else {
            return;
        };
        let theme = gtk::IconTheme::for_display(&display);
        self.icon_installed.set(theme.has_icon(APP_ID));
        if self.icon_installed.get() {
            return;
        }
        // target/<profile>/dodavo-linux, three steps below the source.
        let icons = std::env::current_exe().ok().and_then(|exe| {
            Some(
                exe.parent()?
                    .parent()?
                    .parent()?
                    .join("linux")
                    .join("icons"),
            )
        });
        if let Some(icons) = icons.filter(|icons| icons.join(format!("{APP_ID}.svg")).is_file()) {
            theme.add_search_path(icons);
        }
    }

    /// The icon on the panel is there while Dodavo keeps running in the
    /// background, once the main window exists.
    fn set_tray(&self) {
        if self.main.borrow().is_none() {
            return;
        }
        let wanted = self.keep_running.get();
        if wanted == self.tray.borrow().is_some() {
            return;
        }
        if !wanted {
            self.tray.take();
            return;
        }
        let installed = self.icon_installed.get();
        let texts = tray::Texts {
            open: linux_tr!(menu_open_dodavo).to_string(),
            transfers: linux_tr!(menu_transfers).to_string(),
            no_transfers: linux_tr!(menu_no_transfers).to_string(),
            copy_id: crate::text::plain(tr!(menu_copy_id)),
            quit: linux_tr!(menu_quit).to_string(),
        };
        self.tray.replace(Some(Tray::start(
            application_id(self.profile.as_deref()),
            self.title(),
            installed.then(|| APP_ID.to_string()),
            texts,
            self.tray_actions.clone(),
        )));
    }

    /// The name of this copy: with its profile, when it has one.
    pub fn title(&self) -> String {
        match &self.profile {
            Some(profile) => format!("Dodavo ({profile})"),
            None => "Dodavo".to_string(),
        }
    }

    /// What the icon on the panel says and lists: the running transfers.
    fn tray_state(&self) -> tray::State {
        let rows = self.rows.borrow();
        let running: Vec<&Row> = rows.values().filter(|row| row.active).collect();
        let tip = match running.as_slice() {
            [] => self.title(),
            [one] => linux_tr!(tray_tip, status = one.state),
            many => linux_tr!(
                tray_tip,
                status = crate::text::plural(
                    &dodavo_core::i18n::linux::s().transfers_in_progress,
                    many.len() as u64
                )
            ),
        };
        tray::State {
            tip,
            transfers: running
                .iter()
                .map(|row| {
                    (
                        row.id,
                        tr!(transfer_menu_entry, name = row.peer, status = row.state),
                    )
                })
                .collect(),
        }
    }

    /// Tells the icon on the panel what runs: at once, and what changed
    /// meanwhile a second later, since a transfer changes many times a
    /// second.
    pub fn show_tray(&self) {
        if self.tray.borrow().is_none() || self.tray_told.replace(true) {
            return;
        }
        self.tell_tray();
        glib::timeout_add_local_once(Duration::from_secs(1), || {
            let app = self::app();
            app.tray_told.set(false);
            app.tell_tray();
        });
    }

    fn tell_tray(&self) {
        if let Some(tray) = self.tray.borrow().as_ref() {
            tray.show(self.tray_state());
        }
    }

    /// What the user chose at the icon on the panel.
    fn tray_chose(self: &Rc<Self>, action: tray::Action) {
        match action {
            tray::Action::Ready => self.tell_tray(),
            tray::Action::Open(leave) => self.main().present_with(leave.as_deref()),
            tray::Action::Transfer(id, leave) => {
                let window = self.progress.borrow().get(&id).cloned();
                match window {
                    Some(window) => window.present_with(leave.as_deref()),
                    None => self.main().present_with(leave.as_deref()),
                }
            }
            tray::Action::CopyId(leave) => {
                // Only the program that the user is in may fill the
                // clipboard: the window comes first, and says what was done.
                self.main().present_with(leave.as_deref());
                let mut tries = 0;
                glib::timeout_add_local(Duration::from_millis(50), move || {
                    let app = self::app();
                    tries += 1;
                    if app.main().window().is_active() || tries == 20 {
                        // A moment later: a screen reader first says which
                        // window came, and then what the message says.
                        glib::timeout_add_local_once(Duration::from_millis(400), || {
                            self::app().copy_my_id();
                        });
                        glib::ControlFlow::Break
                    } else {
                        glib::ControlFlow::Continue
                    }
                });
            }
            tray::Action::Quit(leave) => {
                // The question whether to quit goes over the main window.
                let running = bridge::call("running_count", Value::Null)
                    .as_u64()
                    .unwrap_or(0);
                if running > 0 {
                    self.main().present_with(leave.as_deref());
                }
                self.quit();
            }
        }
    }

    /// Says once that Dodavo runs on when its window was closed, and how
    /// to get it back.
    pub fn hint_at_background(&self) {
        if self.look.borrow().background_hint_shown {
            return;
        }
        let shown = self.tray.borrow().as_ref().is_some_and(Tray::shown);
        let text = if shown {
            linux_tr!(background_hint_tray)
        } else {
            linux_tr!(background_hint)
        };
        self.notify(
            &Notice {
                title: self.title(),
                text: text.to_string(),
            },
            Tell::None,
        );
        self.look.borrow_mut().background_hint_shown = true;
        if look::save(&self.data_dir(), &self.look.borrow()).is_err() {
            bridge::log("warn", "the look file could not be written");
        }
    }

    /// Light or dark, from now on. An error text when the choice could not
    /// be kept; it holds until Dodavo ends all the same.
    pub fn set_theme(&self, theme: Theme) -> Option<String> {
        self.look.borrow_mut().theme = theme;
        look::apply(theme);
        look::save(&self.data_dir(), &self.look.borrow())
            .err()
            .map(|error| error.to_string())
    }

    /// Preferences: the dialog, over the main window.
    pub fn open_preferences(self: &Rc<Self>) {
        let open = self.prefs.borrow().clone();
        match open {
            Some(prefs) => prefs.present(),
            None => {
                let main = self.main();
                main.present();
                let prefs = Prefs::open(self, main.window().upcast_ref());
                self.prefs.replace(Some(prefs));
            }
        }
    }

    /// Change My Contact ID: after a question, a new one takes the place of
    /// the current one, which cancels every transfer.
    pub fn change_contact_id(self: &Rc<Self>) {
        let under_way = self.rows.borrow().values().filter(|row| row.active).count()
            + self
                .offers
                .borrow()
                .iter()
                .map(|window| window.ids().len())
                .sum::<usize>();
        let mut text = format!(
            "{}\n\n{}",
            linux_tr!(change_id_confirm),
            linux_tr!(change_id_text)
        );
        if under_way > 0 {
            text.push_str("\n\n");
            text.push_str(&crate::text::plural(
                &dodavo_core::i18n::linux::s().change_id_transfers,
                under_way as u64,
            ));
        }
        let app = self.clone();
        self.confirm(&text, linux_tr!(change), Kind::Destructive, move || {
            // The network ends every transfer first, which can take a
            // moment: nothing else is started meanwhile.
            let window = app.main().window().clone();
            window.set_sensitive(false);
            glib::spawn_future_local(async move {
                let answer =
                    gio::spawn_blocking(|| bridge::call("change_contact_id", Value::Null)).await;
                window.set_sensitive(true);
                let answer = answer.unwrap_or(Value::Null);
                if let Some(declined) = answer.get("declined").and_then(Value::as_array) {
                    for id in declined.iter().filter_map(Value::as_u64) {
                        app.offer_gone(id);
                    }
                }
                if let Some(id) = bridge::text_of(&answer, "my_id") {
                    app.my_id.replace(id);
                }
                let prefs = app.prefs.borrow().clone();
                if let Some(prefs) = prefs {
                    prefs.show_id();
                }
                match bridge::text_of(&answer, "error") {
                    Some(error) => app.alert(&error),
                    None => app.alert(&format!(
                        "{}\n\n{}",
                        linux_tr!(change_id_done),
                        linux_tr!(change_id_done_text, id = app.my_id.borrow().as_str())
                    )),
                }
            });
        });
    }

    /// The window that the user is in, when it is one of Dodavo's.
    pub fn front(&self) -> Option<gtk::Window> {
        self.gtk
            .windows()
            .into_iter()
            .find(|window| window.is_visible() && window.is_active())
    }

    /// Whether the user is in one of Dodavo's windows now.
    pub fn in_front(&self) -> bool {
        self.front().is_some()
    }

    /// The window that a message or a question goes over: where the user
    /// is, or else the main window when it shows.
    pub fn parent(&self) -> Option<gtk::Window> {
        self.front().or_else(|| self.main().visible_window())
    }

    fn add_actions(self: &Rc<Self>) {
        let actions: [(&str, fn(&Rc<App>)); 6] = [
            ("show-update", |app| app.show_update()),
            ("quit", |app| app.quit()),
            ("show", |app| app.main().present()),
            ("copy-id", |app| app.copy_my_id()),
            ("how", |app| app.alert(linux_tr!(how_it_works))),
            // From any window: the help is about all of them.
            ("help", |app| help::open(app.gtk.active_window().as_ref())),
        ];
        for (name, run) in actions {
            let action = gio::SimpleAction::new(name, None);
            let app = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                if let Some(app) = app.upgrade() {
                    run(&app);
                }
            });
            self.gtk.add_action(&action);
        }
        notify::add_actions(self);
        self.gtk.set_accels_for_action("app.quit", &["<Control>q"]);
        self.gtk
            .set_accels_for_action("app.copy-id", &["<Control><Shift>c"]);
        self.gtk.set_accels_for_action("app.help", &["F1"]);
    }

    fn handle(self: &Rc<Self>, message: Message) {
        match message {
            Message::Status { text, .. } => {
                self.status.replace(text.clone());
                self.main().set_status(&text);
            }
            Message::Row { row, announce } => self.show_row(row, announce),
            Message::RowGone { id } => {
                self.rows.borrow_mut().remove(&id);
                if let Some(window) = self.progress.borrow_mut().remove(&id) {
                    window.window().destroy();
                }
                self.main().show_transfers();
                self.show_tray();
                self.show_tray();
            }
            Message::Notice { id, notice, path } => {
                if self.notify_for.take() == Some(id) {
                    self.notify(&notice, Tell::Transfer(id, path));
                } else if self.said_for.take() != Some(id) {
                    // Not said already, where the user is.
                    self.tell(&notice, Tell::Transfer(id, path));
                }
            }
            Message::Offer { offer, notice } => {
                let taker = self
                    .offers
                    .borrow()
                    .iter()
                    .find(|window| window.takes(&offer))
                    .cloned();
                match taker {
                    Some(window) => window.add(&offer, notice),
                    None => {
                        let window = Incoming::new(&self.gtk, &offer);
                        self.offers.borrow_mut().push(window.clone());
                        // As on Windows, it comes to the front when Dodavo
                        // is in front, and says what it asks. Elsewhere the
                        // desktop keeps it from taking the focus, and the
                        // notification tells of it.
                        if !self.in_front() {
                            self.notify(&notice, Tell::Offer(offer.id));
                        }
                        window.present();
                    }
                }
            }
            Message::OfferGone { id, notice } => {
                self.offer_gone(id);
                self.tell(&notice, Tell::None);
            }
            Message::Declined { notice } => self.tell(&notice, Tell::None),
            Message::Busy { busy } => self.stay_awake(busy),
            Message::Sound(sound) => crate::sound::play(&sound),
            Message::ChatMessage {
                peer,
                name,
                seq,
                entry,
                gone,
                said,
                problem,
                notice,
            } => {
                // Its window opens for it, without taking the focus. One
                // that is there stays as it is.
                let Some(chat) = self.chat(&peer, &name) else {
                    return;
                };
                chat.show_unfocused();
                chat.received(seq, entry, gone, said, problem);
                // In front, the window says it; otherwise the notification
                // does, which a screen reader reads, and never both.
                if !chat.is_front() {
                    self.notify(&notice, Tell::Chat(peer, name));
                }
            }
            Message::ChatAdded {
                peer,
                seq,
                entry,
                gone,
                problem,
            } => {
                let chat = self.chats.borrow().get(&peer.to_lowercase()).cloned();
                if let Some(chat) = chat {
                    chat.added(seq, entry, gone, problem);
                }
            }
            Message::ChatFailed {
                peer,
                name,
                seq,
                index,
                text,
                said,
                notice,
            } => {
                let chat = self.chats.borrow().get(&peer.to_lowercase()).cloned();
                match chat {
                    Some(chat) => chat.failed(seq, index, &text, &said),
                    // Its window was closed meanwhile: the conversation says
                    // that the message was not sent, and this tells the user.
                    None => self.tell(&notice, Tell::Chat(peer, name)),
                }
            }
            Message::ChatTyping {
                peer,
                text,
                announce,
                sound,
            } => {
                let chat = self.chats.borrow().get(&peer.to_lowercase()).cloned();
                if let Some(chat) = chat
                    && chat.typing(text, announce)
                    && let Some(sound) = sound
                {
                    crate::sound::play(&sound);
                }
            }
            Message::UpdateAvailable {
                headline,
                version,
                notes,
                manual,
            } => self.update_available(&headline, &version, &notes, manual),
            Message::UpdateAnswer { text } => {
                self.main().set_status(&self.status.borrow());
                self.alert(&text);
            }
            Message::UpdateProgress { text, fraction } => {
                let window = self.update.borrow().clone();
                if let Some(window) = window {
                    window.progress(&text, fraction);
                }
            }
            Message::UpdateReady { path } => {
                let window = self.update.borrow().clone();
                if let Some(window) = window {
                    window.ready(path);
                }
            }
            Message::UpdateFailed { text } => {
                let window = self.update.borrow().clone();
                if let Some(window) = window {
                    window.fail(&text, None);
                }
            }
            Message::Error { text } => self.alert(&text),
            Message::Fatal { text } => self.fatal(&text),
            _ => {}
        }
    }

    /// A transfer as it is now: its window, the lists, and what is said.
    fn show_row(self: &Rc<Self>, row: Row, announce: Option<String>) {
        let id = row.id;
        let known = self.rows.borrow_mut().insert(id, row.clone()).is_some();
        let window = self.progress.borrow().get(&id).cloned();
        let was_in_front = window.as_ref().is_some_and(Progress::is_active);
        let mut over = false;
        match window {
            Some(window) => {
                if !window.update(&row) {
                    self.progress.borrow_mut().remove(&id);
                    over = true;
                }
            }
            None if row.active && !known => {
                let window = Progress::new(&self.gtk, &row);
                self.progress.borrow_mut().insert(id, window.clone());
                // One that the user started comes to the front. One that
                // starts by itself (automatic, or one that goes on after a
                // start) must not take the focus away from the user.
                let started_here = self
                    .expected
                    .get()
                    .is_some_and(|until| Instant::now() < until);
                if started_here {
                    window.present();
                } else {
                    window.show_unseen();
                }
            }
            // One that ended without a window (it was in the background, or
            // it ended as the program started) leaves the lists.
            None => over = !row.active,
        }
        self.main().show_transfers();
        self.show_tray();

        self.said_for.set(None);
        self.notify_for.set(None);
        if over && !row.sending && row.succeeded && row.path.is_some() {
            // Received in the background: the notification says so, and
            // offers to open it.
            self.notify_for.set(Some(id));
        } else if let Some(text) = announce {
            let window = self.progress.borrow().get(&id).cloned();
            if let Some(window) = window.filter(|window| window.is_active()) {
                window.say(&text);
                self.said_for.set(Some(id));
            } else if let Some(front) = self.front().filter(|_| !was_in_front) {
                speech::say(&front, &format!("{}: {text}", row.item));
                self.said_for.set(Some(id));
            }
        }
        if over {
            bridge::call("remove_row", json!({ "id": id }));
        }
    }

    /// The user is starting transfers here: their windows come to the front.
    pub fn expect_transfers(&self) {
        self.expected
            .set(Some(Instant::now() + Duration::from_secs(10)));
    }

    /// The window of the transfer `id` is gone for good, with its transfer
    /// over: the transfer leaves the lists.
    pub fn forget_transfer(&self, id: u64) {
        self.progress.borrow_mut().remove(&id);
        if self.rows.borrow().get(&id).is_some_and(|row| !row.active) {
            bridge::call("remove_row", json!({ "id": id }));
        }
        self.withdraw(Tell::Transfer(id, None));
    }

    /// Brings the window of the transfer `id` to the front.
    pub fn show_transfer(&self, id: u64) {
        let window = self.progress.borrow().get(&id).cloned();
        if let Some(window) = window {
            window.present();
        }
    }

    /// Brings every transfer's window to the front; those of `peer_id` when
    /// it is given.
    pub fn show_transfers(&self, peer_id: Option<&str>) {
        let windows: Vec<Progress> = self.progress.borrow().values().cloned().collect();
        let rows = self.rows.borrow().clone();
        let mut any = false;
        for window in windows {
            let with_peer = rows.get(&window.id()).is_some_and(|row| {
                peer_id.is_none_or(|peer_id| row.peer_id.eq_ignore_ascii_case(peer_id))
            });
            if with_peer {
                window.present();
                any = true;
            }
        }
        if !any {
            self.alert(tr!(menu_no_transfers));
        }
    }

    /// The setting that the check box of every progress window shows.
    pub fn set_close_when_ended(&self, on: bool) {
        self.close_when_ended.set(on);
        let mut settings = bridge::call("settings", Value::Null);
        settings["close_when_ended"] = json!(on);
        let answer = bridge::call("set_settings", json!({ "settings": settings }));
        let windows: Vec<Progress> = self.progress.borrow().values().cloned().collect();
        for window in windows {
            window.set_close_at_end(on);
        }
        if let Some(error) = bridge::text_of(&answer, "error") {
            self.alert(&error);
        }
    }

    /// The offer `id` waits no more.
    fn offer_gone(&self, id: u64) {
        let windows: Vec<Incoming> = self.offers.borrow().clone();
        for window in windows {
            window.remove(id);
        }
        self.withdraw(Tell::Offer(id));
    }

    pub fn offer_window_closed(&self, closed: &Incoming) {
        self.offers
            .borrow_mut()
            .retain(|window| !window.same(closed));
    }

    /// Brings the window in which the offer `id` waits to the front.
    pub fn show_offer(&self, id: u64) {
        let window = self.offers.borrow().iter().find(|w| w.has(id)).cloned();
        if let Some(window) = window {
            window.present();
        }
    }

    /// A sender was blocked: `answer` is what the library said to that. It
    /// declined the sender's waiting offers, whose windows close.
    pub fn sender_blocked(&self, answer: &Value) {
        if let Some(declined) = answer.get("declined").and_then(Value::as_array) {
            for id in declined.iter().filter_map(Value::as_u64) {
                self.offer_gone(id);
            }
        }
        self.main().reload(None);
        let prefs = self.prefs.borrow().clone();
        if let Some(prefs) = prefs {
            prefs.show_blocked(None);
        }
        if let Some(error) = bridge::text_of(answer, "error") {
            self.alert(&error);
        }
    }

    /// The window of the chat with `peer`, whom the user knows as `name`:
    /// the one that is open, or a new one, which is shown.
    fn chat(&self, peer: &str, name: &str) -> Option<Chat> {
        let key = peer.to_lowercase();
        if let Some(chat) = self.chats.borrow().get(&key) {
            return Some(chat.clone());
        }
        let chat = Chat::open(&self.gtk, peer, name)?;
        self.chats.borrow_mut().insert(key, chat.clone());
        Some(chat)
    }

    /// Opens the chat with `peer`, whom the user knows as `name`, and brings
    /// it to the front.
    pub fn open_chat(&self, peer: &str, name: &str, _activate: bool) {
        match self.chat(peer, name) {
            Some(chat) => chat.present(),
            None => self.alert(tr!(invalid_contact_id)),
        }
    }

    pub fn chat_closed(&self, peer: &str) {
        self.chats.borrow_mut().remove(&peer.to_lowercase());
    }

    /// Closes the chat with `peer`, if it is open.
    pub fn close_chat(&self, peer: &str) {
        let chat = self.chats.borrow().get(&peer.to_lowercase()).cloned();
        if let Some(chat) = chat {
            chat.close();
        }
    }

    /// Every open chat reads its conversation again: who it is with may be a
    /// recipient now, or the conversations were deleted.
    pub fn reload_chats(&self) {
        let chats: Vec<Chat> = self.chats.borrow().values().cloned().collect();
        for chat in chats {
            chat.reload();
        }
    }

    /// Keeps the computer from going to sleep while data moves.
    fn stay_awake(&self, busy: bool) {
        if let Some(cookie) = self.awake.take() {
            self.gtk.uninhibit(cookie);
        }
        if busy {
            let cookie = self.gtk.inhibit(
                gtk::Window::NONE,
                gtk::ApplicationInhibitFlags::SUSPEND,
                Some(linux_tr!(awake_reason)),
            );
            self.awake.set((cookie != 0).then_some(cookie));
        }
    }

    /// Tells the user of something that happened: aloud where they are in
    /// one of Dodavo's windows, and with a notification otherwise, never
    /// both.
    pub fn tell(&self, notice: &Notice, tell: Tell) {
        match self.front() {
            Some(window) => speech::say(&window, &format!("{}. {}", notice.title, notice.text)),
            None => self.notify(notice, tell),
        }
    }

    /// A notification, which leads to what it tells of.
    pub fn notify(&self, notice: &Notice, tell: Tell) {
        notify::post(&self.gtk, notice, &tell);
    }

    /// Takes back the notification of what is settled.
    pub fn withdraw(&self, tell: Tell) {
        notify::withdraw(&self.gtk, &tell);
    }

    /// Tells the user `text`, over the window they are in.
    pub fn alert(&self, text: &str) {
        ask::alert(self.parent().as_ref(), text);
    }

    /// Asks the user `text` with the answers `yes` and Cancel, and runs
    /// `then` after a yes.
    pub fn confirm(&self, text: &str, yes: &str, kind: Kind, then: impl FnOnce() + 'static) {
        ask::confirm(self.parent().as_ref(), text, yes, kind, then);
    }

    /// Nothing can go on: says why, and ends the program.
    fn fatal(self: &Rc<Self>, text: &str) {
        let app = self.clone();
        ask::choose(
            self.parent().as_ref(),
            text,
            &[("ok", tr!(ok), Kind::Plain)],
            move |_| app.quit_now(),
        );
    }

    fn copy_my_id(&self) {
        let id = self.my_id.borrow().clone();
        if let Some(display) = gtk::gdk::Display::default() {
            display.clipboard().set_text(&id);
        }
        self.alert(&tr!(id_copied, id = id));
    }

    /// Help > Check for Updates: the answer comes as a message, whatever
    /// it is.
    pub fn check_for_updates(&self) {
        let window = self.update.borrow().clone();
        if let Some(window) = window {
            ask::present_with(window.window(), None);
            return;
        }
        self.main().set_status(linux_tr!(update_checking));
        bridge::call("check_for_updates", Value::Null);
    }

    /// A newer version is there. One that the user asked about comes to
    /// the front; one that the daily check found waits, and a notification
    /// tells of it.
    fn update_available(self: &Rc<Self>, headline: &str, version: &str, notes: &str, manual: bool) {
        if manual {
            self.main().set_status(&self.status.borrow());
        }
        let open = self.update.borrow().clone();
        let window = match open {
            Some(window) if window.version() == version => window,
            other => {
                if let Some(old) = other {
                    old.window().destroy();
                }
                let installed = self.update_installed.borrow().as_deref() == Some(version);
                let window = Update::new(&self.gtk, headline, version, notes, installed);
                self.update.replace(Some(window.clone()));
                window
            }
        };
        if manual {
            ask::present_with(window.window(), None);
        } else if !window.window().is_visible() {
            ask::show_unfocused(window.window());
            self.notify(
                &Notice {
                    title: linux_tr!(update_balloon_title).to_string(),
                    text: linux_tr!(update_balloon, version = version),
                },
                Tell::Update,
            );
        }
    }

    /// The notification of the update was chosen: its window, or a check
    /// when it was closed meanwhile.
    fn show_update(self: &Rc<Self>) {
        self.withdraw(Tell::Update);
        self.check_for_updates();
    }

    /// Items from a file manager's menu or the command line: the window
    /// that asks who receives them, which takes more items while it is open.
    pub fn send_with(self: &Rc<Self>, paths: Vec<PathBuf>) {
        let open = self.send_to.borrow().clone();
        let window = match open {
            Some(window) => {
                window.add_items(paths);
                window
            }
            None => {
                let window = SendTo::new(&self.gtk, paths);
                self.send_to.replace(Some(window.clone()));
                window
            }
        };
        ask::present_with(window.window(), None);
    }

    pub fn send_to_closed(&self) {
        self.send_to.replace(None);
    }

    pub fn update_window_closed(&self) {
        self.update.replace(None);
        self.withdraw(Tell::Update);
    }

    /// An update put `version` in the place of the program.
    pub fn update_installed(&self, version: &str) {
        self.update_installed.replace(Some(version.to_string()));
    }

    /// Whether a restart would take nothing from the user: no transfer
    /// runs, no offer waits for an answer, and no window is open but the
    /// main window and the one of the update, with no dialog over them. A
    /// chat, the settings or the result of a transfer may be what the user
    /// is in the middle of.
    pub fn restart_disturbs_nothing(&self) -> bool {
        let running = bridge::call("running_count", Value::Null)
            .as_u64()
            .unwrap_or(1);
        if running != 0 || !self.offers.borrow().is_empty() {
            return false;
        }
        let main = self.main();
        if main.window().visible_dialog().is_some() {
            return false;
        }
        let update = self.update.borrow().as_ref().map(|u| u.window().clone());
        self.gtk.windows().iter().all(|window| {
            !window.is_visible()
                || window == main.window().upcast_ref::<gtk::Window>()
                || update
                    .as_ref()
                    .is_some_and(|update| window == update.upcast_ref::<gtk::Window>())
        })
    }

    /// Starts the program again by itself after an update, which the user
    /// asked for: with its window when that shows now, and without it
    /// otherwise.
    pub fn restart_after_update(self: &Rc<Self>) {
        self.restart_hidden
            .set(self.keep_running.get() && !self.main().window().is_visible());
        self.restart();
    }

    /// Ends the program and starts it again, after the question that
    /// quitting asks while transfers run.
    pub fn restart(self: &Rc<Self>) {
        self.restart.set(true);
        self.quit();
    }

    /// Starts the program again in the place of this process, which has
    /// ended everything: the new one finds the profile free, and is the
    /// only copy from its first moment.
    fn start_again(&self) -> ExitCode {
        use std::os::unix::process::CommandExt;
        let Some(copy) = &self.copy else {
            return ExitCode::FAILURE;
        };
        // What the application still has to tell the session, such as that
        // its name is free again, is sent before this process is replaced.
        if let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
            let _ = bus.flush_sync(gio::Cancellable::NONE);
        }
        let mut command = std::process::Command::new(&copy.exe);
        if let Some(profile) = &self.profile {
            command.args(["--profile", profile]);
        }
        if self.update_installed.borrow().is_some() {
            command.arg("--updated");
        }
        if self.restart_hidden.get() {
            command.arg("--minimized");
        }
        // Returns only when the program could not be started.
        let _error = command.exec();
        ExitCode::FAILURE
    }

    /// Quit: asks first while transfers run, since they stop.
    pub fn quit(self: &Rc<Self>) {
        let running = bridge::call("running_count", Value::Null)
            .as_u64()
            .unwrap_or(0);
        if running == 0 {
            self.quit_now();
            return;
        }
        let heading = crate::text::plural(&dodavo_core::i18n::linux::s().quit_instruction, running);
        let app = self.clone();
        // Shown also while every window is hidden: the tray's Quit asks too.
        ask::choose(
            self.parent().as_ref(),
            &format!("{heading}\n\n{}", linux_tr!(quit_text)),
            &[
                ("stay", linux_tr!(dont_quit), Kind::Plain),
                ("keep", linux_tr!(quit_keep), Kind::Suggested),
                (
                    "cancel",
                    linux_tr!(quit_cancel_transfers),
                    Kind::Destructive,
                ),
            ],
            move |answer| match answer {
                "keep" => app.quit_now(),
                "cancel" => {
                    bridge::call("cancel_all", Value::Null);
                    app.quit_now();
                }
                // Dodavo stays, so it is not started again either.
                _ => app.restart.set(false),
            },
        );
    }

    /// Ends the program: the library suspends what runs, and writes its log.
    pub fn quit_now(&self) {
        // A build of an update ends with the program that asked for it.
        if let Some(window) = self.update.take() {
            window.stop();
        }
        self.tray.take();
        bridge::call("shutdown", Value::Null);
        self.hold.borrow_mut().take();
        self.gtk.quit();
    }

    /// Sends each of `paths` to each of the recipients `peer_ids`, after
    /// the warning that a folder may not fit its temporary archive.
    pub fn send(self: &Rc<Self>, peer_ids: Vec<String>, paths: Vec<PathBuf>) {
        let check = bridge::call("check_send", json!({ "paths": paths }));
        match bridge::text_of(&check, "temp_warning") {
            None => self.send_now(&peer_ids, &paths),
            Some(warning) => {
                let (again, go_on) = (self.clone(), self.clone());
                let (ids, items) = (peer_ids.clone(), paths.clone());
                ask::warn_about_temp(
                    self.parent().as_ref(),
                    &warning,
                    move || again.send(ids, items),
                    move || go_on.send_now(&peer_ids, &paths),
                );
            }
        }
    }

    fn send_now(&self, peer_ids: &[String], paths: &[PathBuf]) {
        self.expect_transfers();
        let answer = bridge::call("send", json!({ "peer_ids": peer_ids, "paths": paths }));
        if let Some(error) = bridge::text_of(&answer, "error") {
            self.alert(&error);
        }
    }

    /// What the list says beside the recipient `peer_id` of the transfers
    /// that run with them.
    pub fn transfers_with(&self, peer_id: &str) -> String {
        let rows = self.rows.borrow();
        let mut running = rows
            .values()
            .filter(|row| row.active && row.peer_id.eq_ignore_ascii_case(peer_id));
        match (running.next(), running.count()) {
            (None, _) => String::new(),
            (Some(row), 0) => row.state.clone(),
            (Some(_), more) => trn!(transfers_in_progress, more + 1),
        }
    }

    /// How many transfers run with the recipient `peer_id`.
    pub fn count_with(&self, peer_id: &str) -> usize {
        self.rows
            .borrow()
            .values()
            .filter(|row| row.active && row.peer_id.eq_ignore_ascii_case(peer_id))
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(list: &[&str]) -> Arguments {
        Arguments::parse(list.iter().map(OsString::from))
    }

    #[test]
    fn the_command_line_is_read_as_on_windows() {
        assert_eq!(arguments(&[]), Arguments::default());
        let a = arguments(&["--profile", "alice", "--minimized"]);
        assert_eq!(a.profile.as_deref(), Some("alice"));
        assert!(a.minimized);
        assert_eq!(a.send, None);
        // Everything after --send is a path, also what looks like an option.
        let a = arguments(&["--send", "a b.txt", "--minimized"]);
        assert!(!a.minimized);
        assert_eq!(
            a.send,
            Some(vec![PathBuf::from("a b.txt"), PathBuf::from("--minimized")])
        );
        assert_eq!(arguments(&["--send"]).send, Some(vec![]));
    }

    #[test]
    fn each_profile_is_an_application_of_its_own() {
        assert_eq!(application_id(None), "com.hrvojekatic.dodavo");
        assert_eq!(
            application_id(Some("alice")),
            "com.hrvojekatic.dodavo.profile_alice"
        );
        let odd = application_id(Some("a b/ć"));
        assert!(gio::Application::id_is_valid(&odd), "{odd}");
    }
}
