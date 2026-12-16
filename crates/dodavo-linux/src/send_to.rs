//! "Send with Dodavo": items that came from outside the program, from a
//! file manager's menu or the command line (`--send`), wait here until the
//! user chooses who receives them, as on Windows (`src/ui/send_to.rs`).
//!
//! Nothing is sent before the user chooses Send, so a start with `--send`
//! can only open this window. Each item is a transfer of its own, and with
//! several recipients each of them gets one.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use dodavo_core::i18n::{linux_tr, tr, trn};
use gtk::glib;
use serde_json::Value;

use crate::{
    app, ask, bridge,
    keys::Keys,
    main_window::Contact,
    recipient, speech,
    text::{label, plain},
};

struct Line {
    contact: Contact,
    row: gtk::ListBoxRow,
    check: gtk::CheckButton,
}

struct Inner {
    window: adw::Window,
    paths: RefCell<Vec<PathBuf>>,
    count: gtk::Label,
    items: gtk::ListBox,
    prompt: gtk::Label,
    recipients_label: gtk::Label,
    recipients: gtk::ListBox,
    scroller: gtk::ScrolledWindow,
    lines: RefCell<Vec<Line>>,
    send: gtk::Button,
    add: gtk::Button,
    /// The window said what it is for.
    said: Cell<bool>,
    /// The recipients were read once.
    loaded: Cell<bool>,
}

#[derive(Clone)]
pub struct SendTo(Rc<Inner>);

impl SendTo {
    pub fn new(application: &adw::Application, paths: Vec<PathBuf>) -> SendTo {
        let window = adw::Window::builder()
            .application(application)
            .title(linux_tr!(send_with))
            .default_width(480)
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
        let count = wrapped("");
        count.add_css_class("title-4");
        content.append(&count);

        let items_label = gtk::Label::builder()
            .label(shared(&mut keys, tr!(send_to_items_label)))
            .use_underline(true)
            .xalign(0.0)
            .build();
        let items = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .build();
        items.add_css_class("boxed-list");
        speech::labelled_list(&items_label, &items);
        let items_scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .min_content_height(80)
            .max_content_height(110)
            .propagate_natural_height(true)
            .focusable(false)
            .child(&items)
            .build();
        content.append(&items_label);
        content.append(&items_scroller);

        let prompt = wrapped("");
        prompt.set_margin_top(6);
        content.append(&prompt);
        let recipients_label = gtk::Label::builder()
            .label(shared(&mut keys, tr!(send_to_recipient_label)))
            .use_underline(true)
            .xalign(0.0)
            .build();
        let recipients = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Browse)
            .build();
        recipients.add_css_class("boxed-list");
        speech::labelled_list(&recipients_label, &recipients);
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .min_content_height(160)
            .max_content_height(160)
            .focusable(false)
            .child(&recipients)
            .build();
        content.append(&recipients_label);
        content.append(&scroller);

