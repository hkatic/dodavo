//! Messages and questions: libadwaita's alert dialogs, over the window they
//! belong to, or on their own when there is none on the screen.

use std::{cell::RefCell, path::PathBuf, time::Duration};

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
    // What a dialog holds is its child until it is shown.
    if let Some(child) = dialog.child() {
        skip_scrollers(&child);
    }
    present(&dialog, parent);
    dialog
}

/// Takes the scrolling areas inside `widget` out of the places that Tab
/// stops at. The text of a question is in one, which takes the focus for
/// itself when nothing in it can: a screen reader calls it a scroll pane
/// without a name, between two answers. The question is read when it
/// opens, and is short.
fn skip_scrollers(widget: &gtk::Widget) {
    if let Some(scroller) = widget.downcast_ref::<gtk::ScrolledWindow>() {
        scroller.set_can_focus(false);
    }
    let mut child = widget.first_child();
    while let Some(widget) = child {
        if let Some(scroller) = widget.downcast_ref::<gtk::ScrolledWindow>() {
            scroller.set_can_focus(false);
        }
        skip_scrollers(&widget);
        child = widget.next_sibling();
    }
}

/// Whether the focus of `window` is nowhere: on nothing, or on what is no
/// longer in the window.
fn focus_lost(window: &gtk::Window) -> bool {
    match gtk::prelude::GtkWindowExt::focus(window) {
        None => true,
        // The menu bar is where a dialog that was chosen from a menu finds
        // the focus, and gives it back to; it belongs in the window.
        Some(widget) => {
            widget.root().is_none()
                || !widget.is_mapped()
                || widget
                    .ancestor(gtk::PopoverMenuBar::static_type())
                    .is_some()
        }
    }
}

/// Puts the focus of `window` somewhere in it, when it is nowhere: into the
/// dialog that is open over it, or else to the list of the main window, or
/// to the first control of another one. A window whose focus is on a
/// control that is gone takes no keys at all, not even its shortcuts.
pub fn mend_focus(window: &gtk::Window) {
    if !focus_lost(window) {
        return;
    }
    gtk::prelude::GtkWindowExt::set_focus(window, None::<&gtk::Widget>);
    let dialog = match window.downcast_ref::<adw::ApplicationWindow>() {
        Some(window) => window.visible_dialog(),
        None => window
            .downcast_ref::<adw::Window>()
            .and_then(|window| window.visible_dialog()),
    };
    if let Some(dialog) = dialog {
        dialog.child_focus(gtk::DirectionType::TabForward);
        return;
    }
    let main = crate::app::app().main.borrow().clone();
    match main {
        Some(main) if main.window().upcast_ref::<gtk::Window>() == window => main.focus_list(),
        _ => {
            window.child_focus(gtk::DirectionType::TabForward);
        }
    }
}

/// Shows `dialog` over `parent`. A dialog gives the focus back to where it
/// was when it closes, so the focus is put somewhere first, and looked
/// after once the dialog has closed: what had it may be gone by then (a
/// recipient that was removed, say).
pub fn present(dialog: &impl IsA<adw::Dialog>, parent: Option<&gtk::Window>) {
    if let Some(parent) = parent {
        mend_focus(parent);
        let window = parent.downgrade();
        dialog.connect_closed(move |_| {
            // At once, and again when the dialog has left the window.
            for wait in [0, 400] {
                let window = window.clone();
                glib::timeout_add_local_once(Duration::from_millis(wait), move || {
                    if let Some(window) = window.upgrade() {
                        mend_focus(&window);
                    }
                });
            }
        });
    }
    help_key(dialog.upcast_ref());
    dialog.present(parent);
}

