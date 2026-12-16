//! The texts of the Linux user interface that the other tables do not have,
//! or that are said differently on Linux (see [`linux_tr`](crate::linux_tr)).
//! The windows take the names of their buttons, menus and labels from the
//! table of `i18n`, with its access keys, as the Windows version does, and
//! the texts of the transfers come from there too. Where the shared code
//! says something differently on Linux ("app", a volume's name), the key is
//! in both tables and the code uses `os_tr!`. Written with GNOME's terms for
//! each language.

use super::{Lang, Plural};

mod en;
mod hr;
mod sl;
mod sr_latn;

super::strings! {
    Strings;
    texts {
        status_connecting,
        status_online,
        status_offline,
        network_problem,
        contact_invalid,
        recipient_gone,
        enter_recipient_name,
        invalid_contact_id,
        own_contact_id,
        contact_id_taken,
        name_taken,
        cancel,
        accept,
        wants_file,
        wants_folder,
        file_description,
        items_total,
        unknown_sender_warning,
        add_to_recipients,
        choose_save_folder,
        folder_unusable,
        space_confirm,
        my_id_label,
        copy,
        always_save_folder_label,
        received_extract,
        received_both,
        enter_my_name,
        invalid_save_folder,
        temp_folder_label,
        temp_folder_default,
        use_default,
        pick_temp_folder,
        invalid_temp_folder,
        warn_fat_temp,
        temp_fat_title,
        temp_fat_receive,
        temp_fat_send,
        temp_fat_choose,
        continue_anyway,
        dont_warn_again,
        settings_not_saved,
        settings_title,
        about_text,
        license_title,
        license_dodavo,
        license_components,
        license_intro,
        website_failed,
        help_failed,
        update_title,
        update_headline,
        release_notes_label,
        install_update,
        remind_later,
        update_downloading,
        update_verifying,
        update_check_failed,
        update_failed,
        update_cancel_confirm,
        settings_unreadable,
        settings_backup,
        identity_failed,
        incoming_balloon_title,
        incoming_balloon,
        receiving_balloon_title,
        receiving_balloon,
        cancelled_balloon_title,
        restored_balloon_title,
        restored_balloon,
        restored_cancelling_balloon,
        update_balloon_title,
        update_balloon,
        updated_balloon_title,
        updated_balloon,
        menu_preferences,
        menu_quit,
        menu_transfers,
        menu_no_transfers,
        menu_open_dodavo,
        change_id_button,
        change,
        change_id_confirm,
        change_id_text,
        change_id_done,
        change_id_done_text,
        change_id_busy,
        change_id_failed,
        change_id_not_ready,
        add_recipient_title,
        edit_recipient_title,
        recipient_name_label,
        recipient_name_help,
        contact_id_label,
        recipient_hint,
        add,
        save,
        remove,
        remove_text,
        block_confirm,
        block_text,
        block_recipient_text,
        block,
        pick_recipient_text,
        no_recipients_title,
        no_recipients_text,
        send_action,
        transfers_title,
        open,
        show_in_finder,
        choose,
        accept_anyway,
        space_ok,
        space_short,
        space_fat,
        settings_general,
        settings_receiving,
        settings_blocked,
        blocked_senders_label,
        blocked_entry,
        blocked_none,
        unblock,
        my_name_label,
        my_name_help,
        open_at_login,
        hide_at_login,
        show_in_menu_bar,
        check_updates,
        language_label,
        language_system,
        always_save,
        auto_accept,
        auto_accept_note,
        limit_size,
        limit_size_label,
        limit_unit_name,
        unit_mb,
        unit_gb,
        over_limit_label,
        over_ask,
        over_decline,
        over_decline_tell,
        recipient_limit_label,
        recipient_limit_help,
        recipient_limit_general,
        recipient_limit_none,
        recipient_limit_own,
        received_folder_label,
        received_zip,
        login_item_failed,
        quit_text,
        quit_keep,
        quit_cancel_transfers,
        dont_quit,
        about_notice,
        license_show_label,
        error_no_access,
        error_name_too_long,
        error_read_only,
        error_system,
        tx_part_in_use,
        tx_peer_part_in_use,
        phase_part_in_use,
        phase_peer_part_in_use,
        part_in_use_balloon,
        peer_part_in_use_balloon,
        notify_saved,
        update_checking,
        panic_message,
        panic_message_goes_on,
        language_restart,
        reopen_later,
        update_latest,
        cancelled_text,
        // Chat, and the sounds with their settings.,
        chat_title,
        chat_unknown_warning,
        chat_history_label,
        chat_message_label,
        chat_add,
        chat_delete,
        chat_head,
        chat_head_mine,
        chat_head_failed,
        chat_entry,
        chat_said,
        chat_typing,
        chat_not_sent,
        chat_not_saved,
        chat_delete_confirm,
        chat_delete_text,
        chat_deleted,
        chat_balloon_title,
        chat_error_cannot_chat,
        several_title,
        several_to,
        several_note,
        delete,
        settings_chat,
        chat_from_label,
        chat_from_anyone,
        chat_from_recipients,
        send_typing,
        announce_typing,
        chat_delete_all,
        chat_delete_all_confirm,
        chat_delete_failed,
        chat_deleted_all,
        settings_sounds,
        sounds_on,
        sounds_events_label,
        sound_choice_default,
        sound_choice_off,
        sound_play,
        sounds_reset,
        sound_pick_title,
        sound_not_playable,
        sound_message_received,
        sound_message_sent,
        sound_typing,
        sound_message_failed,
        sound_incoming,
        sound_started,
        sound_completed,
        sound_failed,
        sound_cancelled,
        sound_connection_lost,
        sound_continues,
        open_failed,
        awake_reason,
        chat_copied,
        appearance_label,
        theme_system,
        theme_light,
        theme_dark,
        sound_play_event,
        unblocked,
        sounds_were_reset,
        background_hint,
        background_hint_tray,
        tray_tip,
        cancel_update,
        update_building,
        update_installed_title,
        update_installed,
        restart_dodavo,
        update_not_self,
        open_website,
        update_err_unpack,
        update_err_script,
        update_err_no_reason,
        show_build_log,
        update_continue,
        send_with,
        file_manager_menu,
        file_manager_menu_failed,
        update_restarting,
        how_it_works,
    }
    plurals {
        folder_description,
        wants_items,
        quit_instruction,
        change_id_transfers,
        transfers_in_progress,
    }
}

