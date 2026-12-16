//! Preferences: what the Settings window is on Windows, with its pages
//! (General, Transfers, Receiving, Chat, Sounds) and the blocked senders as
//! a page of their own. As GNOME's preferences do, each change holds at
//! once; there is no OK and no Cancel.
//!
//! The library keeps the settings (`settings`, `set_settings`); light or
//! dark is the only one that is kept here (`look`).

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use dodavo_core::i18n::{linux_tr, tr};
use gtk::{gio, glib};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    app::App,
    ask::{self, Kind},
    bridge,
    look::Theme,
    sound, speech,
    text::{name, plain},
};

const RECEIVED: [&str; 3] = ["extract", "keep_zip", "both"];
const UNITS: [&str; 2] = ["mb", "gb"];
const OVER: [&str; 3] = ["ask", "decline", "decline_and_tell"];
const CHAT_FROM: [&str; 2] = ["anyone", "recipients"];

/// The sound of an event as the library tells it (see `SoundSetting`).
#[derive(Debug, Clone, Deserialize)]
struct SoundSetting {
    event: String,
    name: String,
    kind: String,
    file: Option<PathBuf>,
    shown: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Blocked {
    name: String,
    id: String,
}

struct Inner {
    app: Rc<App>,
    dialog: adw::PreferencesDialog,
    /// The window that the dialog is in: questions go over it, and what is
    /// said aloud goes through it.
    parent: gtk::Window,
    pages: RefCell<Vec<adw::PreferencesPage>>,
    id_row: adw::ActionRow,
    sounds: adw::PreferencesGroup,
    sound_rows: RefCell<Vec<adw::ComboRow>>,
    blocked: adw::PreferencesGroup,
    blocked_rows: RefCell<Vec<adw::ActionRow>>,
    delete_chats: gtk::Button,
    /// Set while a control is put back to what holds, which is no change of
    /// the user's.
    loading: Cell<bool>,
}

#[derive(Clone)]
pub struct Prefs(Rc<Inner>);

/// A row's title and subtitle are the texts as they are: a name with `&` or
/// `<` in it is no markup.
fn switch_row(title: &str, on: bool) -> adw::SwitchRow {
    adw::SwitchRow::builder()
        .title(title)
        .use_markup(false)
        .active(on)
        .build()
}

fn combo_row(title: &str, choices: &[&str], selected: usize) -> adw::ComboRow {
    adw::ComboRow::builder()
        .title(title)
        .use_markup(false)
        .model(&gtk::StringList::new(choices))
        .selected(selected as u32)
        .build()
}

/// A button at the end of a row, which a screen reader tells the row of.
fn row_button(row: &impl IsA<adw::PreferencesRow>, text: &str) -> gtk::Button {
    let button = gtk::Button::builder()
        .label(text)
        .valign(gtk::Align::Center)
        .build();
    // A button's name is its label; the row it belongs to is said after it.
    speech::described(&button, &row.title());
    button
}

fn index_of(choices: &[&str], value: &Value) -> usize {
    let value = value.as_str().unwrap_or_default();
    choices.iter().position(|c| *c == value).unwrap_or(0)
}

impl Prefs {
    pub fn open(app: &Rc<App>, parent: &gtk::Window) -> Prefs {
        let dialog = adw::PreferencesDialog::builder()
            .title(linux_tr!(settings_title))
            .content_width(760)
            .content_height(620)
            .build();
        let this = Prefs(Rc::new(Inner {
            app: app.clone(),
            dialog,
            parent: parent.clone(),
            pages: RefCell::new(Vec::new()),
            id_row: adw::ActionRow::builder()
                .title(name(linux_tr!(my_id_label)))
                .use_markup(false)
                .build(),
            sounds: adw::PreferencesGroup::builder()
                .title(name(linux_tr!(sounds_events_label)))
                .build(),
            sound_rows: RefCell::new(Vec::new()),
            blocked: adw::PreferencesGroup::builder()
                .title(name(linux_tr!(blocked_senders_label)))
                .build(),
            blocked_rows: RefCell::new(Vec::new()),
            delete_chats: gtk::Button::builder()
                .label(linux_tr!(chat_delete_all))
                .halign(gtk::Align::Start)
                .build(),
            loading: Cell::new(false),
        }));
        let settings = bridge::call("settings", Value::Null);
        this.general(&settings);
        this.transfers(&settings);
        this.receiving(&settings);
        this.chat(&settings);
        this.sounds_page();
        this.blocked_page();
        this.add_shortcuts();
        {
            let app = Rc::downgrade(app);
            this.0.dialog.connect_closed(move |_| {
                if let Some(app) = app.upgrade() {
                    app.prefs.borrow_mut().take();
                }
            });
        }
        ask::present(&this.0.dialog, Some(parent));
        this
    }

