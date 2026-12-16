//! Someone wants to send something: the Incoming Transfer window, as on
//! Windows (`src/ui/incoming.rs`).
//!
//! All the offers of one sender that wait for an answer share a window, with
//! one answer. Several selected items arrive as that many offers, and windows
//! of their own would open on top of each other: answering the one in front
//! would leave the others behind it, waiting unseen.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use dodavo_core::i18n::{linux_tr, tr};
use gtk::glib;
use serde::Deserialize;
use serde_json::json;

use crate::{
    app::{self, Tell},
    ask::{self, Kind},
    bridge::{self, Notice, Offer, Space},
    keys::Keys,
    speech,
    text::{label, plain},
};

/// An item that arrived more recently than this is not covered by Accept:
/// nobody can have seen it, and Enter may be on its way already. It stays in
/// the window.
const SEEN_AFTER: Duration = Duration::from_secs(1);
/// Offers of a selection arrive one by one; what the window says of them is
/// asked for, and said, once they have stopped coming.
const SETTLE_AFTER: Duration = Duration::from_millis(300);

/// What the library says of several offers together (see `OffersOut`).
#[derive(Debug, Default, Deserialize)]
struct Offers {
    headline: String,
    description: String,
    items: Vec<String>,
    over_limit: Option<String>,
    space: Space,
}

struct Inner {
    window: adw::Window,
    /// What the window opened with: who sends.
    offer: Offer,
    waiting: RefCell<Vec<(u64, Instant)>>,
    answered: Cell<bool>,
    /// Whether the sender is a recipient by now.
    known: Cell<bool>,
    /// An offer was added since the window last said what waits, with what
    /// tells of it elsewhere.
    added: RefCell<Option<(Notice, u64)>>,
    settle: RefCell<Option<glib::SourceId>>,
    /// A question is open over the window: a new offer gets its own.
    asking: Cell<bool>,
    headline: gtk::Label,
    description: gtk::Label,
    limit: gtk::Label,
    items_label: gtk::Label,
    items: gtk::ListBox,
    items_scroller: gtk::ScrolledWindow,
    warning: gtk::Label,
    add: gtk::CheckButton,
    dir: gtk::Entry,
    space: gtk::Label,
    accept: gtk::Button,
}

#[derive(Clone)]
pub struct Incoming(Rc<Inner>);

