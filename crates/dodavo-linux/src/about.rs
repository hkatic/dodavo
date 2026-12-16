//! What the Help menu leads to besides the help itself: About Dodavo, the
//! license texts, the log and the page for donations.

use std::rc::Rc;

use adw::prelude::*;
use dodavo_core::i18n::{linux_tr, tr};
use gtk::glib;
use serde_json::Value;

use crate::{
    app::{APP_ID, App},
    ask, bridge,
    text::{name, plain},
};

/// The GPL asks for these where the program tells of itself: who holds the
/// copyright, that there is no warranty, and how to read the license. They
/// stay when this dialog changes.
fn notices(app: &App) -> (String, String) {
    let started = app.started.borrow();
    let copyright = format!("Copyright © {} {}", started.copyright, started.author);
    (copyright, linux_tr!(about_notice).to_string())
}

/// About Dodavo.
pub fn about(app: &Rc<App>, parent: &gtk::Window) {
    let started = app.started.borrow().clone();
    let (copyright, notice) = notices(app);
    // The texts are plain, and the dialog reads them as markup. What the
    // program is goes under Details, the notices under Legal.
    let comments = glib::markup_escape_text(linux_tr!(about_text));
    let license = glib::markup_escape_text(&notice);
    let dialog = adw::AboutDialog::builder()
        .application_name("Dodavo")
        .application_icon(APP_ID)
        .version(&started.version)
        .developer_name(&started.author)
        .website(&started.website)
        .issue_url(format!("{}/issues", started.website))
        .copyright(&copyright)
        .license_type(gtk::License::Custom)
        .license(license)
        .comments(comments)
        .build();
    if !started.donate_url.is_empty() {
        dialog.add_link(&plain(tr!(menu_donate)), &started.donate_url);
    }
    ask::present(&dialog, Some(parent));
}

/// The License window: Dodavo's license, or those of the components it is
/// built from, in a text that can be read line by line.
pub fn license(app: &Rc<App>, parent: &gtk::Window) {
    let texts = bridge::call("licenses", Value::Null);
    let pages = [
        bridge::text_of(&texts, "dodavo").unwrap_or_default(),
        bridge::text_of(&texts, "components").unwrap_or_default(),
    ];
    let website = app.started.borrow().website.clone();

    let intro = gtk::Label::builder()
        .label(linux_tr!(license_intro, app = "Dodavo", website = website))
        .wrap(true)
        .xalign(0.0)
        .build();
    let choice =
        gtk::DropDown::from_strings(&[linux_tr!(license_dodavo), linux_tr!(license_components)]);
    choice.set_hexpand(true);
    let choice_label = gtk::Label::builder()
        .label(linux_tr!(license_show_label))
        .mnemonic_widget(&choice)
        .build();
    choice.update_relation(&[gtk::accessible::Relation::LabelledBy(&[
        choice_label.upcast_ref()
    ])]);
    let choice_row = gtk::Box::builder().spacing(12).build();
    choice_row.append(&choice_label);
    choice_row.append(&choice);

    let text = gtk::TextView::builder()
        .editable(false)
        .cursor_visible(true)
        .monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar)
        .top_margin(8)
        .bottom_margin(8)
        .left_margin(8)
        .right_margin(8)
        .build();
    text.update_property(&[gtk::accessible::Property::Label(&name(tr!(
        license_text_label
    )))]);
    text.buffer().set_text(&pages[0]);
    let scroller = gtk::ScrolledWindow::builder()
        .child(&text)
        .vexpand(true)
        .has_frame(true)
        .focusable(false)
        .build();

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    content.append(&intro);
    content.append(&choice_row);
    content.append(&scroller);

    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&content));
    let dialog = adw::Dialog::builder()
        .title(linux_tr!(license_title))
        .content_width(760)
        .content_height(620)
        .child(&view)
        .build();

    let shown = text.clone();
    choice.connect_selected_notify(move |choice| {
        let page = &pages[(choice.selected() as usize).min(pages.len() - 1)];
        let buffer = shown.buffer();
        buffer.set_text(page);
        // From its beginning, also for who reads with the keyboard.
        buffer.place_cursor(&buffer.start_iter());
    });
    let buffer = text.buffer();
    buffer.place_cursor(&buffer.start_iter());
    // The focus starts at the choice, which the dialog says when it opens.
    dialog.set_focus(Some(&choice));
    ask::present(&dialog, Some(parent));
}

/// Shows the log file in its folder, with everything written to it.
pub fn show_log(parent: &gtk::Window) {
    let answer = bridge::call("flush_log", Value::Null);
    match bridge::text_of(&answer, "path").filter(|path| !path.is_empty()) {
        Some(path) => ask::open(Some(parent), std::path::Path::new(&path), true),
        None => ask::alert(Some(parent), linux_tr!(open_failed)),
    }
}

/// Opens the page for donations in the browser.
pub fn donate(app: &Rc<App>, parent: &gtk::Window) {
    let url = app.started.borrow().donate_url.clone();
    if !url.is_empty() {
        ask::open_url(Some(parent), &url);
    }
}
