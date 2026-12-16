//! The icon of Dodavo among the status icons of the panel, where the desktop
//! has such a place: what the notification area icon is on Windows. It is a
//! StatusNotifierItem, which KDE, MATE, Xfce, LXQt, Cinnamon and Ubuntu's
//! GNOME show; GNOME itself shows none without an extension, and Dodavo then
//! runs in the background all the same.
//!
//! The icon lives on a thread of the library that speaks for it (`ksni`):
//! what the user chooses there comes to the windows' thread as an `Action`.

use std::{
    cell::RefCell,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use ksni::blocking::TrayMethods;

/// What the user chose at the icon. Where the desktop gave leave to bring a
/// window to the front for it, that comes along.
#[derive(Debug)]
pub enum Action {
    /// The icon is there: what it shows can be told.
    Ready,
    Open(Option<String>),
    Transfer(u64, Option<String>),
    CopyId(Option<String>),
    Quit(Option<String>),
}

/// The texts of the menu.
#[derive(Debug, Clone, Default)]
pub struct Texts {
    pub open: String,
    pub transfers: String,
    pub no_transfers: String,
    pub copy_id: String,
    pub quit: String,
}

/// What the icon shows of the transfers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    /// "Dodavo", or with what runs.
    pub tip: String,
    /// The running transfers: the id and the line of each.
    pub transfers: Vec<(u64, String)>,
}

struct Item {
    id: String,
    title: String,
    icon_name: String,
    icons: Vec<ksni::Icon>,
    texts: Texts,
    state: State,
    actions: async_channel::Sender<Action>,
    shown: Arc<AtomicBool>,
}

/// The leave to come to the front that the desktop gave for the click that
/// is being handled. It may come a moment after the click.
fn leave() -> Option<String> {
    ksni::current_xdg_activation_token().or_else(|| {
        std::thread::sleep(Duration::from_millis(1));
        ksni::current_xdg_activation_token()
    })
}

/// A text as a menu shows it whole: an underscore there marks an access key.
pub fn menu_label(text: &str) -> String {
    text.replace('_', "__")
}

impl Item {
    fn tell(&self, action: Action) {
        // Never full, and closed only while the program ends.
        let _ = self.actions.try_send(action);
    }
}

impl ksni::Tray for Item {
    fn id(&self) -> String {
        self.id.clone()
    }

    fn title(&self) -> String {
        self.title.clone()
    }

    fn icon_name(&self) -> String {
        self.icon_name.clone()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.icons.clone()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: self.state.tip.clone(),
            ..Default::default()
        }
    }

    /// What a screen reader says of the icon.
    fn icon_accessible_desc(&self) -> String {
        self.state.tip.clone()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.tell(Action::Open(leave()));
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::{MenuItem, StandardItem, SubMenu};
        let item = |label: &str, action: fn(Option<String>) -> Action| -> MenuItem<Self> {
            StandardItem {
                label: menu_label(label),
                activate: Box::new(move |item: &mut Item| item.tell(action(leave()))),
                ..Default::default()
            }
            .into()
        };
        let transfers: Vec<MenuItem<Self>> = if self.state.transfers.is_empty() {
            vec![
                StandardItem {
                    label: menu_label(&self.texts.no_transfers),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            ]
        } else {
            self.state
                .transfers
                .iter()
                .map(|(id, line)| {
                    let id = *id;
                    StandardItem {
                        label: menu_label(line),
                        activate: Box::new(move |item: &mut Item| {
                            item.tell(Action::Transfer(id, leave()));
                        }),
                        ..Default::default()
                    }
                    .into()
                })
                .collect()
        };
        vec![
            item(&self.texts.open, Action::Open),
            SubMenu {
                label: menu_label(&self.texts.transfers),
                submenu: transfers,
                ..Default::default()
            }
            .into(),
            item(&self.texts.copy_id, Action::CopyId),
            MenuItem::Separator,
            item(&self.texts.quit, Action::Quit),
        ]
    }

    fn watcher_online(&self) {
        if !self.shown.swap(true, Ordering::Relaxed) {
            dodavo_core::log_info!("the desktop takes the status icon");
        }
    }

    /// No panel takes the icon (now): it waits for one that does.
    fn watcher_offline(&self, _reason: ksni::OfflineReason) -> bool {
        if self.shown.swap(false, Ordering::Relaxed) {
            dodavo_core::log_info!("no status icon: the desktop takes none");
        }
        true
    }
}

#[derive(Default)]
struct Shared {
    handle: Mutex<Option<ksni::blocking::Handle<Item>>>,
    stopped: AtomicBool,
}

/// The icon, from when it is asked for until it is taken away.
pub struct Tray {
    shared: Arc<Shared>,
    shown: Arc<AtomicBool>,
    /// What the icon was last told to show.
    told: RefCell<Option<State>>,
}

