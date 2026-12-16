//! Messages and questions: libadwaita's alert dialogs, over the window they
//! belong to, or on their own when there is none on the screen.

use std::{cell::RefCell, path::PathBuf};

use adw::prelude::*;
use dodavo_core::i18n::{linux_tr, tr};
use gtk::{gio, glib};
use serde_json::json;

use crate::{bridge, keys::Keys, text::label};

/// A text of several paragraphs as a dialog shows it: the first paragraph is
/// its heading, the rest its body.
pub fn heading_and_body(text: &str) -> (String, Option<String>) {
    match text.split_once("\n\n") {
        Some((heading, body)) => (heading.to_string(), Some(body.to_string())),
        None => (text.to_string(), None),
    }
}

/// How an answer looks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Plain,
    /// What the question is about, when it is safe.
    Suggested,
    /// What cannot be undone.
    Destructive,
}

/// Asks `text` with `answers` (an id, a label without an access key, how it
/// looks); the first answer is what Escape gives, and the default unless a
/// suggested one is there. `then` gets the id of the answer.
pub fn choose(
    parent: Option<&gtk::Window>,
    text: &str,
    answers: &[(&str, &str, Kind)],
    then: impl FnOnce(&str) + 'static,
) -> adw::AlertDialog {
    let (heading, body) = heading_and_body(text);
    let dialog = adw::AlertDialog::new(Some(&heading), body.as_deref());
    let mut keys = Keys::default();
    for (id, text, kind) in answers {
        dialog.add_response(id, &keys.label(text));
        match kind {
            Kind::Plain => {}
            Kind::Suggested => {
                dialog.set_response_appearance(id, adw::ResponseAppearance::Suggested)
            }
            Kind::Destructive => {
                dialog.set_response_appearance(id, adw::ResponseAppearance::Destructive)
            }
        }
    }
    if let Some((first, _, _)) = answers.first() {
        dialog.set_close_response(first);
        let default = answers
            .iter()
            .find(|(_, _, kind)| *kind == Kind::Suggested)
            .map_or(*first, |(id, _, _)| *id);
        dialog.set_default_response(Some(default));
    }
    let then = RefCell::new(Some(then));
    dialog.connect_response(None, move |_, response| {
        if let Some(then) = then.take() {
            then(response);
        }
    });
    dialog.present(parent);
    dialog
}

/// Tells the user `text`.
pub fn alert(parent: Option<&gtk::Window>, text: &str) {
    choose(parent, text, &[("ok", tr!(ok), Kind::Plain)], |_| {});
}

/// Asks `text` with `yes` and Cancel, which is the default, and runs `then`
/// after a yes.
pub fn confirm(
    parent: Option<&gtk::Window>,
    text: &str,
    yes: &str,
    kind: Kind,
    then: impl FnOnce() + 'static,
) {
    // Never the default: what is asked about is not done by an Enter that
    // was on its way to something else.
    let kind = if kind == Kind::Suggested {
        Kind::Plain
    } else {
        kind
    };
    choose(
        parent,
        text,
        &[("cancel", tr!(cancel), Kind::Plain), ("yes", yes, kind)],
        move |answer| {
            if answer == "yes" {
                then();
            }
        },
    );
}

/// The system's dialog for choosing a folder; `then` gets the one chosen.
pub fn pick_folder(
    parent: Option<&gtk::Window>,
    title: &str,
    start: Option<&std::path::Path>,
    then: impl FnOnce(PathBuf) + 'static,
) {
    let dialog = gtk::FileDialog::builder().title(title).modal(true).build();
    if let Some(start) = start {
        dialog.set_initial_folder(Some(&gio::File::for_path(start)));
    }
    dialog.select_folder(parent, gio::Cancellable::NONE, move |result| {
        if let Some(path) = result.ok().and_then(|file| file.path()) {
            then(path);
        }
    });
}

