//! The library that holds the state of the program (`dodavo-ffi`): what it
//! is asked (`call`) and what it tells (`Message`), both as JSON, as the
//! Mac's and Android's interfaces have them.

use std::{path::PathBuf, time::Duration};

use serde::Deserialize;
use serde_json::{Value, json};

/// What the library says at the start (see `Started` there).
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Started {
    pub fatal: Option<String>,
    pub already_running: bool,
    pub warning: Option<String>,
    pub my_id: String,
    pub status: String,
    pub profile: Option<String>,
    pub language: String,
    pub version: String,
    pub author: String,
    pub copyright: String,
    pub website: String,
    pub donate_url: String,
    pub hide_at_login: bool,
    pub show_in_menu_bar: bool,
    pub open_at_login: bool,
    pub chat_max_chars: usize,
    pub languages: Vec<(String, String)>,
    pub log_path: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Notice {
    pub title: String,
    pub text: String,
}

/// A transfer as it is shown (see `dodavo_core::view::Row`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Row {
    pub id: u64,
    pub peer_id: String,
    pub peer: String,
    pub sending: bool,
    pub item: String,
    pub active: bool,
    pub succeeded: bool,
    pub status: String,
    pub state: String,
    pub fraction: Option<f64>,
    pub amount: String,
    pub speed: String,
    pub remaining: String,
    pub detail: String,
    pub can_pause: bool,
    pub paused: bool,
    pub can_cancel: bool,
    pub path: Option<PathBuf>,
    pub moving_data: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Space {
    pub text: String,
    pub fits: bool,
    pub enough: Option<bool>,
}

/// An item that someone wants to send (see `OfferOut`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Offer {
    pub id: u64,
    pub from_id: String,
    pub from_name: String,
    pub known: bool,
    pub headline: String,
    pub description: String,
    pub unknown_warning: Option<String>,
    pub add_label: Option<String>,
    pub dir: PathBuf,
    pub space: Space,
    pub over_limit: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct ChatEntry {
    pub time: u64,
    pub mine: bool,
    pub failed: bool,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Sound {
    pub event: String,
    pub file: Option<PathBuf>,
}

/// What the library tells the user interface (see `Out` there).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    Status {
        online: bool,
        text: String,
    },
    Row {
        row: Row,
        announce: Option<String>,
    },
    RowGone {
        id: u64,
    },
    Notice {
        id: u64,
        notice: Notice,
        path: Option<PathBuf>,
    },
    Offer {
        offer: Offer,
        notice: Notice,
    },
    OfferGone {
        id: u64,
        notice: Notice,
    },
    Declined {
        notice: Notice,
    },
    Busy {
        busy: bool,
    },
    UpdateAvailable {
        headline: String,
        #[serde(default)]
        version: String,
        notes: String,
        manual: bool,
    },
    UpdateAnswer {
        text: String,
    },
    UpdateProgress {
        text: String,
        fraction: Option<f64>,
    },
    UpdateReady {
        path: PathBuf,
    },
    UpdateFailed {
        text: String,
    },
    ChatMessage {
        peer: String,
        name: String,
        seq: u64,
        entry: ChatEntry,
        gone: usize,
        said: String,
        problem: Option<String>,
        notice: Notice,
    },
    ChatAdded {
        peer: String,
        seq: u64,
        entry: ChatEntry,
        gone: usize,
        problem: Option<String>,
    },
    ChatFailed {
        peer: String,
        name: String,
        seq: u64,
        index: Option<usize>,
        text: String,
        said: String,
        notice: Notice,
    },
    ChatTyping {
        peer: String,
        text: Option<String>,
        announce: bool,
        sound: Option<Sound>,
    },
    Sound(Sound),
    Error {
        text: String,
    },
    Fatal {
        text: String,
    },
    /// What a later version of the library tells and this does not know.
    #[serde(other)]
    Unknown,
}

/// Starts the library with `profile`.
pub fn start(profile: Option<&str>) -> Started {
    let answer = dodavo_ffi::start(&json!({ "profile": profile }).to_string(), None);
    serde_json::from_str(&answer).unwrap_or_else(|_| Started {
        fatal: Some("The program could not start.".into()),
        ..Started::default()
    })
}

/// Asks the library for `name` with `arguments` (an object, or null for
/// none). The answer is null when it has none.
pub fn call(name: &str, arguments: Value) -> Value {
    let mut request = match arguments {
        Value::Object(map) => map,
        _ => serde_json::Map::new(),
    };
    request.insert("call".into(), Value::String(name.into()));
    serde_json::from_str(&dodavo_ffi::call(&Value::Object(request).to_string()))
        .unwrap_or(Value::Null)
}

/// The text of `key` in an answer, when it has one that is not empty: an
/// error, mostly.
pub fn text_of(answer: &Value, key: &str) -> Option<String> {
    answer
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// A line for the log: a fixed text of ours, never a name, a path or what
/// the user wrote (see `dodavo_core::logging`).
pub fn log(level: &str, message: &str) {
    call("log", json!({ "level": level, "message": message }));
}

/// Passes each message of the library to `handle` on the main thread, in
/// the order they come, for as long as the program runs.
pub fn listen(handle: impl Fn(Message) + 'static) {
    let (sender, receiver) = async_channel::unbounded::<String>();
    std::thread::Builder::new()
        .name("messages".into())
        .spawn(move || {
            loop {
                if let Some(message) = dodavo_ffi::wait(Duration::from_secs(1))
                    && sender.send_blocking(message).is_err()
                {
                    break;
                }
            }
        })
        .expect("the thread that waits for messages");
    gtk::glib::MainContext::default().spawn_local(async move {
        while let Ok(text) = receiver.recv().await {
            match serde_json::from_str::<Message>(&text) {
                Ok(Message::Unknown) | Err(_) => log("warn", "a message could not be read"),
                Ok(message) => handle(message),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_read_as_the_library_writes_them() {
        let status: Message =
            serde_json::from_str(r#"{"type":"status","online":true,"text":"Online"}"#).unwrap();
        assert_eq!(
            status,
            Message::Status {
                online: true,
                text: "Online".into()
            }
        );
        let sound: Message =
            serde_json::from_str(r#"{"type":"sound","event":"incoming","file":null}"#).unwrap();
        assert_eq!(
            sound,
            Message::Sound(Sound {
                event: "incoming".into(),
                file: None
            })
        );
        let later: Message = serde_json::from_str(r#"{"type":"something_new","x":1}"#).unwrap();
        assert_eq!(later, Message::Unknown);
    }
}
