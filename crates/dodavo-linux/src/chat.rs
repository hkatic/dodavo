//! Chat: one window for each person, as on Windows (`src/ui/chat.rs`). The
//! library holds the conversations (`crates/dodavo-ffi/src/core/chat.rs`);
//! this shows the one that is open.
//!
//! A message that arrives while the user is in the window is said aloud, a
//! moment after the last one, all that came together; elsewhere the
//! notification tells of it, and never both.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use dodavo_core::i18n::{linux_tr, tr};
use gtk::{gdk, glib};
use serde::Deserialize;
use serde_json::json;

use crate::{
    app,
    ask::{self, Kind},
    bridge::{self, ChatEntry},
    keys::Keys,
    recipient, speech,
    text::name,
};

/// What arrived is said once nothing more has come for this long.
const SAY_AFTER: Duration = Duration::from_millis(300);
/// A screen reader tells of a window that came to the front for about this
/// long; what is said meanwhile would take the place of that, or be lost.
const DESCRIBED_FOR: Duration = Duration::from_secs(2);

/// A chat as the library gives it to its window (see `ChatOut`).
#[derive(Debug, Clone, Default, Deserialize)]
struct Info {
    peer: String,
    name: String,
    known: bool,
    title: String,
    warning: Option<String>,
    entries: Vec<ChatEntry>,
    seq: u64,
    max_chars: usize,
}

struct Inner {
    window: adw::Window,
    info: RefCell<Info>,
    /// The messages, as the rows of the list show them, one for one.
    entries: RefCell<Vec<ChatEntry>>,
    seq: Cell<u64>,
    warning: gtk::Label,
    add: gtk::Button,
    list: gtk::ListBox,
    scroller: gtk::ScrolledWindow,
    field: gtk::Entry,
    status: gtk::Label,
    delete: gtk::Button,
    /// What arrived and was not said yet.
    unspoken: RefCell<Vec<String>>,
    speaking: RefCell<Option<glib::SourceId>>,
    /// "… is typing", held back while a message is about to be said.
    typing_waiting: RefCell<Option<String>>,
    shows_typing: Cell<bool>,
    /// Until when the screen reader tells of the window itself.
    described_until: Cell<Instant>,
    /// What the user last told the other side about typing.
    told_typing: Cell<bool>,
}

#[derive(Clone)]
pub struct Chat(Rc<Inner>);