/// Tells of a temporary archive that its drive cannot hold (`warning`), and
/// offers another folder for temporary files (then `again`), going on anyway
/// (`go_on`) or neither.
pub fn warn_about_temp(
    parent: Option<&gtk::Window>,
    warning: &str,
    again: impl FnOnce() + 'static,
    go_on: impl FnOnce() + 'static,
) {
    let (heading, body) = (linux_tr!(temp_fat_title), warning);
    let dialog = adw::AlertDialog::new(Some(heading), Some(body));
    let mut keys = Keys::default();
    dialog.add_response("cancel", &keys.label(tr!(cancel)));
    dialog.add_response("choose", &keys.label(linux_tr!(temp_fat_choose)));
    dialog.add_response("go_on", &keys.label(linux_tr!(continue_anyway)));
    dialog.set_close_response("cancel");
    dialog.set_default_response(Some("choose"));
    let dont_warn = gtk::CheckButton::builder()
        .label(keys.label(linux_tr!(dont_warn_again)))
        .use_underline(true)
        .build();
    dialog.set_extra_child(Some(&dont_warn));
    let parent = parent.cloned();
    let parent_then = parent.clone();
    let actions = RefCell::new(Some((again, go_on)));
    dialog.connect_response(None, move |_, response| {
        let Some((again, go_on)) = actions.take() else {
            return;
        };
        if response != "cancel" && dont_warn.is_active() {
            bridge::call("warn_fat_temp", json!({ "on": false }));
        }
        match response {
            "choose" => {
                let parent = parent_then.clone();
                pick_folder(
                    parent_then.as_ref(),
                    linux_tr!(pick_temp_folder),
                    None,
                    move |dir| {
                        let answer = bridge::call("set_temp_dir", json!({ "dir": dir }));
                        match bridge::text_of(&answer, "error") {
                            Some(error) => alert(parent.as_ref(), &error),
                            None => again(),
                        }
                    },
                );
            }
            "go_on" => go_on(),
            _ => {}
        }
    });
    dialog.present(parent.as_ref());
}

/// Opens `path` with the program that the system has for it, or shows it in
/// its folder.
pub fn open(parent: Option<&gtk::Window>, path: &std::path::Path, in_folder: bool) {
    let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(path)));
    let parent_then = parent.cloned();
    let done = move |result: Result<(), glib::Error>| {
        if let Err(error) = result
            && !error.matches(gio::IOErrorEnum::Cancelled)
            && !error.matches(gtk::DialogError::Dismissed)
        {
            bridge::log("warn", "an item could not be opened");
            alert(parent_then.as_ref(), linux_tr!(open_failed));
        }
    };
    if in_folder {
        launcher.open_containing_folder(parent, gio::Cancellable::NONE, done);
    } else {
        launcher.launch(parent, gio::Cancellable::NONE, done);
    }
}

/// Opens a web address in the browser.
pub fn open_url(parent: Option<&gtk::Window>, url: &str) {
    gtk::UriLauncher::new(url).launch(parent, gio::Cancellable::NONE, |_| {});
}

/// Shows a window that the user did not ask for, without taking the focus
/// from what they are doing: keys on their way to another window must not
/// land in this one, where Enter would answer a question or send a message
/// to someone else. A window cannot be put on the screen without the focus
/// here, so it starts minimized, where the desktop lists it with the others,
/// and a notification leads to it.
pub fn show_unfocused(window: &impl IsA<gtk::Window>) {
    let window = window.upcast_ref::<gtk::Window>();
    window.minimize();
    window.set_visible(true);
}

/// Moves the keyboard focus of `window` to `widget`.
pub fn focus(window: &impl IsA<gtk::Window>, widget: &impl IsA<gtk::Widget>) {
    gtk::prelude::GtkWindowExt::set_focus(window, Some(widget));
}

/// A button whose label has the access key that `keys` gives it.
pub fn button(keys: &mut Keys, text: &str) -> gtk::Button {
    gtk::Button::builder()
        .label(keys.label(text))
        .use_underline(true)
        .build()
}

/// A button with a label of the shared table, which has its access key.
pub fn shared_button(keys: &mut Keys, text: &str) -> gtk::Button {
    let text = label(text);
    keys.keep(&text);
    gtk::Button::builder()
        .label(text)
        .use_underline(true)
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_of_paragraphs_has_a_heading() {
        assert_eq!(heading_and_body("One."), ("One.".into(), None));
        assert_eq!(
            heading_and_body("One?\n\nTwo.\n\nThree."),
            ("One?".into(), Some("Two.\n\nThree.".into()))
        );
    }
}