    pub fn present(&self) {
        self.0.dialog.grab_focus();
    }

    fn page(&self, title: &str, icon: &str) -> adw::PreferencesPage {
        let page = adw::PreferencesPage::builder()
            .title(title)
            .icon_name(icon)
            .build();
        self.0.dialog.add(&page);
        self.0.pages.borrow_mut().push(page.clone());
        page
    }

    fn alert(&self, text: &str) {
        ask::alert(Some(&self.0.parent), text);
    }

    fn say(&self, text: &str) {
        speech::say(&self.0.parent, text);
    }

    /// Changes one setting and saves the settings. False when they cannot
    /// hold, which the user is told.
    fn set(&self, key: &str, value: Value) -> bool {
        let mut settings = bridge::call("settings", Value::Null);
        settings[key] = value;
        let check = bridge::call("settings_problem", json!({ "settings": settings }));
        if let Some(problem) = bridge::text_of(&check, "problem") {
            self.alert(&problem);
            return false;
        }
        let answer = bridge::call("set_settings", json!({ "settings": settings }));
        if let Some(error) = bridge::text_of(&answer, "error") {
            self.alert(&error);
            return false;
        }
        self.0.app.settings_changed(&settings, true);
        true
    }

    /// A switch that is one of the library's settings.
    fn switch(
        &self,
        group: &adw::PreferencesGroup,
        title: &str,
        key: &'static str,
        settings: &Value,
    ) -> adw::SwitchRow {
        let row = switch_row(title, settings[key].as_bool().unwrap_or(false));
        let this = self.clone();
        row.connect_active_notify(move |row| {
            if this.0.loading.get() {
                return;
            }
            if !this.set(key, json!(row.is_active())) {
                this.0.loading.set(true);
                row.set_active(!row.is_active());
                this.0.loading.set(false);
            }
        });
        group.add(&row);
        row
    }

    /// A list of choices that is one of the library's settings, each choice
    /// with the word that the settings know it by.
    fn choice(
        &self,
        group: &adw::PreferencesGroup,
        title: &str,
        key: &'static str,
        codes: &'static [&'static str],
        texts: &[&str],
        settings: &Value,
    ) -> adw::ComboRow {
        let row = combo_row(title, texts, index_of(codes, &settings[key]));
        let this = self.clone();
        row.connect_selected_notify(move |row| {
            if let Some(code) = codes.get(row.selected() as usize) {
                this.set(key, json!(code));
            }
        });
        group.add(&row);
        row
    }