impl Tray {
    /// Asks the desktop for an icon. `id` names it for the desktop, which
    /// keeps its place by that; `icon_name` is the installed icon, and
    /// without one the icon is sent as a drawing. `actions` gets what the
    /// user chooses, and `Action::Ready` once the icon can be told things.
    pub fn start(
        id: String,
        title: String,
        icon_name: Option<String>,
        texts: Texts,
        actions: async_channel::Sender<Action>,
    ) -> Tray {
        let shown = Arc::new(AtomicBool::new(false));
        let icons = match icon_name {
            Some(_) => Vec::new(),
            None => crate::icon::SIZES
                .iter()
                .filter_map(|size| {
                    Some(ksni::Icon {
                        width: *size,
                        height: *size,
                        data: crate::icon::argb(*size)?,
                    })
                })
                .collect(),
        };
        let item = Item {
            id,
            title: title.clone(),
            icon_name: icon_name.unwrap_or_default(),
            icons,
            texts,
            state: State {
                tip: title,
                transfers: Vec::new(),
            },
            actions: actions.clone(),
            shown: shown.clone(),
        };
        let shared = Arc::new(Shared::default());
        let (theirs, seen) = (shared.clone(), shown.clone());
        // Asking waits for the desktop's answer, which the windows must not.
        let started = std::thread::Builder::new()
            .name("tray".to_string())
            .spawn(move || {
                seen.store(true, Ordering::Relaxed);
                // A desktop that has no place for it yet may get one later
                // (an extension that is turned on): the icon waits for it.
                match item.assume_sni_available(true).spawn() {
                    Ok(handle) => {
                        *theirs
                            .handle
                            .lock()
                            .unwrap_or_else(|lock| lock.into_inner()) = Some(handle);
                        if theirs.stopped.load(Ordering::Relaxed) {
                            // Taken away while it was asked for.
                            if let Some(handle) = theirs
                                .handle
                                .lock()
                                .unwrap_or_else(|lock| lock.into_inner())
                                .take()
                            {
                                handle.shutdown();
                            }
                        } else {
                            let _ = actions.try_send(Action::Ready);
                        }
                    }
                    Err(_) => {
                        seen.store(false, Ordering::Relaxed);
                        dodavo_core::log_info!("no status icon: the desktop takes none");
                    }
                }
            });
        if started.is_err() {
            dodavo_core::log_warn!("no status icon: its thread could not start");
        }
        Tray {
            shared,
            shown,
            told: RefCell::new(None),
        }
    }

    /// Whether a panel shows the icon, as far as that is known.
    pub fn shown(&self) -> bool {
        self.shown.load(Ordering::Relaxed)
            && self
                .shared
                .handle
                .lock()
                .unwrap_or_else(|lock| lock.into_inner())
                .is_some()
    }

    /// Shows `state`, unless the icon shows that already.
    pub fn show(&self, state: State) {
        if self.told.borrow().as_ref() == Some(&state) {
            return;
        }
        let handle = self
            .shared
            .handle
            .lock()
            .unwrap_or_else(|lock| lock.into_inner());
        let Some(handle) = handle.as_ref() else {
            // Not there yet: `Action::Ready` asks again.
            return;
        };
        let new = state.clone();
        handle.update(move |item| item.state = new);
        self.told.replace(Some(state));
    }

    /// Takes the icon away.
    pub fn stop(&self) {
        self.shared.stopped.store(true, Ordering::Relaxed);
        if let Some(handle) = self
            .shared
            .handle
            .lock()
            .unwrap_or_else(|lock| lock.into_inner())
            .take()
        {
            handle.shutdown();
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(state: State) -> (Item, async_channel::Receiver<Action>) {
        let (actions, chosen) = async_channel::unbounded();
        let item = Item {
            id: "dodavo".to_string(),
            title: "Dodavo".to_string(),
            icon_name: String::new(),
            icons: Vec::new(),
            texts: Texts {
                open: "Open Dodavo".to_string(),
                transfers: "Transfers".to_string(),
                no_transfers: "No Running Transfers".to_string(),
                copy_id: "Copy My Contact ID".to_string(),
                quit: "Quit Dodavo".to_string(),
            },
            state,
            actions,
            shown: Arc::new(AtomicBool::new(false)),
        };
        (item, chosen)
    }

    fn labels(items: &[ksni::MenuItem<Item>]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                ksni::MenuItem::Standard(item) => item.label.clone(),
                ksni::MenuItem::SubMenu(menu) => format!("{} >", menu.label),
                ksni::MenuItem::Separator => "-".to_string(),
                _ => "?".to_string(),
            })
            .collect()
    }

    #[test]
    fn the_menu_is_the_one_of_the_windows_icon() {
        use ksni::Tray as _;
        let (item, _chosen) = item(State::default());
        let menu = item.menu();
        assert_eq!(
            labels(&menu),
            [
                "Open Dodavo",
                "Transfers >",
                "Copy My Contact ID",
                "-",
                "Quit Dodavo"
            ]
        );
        let ksni::MenuItem::SubMenu(transfers) = &menu[1] else {
            panic!("a submenu");
        };
        assert_eq!(labels(&transfers.submenu), ["No Running Transfers"]);
        let ksni::MenuItem::Standard(none) = &transfers.submenu[0] else {
            panic!("an item");
        };
        assert!(!none.enabled);
    }

    #[test]
    fn a_transfer_is_an_item_that_names_it() {
        use ksni::Tray as _;
        let (mut item, chosen) = item(State {
            tip: "Dodavo – Sending".to_string(),
            transfers: vec![(7, "Ana: my_file.txt".to_string())],
        });
        let menu = item.menu();
        let ksni::MenuItem::SubMenu(transfers) = &menu[1] else {
            panic!("a submenu");
        };
        // An underscore of a name is not an access key.
        assert_eq!(labels(&transfers.submenu), ["Ana: my__file.txt"]);
        let ksni::MenuItem::Standard(first) = &transfers.submenu[0] else {
            panic!("an item");
        };
        (first.activate)(&mut item);
        assert!(matches!(chosen.try_recv(), Ok(Action::Transfer(7, None))));
        item.activate(0, 0);
        assert!(matches!(chosen.try_recv(), Ok(Action::Open(None))));
        assert_eq!(item.tool_tip().title, "Dodavo – Sending");
    }
}
