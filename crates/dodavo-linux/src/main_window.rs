//! The main window: the recipients, what to send them, the menu bar and the
//! status, as the Windows program has them (`src/ui/main_window.rs`).

use std::{
    cell::RefCell,
    path::PathBuf,
    rc::{Rc, Weak},
};

use adw::prelude::*;
use dodavo_core::i18n::{linux_tr, tr, trn};
use gtk::{gdk, gio, glib};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    about,
    app::App,
    ask::{self, Kind},
    bridge,
    keys::Keys,
    recipient, speech,
    text::{label, plain},
};

/// A recipient as the library lists them.
#[derive(Debug, Clone, Deserialize)]
pub struct Contact {
    pub name: String,
    pub id: String,
    pub limit: Value,
}

struct Line {
    contact: Contact,
    row: gtk::ListBoxRow,
    check: gtk::CheckButton,
    state: gtk::Label,
}

struct Inner {
    app: Weak<App>,
    window: adw::ApplicationWindow,
    list: gtk::ListBox,
    status: gtk::Label,
    lines: RefCell<Vec<Line>>,
    /// Add Recipient…: where the focus is while there is no recipient.
    add: gtk::Button,
    transfers: gio::Menu,
    context: gtk::PopoverMenu,
}

#[derive(Clone)]
pub struct MainWindow(Rc<Inner>);

impl MainWindow {
    pub fn new(app: &Rc<App>) -> MainWindow {
        let title = app.title();
        let window = adw::ApplicationWindow::builder()
            .application(&app.gtk)
            .title(title)
            // As wide as the row of buttons is in this language.
            .default_width(-1)
            .default_height(520)
            .build();
        // Closing it only hides it while Dodavo keeps running (see `close`).
        window.set_hide_on_close(true);

        let transfers = gio::Menu::new();
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.add_top_bar(&gtk::PopoverMenuBar::from_model(Some(&menu_bar(
            &transfers,
        ))));

        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .margin_top(12)
            .margin_bottom(6)
            .margin_start(12)
            .margin_end(12)
            .build();
        let heading = gtk::Label::builder()
            .label(label(tr!(recipients_label)))
            .use_underline(true)
            .xalign(0.0)
            .build();
        content.append(&heading);

        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Browse)
            .activate_on_single_click(false)
            .build();
        list.add_css_class("boxed-list");
        speech::labelled_list(&heading, &list);
        let (empty_title, empty_text) = tr!(empty_list)
            .split_once('\n')
            .unwrap_or((tr!(empty_list), ""));
        list.set_placeholder(Some(
            &adw::StatusPage::builder()
                .icon_name("avatar-default-symbolic")
                .title(empty_title)
                .description(empty_text)
                .build(),
        ));
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .focusable(false)
            .vexpand(true)
            .child(&list)
            .build();
        content.append(&scroller);

        let buttons = gtk::Box::builder()
            .spacing(6)
            .margin_top(6)
            .homogeneous(false)
            .build();
        let mut add = None;
        for (text, action, suggested) in [
            (tr!(send_file), "win.send-file", true),
            (tr!(send_folder), "win.send-folder", false),
            (tr!(chat_recipient_button), "win.chat", false),
            (tr!(add_recipient), "win.add", false),
            (tr!(copy_my_id), "app.copy-id", false),
        ] {
            let button = gtk::Button::builder()
                .label(text)
                .action_name(action)
                .build();
            if suggested {
                button.add_css_class("suggested-action");
            }
            if action == "win.add" {
                add = Some(button.clone());
            }
            buttons.append(&button);
        }
        // The window opens as wide as the buttons need; in one that the
        // user made narrower, the row scrolls to the button with the focus.
        let button_scroller = gtk::ScrolledWindow::builder()
            .vscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_width(true)
            .focusable(false)
            .child(&buttons)
            .build();
        content.append(&button_scroller);
        view.set_content(Some(&content));