    fn general(&self, settings: &Value) {
        let app = &self.0.app;
        let page = self.page(linux_tr!(settings_general), "preferences-system-symbolic");

        let you = adw::PreferencesGroup::new();
        let my_name = adw::EntryRow::builder()
            .title(name(linux_tr!(my_name_label)))
            .use_markup(false)
            .text(settings["my_name"].as_str().unwrap_or_default())
            .show_apply_button(true)
            .build();
        my_name.set_tooltip_text(Some(linux_tr!(my_name_help)));
        speech::described(&my_name, linux_tr!(my_name_help));
        {
            let this = self.clone();
            my_name.connect_apply(move |row| {
                this.set("my_name", json!(row.text().trim()));
            });
        }
        you.add(&my_name);
        let id_row = &self.0.id_row;
        id_row.set_subtitle(&app.my_id.borrow());
        let copy = row_button(id_row, linux_tr!(copy));
        let change = row_button(id_row, linux_tr!(change_id_button));
        copy.set_action_name(Some("app.copy-id"));
        change.set_action_name(Some("win.change-id"));
        id_row.add_suffix(&copy);
        id_row.add_suffix(&change);
        you.add(id_row);
        page.add(&you);

        let looks = adw::PreferencesGroup::new();
        let languages = app.started.borrow().languages.clone();
        let mut names = vec![linux_tr!(language_system).to_string()];
        names.extend(languages.iter().map(|(_, name)| name.clone()));
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let now = settings["language"].as_str();
        let selected = languages
            .iter()
            .position(|(code, _)| Some(code.as_str()) == now)
            .map_or(0, |index| index + 1);
        let language = combo_row(&name(linux_tr!(language_label)), &names, selected);
        language.set_subtitle(linux_tr!(language_restart));
        {
            let this = self.clone();
            language.connect_selected_notify(move |row| {
                let code = match row.selected() {
                    0 => Value::Null,
                    index => json!(languages[index as usize - 1].0),
                };
                this.set("language", code);
            });
        }
        looks.add(&language);
        let theme = combo_row(
            &name(linux_tr!(appearance_label)),
            &[
                linux_tr!(theme_system),
                linux_tr!(theme_light),
                linux_tr!(theme_dark),
            ],
            Theme::ALL
                .iter()
                .position(|theme| *theme == app.look.borrow().theme)
                .unwrap_or(0),
        );
        {
            let this = self.clone();
            theme.connect_selected_notify(move |row| {
                let theme = Theme::ALL[(row.selected() as usize).min(2)];
                if let Some(error) = this.0.app.set_theme(theme) {
                    this.alert(&linux_tr!(settings_not_saved, error = error));
                }
            });
        }
        looks.add(&theme);
        page.add(&looks);

        let running = adw::PreferencesGroup::new();
        let at_login = self.switch(
            &running,
            linux_tr!(open_at_login),
            "open_at_login",
            settings,
        );
        let hidden = self.switch(
            &running,
            linux_tr!(hide_at_login),
            "hide_at_login",
            settings,
        );
        let background = self.switch(
            &running,
            linux_tr!(show_in_menu_bar),
            "show_in_menu_bar",
            settings,
        );
        self.switch(
            &running,
            linux_tr!(check_updates),
            "check_updates",
            settings,
        );
        if crate::app::app().file_manager_menu().is_some() {
            self.switch(
                &running,
                linux_tr!(file_manager_menu),
                "explorer_menu",
                settings,
            );
        }
        // A hidden start is one at login, of a program that goes on without
        // its window.
        let depends = {
            let (at_login, hidden, background) =
                (at_login.clone(), hidden.clone(), background.clone());
            move || hidden.set_sensitive(at_login.is_active() && background.is_active())
        };
        depends();
        let again = depends.clone();
        at_login.connect_active_notify(move |_| again());
        background.connect_active_notify(move |_| depends());
        page.add(&running);
    }

    /// A row that shows a folder, with a button that chooses another.
    /// `chosen` gets the folder, and says whether it holds.
    fn folder_row(
        &self,
        title: &str,
        shown: &str,
        pick_title: &'static str,
        chosen: impl Fn(&Prefs, PathBuf) -> bool + 'static,
    ) -> adw::ActionRow {
        let row = adw::ActionRow::builder()
            .title(title)
            .subtitle(shown)
            .use_markup(false)
            .build();
        let choose = row_button(&row, linux_tr!(choose));
        let this = self.clone();
        let shows = row.clone();
        let chosen = Rc::new(chosen);
        choose.connect_clicked(move |_| {
            let (this, shows, chosen) = (this.clone(), shows.clone(), chosen.clone());
            // The folder that holds now, when the row shows one.
            let start = shows
                .subtitle()
                .map(|shown| PathBuf::from(shown.as_str()))
                .filter(|folder| folder.is_dir());
            let parent = this.0.parent.clone();
            ask::pick_folder(Some(&parent), pick_title, start.as_deref(), move |dir| {
                if chosen(&this, dir.clone()) {
                    shows.set_subtitle(&dir.display().to_string());
                }
            });
        });
        row.add_suffix(&choose);
        row
    }

