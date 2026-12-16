//! The window of one transfer, as on Windows (`src/ui/progress.rs`): what it
//! does now, how far it is, and Chat, Pause, Minimize to background and
//! Cancel. When the transfer ends, the window stays and shows the result.
//!
//! The library works out what a transfer shows (`Row`); this draws it.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use adw::prelude::*;
use dodavo_core::i18n::tr;
use gtk::glib;
use serde_json::json;

use crate::{
    app::{self, Tell},
    ask::{self, Kind},
    bridge::{self, Notice, Row},
    keys::Keys,
    speech,
    text::{label, plain},
};

struct Inner {
    id: u64,
    window: adw::Window,
    status: gtk::Label,
    bar: gtk::ProgressBar,
    /// Amount, speed and time remaining: each a caption and its value.
    lines: [(gtk::Label, gtk::Label); 3],
    detail: gtk::Label,
    close_at_end: gtk::CheckButton,
    chat: gtk::Button,
    pause: gtk::Button,
    background: gtk::Button,
    open: gtk::Button,
    open_folder: gtk::Button,
    cancel: gtk::Button,
    close: gtk::Button,
    row: RefCell<Row>,
    /// The user cancelled it by closing the window, which stays hidden until
    /// the transfer ends: a cancel may come too late.
    closing: Cell<bool>,
    /// It opened by itself, minimized, and the user has not been in it.
    unseen: Cell<bool>,
    /// Set while the check box is changed from here, not by the user.
    setting_box: Cell<bool>,
}

#[derive(Clone)]
pub struct Progress(Rc<Inner>);