impl Incoming {
    pub fn new(application: &adw::Application, offer: &Offer) -> Incoming {
        let window = adw::Window::builder()
            .application(application)
            .title(tr!(incoming_title))
            .default_width(520)
            .resizable(false)
            .build();
        let mut keys = Keys::default();
        let shared = |keys: &mut Keys, text: &str| {
            let text = label(text);
            keys.keep(&text);
            text
        };

        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .margin_top(6)
            .margin_bottom(18)
            .margin_start(18)
            .margin_end(18)
            .build();
        let headline = wrapped(&offer.headline);
        headline.add_css_class("title-4");
        let description = wrapped(&offer.description);
        let limit = wrapped(offer.over_limit.as_deref().unwrap_or(""));
        limit.set_visible(offer.over_limit.is_some());
        content.append(&headline);
        content.append(&description);
        content.append(&limit);

        let items_label = gtk::Label::builder()
            .label(shared(&mut keys, tr!(incoming_items_label)))
            .use_underline(true)
            .xalign(0.0)
            .visible(false)
            .build();
        let items = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .build();
        items.add_css_class("boxed-list");
        speech::labelled_list(&items_label, &items);
        let items_scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .min_content_height(110)
            .max_content_height(110)
            .focusable(false)
            .child(&items)
            .visible(false)
            .build();
        content.append(&items_label);
        content.append(&items_scroller);

        let warning = wrapped(offer.unknown_warning.as_deref().unwrap_or(""));
        let add = gtk::CheckButton::builder()
            .label(shared(
                &mut keys,
                &tr!(add_to_recipients, name = offer.from_name),
            ))
            .use_underline(true)
            .build();
        let unknown = offer.unknown_warning.is_some() && offer.add_label.is_some();
        warning.set_visible(unknown);
        add.set_visible(unknown);
        content.append(&warning);
        content.append(&add);

        let dir_label = gtk::Label::builder()
            .label(shared(&mut keys, tr!(save_to)))
            .use_underline(true)
            .xalign(0.0)
            .build();
        let dir = gtk::Entry::builder()
            .text(offer.dir.display().to_string())
            .hexpand(true)
            .activates_default(true)
            .build();
        speech::labelled(&dir_label, &dir);
        let browse = ask::shared_button(&mut keys, tr!(browse));
        let dir_row = gtk::Box::builder().spacing(6).build();
        dir_row.append(&dir_label);
        dir_row.append(&dir);
        dir_row.append(&browse);
        content.append(&dir_row);
        let space = wrapped(&offer.space.text);
        space.add_css_class("dim-label");
        content.append(&space);

        let block = ask::shared_button(&mut keys, tr!(block_sender));
        let chat = ask::shared_button(&mut keys, tr!(chat_button));
        let accept = ask::shared_button(&mut keys, tr!(accept));
        accept.add_css_class("suggested-action");
        let decline = ask::shared_button(&mut keys, tr!(decline));
        let buttons = gtk::Box::builder().spacing(6).margin_top(12).build();
        buttons.append(&block);
        buttons.append(&chat);
        let end = gtk::Box::builder()
            .spacing(6)
            .hexpand(true)
            .halign(gtk::Align::End)
            .build();
        end.append(&decline);
        end.append(&accept);
        buttons.append(&end);
        content.append(&buttons);

        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&content));
        window.set_content(Some(&view));
        window.set_default_widget(Some(&accept));
        ask::focus(&window, &accept);

        let this = Incoming(Rc::new(Inner {
            window,
            offer: offer.clone(),
            waiting: RefCell::new(vec![(offer.id, Instant::now())]),
            answered: Cell::new(false),
            known: Cell::new(offer.known),
            added: RefCell::new(None),
            settle: RefCell::new(None),
            asking: Cell::new(false),
            headline,
            description,
            limit,
            items_label,
            items,
            items_scroller,
            warning,
            add,
            dir,
            space,
            accept: accept.clone(),
        }));

        let that = this.clone();
        browse.connect_clicked(move |_| that.browse());
        let that = this.clone();
        block.connect_clicked(move |_| that.block());
        let that = this.clone();
        chat.connect_clicked(move |_| {
            app::app().open_chat(&that.0.offer.from_id, &that.0.offer.from_name, true);
        });
        let that = this.clone();
        accept.connect_clicked(move |_| {
            let seen = that.seen(Instant::now());
            that.accept(seen, false);
        });
        let that = this.clone();
        decline.connect_clicked(move |_| that.0.window.close());
        // The space is told for the folder that is there now.
        let that = this.clone();
        this.0
            .dir
            .connect_changed(move |_| that.refresh_space(false));

        let shortcuts = gtk::ShortcutController::new();
        let that = this.clone();
        shortcuts.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string("Escape"),
            Some(gtk::CallbackAction::new(move |_, _| {
                that.0.window.close();
                glib::Propagation::Stop
            })),
        ));
        let that = this.clone();
        shortcuts.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string("<Control>b"),
            Some(gtk::CallbackAction::new(move |_, _| {
                that.block();
                glib::Propagation::Stop
            })),
        ));
        let that = this.clone();
        shortcuts.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string("<Control>m"),
            Some(gtk::CallbackAction::new(move |_, _| {
                app::app().open_chat(&that.0.offer.from_id, &that.0.offer.from_name, true);
                glib::Propagation::Stop
            })),
        ));
        this.0.window.add_controller(shortcuts);

        // Closing the window declines what still waits in it.
        let that = this.clone();
        this.0.window.connect_close_request(move |_| {
            that.closed();
            glib::Propagation::Proceed
        });
        // What the window asks is said once the user is in it: a screen
        // reader reads only its title and the button with the focus.
        let that = this.clone();
        let said = Cell::new(false);
        this.0.window.connect_is_active_notify(move |window| {
            if window.is_active() && !said.replace(true) {
                let that = that.clone();
                glib::timeout_add_local_once(Duration::from_millis(600), move || {
                    if that.0.window.is_active() {
                        speech::say(&that.0.window, &that.summary());
                    }
                });
            }
        });
        this
    }

    pub fn window(&self) -> &adw::Window {
        &self.0.window
    }

    pub fn present(&self) {
        self.0.window.present();
    }

    pub fn ids(&self) -> Vec<u64> {
        self.0.waiting.borrow().iter().map(|(id, _)| *id).collect()
    }

    pub fn has(&self, id: u64) -> bool {
        self.0
            .waiting
            .borrow()
            .iter()
            .any(|(other, _)| *other == id)
    }

    fn dir(&self) -> PathBuf {
        PathBuf::from(self.0.dir.text().as_str())
    }

    /// Everything the window says, as one text for a screen reader.
    fn summary(&self) -> String {
        let inner = &self.0;
        [
            &inner.headline,
            &inner.description,
            &inner.limit,
            &inner.warning,
            &inner.space,
        ]
        .iter()
        .filter(|label| label.is_visible())
        .map(|label| label.label().to_string())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
    }

    /// Whether `other` goes into this window: an offer of the same sender,
    /// while the window still waits for its answer and asks nothing (a window
    /// with a question open would hold the new offer up).
    pub fn takes(&self, other: &Offer) -> bool {
        !self.0.answered.get()
            && !self.0.asking.get()
            && self.0.window.is_visible()
            && other.from_id.eq_ignore_ascii_case(&self.0.offer.from_id)
    }

    /// Another offer of the same sender waits here too. `notice` tells of it
    /// while the window is not in front.
    pub fn add(&self, other: &Offer, notice: Notice) {
        self.0.waiting.borrow_mut().push((other.id, Instant::now()));
        self.0.added.replace(Some((notice, other.id)));
        self.changed();
    }

    /// The offer `id` waits no more: its sender gave up, or it was declined
    /// from elsewhere. The window closes when that was the last one.
    pub fn remove(&self, id: u64) {
        if !self.has(id) {
            return;
        }
        self.0
            .waiting
            .borrow_mut()
            .retain(|(other, _)| *other != id);
        if self.0.waiting.borrow().is_empty() {
            self.0.answered.set(true);
            self.0.window.close();
        } else {
            self.changed();
        }
    }

    /// What waits here has changed: the window says so once the changes stop.
    fn changed(&self) {
        if let Some(timer) = self.0.settle.take() {
            timer.remove();
        }
        let this = self.clone();
        let timer = glib::timeout_add_local_once(SETTLE_AFTER, move || {
            this.0.settle.take();
            this.settled();
        });
        self.0.settle.replace(Some(timer));
    }

    fn settled(&self) {
        if self.0.answered.get() || self.0.waiting.borrow().is_empty() {
            return;
        }
        self.show();
        let Some((notice, id)) = self.0.added.take() else {
            return;
        };
        // Where the user is, the screen reader says it; elsewhere the
        // notification does, and never both.
        if self.0.window.is_active() {
            speech::say(&self.0.window, &self.0.headline.label());
        } else {
            app::app().notify(&notice, Tell::Offer(id));
        }
    }

    /// Says what waits for an answer, and arranges the window for it.
    fn show(&self) {
        let answer = bridge::call("offers", json!({ "ids": self.ids(), "dir": self.dir() }));
        let Ok(info) = serde_json::from_value::<Offers>(answer) else {
            return;
        };
        let inner = &self.0;
        inner.headline.set_label(&info.headline);
        inner.description.set_label(&info.description);
        inner
            .limit
            .set_label(info.over_limit.as_deref().unwrap_or(""));
        inner.limit.set_visible(info.over_limit.is_some());
        inner.space.set_label(&info.space.text);
        // The focus must not stay in a list that goes away.
        let in_list = gtk::prelude::GtkWindowExt::focus(&inner.window)
            .is_some_and(|widget| widget.is_ancestor(&inner.items));
        while let Some(row) = inner.items.row_at_index(0) {
            inner.items.remove(&row);
        }
        for item in &info.items {
            let text = gtk::Label::builder()
                .label(item)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::Middle)
                .margin_top(6)
                .margin_bottom(6)
                .margin_start(10)
                .margin_end(10)
                .tooltip_text(item)
                .build();
            inner
                .items
                .append(&gtk::ListBoxRow::builder().child(&text).build());
        }
        let several = !info.items.is_empty();
        inner.items_label.set_visible(several);
        inner.items_scroller.set_visible(several);
        if in_list {
            ask::focus(&inner.window, &inner.accept);
        }
        let unknown = !inner.known.get() && inner.offer.add_label.is_some();
        inner.warning.set_visible(unknown);
        inner.add.set_visible(unknown);
    }

    /// The line about the free space, for the folder that is there now.
    fn refresh_space(&self, say: bool) {
        let answer = bridge::call("space", json!({ "ids": self.ids(), "dir": self.dir() }));
        if let Ok(space) = serde_json::from_value::<Space>(answer) {
            self.0.space.set_label(&space.text);
            if say {
                // After the screen reader has told where the focus went with
                // the dialog gone.
                let this = self.clone();
                glib::timeout_add_local_once(Duration::from_millis(1500), move || {
                    speech::say(&this.0.window, &this.0.space.label());
                });
            }
        }
    }

    fn browse(&self) {
        let this = self.clone();
        let window = self.0.window.clone().upcast::<gtk::Window>();
        self.0.asking.set(true);
        let done = self.clone();
        ask::pick_folder(
            Some(&window),
            tr!(pick_save_folder),
            Some(&self.dir()),
            move |dir| {
                this.0.dir.set_text(&dir.display().to_string());
                this.refresh_space(true);
            },
        );
        // The dialog is the system's: the window asks nothing by itself.
        done.0.asking.set(false);
    }

    /// What an Accept at `now` covers. The first item is what the window
    /// opened with, so it goes as a single offer always did.
    fn seen(&self, now: Instant) -> Vec<u64> {
        self.0
            .waiting
            .borrow()
            .iter()
            .enumerate()
            .filter(|(index, (_, since))| *index == 0 || now.duration_since(*since) >= SEEN_AFTER)
            .map(|(_, (id, _))| *id)
            .collect()
    }

    /// Accepts the offers `accepted` unless something stands in the way.
    /// `ignore_temp`: the user has heard of the temporary file that is too
    /// large for its drive, and goes on anyway.
    fn accept(&self, accepted: Vec<u64>, ignore_temp: bool) {
        let window = self.0.window.clone().upcast::<gtk::Window>();
        let check = bridge::call(
            "check_accept",
            json!({ "ids": accepted, "dir": self.dir(), "ignore_temp": ignore_temp }),
        );
        if let Some(problem) = bridge::text_of(&check, "problem") {
            ask::alert(Some(&window), &problem);
            return;
        }
        if let Some(warning) = bridge::text_of(&check, "temp_warning") {
            let (again, go_on) = (self.clone(), self.clone());
            let (ids_again, ids_on) = (accepted.clone(), accepted);
            ask::warn_about_temp(
                Some(&window),
                &warning,
                move || {
                    // With another folder for temporary files, the line about
                    // the space may say something else.
                    again.refresh_space(false);
                    again.accept(ids_again, false);
                },
                move || go_on.accept(ids_on, true),
            );
            return;
        }
        match bridge::text_of(&check, "confirm") {
            None => self.finish_accepting(accepted),
            Some(question) => {
                let this = self.clone();
                ask::confirm(
                    Some(&window),
                    &question,
                    linux_tr!(accept_anyway),
                    Kind::Plain,
                    move || this.finish_accepting(accepted),
                );
            }
        }
    }

    fn finish_accepting(&self, accepted: Vec<u64>) {
        let inner = &self.0;
        let offer = &inner.offer;
        if !inner.known.get() && inner.add.is_active() && offer.add_label.is_some() {
            // A name that is taken is not worth losing the transfer for: the
            // sender stays unknown, and can be added afterwards.
            let who = json!({ "name": offer.from_name, "contact_id": offer.from_id });
            let problem = bridge::text_of(&bridge::call("check_recipient", who.clone()), "problem")
                .or_else(|| bridge::text_of(&bridge::call("add_recipient", who), "error"));
            app::app().main().reload(None);
            // Should something stay in this window, this is settled now.
            if problem.is_none() {
                inner.known.set(true);
            }
        }
        app::app().expect_transfers();
        bridge::call("accept", json!({ "ids": accepted, "dir": self.dir() }));
        inner
            .waiting
            .borrow_mut()
            .retain(|(id, _)| !accepted.contains(id));
        for id in &accepted {
            app::app().withdraw(Tell::Offer(*id));
        }
        if inner.waiting.borrow().is_empty() {
            inner.answered.set(true);
            inner.window.close();
        } else {
            // What arrived a moment before the answer stays, to be seen.
            self.show();
            speech::say(&inner.window, &inner.headline.label());
        }
    }

    fn block(&self) {
        let offer = self.0.offer.clone();
        let text = format!(
            "{}\n\n{}",
            linux_tr!(block_confirm, name = offer.from_name),
            if self.0.known.get() {
                linux_tr!(block_recipient_text, settings = linux_tr!(settings_title))
            } else {
                linux_tr!(block_text, settings = linux_tr!(settings_title))
            }
        );
        let this = self.clone();
        ask::confirm(
            Some(self.0.window.upcast_ref()),
            &text,
            &plain(tr!(ctx_block)),
            Kind::Destructive,
            move || {
                let answer = bridge::call(
                    "block",
                    json!({ "name": offer.from_name, "contact_id": offer.from_id }),
                );
                // The library declined this sender's offers, and the windows
                // close with them.
                this.0.answered.set(true);
                app::app().sender_blocked(&answer);
                this.0.window.close();
            },
        );
    }

    /// The window is closing: what still waits in it is declined.
    fn closed(&self) {
        if let Some(timer) = self.0.settle.take() {
            timer.remove();
        }
        let ids = self.ids();
        if !self.0.answered.replace(true) {
            for id in &ids {
                bridge::call("decline", json!({ "id": id }));
            }
        }
        self.0.waiting.borrow_mut().clear();
        for id in ids {
            app::app().withdraw(Tell::Offer(id));
        }
        app::app().offer_window_closed(self);
    }

    pub fn same(&self, other: &Incoming) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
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
