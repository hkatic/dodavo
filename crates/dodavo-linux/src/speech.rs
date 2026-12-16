//! What a screen reader is told of changes that do not move the focus.
//!
//! GTK drops a message that is sent through a widget whose accessible object
//! no screen reader has asked for yet, without a word, so every message goes
//! through a window: Orca knows the window that the user is in.

use gtk::prelude::*;

/// Says `text` after what is being said now.
pub fn say(window: &impl IsA<gtk::Accessible>, text: &str) {
    if !text.is_empty() {
        window.announce(text, gtk::AccessibleAnnouncementPriority::Medium);
    }
}

/// Says `text` at once, in place of what is being said: for what the user
/// must not miss.
pub fn say_now(window: &impl IsA<gtk::Accessible>, text: &str) {
    if !text.is_empty() {
        window.announce(text, gtk::AccessibleAnnouncementPriority::High);
    }
}

/// Gives `widget` the name of the label that stands before it, and the
/// label's access key moves the focus to it.
pub fn labelled(label: &gtk::Label, widget: &(impl IsA<gtk::Widget> + IsA<gtk::Accessible>)) {
    label.set_mnemonic_widget(Some(widget));
    widget.update_relation(&[gtk::accessible::Relation::LabelledBy(&[label.upcast_ref()])]);
}

/// Gives `list` the name of the label before it, whose access key moves the
/// focus to the selected row, or to the first one. (A list is no place for
/// the focus by itself, so GTK's own handling of the access key does nothing.)
pub fn labelled_list(label: &gtk::Label, list: &gtk::ListBox) {
    labelled(label, list);
    crate::ask::tab_leaves(list);
    list.connect_mnemonic_activate(|list, _| {
        if let Some(row) = list.selected_row().or_else(|| list.row_at_index(0)) {
            row.grab_focus();
        }
        gtk::glib::Propagation::Stop
    });
}

/// Gives `widget` a name that is not on the screen.
pub fn named(widget: &impl IsA<gtk::Accessible>, name: &str) {
    widget.update_property(&[gtk::accessible::Property::Label(name)]);
}

/// What a screen reader says of `widget` after its name.
pub fn described(widget: &impl IsA<gtk::Accessible>, text: &str) {
    widget.update_property(&[gtk::accessible::Property::Description(text)]);
}