impl Progress {
    pub fn new(application: &adw::Application, row: &Row) -> Progress {
        let title = if row.sending {
            tr!(to_peer, name = row.peer, item = row.item)
        } else {
            tr!(from_peer, name = row.peer, item = row.item)
        };
        let window = adw::Window::builder()
            .application(application)
            .title(&title)
            .default_width(520)
            .resizable(false)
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
        let heading = gtk::Label::builder()
            .label(&title)
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .build();
        heading.add_css_class("title-4");
        content.append(&heading);
        let status = wrapped("");
        content.append(&status);
        let bar = gtk::ProgressBar::builder()
            .margin_top(4)
            .margin_bottom(4)
            .build();
        speech::named(&bar, tr!(progress_bar));
        content.append(&bar);

        let grid = gtk::Grid::builder()
            .column_spacing(12)
            .row_spacing(4)
            .build();
        let captions = [tr!(progress_bar), tr!(row_speed), tr!(row_remaining)];
        let lines: [(gtk::Label, gtk::Label); 3] = std::array::from_fn(|i| {
            let caption = if i == 0 {
                format!("{}:", captions[0])
            } else {
                captions[i].to_string()
            };
            let caption = gtk::Label::builder().label(caption).xalign(0.0).build();
            caption.add_css_class("dim-label");
            let value = gtk::Label::builder().xalign(0.0).hexpand(true).build();
            value.add_css_class("numeric");
            grid.attach(&caption, 0, i as i32, 1, 1);
            grid.attach(&value, 1, i as i32, 1, 1);
            (caption, value)
        });
        content.append(&grid);
        let detail = wrapped("");
        detail.add_css_class("dim-label");
        content.append(&detail);

        let close_at_end = gtk::CheckButton::builder()
            .label(shared(&mut keys, tr!(close_this_window)))
            .use_underline(true)
            .active(app::app().close_when_ended.get())
            .margin_top(6)
            .build();
        content.append(&close_at_end);

        let chat = ask::shared_button(&mut keys, tr!(chat_button));
        let pause = ask::shared_button(&mut keys, tr!(pause));
        // Resume takes Pause's place, with its own access key.
        keys.keep(&label(tr!(resume)));
        let background = ask::shared_button(&mut keys, tr!(minimize_background));
        let open = ask::shared_button(&mut keys, tr!(open_file));
        let open_folder = ask::shared_button(&mut keys, tr!(open_containing_folder));
        let cancel = ask::button(&mut keys, tr!(cancel));
        let close = ask::button(&mut keys, tr!(close));
        let buttons = gtk::Box::builder().spacing(6).margin_top(12).build();
        buttons.append(&chat);
        let end = gtk::Box::builder()
            .spacing(6)
            .hexpand(true)
            .halign(gtk::Align::End)
            .build();
        for button in [&pause, &background, &open, &open_folder, &cancel, &close] {
            end.append(button);
        }
        buttons.append(&end);
        content.append(&buttons);

        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&content));
        window.set_content(Some(&view));

        let this = Progress(Rc::new(Inner {
            id: row.id,
            window,
            status,
            bar,
            lines,
            detail,
            close_at_end,
            chat,
            pause,
            background,
            open,
            open_folder,
            cancel,
            close,
            row: RefCell::new(row.clone()),
            closing: Cell::new(false),
            unseen: Cell::new(false),
            setting_box: Cell::new(false),
        }));
        this.connect();
        this.show(row);
        let first = if row.active {
            &this.0.pause
        } else {
            &this.0.close
        };
        ask::focus(&this.0.window, first);
        this
    }

    pub fn id(&self) -> u64 {
        self.0.id
    }

    pub fn window(&self) -> &adw::Window {
        &self.0.window
    }

    pub fn is_active(&self) -> bool {
        self.0.window.is_active()
    }

    /// Whether the window is on the screen, not in the background.
    pub fn is_shown(&self) -> bool {
        self.0.window.is_visible()
    }

    pub fn present(&self) {
        if !self.0.closing.get() {
            self.0.window.present();
        }
    }

    /// Brings the window to the front with the leave that the desktop gave
    /// for it (see `ask::present_with`).
    pub fn present_with(&self, leave: Option<&str>) {
        if !self.0.closing.get() {
            ask::present_with(&self.0.window, leave);
        }
    }

    /// Shows the window of a transfer that started by itself: minimized, so
    /// that it takes no focus.
    pub fn show_unseen(&self) {
        self.0.unseen.set(true);
        ask::show_unfocused(&self.0.window);
    }

    fn row(&self) -> Row {
        self.0.row.borrow().clone()
    }

    fn connect(&self) {
        let this = self.clone();
        self.0.chat.connect_clicked(move |_| {
            let row = this.row();
            app::app().open_chat(&row.peer_id, &row.peer, true);
        });
        let this = self.clone();
        self.0.pause.connect_clicked(move |_| {
            let call = if this.row().paused { "resume" } else { "pause" };
            bridge::call(call, json!({ "id": this.0.id }));
        });
        let this = self.clone();
        self.0
            .background
            .connect_clicked(move |_| this.to_background());
        let this = self.clone();
        self.0.open.connect_clicked(move |_| this.open_item(false));
        let this = self.clone();
        self.0
            .open_folder
            .connect_clicked(move |_| this.open_item(true));
        let this = self.clone();
        self.0.cancel.connect_clicked(move |_| {
            let that = this.clone();
            ask::confirm(
                Some(this.0.window.upcast_ref()),
                tr!(cancel_confirm),
                &plain(tr!(cancel_transfer)),
                Kind::Destructive,
                move || that.cancel(),
            );
        });
        let this = self.clone();
        self.0.close.connect_clicked(move |_| this.0.window.close());
        let this = self.clone();
        self.0.window.connect_is_active_notify(move |window| {
            if window.is_active() {
                this.0.unseen.set(false);
            }
        });

        let this = self.clone();
        self.0.close_at_end.connect_toggled(move |check| {
            if !this.0.setting_box.get() {
                app::app().set_close_when_ended(check.is_active());
            }
        });

        // Escape closes the window, as its close button does.
        let keys = gtk::ShortcutController::new();
        let this = self.clone();
        keys.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string("Escape"),
            Some(gtk::CallbackAction::new(move |_, _| {
                this.0.window.close();
                glib::Propagation::Stop
            })),
        ));
        self.0.window.add_controller(keys);

        let this = self.clone();
        self.0.window.connect_close_request(move |_| {
            let row = this.row();
            if !row.active {
                // Over: the window goes, and its transfer leaves the lists.
                app::app().forget_transfer(this.0.id);
                return glib::Propagation::Proceed;
            }
            if !row.can_cancel {
                // Nothing to ask: it can only go on.
                this.to_background();
                return glib::Propagation::Stop;
            }
            let that = this.clone();
            ask::choose(
                Some(this.0.window.upcast_ref()),
                &format!(
                    "{}\n\n{}",
                    tr!(close_running_instruction),
                    tr!(close_running_text)
                ),
                &[
                    ("stay", tr!(cancel), Kind::Plain),
                    (
                        "background",
                        &plain(tr!(continue_background)),
                        Kind::Suggested,
                    ),
                    ("cancel", &plain(tr!(cancel_transfer)), Kind::Destructive),
                ],
                move |answer| match answer {
                    "background" => that.to_background(),
                    "cancel" => {
                        // Hidden until the transfer ends: a cancel that came
                        // too late is still told then.
                        that.0.closing.set(true);
                        that.0.window.set_visible(false);
                        that.cancel();
                    }
                    _ => {}
                },
            );
            glib::Propagation::Stop
        });
    }

    fn cancel(&self) {
        bridge::call("cancel", json!({ "id": self.0.id }));
    }

    /// Minimize to background: the window goes, the transfer goes on, and
    /// the Transfers menu brings the window back.
    fn to_background(&self) {
        self.0.window.set_visible(false);
        let row = self.row();
        app::app().tell(
            &Notice {
                title: tr!(background_balloon_title).to_string(),
                text: tr!(background_balloon, item = row.item),
            },
            Tell::Transfer(self.0.id, None),
        );
    }

    fn open_item(&self, in_folder: bool) {
        let Some(path) = self.row().path else {
            return;
        };
        // Over the main window when it shows: this one closes.
        let parent = app::app().main().visible_window();
        ask::open(parent.as_ref(), &path, in_folder);
        self.0.window.close();
    }

    /// The check box of every progress window follows the one setting.
    pub fn set_close_at_end(&self, on: bool) {
        self.0.setting_box.set(true);
        self.0.close_at_end.set_active(on);
        self.0.setting_box.set(false);
    }

    /// Shows the transfer as it is now. Returns whether the window is still
    /// there: one whose transfer ended closes by itself when the user chose
    /// that, when it was in the background, and after a cancel that hid it.
    pub fn update(&self, row: &Row) -> bool {
        let ended = self.0.row.borrow().active && !row.active;
        self.0.row.replace(row.clone());
        // One that the user never looked at closes when its transfer
        // completed, as a minimized one does on Windows; the notification
        // tells of it. One that failed stays, with why.
        let unseen = self.0.unseen.get() && row.succeeded;
        if ended
            && (self.0.closing.get()
                || !self.is_shown()
                || unseen
                || app::app().close_when_ended.get())
        {
            self.0.window.destroy();
            return false;
        }
        self.show(row);
        if ended {
            // The focus must not stay on a button that went away.
            let next = if self.0.open.is_visible() {
                &self.0.open
            } else {
                &self.0.close
            };
            ask::focus(&self.0.window, next);
        }
        true
    }

    fn show(&self, row: &Row) {
        let inner = &self.0;
        inner.status.set_label(&row.status);
        match row.fraction {
            Some(fraction) => inner.bar.set_fraction(fraction.clamp(0.0, 1.0)),
            None if row.active => inner.bar.pulse(),
            None => inner
                .bar
                .set_fraction(if row.succeeded { 1.0 } else { 0.0 }),
        }
        inner.bar.set_visible(row.active || row.succeeded);
        for ((caption, value), text) in
            inner
                .lines
                .iter()
                .zip([&row.amount, &row.speed, &row.remaining])
        {
            value.set_label(text);
            caption.set_visible(!text.is_empty());
            value.set_visible(!text.is_empty());
        }
        inner.detail.set_label(&row.detail);
        inner.detail.set_visible(!row.detail.is_empty());

        let focus = gtk::prelude::GtkWindowExt::focus(&inner.window);
        let had = |button: &gtk::Button| focus.as_ref() == Some(button.upcast_ref());
        let lost_focus = (had(&inner.pause) && !(row.active && row.can_pause))
            || (had(&inner.cancel) && !row.can_cancel);

        let pause = label(if row.paused { tr!(resume) } else { tr!(pause) });
        if inner.pause.label().as_deref() != Some(pause.as_str()) {
            inner.pause.set_label(&pause);
        }
        inner.pause.set_visible(row.active);
        inner.pause.set_sensitive(row.can_pause);
        inner.background.set_visible(row.active);
        inner.cancel.set_visible(row.active);
        inner.cancel.set_sensitive(row.can_cancel);
        inner.close_at_end.set_visible(row.active);
        let received = !row.active && !row.sending && row.succeeded && row.path.is_some();
        let is_dir = row.path.as_ref().is_some_and(|path| path.is_dir());
        inner.open.set_visible(received && !is_dir);
        inner.open_folder.set_visible(received);
        inner.close.set_visible(!row.active);
        if lost_focus && row.active {
            ask::focus(&inner.window, &inner.background);
        }
    }

    /// Says `text` when the user is in this window.
    pub fn say(&self, text: &str) {
        speech::say(&self.0.window, text);
    }
}

fn wrapped(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .build()
}

/// A label of the shared table as GTK takes it, with its access key noted.
fn shared(keys: &mut Keys, text: &str) -> String {
    let text = label(text);
    keys.keep(&text);
    text
}