    fn transfers(&self, settings: &Value) {
        let page = self.page(linux_tr!(transfers_title), "send-to-symbolic");
        let windows = adw::PreferencesGroup::new();
        self.switch(
            &windows,
            &plain(tr!(close_when_ended)),
            "close_when_ended",
            settings,
        );
        page.add(&windows);

        let temp = adw::PreferencesGroup::new();
        let shown = settings["temp_dir"]
            .as_str()
            .unwrap_or(linux_tr!(temp_folder_default));
        let row = self.folder_row(
            &name(linux_tr!(temp_folder_label)),
            shown,
            linux_tr!(pick_temp_folder),
            |this, dir| this.set("temp_dir", json!(dir)),
        );
        let default = row_button(&row, linux_tr!(use_default));
        default.set_sensitive(settings["temp_dir"].is_string());
        {
            let (this, row) = (self.clone(), row.clone());
            default.connect_clicked(move |default| {
                if this.set("temp_dir", Value::Null) {
                    row.set_subtitle(linux_tr!(temp_folder_default));
                    // The button goes grey under the focus: on to the row's
                    // other button.
                    default.child_focus(gtk::DirectionType::TabBackward);
                    default.set_sensitive(false);
                    this.say(linux_tr!(temp_folder_default));
                }
            });
        }
        {
            // Use Default is for a folder that the user chose.
            let default = default.clone();
            row.connect_subtitle_notify(move |row| {
                let chosen = row
                    .subtitle()
                    .is_some_and(|s| s != linux_tr!(temp_folder_default));
                default.set_sensitive(chosen);
            });
        }
        row.add_suffix(&default);
        temp.add(&row);
        self.switch(&temp, linux_tr!(warn_fat_temp), "warn_fat_temp", settings);
        page.add(&temp);
    }

    fn receiving(&self, settings: &Value) {
        let page = self.page(linux_tr!(settings_receiving), "folder-download-symbolic");

        let saving = adw::PreferencesGroup::new();
        let always = self.switch(&saving, linux_tr!(always_save), "always_save", settings);
        let folder = self.folder_row(
            &name(linux_tr!(always_save_folder_label)),
            settings["always_save_dir"].as_str().unwrap_or_default(),
            tr!(pick_save_folder),
            |this, dir| this.set("always_save_dir", json!(dir)),
        );
        folder.set_sensitive(always.is_active());
        {
            let folder = folder.clone();
            always.connect_active_notify(move |always| folder.set_sensitive(always.is_active()));
        }
        saving.add(&folder);
        let auto = self.switch(&saving, linux_tr!(auto_accept), "auto_accept", settings);
        auto.set_subtitle(linux_tr!(auto_accept_note));
        self.choice(
            &saving,
            &name(linux_tr!(received_folder_label)),
            "received_folder",
            &RECEIVED,
            &[
                linux_tr!(received_extract),
                linux_tr!(received_zip),
                linux_tr!(received_both),
            ],
            settings,
        );
        page.add(&saving);

        let limit = adw::PreferencesGroup::new();
        let limited = self.switch(&limit, linux_tr!(limit_size), "limit_size", settings);
        let number = adw::EntryRow::builder()
            .title(name(linux_tr!(limit_size_label)))
            .use_markup(false)
            .text(settings["limit_number"].as_str().unwrap_or_default())
            .input_purpose(gtk::InputPurpose::Digits)
            .show_apply_button(true)
            .build();
        {
            let this = self.clone();
            number.connect_apply(move |row| {
                this.set("limit_number", json!(row.text().trim()));
            });
        }
        limit.add(&number);
        let unit = self.choice(
            &limit,
            linux_tr!(limit_unit_name),
            "limit_unit",
            &UNITS,
            &[linux_tr!(unit_mb), linux_tr!(unit_gb)],
            settings,
        );
        let over = self.choice(
            &limit,
            &name(linux_tr!(over_limit_label)),
            "over_limit",
            &OVER,
            &[
                linux_tr!(over_ask),
                linux_tr!(over_decline),
                linux_tr!(over_decline_tell),
            ],
            settings,
        );
        let depends = {
            let (limited, number, unit, over) = (limited.clone(), number, unit, over);
            move || {
                let on = limited.is_active();
                number.set_sensitive(on);
                unit.set_sensitive(on);
                over.set_sensitive(on);
            }
        };
        depends();
        limited.connect_active_notify(move |_| depends());
        page.add(&limit);
    }