        let status = gtk::Label::builder()
            .label(app.status.borrow().as_str())
            .xalign(0.0)
            .wrap(true)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(12)
            .margin_end(12)
            .build();
        status.add_css_class("dim-label");
        view.add_bottom_bar(&status);
        window.set_content(Some(&view));

        let context = gtk::PopoverMenu::from_model(Some(&context_menu(0)));
        context.set_parent(&list);
        context.set_has_arrow(false);
        context.set_halign(gtk::Align::Start);

        let this = MainWindow(Rc::new(Inner {
            app: Rc::downgrade(app),
            window,
            list,
            status,
            lines: RefCell::new(Vec::new()),
            add: add.expect("the button exists"),
            transfers,
            context,
        }));
        this.add_actions(app);
        this.connect();
        this.reload(None);
        this.show_transfers();
        this.focus_list();
        this
    }

    fn app(&self) -> Rc<App> {
        self.0.app.upgrade().expect("the application is running")
    }

    pub fn window(&self) -> &adw::ApplicationWindow {
        &self.0.window
    }

    pub fn present(&self) {
        self.0.window.present();
    }

    /// Brings the window to the front with the leave that the desktop gave
    /// for it (see `ask::present_with`).
    pub fn present_with(&self, leave: Option<&str>) {
        ask::present_with(&self.0.window, leave);
    }

    /// The window, when it is on the screen.
    pub fn visible_window(&self) -> Option<gtk::Window> {
        self.0
            .window
            .is_visible()
            .then(|| self.0.window.clone().upcast())
    }

    pub fn set_status(&self, text: &str) {
        self.0.status.set_label(text);
        if self.0.window.is_active() {
            speech::say(&self.0.window, text);
        }
    }

    fn add_actions(&self, app: &Rc<App>) {
        let actions: [(&str, fn(&MainWindow)); 17] = [
            ("send-file", |w| w.pick(false)),
            ("send-folder", |w| w.pick(true)),
            ("add", |w| recipient::add(w)),
            ("edit", |w| w.edit()),
            ("remove", |w| w.remove()),
            ("block", |w| w.block()),
            ("chat", |w| w.chat()),
            ("no-transfers", |_| {}),
            ("preferences", |w| w.app().open_preferences()),
            ("about", |w| about::about(&w.app(), w.0.window.upcast_ref())),
            ("license", |w| {
                about::license(&w.app(), w.0.window.upcast_ref())
            }),
            ("log", |w| about::show_log(w.0.window.upcast_ref())),
            ("donate", |w| {
                about::donate(&w.app(), w.0.window.upcast_ref())
            }),
            ("change-id", |w| w.app().change_contact_id()),
            ("check-updates", |w| w.app().check_for_updates()),
            ("show-transfers", |w| w.app().show_transfers(None)),
            ("show-contact-transfers", |w| {
                if let Some(contact) = w.one() {
                    w.app().show_transfers(Some(&contact.id));
                }
            }),
        ];
        for (name, run) in actions {
            let action = gio::SimpleAction::new(name, None);
            let this = self.clone();
            action.connect_activate(move |_, _| {
                run(&this);
                this.leave_menu_bar();
            });
            self.0.window.add_action(&action);
        }
        let show = gio::SimpleAction::new("show-transfer", Some(glib::VariantTy::UINT64));
        let this = self.clone();
        show.connect_activate(move |_, id| {
            if let Some(id) = id.and_then(|id| id.get::<u64>()) {
                this.app().show_transfer(id);
            }
        });
        self.0.window.add_action(&show);
        for (action, keys) in [
            ("win.send-file", &["<Control>o"][..]),
            ("win.send-folder", &["<Control><Shift>o"]),
            ("win.chat", &["<Control>m"]),
            ("win.add", &["<Control>n"]),
            ("win.edit", &["F2"]),
            ("win.remove", &["Delete"]),
            ("win.block", &["<Control>b"]),
            ("win.preferences", &["<Control>comma"]),
            ("win.show-transfers", &["<Control>t"]),
        ] {
            app.gtk.set_accels_for_action(action, keys);
        }
    }

    fn connect(&self) {
        // Enter and Space on a recipient check or clear its box.
        self.0.list.connect_row_activated(|_, row| {
            if let Some(check) = check_of(row) {
                check.set_active(!check.is_active());
            }
        });

        // The menu of a recipient: the right mouse button, Shift+F10 and the
        // Menu key.
        let click = gtk::GestureClick::builder()
            .button(gdk::BUTTON_SECONDARY)
            .build();
        let this = self.clone();
        click.connect_pressed(move |_, _, x, y| {
            if let Some(row) = this.0.list.row_at_y(y as i32) {
                this.0.list.select_row(Some(&row));
                row.grab_focus();
            }
            this.show_context(Some((x, y)));
        });
        self.0.list.add_controller(click);
        let keys = gtk::ShortcutController::new();
        for trigger in ["Menu", "<Shift>F10"] {
            let this = self.clone();
            keys.add_shortcut(gtk::Shortcut::new(
                gtk::ShortcutTrigger::parse_string(trigger),
                Some(gtk::CallbackAction::new(move |_, _| {
                    this.show_context(None);
                    glib::Propagation::Stop
                })),
            ));
        }
        self.0.list.add_controller(keys);

        // Files and folders dropped on a recipient go to that one, and
        // dropped on a checked one, or elsewhere in the window, to the
        // chosen recipients: the checked ones, or the selected one.
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        let this = self.clone();
        drop.connect_drop(move |_, value, x, y| {
            let Ok(files) = value.get::<gdk::FileList>() else {
                return false;
            };
            let paths: Vec<PathBuf> = files.files().iter().filter_map(gio::File::path).collect();
            if paths.is_empty() {
                return false;
            }
            let onto = this
                .0
                .window
                .compute_point(&this.0.list, &gtk::graphene::Point::new(x as f32, y as f32))
                .filter(|point| (0.0..this.0.list.width() as f32).contains(&point.x()))
                .and_then(|point| this.0.list.row_at_y(point.y() as i32))
                .and_then(|row| {
                    let lines = this.0.lines.borrow();
                    let line = lines.iter().find(|line| line.row == row)?;
                    (!line.check.is_active()).then(|| line.contact.clone())
                });
            this.offer_items(paths, onto);
            true
        });
        self.0.window.add_controller(drop);

        let this = self.clone();
        self.0.window.connect_close_request(move |_| {
            let app = this.app();
            if app.keep_running.get() {
                // Hidden: Dodavo goes on receiving.
                app.hint_at_background();
                glib::Propagation::Proceed
            } else {
                app.quit();
                glib::Propagation::Stop
            }
        });
    }

    fn show_context(&self, at: Option<(f64, f64)>) {
        let Some(row) = self.0.list.selected_row() else {
            return;
        };
        let place = match at {
            Some((x, y)) => gdk::Rectangle::new(x as i32, y as i32, 1, 1),
            None => {
                let bounds = row.compute_bounds(&self.0.list);
                let (x, y, height) = bounds.map_or((0.0, 0.0, 0.0), |b| (b.x(), b.y(), b.height()));
                gdk::Rectangle::new(x as i32 + 24, (y + height) as i32, 1, 1)
            }
        };
        let running = self
            .selected()
            .map_or(0, |contact| self.app().count_with(&contact.id));
        self.0.context.set_menu_model(Some(&context_menu(running)));
        self.0.context.set_pointing_to(Some(&place));
        self.0.context.popup();
    }

    /// Reads the recipients again, keeping the checks, and selects the one
    /// with the Contact ID `select`, or the one that was selected.
    pub fn reload(&self, select: Option<&str>) {
        let contacts: Vec<Contact> =
            serde_json::from_value(bridge::call("contacts", Value::Null)).unwrap_or_default();
        let checked: Vec<String> = self
            .0
            .lines
            .borrow()
            .iter()
            .filter(|line| line.check.is_active())
            .map(|line| line.contact.id.clone())
            .collect();
        let selected = select
            .map(str::to_string)
            .or_else(|| self.selected().map(|contact| contact.id));
        let had_focus = gtk::prelude::GtkWindowExt::focus(&self.0.window)
            .is_some_and(|widget| widget.is_ancestor(&self.0.list));

        // Row by row: the list has other children (its placeholder, the
        // context menu), which `remove_all` would try to remove for ever.
        for line in self.0.lines.take() {
            self.0.list.remove(&line.row);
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
                .active(
                    checked
                        .iter()
                        .any(|id| id.eq_ignore_ascii_case(&contact.id)),
                )
                .build();
            let texts = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .valign(gtk::Align::Center)
                .hexpand(true)
                .build();
            let name = gtk::Label::builder()
                .label(&contact.name)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            let state = gtk::Label::builder()
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .visible(false)
                .build();
            state.add_css_class("dim-label");
            state.add_css_class("caption");
            texts.append(&name);
            texts.append(&state);
            let content = gtk::Box::builder()
                .spacing(12)
                .margin_top(8)
                .margin_bottom(8)
                .margin_start(12)
                .margin_end(12)
                .build();
            content.append(&check);
            content.append(&texts);
            let row = gtk::ListBoxRow::builder().child(&content).build();
            self.0.list.append(&row);
            lines.push(Line {
                contact,
                row,
                check,
                state,
            });
        }
        // An empty list is no place for the focus: Tab would end there, on
        // nothing, and the window would take no more keys.
        ask::list_takes_focus(&self.0.list, !lines.is_empty());
        let target = lines
            .iter()
            .find(|line| {
                selected
                    .as_deref()
                    .is_some_and(|id| id.eq_ignore_ascii_case(&line.contact.id))
            })
            .or(lines.first())
            .map(|line| line.row.clone());
        self.0.lines.replace(lines);
        if let Some(row) = target {
            self.0.list.select_row(Some(&row));
            if had_focus {
                row.grab_focus();
            }
        } else if had_focus {
            // The last recipient is gone: on to Add Recipient….
            self.focus_list();
        }
        self.show_transfers();
    }

    /// After a command from the menu bar that opened nothing in this
    /// window, the focus goes back into the window: the menu bar keeps it
    /// otherwise, and the next key would open a menu again.
    fn leave_menu_bar(&self) {
        let this = self.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || {
            let window = &this.0.window;
            let in_menu_bar = gtk::prelude::GtkWindowExt::focus(window).is_some_and(|widget| {
                widget.is_mapped()
                    && widget
                        .ancestor(gtk::PopoverMenuBar::static_type())
                        .is_some()
                    && widget.ancestor(gtk::Popover::static_type()).is_none()
            });
            if in_menu_bar && window.visible_dialog().is_none() {
                this.focus_list();
            }
        });
    }

    /// Moves the focus to the selected recipient, or to Add Recipient…
    /// while there is none. The window always has the focus somewhere: a
    /// dialog gives it back to where it was, and with nowhere to give it
    /// back to, the window would take no keys once the dialog has closed.
    pub fn focus_list(&self) {
        match self
            .0
            .list
            .selected_row()
            .or_else(|| self.0.list.row_at_index(0))
        {
            Some(row) => ask::focus(&self.0.window, &row),
            None => ask::focus(&self.0.window, &self.0.add),
        };
    }

    /// Shows what runs: beside each recipient, and in the Transfers menu.
    pub fn show_transfers(&self) {
        let app = self.app();
        for line in self.0.lines.borrow().iter() {
            let text = app.transfers_with(&line.contact.id);
            line.state.set_visible(!text.is_empty());
            line.state.set_label(&text);
        }
        self.0.transfers.remove_all();
        let rows = app.rows.borrow();
        let running: Vec<_> = rows.values().filter(|row| row.active).collect();
        if running.is_empty() {
            // An item that can be gone to and does nothing. A greyed-out
            // one is passed over by the keyboard, and a screen reader would
            // then say nothing at all of a menu that only has such items.
            self.0
                .transfers
                .append(Some(tr!(menu_no_transfers)), Some("win.no-transfers"));
        }
        for row in running {
            let text = tr!(transfer_menu_entry, name = row.peer, status = row.state);
            let item = gio::MenuItem::new(Some(&text.replace('_', "__")), None);
            item.set_action_and_target_value(Some("win.show-transfer"), Some(&row.id.to_variant()));
            self.0.transfers.append_item(&item);
        }
    }

    fn selected(&self) -> Option<Contact> {
        let row = self.0.list.selected_row()?;
        self.0
            .lines
            .borrow()
            .iter()
            .find(|line| line.row == row)
            .map(|line| line.contact.clone())
    }

    /// Who a send goes to: the recipients whose boxes are checked, or the
    /// selected one when none is. Says what is missing when there is nobody.
    fn recipients(&self) -> Option<Vec<Contact>> {
        let lines = self.0.lines.borrow();
        let checked: Vec<Contact> = lines
            .iter()
            .filter(|line| line.check.is_active())
            .map(|line| line.contact.clone())
            .collect();
        if !checked.is_empty() {
            return Some(checked);
        }
        let empty = lines.is_empty();
        drop(lines);
        match self.selected() {
            Some(contact) => Some(vec![contact]),
            None => {
                self.app().alert(if empty {
                    tr!(no_recipients_yet)
                } else {
                    tr!(select_recipient_first)
                });
                None
            }
        }
    }

    /// The selected recipient, for what is done to one; says so when there
    /// is none.
    fn one(&self) -> Option<Contact> {
        let contact = self.selected();
        if contact.is_none() {
            let empty = self.0.lines.borrow().is_empty();
            self.app().alert(if empty {
                tr!(no_recipients_yet)
            } else {
                tr!(select_recipient_first)
            });
        }
        contact
    }

    pub fn clear_checks(&self) {
        for line in self.0.lines.borrow().iter() {
            line.check.set_active(false);
        }
    }

    /// Send File… and Send Folder…: the system's dialog, then the sends.
    fn pick(&self, folders: bool) {
        let Some(recipients) = self.recipients() else {
            return;
        };
        let names = names_of(&recipients);
        let title = match (folders, recipients.len()) {
            (false, 1) => tr!(pick_file_title, name = names),
            (true, 1) => tr!(pick_folder_title, name = names),
            (false, _) => tr!(pick_file_title_many, names = names),
            (true, _) => tr!(pick_folder_title_many, names = names),
        };
        let dialog = gtk::FileDialog::builder().title(title).modal(true).build();
        let this = self.clone();
        let done = move |result: Result<gio::ListModel, glib::Error>| {
            let Ok(files) = result else {
                return;
            };
            let paths: Vec<PathBuf> = files
                .iter::<gio::File>()
                .filter_map(|file| file.ok().and_then(|file| file.path()))
                .collect();
            if paths.is_empty() {
                return;
            }
            this.clear_checks();
            let ids = recipients.iter().map(|c| c.id.clone()).collect();
            this.app().send(ids, paths);
        };
        if folders {
            dialog.select_multiple_folders(Some(&self.0.window), gio::Cancellable::NONE, done);
        } else {
            dialog.open_multiple(Some(&self.0.window), gio::Cancellable::NONE, done);
        }
    }

    /// Items that were dropped on the window: asks before it sends them, to
    /// the recipient `onto` whom they were dropped, or else to the chosen
    /// recipients.
    fn offer_items(&self, paths: Vec<PathBuf>, onto: Option<Contact>) {
        self.present();
        if paths.is_empty() {
            return;
        }
        let Some(recipients) = onto.map(|one| vec![one]).or_else(|| self.recipients()) else {
            return;
        };
        let n = paths.len() as u64;
        let question = if recipients.len() == 1 {
            trn!(drop_confirm, n, name = recipients[0].name)
        } else {
            trn!(drop_confirm_many, n, names = names_of(&recipients))
        };
        let this = self.clone();
        self.app().confirm(
            &question,
            &plain(tr!(send_to_send)),
            Kind::Suggested,
            move || {
                this.clear_checks();
                let ids = recipients.iter().map(|c| c.id.clone()).collect();
                this.app().send(ids, paths);
            },
        );
    }

    /// Chat…: the chat with the selected recipient, or one message to each
    /// of the checked ones.
    fn chat(&self) {
        let Some(recipients) = self.recipients() else {
            return;
        };
        let app = self.app();
        if let [one] = recipients.as_slice() {
            app.open_chat(&one.id, &one.name, true);
            self.clear_checks();
            return;
        }
        let peers = recipients
            .into_iter()
            .map(|contact| (contact.id, contact.name))
            .collect();
        let max_chars = app.started.borrow().chat_max_chars;
        crate::chat::message_several(self.0.window.upcast_ref(), peers, max_chars);
    }

    fn edit(&self) {
        if let Some(contact) = self.one() {
            recipient::edit(self, &contact);
        }
    }

    fn remove(&self) {
        let Some(contact) = self.one() else {
            return;
        };
        let this = self.clone();
        self.app().confirm(
            &format!(
                "{}\n\n{}",
                tr!(remove_confirm, name = contact.name),
                linux_tr!(remove_text)
            ),
            &plain(tr!(ctx_remove)),
            Kind::Destructive,
            move || {
                let answer = bridge::call("remove_recipient", json!({ "contact_id": contact.id }));
                this.reload(None);
                if let Some(error) = bridge::text_of(&answer, "error") {
                    this.app().alert(&error);
                }
            },
        );
    }

    fn block(&self) {
        let Some(contact) = self.one() else {
            return;
        };
        let this = self.clone();
        self.app().confirm(
            &format!(
                "{}\n\n{}",
                linux_tr!(block_confirm, name = contact.name),
                linux_tr!(block_recipient_text, settings = linux_tr!(settings_title))
            ),
            &plain(tr!(ctx_block)),
            Kind::Destructive,
            move || {
                let answer = bridge::call(
                    "block",
                    json!({ "name": contact.name, "contact_id": contact.id }),
                );
                this.reload(None);
                if let Some(error) = bridge::text_of(&answer, "error") {
                    this.app().alert(&error);
                }
            },
        );
    }
}