/// The table of `lang`.
pub fn strings(lang: Lang) -> &'static Strings {
    match lang {
        Lang::En => &en::EN,
        Lang::Hr => &hr::HR,
        Lang::SrLatn => &sr_latn::SR_LATN,
        Lang::Sl => &sl::SL,
    }
}

/// The texts of the current language.
pub fn s() -> &'static Strings {
    strings(super::lang())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn placeholders(text: &str) -> BTreeSet<String> {
        let mut set = BTreeSet::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            let after = &rest[start + 1..];
            let Some(end) = after.find('}') else { break };
            set.insert(after[..end].to_string());
            rest = &after[end + 1..];
        }
        set
    }

    #[test]
    fn tables_match_english() {
        let en = strings(Lang::En);
        for lang in Lang::ALL {
            let table = strings(lang);
            assert_eq!(table.lang, lang);
            for ((key, text), (_, en_text)) in table.texts().into_iter().zip(en.texts()) {
                assert!(!text.is_empty(), "{lang:?}: {key} is empty");
                assert_eq!(placeholders(text), placeholders(en_text), "{lang:?}: {key}");
            }
            for ((key, plural), (_, en_plural)) in table.plurals().into_iter().zip(en.plurals()) {
                for (form, en_form) in [
                    (plural.one, en_plural.one),
                    (plural.two, en_plural.two),
                    (plural.few, en_plural.few),
                    (plural.other, en_plural.other),
                ] {
                    assert!(!form.is_empty(), "{lang:?}: {key} is empty");
                    assert_eq!(placeholders(form), placeholders(en_form), "{lang:?}: {key}");
                }
            }
        }
    }

    /// What only makes sense on Windows does not come along, nor do access
    /// keys: a text of this table that names a control gets its key where
    /// the window is made.
    #[test]
    fn no_other_systems_in_the_linux_texts() {
        for lang in Lang::ALL {
            for (key, text) in strings(lang).texts() {
                assert!(!text.contains('&'), "{lang:?}: {key}");
                assert!(!text.contains('\t'), "{lang:?}: {key}");
                for word in [
                    "Windows",
                    "Explorer",
                    "Setup",
                    "program ",
                    "programa",
                    "taskbar",
                    "notification area",
                    "područj",
                    "območj",
                    "oblast",
                    "Finder",
                    "Dock",
                    "macOS",
                    "VoiceOver",
                    "Android",
                    "TalkBack",
                ] {
                    assert!(!text.contains(word), "{lang:?}: {key}: {word}");
                }
            }
        }
    }
}