    fn chat(&self, settings: &Value) {
        let page = self.page(linux_tr!(settings_chat), "chat-message-new-symbolic");
        let group = adw::PreferencesGroup::new();
        let from = self.choice(
            &group,
            &name(linux_tr!(chat_from_label)),
            "chat_from",
            &CHAT_FROM,
            &[linux_tr!(chat_from_anyone), linux_tr!(chat_from_recipients)],
            settings,
        );
        self.switch(&group, linux_tr!(send_typing), "send_typing", settings);
        self.switch(
            &group,
            linux_tr!(announce_typing),
            "announce_typing",
            settings,
        );
        page.add(&group);

        let conversations = adw::PreferencesGroup::new();
        let delete = &self.0.delete_chats;
        delete.add_css_class("destructive-action");
        delete.set_sensitive(
            bridge::call("any_chats", Value::Null)
                .as_bool()
                .unwrap_or(true),
        );
        let this = self.clone();
        delete.connect_clicked(move |_| {
            let (this, from) = (this.clone(), from.clone());
            let parent = this.0.parent.clone();
            ask::confirm(
                Some(&parent),
                &format!(
                    "{}\n\n{}",
                    linux_tr!(chat_delete_all_confirm),
                    linux_tr!(chat_delete_text)
                ),
                linux_tr!(delete),
                Kind::Destructive,
                move || {
                    let answer = bridge::call("chat_delete_all", Value::Null);
                    if let Some(error) = bridge::text_of(&answer, "error") {
                        this.alert(&error);
                        return;
                    }
                    this.0.app.reload_chats();
                    // The button goes grey: the focus goes to where the page
                    // begins.
                    from.grab_focus();
                    this.0.delete_chats.set_sensitive(false);
                    // Once the question is gone: what is said as it closes
                    // is lost.
                    let this = this.clone();
                    glib::timeout_add_local_once(Duration::from_millis(500), move || {
                        this.say(linux_tr!(chat_deleted_all));
                    });
                },
            );
        });
        conversations.add(delete);
        page.add(&conversations);
    }

    fn sounds_page(&self) {
        let page = self.page(linux_tr!(settings_sounds), "audio-speakers-symbolic");
        let all = adw::PreferencesGroup::new();
        let sounds = bridge::call("sounds", Value::Null);
        let on = switch_row(linux_tr!(sounds_on), sounds["on"].as_bool().unwrap_or(true));
        {
            let this = self.clone();
            on.connect_active_notify(move |row| {
                let answer = bridge::call("set_sounds_on", json!({ "on": row.is_active() }));
                if let Some(error) = bridge::text_of(&answer, "error") {
                    this.alert(&error);
                }
            });
        }
        all.add(&on);
        page.add(&all);
        page.add(&self.0.sounds);
        self.show_sounds(None);

        let rest = adw::PreferencesGroup::new();
        let reset = gtk::Button::builder()
            .label(linux_tr!(sounds_reset))
            .halign(gtk::Align::Start)
            .build();
        let this = self.clone();
        reset.connect_clicked(move |_| {
            let answer = bridge::call("reset_sounds", Value::Null);
            if let Some(error) = bridge::text_of(&answer, "error") {
                this.alert(&error);
                return;
            }
            this.show_sounds(None);
            this.say(linux_tr!(sounds_were_reset));
        });
        rest.add(&reset);
        page.add(&rest);
    }

    /// Lists the events with the sound of each, and moves the focus to the
    /// row of `focus`, an event, when there is one.
    fn show_sounds(&self, focus: Option<&str>) {
        for row in self.0.sound_rows.take() {
            self.0.sounds.remove(&row);
        }
        let sounds = bridge::call("sounds", Value::Null);
        let events: Vec<SoundSetting> =
            serde_json::from_value(sounds["events"].clone()).unwrap_or_default();
        let mut rows = Vec::new();
        for setting in events {
            let row = self.sound_row(&setting);
            self.0.sounds.add(&row);
            if focus == Some(setting.event.as_str()) {
                let row = row.clone();
                glib::idle_add_local_once(move || {
                    row.grab_focus();
                });
            }
            rows.push(row);
        }
        self.0.sound_rows.replace(rows);
    }