fn check_of(row: &gtk::ListBoxRow) -> Option<gtk::CheckButton> {
    row.child()?.first_child()?.downcast().ok()
}

/// The names of several recipients as a title or a question lists them: the
/// first three, and how many more.
fn names_of(recipients: &[Contact]) -> String {
    const SHOWN: usize = 3;
    let names: Vec<&str> = recipients
        .iter()
        .take(SHOWN)
        .map(|c| c.name.as_str())
        .collect();
    let names = names.join(", ");
    if recipients.len() > SHOWN {
        tr!(names_and_more, names = names, n = recipients.len() - SHOWN)
    } else {
        names
    }
}

/// `own`, which are texts of Linux's table, as labels with an access key
/// each: a letter that the labels `others` of the same menu, which have
/// theirs from the shared table, leave free.
fn with_free_keys(others: &[&str], own: &[&str]) -> Vec<String> {
    let mut keys = Keys::default();
    for text in others {
        keys.keep(&label(text));
    }
    own.iter().map(|text| keys.label(text)).collect()
}

fn item(menu: &gio::Menu, text: &str, action: &str) {
    menu.append(Some(&label(text)), Some(action));
}

fn section(menu: &gio::Menu, items: &[(&str, &str)]) {
    let section = gio::Menu::new();
    for (text, action) in items {
        item(&section, text, action);
    }
    menu.append_section(None, &section);
}