/// F1 in a dialog. A dialog keeps the keys of the window it is over to
/// itself, the application's among them, so each gets the one that is to
/// work everywhere.
fn help_key(dialog: &adw::Dialog) {
    const NAME: &str = "dodavo-help-key";
    let has = dialog
        .observe_controllers()
        .into_iter()
        .flatten()
        .filter_map(|controller| controller.downcast::<gtk::EventController>().ok())
        .any(|controller| controller.name().as_deref() == Some(NAME));
    if has {
        return;
    }
    let keys = gtk::ShortcutController::new();
    keys.set_name(Some(NAME));
    keys.set_scope(gtk::ShortcutScope::Managed);
    keys.add_shortcut(gtk::Shortcut::new(
        gtk::ShortcutTrigger::parse_string("F1"),
        Some(gtk::NamedAction::new("app.help")),
    ));
    dialog.add_controller(keys);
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
    present(&dialog, parent.as_ref());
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
    let parent_then = parent.cloned();
    gtk::UriLauncher::new(url).launch(parent, gio::Cancellable::NONE, move |result| {
        if let Err(error) = result
            && !error.matches(gio::IOErrorEnum::Cancelled)
            && !error.matches(gtk::DialogError::Dismissed)
        {
            bridge::log("warn", "a web page could not be opened");
            alert(
                parent_then.as_ref(),
                &linux_tr!(website_failed, error = error.message()),
            );
        }
    });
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
    WAITING.with(|waiting| {
        let mut waiting = waiting.borrow_mut();
        waiting.retain(|other| other.upgrade().is_some());
        if !waiting
            .iter()
            .any(|other| other.upgrade().as_ref() == Some(window))
        {
            waiting.push(window.downgrade());
        }
    });
}

thread_local! {
    /// The windows that were shown minimized and that the user has not
    /// been in since.
    static WAITING: RefCell<Vec<glib::WeakRef<gtk::Window>>> = const { RefCell::new(Vec::new()) };
}

/// Whether `window` still waits minimized, as `show_unfocused` showed it;
/// asking ends the wait.
fn waited_minimized(window: &gtk::Window) -> bool {
    WAITING.with(|waiting| {
        let mut waiting = waiting.borrow_mut();
        let before = waiting.len();
        waiting.retain(|other| other.upgrade().is_some_and(|other| &other != window));
        waiting.len() != before
    }) && !window.is_active()
}

/// Brings `window` to the front. On Wayland a program may put a window in
/// front of the others only with the desktop's leave, which comes with what
/// the user did somewhere else (a click on the icon on the panel): `leave`
/// is that, and without it the desktop decides, and may only say that the
/// window is ready.
pub fn present_with(window: &impl IsA<gtk::Window>, leave: Option<&str>) {
    let window = window.upcast_ref::<gtk::Window>();
    // A minimized window comes back only with the desktop's leave, which a
    // program does not get for every key that the user asks with. Shown
    // anew, it opens as any window that the user asked for.
    if waited_minimized(window) {
        window.set_visible(false);
        window.unminimize();
    }
    if let Some(leave) = leave {
        window.set_startup_id(leave);
    }
    window.present();
}

/// Says whether the focus can go into `list`, which it must not while the
/// list is empty: the scrolling area around a list takes the focus for
/// itself when nothing in it can, and one that is no place for the focus
/// then leaves the window with the focus nowhere, where Tab does not get
/// out of again.
pub fn list_takes_focus(list: &gtk::ListBox, takes: bool) {
    list.set_can_focus(takes);
    if let Some(scroller) = list.ancestor(gtk::ScrolledWindow::static_type()) {
        scroller.set_can_focus(takes);
    }
}

/// Makes Tab and Shift+Tab leave `list`, a list of things that the arrow
/// keys move in. GTK moves the focus from row to row with Tab as well, so
/// that a long list has to be gone through to its end before the buttons
/// after it are reached.
pub fn tab_leaves(list: &gtk::ListBox) {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak = list.downgrade();
    keys.connect_key_pressed(move |_, key, _, state| {
        use gtk::gdk::{Key, ModifierType};
        let direction = match key {
            Key::Tab | Key::KP_Tab if !state.contains(ModifierType::SHIFT_MASK) => {
                gtk::DirectionType::TabForward
            }
            Key::Tab | Key::KP_Tab | Key::ISO_Left_Tab => gtk::DirectionType::TabBackward,
            _ => return glib::Propagation::Proceed,
        };
        if state.intersects(ModifierType::CONTROL_MASK | ModifierType::ALT_MASK) {
            return glib::Propagation::Proceed;
        }
        let Some(list) = weak.upgrade() else {
            return glib::Propagation::Proceed;
        };
        let Some(root) = list.root() else {
            return glib::Propagation::Proceed;
        };
        // The window looks for the next place after the one that has the
        // focus, and passes over the list while that takes none.
        let could = list.can_focus();
        list.set_can_focus(false);
        root.child_focus(direction);
        list.set_can_focus(could);
        glib::Propagation::Stop
    });
    list.add_controller(keys);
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