impl Chat {
    /// Opens the window of the chat with `peer`. None when there can be no
    /// chat with them (it is no Contact ID).
    pub fn open(application: &adw::Application, peer: &str, known_as: &str) -> Option<Chat> {
        let answer = bridge::call("chat_open", json!({ "peer": peer, "name": known_as }));
        let info: Info = serde_json::from_value(answer).ok()?;
        let window = adw::Window::builder()
            .application(application)
            .title(&info.title)
            .default_width(520)
            .default_height(560)
            .build();
        let mut keys = Keys::default();

        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .margin_top(6)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        let warning = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .build();
        let add = ask::button(&mut keys, linux_tr!(chat_add));
        add.set_halign(gtk::Align::Start);
        content.append(&warning);
        content.append(&add);

        let list_label = gtk::Label::builder()
            .label(keys.label(&format!("{}:", linux_tr!(chat_history_label))))
            .use_underline(true)
            .xalign(0.0)
            .build();
        // No selection: one that follows the newest message would be read
        // out by a screen reader each time, beside what is said of it.
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .build();
        list.add_css_class("boxed-list");
        speech::labelled(&list_label, &list);
        ask::tab_leaves(&list);
        // The conversation is entered at its end, or where the user was.
        list.connect_mnemonic_activate(|list, _| {
            let last = (0..).map_while(|index| list.row_at_index(index)).last();
            if let Some(row) = list.focus_child().or(last.map(|row| row.upcast())) {
                row.grab_focus();
            }
            glib::Propagation::Stop
        });
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .focusable(false)
            .vexpand(true)
            .child(&list)
            .build();
        content.append(&list_label);
        content.append(&scroller);

        let field_label = gtk::Label::builder()
            .label(keys.label(linux_tr!(chat_message_label)))
            .use_underline(true)
            .xalign(0.0)
            .build();
        let field = gtk::Entry::builder()
            .hexpand(true)
            .max_length(info.max_chars.min(i32::MAX as usize) as i32)
            .activates_default(true)
            .build();
        speech::labelled(&field_label, &field);
        let send = ask::button(&mut keys, linux_tr!(send_action));
        send.add_css_class("suggested-action");
        let field_row = gtk::Box::builder().spacing(6).build();
        field_row.append(&field);
        field_row.append(&send);
        content.append(&field_label);
        content.append(&field_row);

        let status = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .build();
        status.add_css_class("dim-label");
        content.append(&status);

        let delete = ask::button(&mut keys, linux_tr!(chat_delete));
        let block = ask::button(&mut keys, linux_tr!(block));
        let buttons = gtk::Box::builder().spacing(6).build();
        buttons.append(&delete);
        buttons.append(&block);
        content.append(&buttons);

        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&content));
        window.set_content(Some(&view));
        window.set_default_widget(Some(&send));
        ask::focus(&window, &field);

        let this = Chat(Rc::new(Inner {
            window,
            entries: RefCell::new(Vec::new()),
            seq: Cell::new(0),
            info: RefCell::new(info),
            warning,
            add: add.clone(),
            list,
            scroller,
            field,
            status,
            delete: delete.clone(),
            unspoken: RefCell::new(Vec::new()),
            speaking: RefCell::new(None),
            typing_waiting: RefCell::new(None),
            shows_typing: Cell::new(false),
            described_until: Cell::new(Instant::now()),
            told_typing: Cell::new(false),
        }));
        let info = this.0.info.borrow().clone();
        this.show(info);

        let that = this.clone();
        send.connect_clicked(move |_| that.send());
        let that = this.clone();
        add.connect_clicked(move |_| that.add_to_recipients());
        let that = this.clone();
        delete.connect_clicked(move |_| that.delete());
        let that = this.clone();
        block.connect_clicked(move |_| that.block());
        let that = this.clone();
        this.0.field.connect_changed(move |field| {
            that.tell_typing(!field.text().is_empty());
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
        let that = this.clone();
        shortcuts.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string("<Control>b"),
            Some(gtk::CallbackAction::new(move |_, _| {
                that.block();
                glib::Propagation::Stop
            })),
        ));
        this.0.window.add_controller(shortcuts);
        // Ctrl+C in the conversation copies the message that the user is at.
        let copy = gtk::ShortcutController::new();
        let that = this.clone();
        copy.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string("<Control>c"),
            Some(gtk::CallbackAction::new(move |_, _| {
                that.copy_selected();
                glib::Propagation::Stop
            })),
        ));
        this.0.list.add_controller(copy);

        let that = this.clone();
        this.0.window.connect_is_active_notify(move |window| {
            if window.is_active() {
                that.0.described_until.set(Instant::now() + DESCRIBED_FOR);
                app::app().withdraw(app::Tell::Chat(that.peer(), String::new()));
            } else {
                // The user went elsewhere: they are not typing here now.
                that.tell_typing(false);
            }
        });
        let that = this.clone();
        this.0.window.connect_close_request(move |_| {
            if let Some(timer) = that.0.speaking.take() {
                timer.remove();
            }
            let peer = that.peer();
            bridge::call("chat_closed", json!({ "peer": peer }));
            app::app().chat_closed(&peer);
            glib::Propagation::Proceed
        });
        Some(this)
    }

    pub fn peer(&self) -> String {
        self.0.info.borrow().peer.clone()
    }

    pub fn present(&self) {
        ask::present_with(&self.0.window, None);
    }

    /// Shows the window, if it does not show yet, without taking the focus.
    pub fn show_unfocused(&self) {
        if !self.0.window.is_visible() {
            ask::show_unfocused(&self.0.window);
        }
    }

    pub fn close(&self) {
        self.0.window.close();
    }

    /// Whether the user is in this window.
    pub fn is_front(&self) -> bool {
        self.0.window.is_active()
    }

    /// Shows who the chat is with, and its messages, as the library has them.
    fn show(&self, info: Info) {
        let inner = &self.0;
        inner.window.set_title(Some(&info.title));
        inner
            .warning
            .set_label(info.warning.as_deref().unwrap_or(""));
        inner.warning.set_visible(info.warning.is_some());
        inner.add.set_visible(!info.known);
        while let Some(row) = inner.list.row_at_index(0) {
            inner.list.remove(&row);
        }
        for entry in &info.entries {
            inner.list.append(&self.row(entry, &info.name));
        }
        // An empty list is no place for the focus.
        ask::list_takes_focus(&inner.list, !info.entries.is_empty());
        inner.entries.replace(info.entries.clone());
        inner.seq.set(info.seq);
        inner.unspoken.borrow_mut().clear();
        inner.delete.set_sensitive(!info.entries.is_empty());
        inner.info.replace(info);
        self.to_last();
    }

    /// Reads the chat again: who it is with may have changed, or it was
    /// deleted.
    pub fn reload(&self) {
        let answer = bridge::call("chat_open", json!({ "peer": self.peer() }));
        if let Ok(info) = serde_json::from_value::<Info>(answer) {
            let at_delete = gtk::prelude::GtkWindowExt::focus(&self.0.window)
                .is_some_and(|widget| widget == *self.0.delete.upcast_ref::<gtk::Widget>());
            let empty = info.entries.is_empty();
            self.show(info);
            if empty && at_delete {
                ask::focus(&self.0.window, &self.0.field);
            }
        }
    }

    /// Who wrote a message and when: the time of day for today, and the date
    /// with it for another day.
    fn head(entry: &ChatEntry, their_name: &str) -> String {
        let time = glib::DateTime::from_unix_local(entry.time as i64).ok();
        let today = glib::DateTime::now_local().ok();
        let same_day = match (&time, &today) {
            (Some(a), Some(b)) => a.ymd() == b.ymd(),
            _ => false,
        };
        let format = if same_day { "%H:%M" } else { "%x %H:%M" };
        let time = time
            .and_then(|time| time.format(format).ok())
            .map(|text| text.to_string())
            .unwrap_or_default();
        if !entry.mine {
            linux_tr!(chat_head, name = their_name, time = time)
        } else if entry.failed {
            linux_tr!(chat_head_failed, time = time)
        } else {
            linux_tr!(chat_head_mine, time = time)
        }
    }

    /// A message as a screen reader reads it, and as it is copied.
    fn line(entry: &ChatEntry, their_name: &str) -> String {
        linux_tr!(
            chat_entry,
            head = Self::head(entry, their_name),
            text = entry.text
        )
    }

    fn row(&self, entry: &ChatEntry, their_name: &str) -> gtk::ListBoxRow {
        let head = gtk::Label::builder()
            .label(Self::head(entry, their_name))
            .xalign(0.0)
            .build();
        head.add_css_class("caption");
        head.add_css_class(if entry.failed { "error" } else { "dim-label" });
        let text = gtk::Label::builder()
            .label(&entry.text)
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .selectable(false)
            .build();
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(10)
            .margin_end(10)
            .build();
        content.append(&head);
        content.append(&text);
        // A screen reader reads the two lines of a row, one after the other.
        gtk::ListBoxRow::builder().child(&content).build()
    }

    /// Selects the last message and scrolls to it, so that the conversation
    /// is entered at its end.
    fn to_last(&self) {
        let count = self.0.entries.borrow().len() as i32;
        if count == 0 {
            return;
        }
        // Where Tab enters the list, without moving the focus there.
        if let Some(row) = self.0.list.row_at_index(count - 1) {
            self.0.list.set_focus_child(Some(&row));
        }
        // Once the new row has its place.
        let scroller = self.0.scroller.clone();
        glib::idle_add_local_once(move || {
            let adjustment = scroller.vadjustment();
            adjustment.set_value(adjustment.upper() - adjustment.page_size());
        });
    }

    /// Whether the user is reading the conversation: they stay where they are
    /// when a message comes.
    fn reading(&self) -> bool {
        gtk::prelude::GtkWindowExt::focus(&self.0.window)
            .is_some_and(|widget| widget.is_ancestor(&self.0.list))
    }

    /// Adds a message; the oldest `gone` leave (the library keeps so many).
    fn append(&self, entry: ChatEntry, gone: usize) {
        let reading = self.reading();
        let name = self.0.info.borrow().name.clone();
        {
            let mut entries = self.0.entries.borrow_mut();
            let leaving = gone.min(entries.len());
            for _ in 0..leaving {
                if let Some(row) = self.0.list.row_at_index(0) {
                    self.0.list.remove(&row);
                }
            }
            entries.drain(..leaving);
            self.0.list.append(&self.row(&entry, &name));
            ask::list_takes_focus(&self.0.list, true);
            entries.push(entry);
        }
        self.0.delete.set_sensitive(true);
        if !reading {
            self.to_last();
        }
    }

    fn copy_selected(&self) {
        let Some(row) = self
            .0
            .list
            .focus_child()
            .and_then(|child| child.downcast::<gtk::ListBoxRow>().ok())
        else {
            return;
        };
        let entries = self.0.entries.borrow();
        let Some(entry) = entries.get(row.index().max(0) as usize) else {
            return;
        };
        let name = self.0.info.borrow().name.clone();
        if let Some(display) = gdk::Display::default() {
            display.clipboard().set_text(&Self::line(entry, &name));
        }
        self.say(linux_tr!(chat_copied), true);
    }

    // What the library says.

    /// A message arrived.
    pub fn received(
        &self,
        seq: u64,
        entry: ChatEntry,
        gone: usize,
        said: String,
        problem: Option<String>,
    ) {
        // A window that opened for this message has it already.
        if seq > self.0.seq.get() {
            self.0.seq.set(seq);
            self.append(entry, gone);
        }
        {
            let mut unspoken = self.0.unspoken.borrow_mut();
            unspoken.push(said);
            unspoken.extend(problem);
        }
        // Whoever wrote is not typing any more.
        self.0.typing_waiting.take();
        // Said once no more has come for a moment, all at once.
        if let Some(timer) = self.0.speaking.take() {
            timer.remove();
        }
        let this = self.clone();
        let timer = glib::timeout_add_local_once(SAY_AFTER, move || {
            this.0.speaking.take();
            this.speak();
        });
        self.0.speaking.replace(Some(timer));
    }

    /// A message of the user's is in the chat.
    pub fn added(&self, seq: u64, entry: ChatEntry, gone: usize, problem: Option<String>) {
        if seq > self.0.seq.get() {
            self.0.seq.set(seq);
            self.append(entry, gone);
            self.to_last();
        }
        if let Some(problem) = problem {
            self.say(&problem, true);
        }
    }

    /// A message of the user's was not delivered.
    pub fn failed(&self, seq: u64, index: Option<usize>, text: &str, said: &str) {
        if seq > self.0.seq.get()
            && let Some(index) = index
        {
            self.0.seq.set(seq);
            let name = self.0.info.borrow().name.clone();
            let mut entries = self.0.entries.borrow_mut();
            if let Some(entry) = entries.get_mut(index) {
                entry.failed = true;
                let reading = self.reading();
                let at = self
                    .0
                    .list
                    .focus_child()
                    .and_then(|child| child.downcast::<gtk::ListBoxRow>().ok())
                    .map(|row| row.index());
                if let Some(old) = self.0.list.row_at_index(index as i32) {
                    self.0.list.remove(&old);
                }
                self.0.list.insert(&self.row(entry, &name), index as i32);
                // A user who was at that message stays at it.
                if reading
                    && at == Some(index as i32)
                    && let Some(row) = self.0.list.row_at_index(index as i32)
                {
                    row.grab_focus();
                }
            }
        }
        // Back into the field, to send it again, unless the user is writing
        // the next one.
        if self.0.field.text().is_empty() {
            self.0.field.set_text(text);
            self.0.field.set_position(-1);
        }
        self.say(said, true);
    }

    /// The other person is typing, which `text` says, or has stopped. Returns
    /// whether the sound for it plays: when the window in front says it.
    pub fn typing(&self, text: Option<String>, aloud: bool) -> bool {
        let Some(text) = text else {
            self.0.typing_waiting.take();
            if self.0.shows_typing.get() {
                self.say("", false);
            }
            return false;
        };
        // Not over a message that is about to be said.
        if !self.0.unspoken.borrow().is_empty() {
            self.0.typing_waiting.replace(Some(text));
            return false;
        }
        let front = self.is_front();
        self.say(&text, aloud && front);
        self.0.shows_typing.set(true);
        aloud && front
    }

    /// Says what arrived since the last time.
    fn speak(&self) {
        let text = self.0.unspoken.take().join("  ");
        if text.is_empty() {
            return;
        }
        self.say(&text, true);
        // Someone who went on writing meanwhile: the line says so, quietly,
        // now that the message is said. The conversation has the message.
        if let Some(typing) = self.0.typing_waiting.take() {
            self.0.status.set_label(&typing);
            self.0.shows_typing.set(true);
        }
    }

    /// Puts `text` into the status line, and has the screen reader say it
    /// when `aloud`, if the user is in this window: after the screen reader
    /// has told of the window.
    fn say(&self, text: &str, aloud: bool) {
        self.0.shows_typing.set(false);
        self.0.status.set_label(text);
        if !aloud || text.is_empty() || !self.is_front() {
            return;
        }
        let wait = self
            .0
            .described_until
            .get()
            .saturating_duration_since(Instant::now());
        if wait.is_zero() {
            speech::say(&self.0.window, text);
            return;
        }
        let this = self.clone();
        let text = text.to_string();
        glib::timeout_add_local_once(wait, move || {
            if this.is_front() {
                speech::say(&this.0.window, &text);
            }
        });
    }

    // What the user does.

    /// Tells the other side that the user is writing, or has stopped; the
    /// library decides how often that goes out.
    fn tell_typing(&self, on: bool) {
        if on || self.0.told_typing.get() {
            self.0.told_typing.set(on);
            bridge::call("chat_typing", json!({ "peer": self.peer(), "on": on }));
        }
    }

    fn send(&self) {
        let text = self.0.field.text().trim().to_string();
        ask::focus(&self.0.window, &self.0.field);
        if text.is_empty() {
            return;
        }
        let answer = bridge::call("chat_send", json!({ "peer": self.peer(), "text": text }));
        if let Some(error) = bridge::text_of(&answer, "error") {
            ask::alert(Some(self.0.window.upcast_ref()), &error);
            return;
        }
        self.0.field.set_text("");
        self.say("", false);
    }

    fn add_to_recipients(&self) {
        let info = self.0.info.borrow().clone();
        let this = self.clone();
        recipient::propose(
            self.0.window.upcast_ref(),
            &info.name,
            &info.peer,
            // With another Contact ID written there, it is another person who
            // became a recipient, and this chat stays as it is.
            move || this.reload(),
        );
    }

    /// Blocks the other person, if the user confirms it, which closes the
    /// chat.
    fn block(&self) {
        let info = self.0.info.borrow().clone();
        let text = format!(
            "{}\n\n{}",
            linux_tr!(block_confirm, name = info.name),
            if info.known {
                linux_tr!(block_recipient_text, settings = linux_tr!(settings_title))
            } else {
                linux_tr!(block_text, settings = linux_tr!(settings_title))
            }
        );
        ask::confirm(
            Some(self.0.window.upcast_ref()),
            &text,
            linux_tr!(block),
            Kind::Destructive,
            move || {
                let answer = bridge::call(
                    "block",
                    json!({ "name": info.name, "contact_id": info.peer }),
                );
                let app = app::app();
                app.sender_blocked(&answer);
                app.close_chat(&info.peer);
            },
        );
    }

    fn delete(&self) {
        let info = self.0.info.borrow().clone();
        let this = self.clone();
        ask::confirm(
            Some(self.0.window.upcast_ref()),
            &format!(
                "{}\n\n{}",
                linux_tr!(chat_delete_confirm, name = info.name),
                linux_tr!(chat_delete_text)
            ),
            linux_tr!(delete),
            Kind::Destructive,
            move || {
                let answer = bridge::call("chat_delete", json!({ "peer": info.peer }));
                if let Some(error) = bridge::text_of(&answer, "error") {
                    ask::alert(Some(this.0.window.upcast_ref()), &error);
                    return;
                }
                this.reload();
                ask::focus(&this.0.window, &this.0.field);
                // Once the question is gone: what is said as it closes is
                // lost.
                let that = this.clone();
                glib::timeout_add_local_once(Duration::from_millis(500), move || {
                    that.say(linux_tr!(chat_deleted), true);
                });
            },
        );
    }
}