/// File, Transfers and Help, as on Windows.
fn menu_bar(transfers: &gio::Menu) -> gio::Menu {
    let file = gio::Menu::new();
    section(
        &file,
        &[
            (tr!(menu_send_file), "win.send-file"),
            (tr!(menu_send_folder), "win.send-folder"),
            (tr!(menu_chat), "win.chat"),
        ],
    );
    section(
        &file,
        &[
            (tr!(menu_add), "win.add"),
            (tr!(menu_edit), "win.edit"),
            (tr!(menu_remove), "win.remove"),
            (tr!(menu_block), "win.block"),
        ],
    );
    section(
        &file,
        &[
            (tr!(menu_copy_id), "app.copy-id"),
            (tr!(menu_change_id), "win.change-id"),
        ],
    );
    let own = with_free_keys(
        &[
            tr!(menu_send_file),
            tr!(menu_send_folder),
            tr!(menu_chat),
            tr!(menu_add),
            tr!(menu_edit),
            tr!(menu_remove),
            tr!(menu_block),
            tr!(menu_copy_id),
            tr!(menu_change_id),
        ],
        &[linux_tr!(menu_preferences), linux_tr!(menu_quit)],
    );
    for (text, action) in own.iter().zip(["win.preferences", "app.quit"]) {
        let section = gio::Menu::new();
        section.append(Some(text), Some(action));
        file.append_section(None, &section);
    }

    // The transfers that run, then Show All Transfers.
    let transfers_menu = gio::Menu::new();
    transfers_menu.append_section(None, transfers);
    section(
        &transfers_menu,
        &[(tr!(menu_show_transfers), "win.show-transfers")],
    );

    let help = gio::Menu::new();
    section(
        &help,
        &[
            (tr!(menu_view_help), "app.help"),
            (tr!(menu_how), "app.how"),
            (tr!(menu_show_log), "win.log"),
        ],
    );
    section(
        &help,
        &[
            (tr!(menu_license), "win.license"),
            (tr!(menu_donate), "win.donate"),
        ],
    );
    section(
        &help,
        &[
            (tr!(menu_check_updates), "win.check-updates"),
            (tr!(menu_about), "win.about"),
        ],
    );

    let bar = gio::Menu::new();
    bar.append_submenu(Some(&label(tr!(menu_file))), &file);
    bar.append_submenu(Some(&label(tr!(menu_transfers))), &transfers_menu);
    bar.append_submenu(Some(&label(tr!(menu_help))), &help);
    bar
}