    /// The row of an event: what it plays, as a list to choose from (the
    /// built-in sound, none, the user's file when there is one, and Choose…
    /// for another file), and a button that plays it.
    fn sound_row(&self, setting: &SoundSetting) -> adw::ComboRow {
        let mut choices = vec![
            linux_tr!(sound_choice_default).to_string(),
            linux_tr!(sound_choice_off).to_string(),
        ];
        if setting.file.is_some() {
            choices.push(setting.shown.clone());
        }
        choices.push(linux_tr!(choose).to_string());
        let choices: Vec<&str> = choices.iter().map(String::as_str).collect();
        let selected = match setting.kind.as_str() {
            "off" => 1,
            "file" if setting.file.is_some() => 2,
            _ => 0,
        };
        let row = combo_row(&setting.name, &choices, selected);
        let play = gtk::Button::builder()
            .icon_name("media-playback-start-symbolic")
            .tooltip_text(linux_tr!(sound_play))
            .valign(gtk::Align::Center)
            .build();
        play.add_css_class("flat");
        speech::named(&play, &linux_tr!(sound_play_event, event = setting.name));
        {
            let event = setting.event.clone();
            play.connect_clicked(move |_| {
                // Plays also while sounds are off.
                bridge::call("try_sound", json!({ "event": event }));
            });
        }
        row.add_suffix(&play);

        let this = self.clone();
        let setting = setting.clone();
        // What holds, to go back to when no file is chosen.
        let holds = Cell::new(selected as u32);
        row.connect_selected_notify(move |row| {
            if this.0.loading.get() {
                return;
            }
            let index = row.selected();
            let choose = if setting.file.is_some() { 3 } else { 2 };
            if index == choose {
                this.choose_sound(row, &setting.event, holds.get());
                return;
            }
            let arguments = match index {
                1 => json!({ "event": setting.event, "kind": "off" }),
                2 => json!({ "event": setting.event, "kind": "file", "file": setting.file }),
                _ => json!({ "event": setting.event, "kind": "default" }),
            };
            let answer = bridge::call("set_sound", arguments);
            if let Some(error) = bridge::text_of(&answer, "error") {
                this.alert(&error);
            }
            holds.set(index);
        });
        row
    }

    /// Choose…: asks for a sound file for `event`. Without one that can be
    /// played, the row goes back to `before`.
    fn choose_sound(&self, row: &adw::ComboRow, event: &str, before: u32) {
        let filter = gtk::FileFilter::new();
        filter.add_mime_type("audio/*");
        let dialog = gtk::FileDialog::builder()
            .title(linux_tr!(sound_pick_title))
            .default_filter(&filter)
            .modal(true)
            .build();
        let (this, row, event) = (self.clone(), row.clone(), event.to_string());
        let back = move |this: &Prefs, row: &adw::ComboRow| {
            this.0.loading.set(true);
            row.set_selected(before);
            this.0.loading.set(false);
        };
        dialog.open(
            Some(&self.0.parent),
            gio::Cancellable::NONE,
            move |result| {
                let Some(file) = result.ok().and_then(|file| file.path()) else {
                    back(&this, &row);
                    return;
                };
                let (this2, row2, event2, file2) =
                    (this.clone(), row.clone(), event.clone(), file.clone());
                sound::check(&file, move |plays| {
                    if !plays {
                        back(&this2, &row2);
                        this2.alert(linux_tr!(sound_not_playable));
                        return;
                    }
                    let answer = bridge::call(
                        "set_sound",
                        json!({ "event": event2, "kind": "file", "file": file2 }),
                    );
                    if let Some(error) = bridge::text_of(&answer, "error") {
                        this2.alert(&error);
                    }
                    // The list of the row names the file now.
                    this2.show_sounds(Some(&event2));
                });
            },
        );
    }