        let add = ask::shared_button(&mut keys, tr!(add_recipient));
        let send = ask::shared_button(&mut keys, tr!(send_to_send));
        send.add_css_class("suggested-action");
        let cancel = ask::shared_button(&mut keys, tr!(cancel));
        let buttons = gtk::Box::builder().spacing(6).margin_top(12).build();
        buttons.append(&add);
        let end = gtk::Box::builder()
            .spacing(6)
            .hexpand(true)
            .halign(gtk::Align::End)
            .build();
        end.append(&cancel);
        end.append(&send);
        buttons.append(&end);
        content.append(&buttons);

        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&content));
        window.set_content(Some(&view));
        window.set_default_widget(Some(&send));

        let this = SendTo(Rc::new(Inner {
            window,
            paths: RefCell::new(Vec::new()),
            count,
            items,
            prompt,
            recipients_label,
            recipients,
            scroller,
            lines: RefCell::new(Vec::new()),
            send: send.clone(),
            add: add.clone(),
            said: Cell::new(false),
            loaded: Cell::new(false),
        }));
        this.reload(None);
        this.add_items(paths);
        this.focus_first();

        // Enter and Space on a recipient check or clear its box, as in the
        // main window.
        this.0.recipients.connect_row_activated(|_, row| {
            if let Some(check) = check_of(row) {
                check.set_active(!check.is_active());
            }
        });
        let that = this.clone();
        send.connect_clicked(move |_| that.send());
        let that = this.clone();
        cancel.connect_clicked(move |_| that.0.window.close());
        let that = this.clone();
        add.connect_clicked(move |_| {
            let then = that.clone();
            recipient::propose(that.0.window.upcast_ref(), "", "", move || {
                // The newest recipient is the one meant.
                then.reload_selecting_new();
            });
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
        this.0.window.connect_is_active_notify(move |window| {
            if !window.is_active() {
                return;
            }
            // The recipients may have changed in another window meanwhile.
            that.reload(None);
            if !that.0.said.replace(true) {
                let that = that.clone();
                glib::timeout_add_local_once(Duration::from_millis(600), move || {
                    if that.0.window.is_active() {
                        speech::say(&that.0.window, &that.summary());
                    }
                });
            }
        });
        this.0.window.connect_close_request(|_| {
            app::app().send_to_closed();
            glib::Propagation::Proceed
        });
        this
    }

    pub fn window(&self) -> &adw::Window {
        &self.0.window
    }

    /// What the window says when it opens: how many items, and what to do.
    fn summary(&self) -> String {
        format!("{} {}", self.0.count.label(), self.0.prompt.label())
    }

    /// More items for the same window: ones that are there already are not
    /// added twice.
    pub fn add_items(&self, paths: Vec<PathBuf>) {
        let mut all = self.0.paths.borrow_mut();
        let before = all.len();
        for path in paths {
            if !all.contains(&path) {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                let text = gtk::Label::builder()
                    .label(&name)
                    .xalign(0.0)
                    .ellipsize(gtk::pango::EllipsizeMode::Middle)
                    .margin_top(6)
                    .margin_bottom(6)
                    .margin_start(10)
                    .margin_end(10)
                    .tooltip_text(path.display().to_string())
                    .build();
                self.0
                    .items
                    .append(&gtk::ListBoxRow::builder().child(&text).build());
                all.push(path);
            }
        }
        let n = all.len() as u64;
        self.0.count.set_label(&trn!(send_to_count, n));
        let added = all.len() != before && before != 0;
        drop(all);
        if added && self.0.window.is_active() {
            speech::say(&self.0.window, &self.0.count.label());
        }
    }

    /// Reads the recipients again, keeping the boxes that are checked and
    /// the row that is selected, or selecting the recipient `select`.
    fn reload(&self, select: Option<&str>) {
        let contacts: Vec<Contact> =
            serde_json::from_value(bridge::call("contacts", Value::Null)).unwrap_or_default();
        {
            let lines = self.0.lines.borrow();
            let same = lines.len() == contacts.len()
                && lines.iter().zip(&contacts).all(|(line, contact)| {
                    line.contact.id == contact.id && line.contact.name == contact.name
                });
            if same && select.is_none() && self.0.loaded.replace(true) {
                return;
            }
        }
        let checked: Vec<String> = self
            .0
            .lines
            .borrow()
            .iter()
            .filter(|line| line.check.is_active())
            .map(|line| line.contact.id.clone())
            .collect();
        let selected = select.map(str::to_string).or_else(|| {
            let row = self.0.recipients.selected_row()?;
            let lines = self.0.lines.borrow();
            let line = lines.iter().find(|line| line.row == row)?;
            Some(line.contact.id.clone())
        });
        let had_focus = gtk::prelude::GtkWindowExt::focus(&self.0.window)
            .is_some_and(|widget| widget.is_ancestor(&self.0.recipients));
        for line in self.0.lines.take() {
            self.0.recipients.remove(&line.row);
        }
        let mut lines = Vec::with_capacity(contacts.len());
        for contact in contacts {
            let check = gtk::CheckButton::builder()
                .valign(gtk::Align::Center)
                // Not a place for the focus, nor a way to one: a box that
                // only is not focusable still answers Tab as if the focus
                // had moved to it, and Tab then never leaves the row.
                .focusable(false)
                .can_focus(false)
                .active(checked.iter().any(|id| *id == contact.id))
                .build();
            let name = gtk::Label::builder()
                .label(&contact.name)
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            let content = gtk::Box::builder()
                .spacing(12)
                .margin_top(8)
                .margin_bottom(8)
                .margin_start(12)
                .margin_end(12)
                .build();
            content.append(&check);
            content.append(&name);
            let row = gtk::ListBoxRow::builder().child(&content).build();
            self.0.recipients.append(&row);
            lines.push(Line {
                contact,
                row,
                check,
            });
        }
        let any = !lines.is_empty();
        ask::list_takes_focus(&self.0.recipients, any);
        self.0.recipients_label.set_visible(any);
        self.0.scroller.set_visible(any);
        self.0.send.set_sensitive(any);
        self.0.prompt.set_label(&if any {
            linux_tr!(pick_recipient_text).to_string()
        } else {
            format!(
                "{} {}",
                linux_tr!(no_recipients_title),
                linux_tr!(no_recipients_text)
            )
        });
        let target = lines
            .iter()
            .find(|line| selected.as_deref() == Some(line.contact.id.as_str()))
            .or(lines.first())
            .map(|line| line.row.clone());
        self.0.lines.replace(lines);
        if let Some(row) = target {
            self.0.recipients.select_row(Some(&row));
            if had_focus || select.is_some() {
                ask::focus(&self.0.window, &row);
            }
        }
    }

    /// After Add Recipient: the list with the recipient that is new in it
    /// selected.
    fn reload_selecting_new(&self) {
        let known: Vec<String> = self
            .0
            .lines
            .borrow()
            .iter()
            .map(|line| line.contact.id.clone())
            .collect();
        let contacts: Vec<Contact> =
            serde_json::from_value(bridge::call("contacts", Value::Null)).unwrap_or_default();
        let new = contacts
            .iter()
            .find(|contact| !known.contains(&contact.id))
            .map(|contact| contact.id.clone());
        match new {
            Some(id) => self.reload(Some(&id)),
            None => self.reload(None),
        }
    }

    /// The focus starts at the recipients, or at Add Recipient… while there
    /// are none.
    fn focus_first(&self) {
        match self
            .0
            .recipients
            .selected_row()
            .or_else(|| self.0.recipients.row_at_index(0))
        {
            Some(row) => ask::focus(&self.0.window, &row),
            None => ask::focus(&self.0.window, &self.0.add),
        }
    }

    /// Whom the items go to: everyone whose box is checked, or the selected
    /// recipient when none is.
    fn chosen(&self) -> Vec<String> {
        let lines = self.0.lines.borrow();
        let checked: Vec<String> = lines
            .iter()
            .filter(|line| line.check.is_active())
            .map(|line| line.contact.id.clone())
            .collect();
        if !checked.is_empty() {
            return checked;
        }
        let selected = self.0.recipients.selected_row();
        lines
            .iter()
            .filter(|line| Some(&line.row) == selected.as_ref())
            .map(|line| line.contact.id.clone())
            .collect()
    }

    fn send(&self) {
        let ids = self.chosen();
        if ids.is_empty() {
            ask::alert(
                Some(self.0.window.upcast_ref()),
                &plain(tr!(select_recipient_first)),
            );
            return;
        }
        let paths = self.0.paths.take();
        self.0.window.close();
        app::app().send(ids, paths);
    }
}

fn check_of(row: &gtk::ListBoxRow) -> Option<gtk::CheckButton> {
    row.child()?.first_child()?.downcast().ok()
}

fn wrapped(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .build()
}
