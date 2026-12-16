//! Notifications, for what happens while the user is not in one of Dodavo's
//! windows. A click on one leads to what it tells of. A screen reader reads
//! a notification as it appears, so nothing is said aloud as well.

use std::{path::PathBuf, rc::Rc};

use dodavo_core::i18n::linux_tr;
use gtk::{gio, glib, prelude::*};

use crate::{app::App, ask, bridge::Notice};

/// What a notification tells of, and so where a click on it leads.
#[derive(Debug, Clone, PartialEq)]
pub enum Tell {
    /// Nothing to go to: the main window.
    None,
    /// A transfer, with the item it received when that is in place.
    Transfer(u64, Option<PathBuf>),
    /// An offer that waits for its answer.
    Offer(u64),
    /// A message in the chat with this Contact ID and name.
    Chat(String, String),
    /// The update: its window.
    Update,
}

impl Tell {
    /// The name by which a later notification of the same thing replaces
    /// this one, and by which it is taken back.
    fn id(&self) -> Option<String> {
        match self {
            Tell::None => None,
            Tell::Transfer(id, _) => Some(format!("transfer-{id}")),
            Tell::Offer(id) => Some(format!("offer-{id}")),
            Tell::Chat(peer, _) => Some(format!("chat-{}", peer.to_lowercase())),
            Tell::Update => Some("update".into()),
        }
    }
}

pub fn post(application: &adw::Application, notice: &Notice, tell: &Tell) {
    let notification = gio::Notification::new(&notice.title);
    notification.set_body(Some(&notice.text));
    match tell {
        Tell::None => notification.set_default_action("app.show"),
        Tell::Transfer(id, None) => notification
            .set_default_action_and_target_value("app.show-transfer", Some(&id.to_variant())),
        Tell::Transfer(_, Some(path)) => {
            let path = path.to_string_lossy().to_variant();
            notification.set_default_action_and_target_value("app.open-item", Some(&path));
            notification.add_button_with_target_value(
                linux_tr!(open),
                "app.open-item",
                Some(&path),
            );
            notification.add_button_with_target_value(
                linux_tr!(show_in_finder),
                "app.show-item",
                Some(&path),
            );
        }
        Tell::Offer(id) => {
            notification.set_priority(gio::NotificationPriority::High);
            notification
                .set_default_action_and_target_value("app.show-offer", Some(&id.to_variant()));
        }
        Tell::Chat(peer, name) => notification.set_default_action_and_target_value(
            "app.open-chat",
            Some(&(peer.as_str(), name.as_str()).to_variant()),
        ),
        Tell::Update => notification.set_default_action("app.show-update"),
    }
    application.send_notification(tell.id().as_deref(), &notification);
}

pub fn withdraw(application: &adw::Application, tell: &Tell) {
    if let Some(id) = tell.id() {
        application.withdraw_notification(&id);
    }
}

/// The actions that the notifications name.
pub fn add_actions(app: &Rc<App>) {
    let add = |name: &str, kind: &glib::VariantTy, run: fn(&Rc<App>, &glib::Variant)| {
        let action = gio::SimpleAction::new(name, Some(kind));
        let app_weak = Rc::downgrade(app);
        action.connect_activate(move |_, parameter| {
            if let (Some(app), Some(parameter)) = (app_weak.upgrade(), parameter) {
                run(&app, parameter);
            }
        });
        app.gtk.add_action(&action);
    };
    add("show-transfer", glib::VariantTy::UINT64, |app, id| {
        if let Some(id) = id.get::<u64>() {
            app.show_transfer(id);
        }
    });
    add("show-offer", glib::VariantTy::UINT64, |app, id| {
        if let Some(id) = id.get::<u64>() {
            app.show_offer(id);
        }
    });
    add("open-item", glib::VariantTy::STRING, |app, path| {
        if let Some(path) = path.get::<String>() {
            ask::open(app.parent().as_ref(), &PathBuf::from(path), false);
        }
    });
    add("show-item", glib::VariantTy::STRING, |app, path| {
        if let Some(path) = path.get::<String>() {
            ask::open(app.parent().as_ref(), &PathBuf::from(path), true);
        }
    });
    let chat = glib::VariantTy::new("(ss)").expect("a valid type");
    add("open-chat", chat, |app, who| {
        if let Some((peer, name)) = who.get::<(String, String)>() {
            app.open_chat(&peer, &name, true);
        }
    });
}