    fn blocked_page(&self) {
        let page = self.page(linux_tr!(settings_blocked), "action-unavailable-symbolic");
        page.add(&self.0.blocked);
        self.show_blocked(None);
    }

    /// Lists the blocked senders, and moves the focus to the row at `focus`,
    /// or to the last one before it.
    pub fn show_blocked(&self, focus: Option<usize>) {
        for row in self.0.blocked_rows.take() {
            self.0.blocked.remove(&row);
        }
        let blocked: Vec<Blocked> =
            serde_json::from_value(bridge::call("blocked", Value::Null)).unwrap_or_default();
        let mut rows = Vec::new();
        let mut buttons = Vec::new();
        for sender in &blocked {
            // A name is the sender's own word: shown as it is, never as
            // markup.
            let row = adw::ActionRow::builder()
                .title(&sender.name)
                .subtitle(linux_tr!(blocked_entry, name = "", id = sender.id).trim())
                .use_markup(false)
                .build();
            let unblock = gtk::Button::builder()
                .label(linux_tr!(unblock))
                .valign(gtk::Align::Center)
                .build();
            speech::described(&unblock, &sender.name);
            let (this, sender) = (self.clone(), sender.clone());
            let index = rows.len();
            unblock.connect_clicked(move |_| {
                let answer = bridge::call("unblock", json!({ "contact_id": sender.id }));
                if let Some(error) = bridge::text_of(&answer, "error") {
                    this.alert(&error);
                    return;
                }
                this.show_blocked(Some(index));
                this.say(&linux_tr!(unblocked, name = sender.name));
            });
            row.add_suffix(&unblock);
            self.0.blocked.add(&row);
            buttons.push(unblock);
            rows.push(row);
        }
        if rows.is_empty() {
            let none = adw::ActionRow::builder()
                .title(linux_tr!(blocked_none))
                .use_markup(false)
                .build();
            self.0.blocked.add(&none);
            rows.push(none);
        }
        if let Some(index) = focus {
            let target: gtk::Widget = match buttons.get(index.min(buttons.len().saturating_sub(1)))
            {
                Some(button) => button.clone().upcast(),
                None => rows[0].clone().upcast(),
            };
            glib::idle_add_local_once(move || {
                target.grab_focus();
            });
        }
        self.0.blocked_rows.replace(rows);
    }

    /// Shows the Contact ID that holds now.
    pub fn show_id(&self) {
        self.0.id_row.set_subtitle(&self.0.app.my_id.borrow());
    }

    /// Ctrl+Page Down and Ctrl+Page Up, and Ctrl+Tab with and without Shift,
    /// go from page to page, as in the Settings window on Windows.
    fn add_shortcuts(&self) {
        let shortcuts = gtk::ShortcutController::new();
        // Before the window's own Ctrl+Tab, which moves the focus.
        shortcuts.set_propagation_phase(gtk::PropagationPhase::Capture);
        for (keys, step) in [
            ("<Control>Page_Down", 1),
            ("<Control>Tab", 1),
            ("<Control>Page_Up", -1),
            ("<Control><Shift>Tab", -1),
            ("<Control><Shift>ISO_Left_Tab", -1),
        ] {
            let this = self.clone();
            shortcuts.add_shortcut(gtk::Shortcut::new(
                gtk::ShortcutTrigger::parse_string(keys),
                Some(gtk::CallbackAction::new(move |_, _| {
                    this.turn(step);
                    glib::Propagation::Stop
                })),
            ));
        }
        self.0.dialog.add_controller(shortcuts);
    }

    /// Goes `step` pages on, around the ends, and says where that is.
    fn turn(&self, step: i32) {
        let pages = self.0.pages.borrow();
        let now = self
            .0
            .dialog
            .visible_page()
            .and_then(|shown| pages.iter().position(|page| *page == shown))
            .unwrap_or(0) as i32;
        let next = &pages[(now + step).rem_euclid(pages.len() as i32) as usize];
        // The focus goes along by itself: into the page, to where it was
        // there last, when it was in the page that is left.
        self.0.dialog.set_visible_page(next);
        self.say(&next.title());
    }
}
