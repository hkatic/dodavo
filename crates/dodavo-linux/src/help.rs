//! The help: a page for each language (`res/help/linux`), built in, which
//! the user's web browser shows, where a screen reader moves by headings.
//!
//! The browser gets the page from Dodavo itself, over the loopback address,
//! and not from a file: a browser that was installed as a snap or a Flatpak
//! reads no file in the folders where a program keeps its own, nor in the
//! temporary ones. What is served is only the page and its style sheet,
//! which are the same for everyone, to this computer alone.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::OnceLock,
    time::Duration,
};

use dodavo_core::i18n::{Lang, linux_tr};

use crate::{ask, bridge};

const CSS: &str = include_str!("../../../res/help/linux/help.css");

fn page(lang: Lang) -> &'static str {
    match lang {
        Lang::En => include_str!("../../../res/help/linux/en.html"),
        Lang::Hr => include_str!("../../../res/help/linux/hr.html"),
        Lang::SrLatn => include_str!("../../../res/help/linux/sr-Latn.html"),
        Lang::Sl => include_str!("../../../res/help/linux/sl.html"),
    }
}

/// What the server gives for the path of a request: the type and the text.
fn resource(path: &str, lang: Lang) -> Option<(&'static str, &'static str)> {
    // A browser may add a query or keep the fragment out; neither matters.
    let path = path.split(['?', '#']).next().unwrap_or_default();
    match path {
        "/" | "/help.html" => Some(("text/html; charset=utf-8", page(lang))),
        "/help.css" => Some(("text/css; charset=utf-8", CSS)),
        _ => None,
    }
}

/// Answers one request. Only GET and HEAD of the two things there are.
fn answer(stream: TcpStream, lang: Lang) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    let mut reader = BufReader::new(stream.try_clone()?.take(16 * 1024));
    let mut first = String::new();
    reader.read_line(&mut first)?;
    // The rest of the request, up to its empty line, so that the browser
    // has sent all of it before the answer closes the connection.
    let mut line = String::new();
    while reader.read_line(&mut line)? > 2 {
        line.clear();
    }
    let mut parts = first.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let mut stream = stream;
    let found = match method {
        "GET" | "HEAD" => resource(path, lang),
        _ => None,
    };
    let (status, kind, body) = match found {
        Some((kind, body)) => ("200 OK", kind, body),
        None => ("404 Not Found", "text/plain; charset=utf-8", ""),
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         X-Content-Type-Options: nosniff\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    if method != "HEAD" {
        stream.write_all(body.as_bytes())?;
    }
    stream.flush()
}

/// Starts the server for the page in `lang`, on a port that the system
/// gives, and returns that port. It runs for as long as the program does.
fn serve(lang: Lang) -> std::io::Result<u16> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    std::thread::Builder::new()
        .name("help".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                // One at a time: a browser asks for two small things.
                let _ = answer(stream, lang);
            }
        })?;
    Ok(port)
}

