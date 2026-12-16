//! Add Recipient and Edit Recipient.

use adw::prelude::*;
use dodavo_core::i18n::linux_tr;
use serde_json::json;

use crate::{
    ask, bridge,
    keys::Keys,
    main_window::{Contact, MainWindow},
    text::name,
};

pub fn add(main: &MainWindow) {
    let list = main.clone();
    show(main.window().upcast_ref(), None, None, move |id| {
        // The library cleans the Contact ID up; the list is read from it.
        list.reload(Some(id));
        // Once the dialog has given the focus back to the window.
        let list = list.clone();
        gtk::glib::idle_add_local_once(move || list.focus_list());
    });
}

pub fn edit(main: &MainWindow, contact: &Contact) {
    let list = main.clone();
    show(
        main.window().upcast_ref(),
        Some(contact.clone()),
        None,
        move |id| {
            list.reload(Some(id));
            let list = list.clone();
            gtk::glib::idle_add_local_once(move || list.focus_list());
        },
    );
}

/// Add Recipient over `parent`, with a name and a Contact ID filled in: for
/// someone who wrote or sent something and is no recipient yet. `then` runs
/// once a recipient was added.
pub fn propose(parent: &gtk::Window, name: &str, id: &str, then: impl Fn() + 'static) {
    show(
        parent,
        None,
        Some((name.to_string(), id.to_string())),
        move |_| {
            crate::app::app().main().reload(None);
            then();
        },
    );
}

const KINDS: [&str; 3] = ["general", "none", "own"];
const UNITS: [&str; 2] = ["mb", "gb"];

fn show(
    parent: &gtk::Window,
    editing: Option<Contact>,
    proposing: Option<(String, String)>,
    done: impl Fn(&str) + 'static,
) {
    let title = if editing.is_some() {
        linux_tr!(edit_recipient_title)
    } else {
        linux_tr!(add_recipient_title)
    };
    let dialog = adw::Dialog::builder()
        .title(title)
        .content_width(480)
        .build();
    let mut keys = Keys::default();

    let cancel = gtk::Button::builder()
        .label(keys.label(linux_tr!(cancel)))
        .use_underline(true)
        .build();
    let ok = gtk::Button::builder()
        .label(keys.label(if editing.is_some() {
            linux_tr!(save)
        } else {
            linux_tr!(add)
        }))
        .use_underline(true)
        .build();
    ok.add_css_class("suggested-action");
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    header.pack_start(&cancel);
    header.pack_end(&ok);

    let who = adw::PreferencesGroup::builder()
        .description(linux_tr!(recipient_hint))
        .build();
    let name_row = adw::EntryRow::builder()
        .title(name(linux_tr!(recipient_name_label)))
        .activates_default(true)
        .build();
    name_row.set_tooltip_text(Some(linux_tr!(recipient_name_help)));
    crate::speech::described(&name_row, linux_tr!(recipient_name_help));
    let id_row = adw::EntryRow::builder()
        .title(name(linux_tr!(contact_id_label)))
        .activates_default(true)
        .build();
    who.add(&name_row);
    who.add(&id_row);

    let limit = editing
        .as_ref()
        .map(|contact| contact.limit.clone())
        .unwrap_or_else(|| json!({ "kind": "general", "number": "", "unit": "mb" }));
    let kind = limit["kind"].as_str().unwrap_or("general").to_string();
    let size = adw::PreferencesGroup::builder()
        .description(linux_tr!(recipient_limit_help))
        .build();
    let kind_row = adw::ComboRow::builder()
        .title(name(linux_tr!(recipient_limit_label)))
        .model(&gtk::StringList::new(&[
            linux_tr!(recipient_limit_general),
            linux_tr!(recipient_limit_none),
            linux_tr!(recipient_limit_own),
        ]))
        .selected(KINDS.iter().position(|k| *k == kind).unwrap_or(0) as u32)
        .build();
    let number_row = adw::EntryRow::builder()
        .title(name(linux_tr!(limit_size_label)))
        .text(limit["number"].as_str().unwrap_or(""))
        .input_purpose(gtk::InputPurpose::Digits)
        .activates_default(true)
        .build();
    let unit = limit["unit"].as_str().unwrap_or("mb").to_string();
    let unit_row = adw::ComboRow::builder()
        .title(linux_tr!(limit_unit_name))
        .model(&gtk::StringList::new(&[
            linux_tr!(unit_mb),
            linux_tr!(unit_gb),
        ]))
        .selected(UNITS.iter().position(|u| *u == unit).unwrap_or(0) as u32)
        .build();
    size.add(&kind_row);
    size.add(&number_row);
    size.add(&unit_row);
    let own = |row: &adw::ComboRow| row.selected() == 2;
    number_row.set_visible(own(&kind_row));
    unit_row.set_visible(own(&kind_row));
    {
        let (number_row, unit_row) = (number_row.clone(), unit_row.clone());
        kind_row.connect_selected_notify(move |row| {
            number_row.set_visible(own(row));
            unit_row.set_visible(own(row));
        });
    }

    if let Some(contact) = &editing {
        name_row.set_text(&contact.name);
        id_row.set_text(&contact.id);
    }
    if let Some((name, id)) = &proposing {
        name_row.set_text(name);
        id_row.set_text(id);
    }

    let page = adw::PreferencesPage::new();
    page.add(&who);
    page.add(&size);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&page));
    dialog.set_child(Some(&view));
    dialog.set_default_widget(Some(&ok));
    dialog.set_focus(Some(&name_row));

    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| {
            dialog.close();
        });
    }
    let window = parent.clone();
    let dialog_for_ok = dialog.clone();
    ok.connect_clicked(move |_| {
        let limit = json!({
            "kind": KINDS[kind_row.selected().min(2) as usize],
            "number": number_row.text().as_str(),
            "unit": UNITS[unit_row.selected().min(1) as usize],
        });
        let (name, id) = (name_row.text().to_string(), id_row.text().to_string());
        let old_id = editing.as_ref().map(|contact| contact.id.clone());
        let check = bridge::call(
            "check_recipient",
            json!({ "name": name, "contact_id": id, "editing": old_id, "limit": limit }),
        );
        if let Some(problem) = bridge::text_of(&check, "problem") {
            ask::alert(Some(&window), &problem);
            return;
        }
        let answer = match &old_id {
            Some(old_id) => bridge::call(
                "edit_recipient",
                json!({ "old_id": old_id, "name": name, "contact_id": id, "limit": limit }),
            ),
            None => bridge::call(
                "add_recipient",
                json!({ "name": name, "contact_id": id, "limit": limit }),
            ),
        };
        dialog_for_ok.close();
        done(id.trim());
        if let Some(error) = bridge::text_of(&answer, "error") {
            ask::alert(Some(&window), &error);
        }
    });
    ask::present(&dialog, Some(parent));
}