/// What can be done with the selected recipient, with whom `running`
/// transfers run.
fn context_menu(running: usize) -> gio::Menu {
    let menu = gio::Menu::new();
    let mut first = vec![
        (tr!(ctx_send_file), "win.send-file"),
        (tr!(ctx_send_folder), "win.send-folder"),
        (tr!(ctx_chat), "win.chat"),
    ];
    match running {
        0 => {}
        1 => first.push((tr!(ctx_show_transfer), "win.show-contact-transfers")),
        _ => first.push((tr!(ctx_show_transfers), "win.show-contact-transfers")),
    }
    section(&menu, &first);
    section(
        &menu,
        &[
            (tr!(ctx_edit), "win.edit"),
            (tr!(ctx_remove), "win.remove"),
            (tr!(ctx_block), "win.block"),
        ],
    );
    menu
}

#[cfg(test)]
mod tests {
    use super::*;
    use dodavo_core::i18n::{Lang, linux};

    /// The key that a GTK label has, in lower case.
    fn key(label: &str) -> Option<String> {
        let at = label.replace("__", "").find('_')?;
        let rest = &label.replace("__", "")[at + 1..];
        rest.chars().next().map(|c| c.to_lowercase().collect())
    }

    #[test]
    fn every_item_of_the_file_menu_has_a_key_of_its_own() {
        for lang in Lang::ALL {
            let core = lang.strings();
            let table = linux::strings(lang);
            let others = [
                core.menu_send_file,
                core.menu_send_folder,
                core.menu_chat,
                core.menu_add,
                core.menu_edit,
                core.menu_remove,
                core.menu_block,
                core.menu_copy_id,
                core.menu_change_id,
            ];
            let own = with_free_keys(&others, &[table.menu_preferences, table.menu_quit]);
            let mut keys: Vec<String> = others
                .iter()
                .map(|text| label(text))
                .chain(own)
                .map(|label| key(&label).unwrap_or_else(|| panic!("{lang:?}: {label} has no key")))
                .collect();
            let all = keys.len();
            keys.sort();
            keys.dedup();
            assert_eq!(keys.len(), all, "{lang:?}: {keys:?}");
        }
    }
}