/// Opens the help in the web browser, in the language of the program.
pub fn open(parent: Option<&gtk::Window>) {
    static PORT: OnceLock<Result<u16, String>> = OnceLock::new();
    let port = PORT.get_or_init(|| {
        serve(dodavo_core::i18n::lang()).map_err(|error| {
            bridge::log("warn", "the help could not be served");
            error.to_string()
        })
    });
    match port {
        Ok(port) => ask::open_url(parent, &format!("http://127.0.0.1:{port}/")),
        Err(error) => ask::alert(parent, &linux_tr!(help_failed, error = error)),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use dodavo_core::i18n::linux;

    use super::*;

    fn attributes<'a>(html: &'a str, attr: &str) -> Vec<&'a str> {
        let marker = format!(" {attr}=\"");
        html.match_indices(&marker)
            .map(|(at, _)| {
                let rest = &html[at + marker.len()..];
                &rest[..rest.find('"').unwrap()]
            })
            .collect()
    }

    fn heading_levels(html: &str) -> Vec<u8> {
        html.match_indices("<h")
            .filter_map(|(at, _)| html[at + 2..].chars().next()?.to_digit(10))
            .map(|level| level as u8)
            .collect()
    }

    /// What a page shows: without tags, as the texts of the program are
    /// written.
    fn visible(html: &str) -> String {
        let mut out = String::with_capacity(html.len());
        let mut in_tag = false;
        for c in html.chars() {
            match c {
                '<' => in_tag = true,
                '>' if in_tag => in_tag = false,
                c if !in_tag => out.push(c),
                _ => {}
            }
        }
        out.replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&")
    }

    /// A label of the shared table as the Linux windows show it: without
    /// its access key and its shortcut.
    fn shown(label: &str) -> String {
        crate::text::plain(label)
    }

    #[test]
    fn pages_are_well_formed() {
        for lang in Lang::ALL {
            let html = page(lang);
            let name = lang.code();
            assert!(html.starts_with("<!DOCTYPE html>"), "{name}: doctype");
            assert!(
                html.contains(&format!("<html lang=\"{}\">", lang.code())),
                "{name}: the page language must match"
            );
            assert!(html.contains("<meta charset=\"utf-8\">"), "{name}: charset");
            assert!(html.contains("<title>"), "{name}: title");
            assert!(html.contains("<main id=\"main\""), "{name}: main landmark");
            assert!(html.contains("href=\"#main\""), "{name}: skip link");
            assert!(
                html.contains("<link rel=\"stylesheet\" href=\"help.css\">"),
                "{name}: the style sheet that the server gives"
            );
            assert!(!html.contains("{{"), "{name}: a text was not filled in");
            let ids = attributes(html, "id");
            let unique: BTreeSet<_> = ids.iter().collect();
            assert_eq!(unique.len(), ids.len(), "{name}: ids must be unique");
            for href in attributes(html, "href") {
                if let Some(target) = href.strip_prefix('#') {
                    assert!(ids.contains(&target), "{name}: link to missing #{target}");
                }
            }
            let levels = heading_levels(html);
            assert_eq!(levels.first(), Some(&1), "{name}: starts with <h1>");
            assert_eq!(
                levels.iter().filter(|&&l| l == 1).count(),
                1,
                "{name}: one <h1>"
            );
            for pair in levels.windows(2) {
                assert!(pair[1] <= pair[0] + 1, "{name}: heading levels skip");
            }
            for tag in [
                "p", "ol", "ul", "li", "section", "table", "tr", "td", "th", "kbd", "code",
                "strong", "a", "h2", "h3",
            ] {
                let open = html.matches(&format!("<{tag}>")).count()
                    + html.matches(&format!("<{tag} ")).count();
                let close = html.matches(&format!("</{tag}>")).count();
                assert_eq!(open, close, "{name}: <{tag}> is not balanced");
            }
        }
    }

    #[test]
    fn pages_have_the_same_structure() {
        let en = page(Lang::En);
        for lang in Lang::ALL {
            let html = page(lang);
            assert_eq!(
                attributes(html, "id"),
                attributes(en, "id"),
                "{lang:?}: ids"
            );
            assert_eq!(
                attributes(html, "href"),
                attributes(en, "href"),
                "{lang:?}: links"
            );
            assert_eq!(
                heading_levels(html),
                heading_levels(en),
                "{lang:?}: headings"
            );
            for tag in ["<p>", "<li>", "<kbd>", "<code>", "<tr>", "<strong>"] {
                assert_eq!(
                    html.matches(tag).count(),
                    en.matches(tag).count(),
                    "{lang:?}: {tag}"
                );
            }
        }
    }

    /// The contents name their headings.
    #[test]
    fn links_name_their_headings() {
        for lang in Lang::ALL {
            let html = page(lang);
            let mut topics = 0;
            for (at, _) in html.match_indices("<li><a href=\"#") {
                let rest = &html[at + "<li><a href=\"#".len()..];
                let (target, rest) = rest.split_once("\">").unwrap();
                let (text, _) = rest.split_once("</a>").unwrap();
                let heading = format!("<h2 id=\"{target}\">{text}</h2>");
                assert!(html.contains(&heading), "{lang:?}: {target}: {text}");
                topics += 1;
            }
            // Every topic is in the contents.
            assert_eq!(topics + 1, html.matches("<h2 ").count(), "{lang:?}");
        }
    }

    /// The pages quote the program, in each language.
    #[test]
    fn pages_use_the_program_texts() {
        for lang in Lang::ALL {
            let table = linux::strings(lang);
            let core = lang.strings();
            let page = visible(page(lang));
            for (key, text) in [
                ("menu_quit", table.menu_quit),
                ("menu_preferences", table.menu_preferences),
                ("menu_open_dodavo", table.menu_open_dodavo),
                ("menu_transfers", table.menu_transfers),
                ("check_updates", table.check_updates),
                ("update_title", table.update_title),
                ("install_update", table.install_update),
                ("cancel_update", table.cancel_update),
                ("remind_later", table.remind_later),
                ("update_balloon_title", table.update_balloon_title),
                ("updated_balloon_title", table.updated_balloon_title),
                ("restart_dodavo", table.restart_dodavo),
                ("reopen_later", table.reopen_later),
                ("show_build_log", table.show_build_log),
                ("open_website", table.open_website),
                ("status_connecting", table.status_connecting),
                ("status_online", table.status_online),
                ("status_offline", table.status_offline),
                ("add", table.add),
                ("settings_general", table.settings_general),
                ("settings_receiving", table.settings_receiving),
                ("settings_chat", table.settings_chat),
                ("settings_sounds", table.settings_sounds),
                ("settings_blocked", table.settings_blocked),
                ("transfers_title", table.transfers_title),
                ("change_id_button", table.change_id_button),
                ("recipient_limit_label", table.recipient_limit_label),
                ("recipient_limit_general", table.recipient_limit_general),
                ("recipient_limit_none", table.recipient_limit_none),
                ("recipient_limit_own", table.recipient_limit_own),
                ("send_with", table.send_with),
                ("file_manager_menu", table.file_manager_menu),
                ("always_save", table.always_save),
                ("always_save_folder_label", table.always_save_folder_label),
                ("accept", table.accept),
                ("auto_accept", table.auto_accept),
                ("auto_accept_note", table.auto_accept_note),
                ("receiving_balloon_title", table.receiving_balloon_title),
                ("unblock", table.unblock),
                ("limit_size", table.limit_size),
                ("limit_size_label", table.limit_size_label),
                ("open", table.open),
                ("show_in_finder", table.show_in_finder),
                ("restored_balloon_title", table.restored_balloon_title),
                ("chat_message_label", table.chat_message_label),
                ("chat_history_label", table.chat_history_label),
                ("several_title", table.several_title),
                ("send_action", table.send_action),
                ("cancel", table.cancel),
                ("chat_add", table.chat_add),
                ("add_recipient_title", table.add_recipient_title),
                ("chat_delete", table.chat_delete),
                ("block", table.block),
                ("chat_error_cannot_chat", table.chat_error_cannot_chat),
                ("chat_from_label", table.chat_from_label),
                ("chat_from_anyone", table.chat_from_anyone),
                ("chat_from_recipients", table.chat_from_recipients),
                ("chat_delete_all", table.chat_delete_all),
                ("dont_quit", table.dont_quit),
                ("quit_keep", table.quit_keep),
                ("quit_cancel_transfers", table.quit_cancel_transfers),
                ("show_in_menu_bar", table.show_in_menu_bar),
                ("open_at_login", table.open_at_login),
                ("hide_at_login", table.hide_at_login),
                ("my_name_label", table.my_name_label),
                ("my_name_help", table.my_name_help),
                ("my_id_label", table.my_id_label),
                ("copy", table.copy),
                ("language_label", table.language_label),
                ("language_system", table.language_system),
                ("language_restart", table.language_restart),
                ("appearance_label", table.appearance_label),
                ("theme_system", table.theme_system),
                ("theme_light", table.theme_light),
                ("theme_dark", table.theme_dark),
                ("temp_folder_label", table.temp_folder_label),
                ("choose", table.choose),
                ("use_default", table.use_default),
                ("warn_fat_temp", table.warn_fat_temp),
                ("temp_fat_choose", table.temp_fat_choose),
                ("continue_anyway", table.continue_anyway),
                ("dont_warn_again", table.dont_warn_again),
                ("received_folder_label", table.received_folder_label),
                ("received_extract", table.received_extract),
                ("received_zip", table.received_zip),
                ("received_both", table.received_both),
                ("over_limit_label", table.over_limit_label),
                ("over_ask", table.over_ask),
                ("over_decline", table.over_decline),
                ("over_decline_tell", table.over_decline_tell),
                ("send_typing", table.send_typing),
                ("announce_typing", table.announce_typing),
                ("sounds_on", table.sounds_on),
                ("sounds_events_label", table.sounds_events_label),
                ("sound_choice_default", table.sound_choice_default),
                ("sound_choice_off", table.sound_choice_off),
                ("sound_play", table.sound_play),
                ("sounds_reset", table.sounds_reset),
                ("sound_message_received", table.sound_message_received),
                ("sound_message_sent", table.sound_message_sent),
                ("sound_typing", table.sound_typing),
                ("sound_message_failed", table.sound_message_failed),
                ("sound_incoming", table.sound_incoming),
                ("sound_started", table.sound_started),
                ("sound_completed", table.sound_completed),
                ("sound_failed", table.sound_failed),
                ("sound_cancelled", table.sound_cancelled),
                ("sound_connection_lost", table.sound_connection_lost),
                ("sound_continues", table.sound_continues),
                ("blocked_senders_label", table.blocked_senders_label),
            ] {
                assert!(page.contains(text), "{lang:?}: {key}: {text}");
            }
            // The texts that the windows share with Windows, as they show
            // here: without the access key and the shortcut.
            for (key, text) in [
                ("menu_file", core.menu_file),
                (
                    "recipients_label",
                    core.recipients_label.trim_end_matches(':'),
                ),
                ("incoming_items_label", core.incoming_items_label),
                ("menu_help", core.menu_help),
                ("menu_view_help", core.menu_view_help),
                ("menu_how", core.menu_how),
                ("menu_show_log", core.menu_show_log),
                ("menu_license", core.menu_license),
                ("menu_donate", core.menu_donate),
                ("menu_check_updates", core.menu_check_updates),
                ("menu_about", core.menu_about),
                ("menu_send_file", core.menu_send_file),
                ("menu_send_folder", core.menu_send_folder),
                ("menu_chat", core.menu_chat),
                ("menu_add", core.menu_add),
                ("menu_edit", core.menu_edit),
                ("menu_remove", core.menu_remove),
                ("menu_block", core.menu_block),
                ("menu_copy_id", core.menu_copy_id),
                ("menu_change_id", core.menu_change_id),
                ("menu_show_transfers", core.menu_show_transfers),
                ("menu_no_transfers", core.menu_no_transfers),
                ("send_file", core.send_file),
                ("send_folder", core.send_folder),
                ("chat_recipient_button", core.chat_recipient_button),
                ("add_recipient", core.add_recipient),
                ("copy_my_id", core.copy_my_id),
                ("ctx_send_file", core.ctx_send_file),
                ("ctx_send_folder", core.ctx_send_folder),
                ("ctx_chat", core.ctx_chat),
                ("ctx_show_transfer", core.ctx_show_transfer),
                ("ctx_show_transfers", core.ctx_show_transfers),
                ("ctx_edit", core.ctx_edit),
                ("ctx_remove", core.ctx_remove),
                ("ctx_block", core.ctx_block),
                ("send_to_items_label", core.send_to_items_label),
                ("send_to_recipient_label", core.send_to_recipient_label),
                ("send_to_send", core.send_to_send),
                ("cancel", core.cancel),
                ("incoming_balloon_title", core.incoming_balloon_title),
                ("browse", core.browse),
                ("incoming_title", core.incoming_title),
                ("save_to", core.save_to),
                ("block_sender", core.block_sender),
                ("decline", core.decline),
                ("chat_button", core.chat_button),
                ("phase_preparing", core.phase_preparing),
                ("phase_sending", core.phase_sending),
                ("phase_receiving", core.phase_receiving),
                ("phase_unpacking", core.phase_unpacking),
                ("phase_paused", core.phase_paused),
                ("phase_waiting_connection", core.phase_waiting_connection),
                ("connection_direct", core.connection_direct),
                ("connection_relay", core.connection_relay),
                ("close_this_window", core.close_this_window),
                ("close_when_ended", core.close_when_ended),
                ("pause", core.pause),
                ("resume", core.resume),
                ("minimize_background", core.minimize_background),
                ("continue_background", core.continue_background),
                ("cancel_transfer", core.cancel_transfer),
                ("done_saved_file", core.done_saved_file),
                ("cancelled", core.cancelled),
                ("cancelling", core.cancelling),
                ("close", core.close),
                ("open_file", core.open_file),
                ("open_containing_folder", core.open_containing_folder),
                (
                    "connection_lost_balloon_title",
                    core.connection_lost_balloon_title,
                ),
                ("notify_too_late_title", core.notify_too_late_title),
                ("error_peer_not_found", core.error_peer_not_found),
                ("error_timeout", core.error_timeout),
                ("chat_error_refused", core.chat_error_refused),
                ("error_connection_lost", core.error_connection_lost),
                ("chat_error_no_answer", core.chat_error_no_answer),
            ] {
                let text = shown(text);
                assert!(page.contains(&text), "{lang:?}: {key}: {text}");
            }
            // The examples are written as the windows write them.
            for (key, text) in [
                (
                    "chat_head_failed",
                    table.chat_head_failed.replace("{time}", "14:35"),
                ),
                (
                    "chat_head_mine",
                    table.chat_head_mine.replace("{time}", "14:33"),
                ),
                ("chat_typing", table.chat_typing.replace("{name}", "Ana")),
                ("chat_title", table.chat_title.replace("{name}", "Ana")),
                (
                    "chat_balloon_title",
                    table.chat_balloon_title.replace("{name}", "Ana"),
                ),
                (
                    "to_peer",
                    core.to_peer
                        .replace("{name}", "Ana")
                        .replace("{item}", "report.pdf"),
                ),
                ("phase_waiting", core.phase_waiting.replace("{name}", "Ana")),
                (
                    "done_sent_file",
                    core.done_sent_file.replace("{name}", "Ana"),
                ),
            ] {
                assert!(page.contains(&text), "{lang:?}: {key}: {text}");
            }
            assert!(
                self::page(lang).contains(dodavo_core::DONATE_URL),
                "{lang:?}"
            );
        }
    }

    /// A manual says what the program needs and does. What was tested, and
    /// how it was made, belongs in `TODO.md`.
    #[test]
    fn the_pages_keep_to_what_the_program_does() {
        for lang in Lang::ALL {
            let page = visible(page(lang)).to_lowercase();
            for word in [
                "tested",
                "testing",
                "as is",
                "testir",
                "takav kakav",
                "preizku",
                "takšen, kot je",
            ] {
                assert!(!page.contains(word), "{lang:?}: {word}");
            }
        }
    }

    /// Nothing of Windows or of the Mac in the pages, except where one is
    /// the other side of a transfer.
    #[test]
    fn the_pages_are_about_linux() {
        for lang in Lang::ALL {
            let page = visible(page(lang));
            for word in [
                "File Explorer",
                "SmartScreen",
                "Setup",
                "taskbar",
                "%APPDATA%",
                "NVDA",
                "JAWS",
                "Narrator",
                "VoiceOver",
                "Finder",
                "⌘",
                "Dock",
                "Eksplorer",
                "Istraživač",
                "Raziskovalec",
            ] {
                assert!(!page.contains(word), "{lang:?}: {word}");
            }
        }
    }

    /// The keys that the page gives are the ones that the windows take.
    #[test]
    fn the_page_gives_the_keys_of_the_main_window() {
        let source = include_str!("main_window.rs");
        let page = page(Lang::En);
        for (accel, keys) in [
            ("<Control>o", "<kbd>Ctrl</kbd>+<kbd>O</kbd>"),
            (
                "<Control><Shift>o",
                "<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>O</kbd>",
            ),
            ("<Control>m", "<kbd>Ctrl</kbd>+<kbd>M</kbd>"),
            ("<Control>n", "<kbd>Ctrl</kbd>+<kbd>N</kbd>"),
            ("\"F2\"", "<kbd>F2</kbd>"),
            ("\"Delete\"", "<kbd>Delete</kbd>"),
            ("<Control>b", "<kbd>Ctrl</kbd>+<kbd>B</kbd>"),
            ("<Control>comma", "<kbd>Ctrl</kbd>+<kbd>,</kbd>"),
            ("<Control>t", "<kbd>Ctrl</kbd>+<kbd>T</kbd>"),
        ] {
            assert!(source.contains(accel), "{accel}");
            assert!(page.contains(keys), "{keys}");
        }
    }

    fn get(port: u16, request: &str) -> String {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }

    #[test]
    fn the_browser_gets_the_page_and_its_style_and_nothing_else() {
        let port = serve(Lang::Hr).unwrap();
        let host = format!("Host: 127.0.0.1:{port}\r\n\r\n");
        let page = get(port, &format!("GET / HTTP/1.1\r\n{host}"));
        assert!(page.starts_with("HTTP/1.1 200 OK\r\n"), "{}", &page[..60]);
        assert!(page.contains("Content-Type: text/html; charset=utf-8\r\n"));
        assert!(page.ends_with(super::page(Lang::Hr)));
        let length = format!("Content-Length: {}\r\n", super::page(Lang::Hr).len());
        assert!(page.contains(&length));

        let css = get(port, &format!("GET /help.css?x HTTP/1.1\r\n{host}"));
        assert!(css.contains("Content-Type: text/css; charset=utf-8\r\n"));
        assert!(css.ends_with(CSS));

        let head = get(port, &format!("HEAD /help.html HTTP/1.1\r\n{host}"));
        assert!(head.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(head.ends_with("\r\n\r\n"));

        for request in [
            "GET /../secret.key HTTP/1.1\r\n",
            "GET /etc/passwd HTTP/1.1\r\n",
            "POST / HTTP/1.1\r\n",
            "nonsense\r\n",
        ] {
            let answer = get(port, &format!("{request}{host}"));
            assert!(
                answer.starts_with("HTTP/1.1 404 Not Found\r\n"),
                "{request}"
            );
            assert!(answer.ends_with("\r\n\r\n"), "{request}");
        }
        // Only this computer is listened to.
        assert_eq!(resource("/", Lang::En).unwrap().1, super::page(Lang::En));
    }
}