/// Ctrl+M with several recipients: one message, which each of them gets as a
/// message of its own.
pub fn message_several(parent: &gtk::Window, peers: Vec<(String, String)>, max_chars: usize) {
    let dialog = adw::Dialog::builder()
        .title(linux_tr!(several_title))
        .content_width(480)
        .build();
    let mut keys = Keys::default();
    let cancel = ask::button(&mut keys, tr!(cancel));
    let send = ask::button(&mut keys, linux_tr!(send_action));
    send.add_css_class("suggested-action");
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    header.pack_start(&cancel);
    header.pack_end(&send);

    let names: Vec<&str> = peers.iter().map(|(_, name)| name.as_str()).collect();
    let group = adw::PreferencesGroup::builder()
        // A group's title is markup, and a name may have `&` or `<` in it.
        .title(glib::markup_escape_text(&linux_tr!(
            several_to,
            names = names.join(", ")
        )))
        .description(linux_tr!(several_note))
        .build();
    let field = adw::EntryRow::builder()
        .title(name(linux_tr!(chat_message_label)))
        .activates_default(true)
        .build();
    // The row's own limit came with libadwaita 1.6; its text widget has one.
    if let Some(text) = field
        .delegate()
        .and_then(|d| d.downcast::<gtk::Text>().ok())
    {
        text.set_max_length(max_chars.min(i32::MAX as usize) as i32);
    }
    group.add(&field);
    let page = adw::PreferencesPage::new();
    page.add(&group);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&page));
    dialog.set_child(Some(&view));
    dialog.set_default_widget(Some(&send));
    dialog.set_focus(Some(&field));

    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| {
            dialog.close();
        });
    }
    let that = dialog.clone();
    let window = parent.clone();
    send.connect_clicked(move |_| {
        let text = field.text().trim().to_string();
        if text.is_empty() {
            field.grab_focus();
            return;
        }
        let ids: Vec<&str> = peers.iter().map(|(id, _)| id.as_str()).collect();
        let answer = bridge::call(
            "chat_send_several",
            json!({ "peer_ids": ids, "text": text }),
        );
        if let Some(error) = bridge::text_of(&answer, "error") {
            ask::alert(Some(&window), &error);
            return;
        }
        that.close();
        app::app().main().clear_checks();
    });
    ask::present(&dialog, Some(parent));
}
