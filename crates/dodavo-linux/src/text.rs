//! Texts: the shared table (`tr!`), which the Windows program uses too, and
//! Linux's own (`linux_tr!`) where GNOME says something differently.

/// A label of the Windows table as GTK takes it: its access key is marked
/// with "_" instead of "&", and a keyboard shortcut after a tab is left out
/// (GTK shows the one of the action).
pub fn label(text: &str) -> String {
    let text = text.split('\t').next().unwrap_or(text);
    let mut out = String::with_capacity(text.len() + 2);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '&' if chars.peek() == Some(&'&') => {
                chars.next();
                out.push('&');
            }
            '&' => out.push('_'),
            '_' => out.push_str("__"),
            c => out.push(c),
        }
    }
    out
}

/// A label without its access key, for where none can be shown (a window
/// title, a name for a screen reader).
pub fn plain(text: &str) -> String {
    let text = text.split('\t').next().unwrap_or(text);
    text.replace("&&", "\u{0}")
        .replace('&', "")
        .replace('\u{0}', "&")
}

/// A label of the Windows table that ends with a colon as a name: without
/// the colon and the access key.
pub fn name(text: &str) -> String {
    plain(text).trim_end_matches(':').to_string()
}

/// A text of Linux's table whose wording depends on the number `n`, with
/// `{n}` filled in.
pub fn plural(text: &dodavo_core::i18n::Plural, n: u64) -> String {
    let lang = dodavo_core::i18n::linux::s().lang;
    dodavo_core::i18n::fill(
        dodavo_core::i18n::pick_plural(lang, text, n),
        &[("n", &n as &dyn std::fmt::Display)],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_get_gtk_access_keys() {
        assert_eq!(label("Send &File…\tCtrl+O"), "Send _File…");
        assert_eq!(label("Save && Close"), "Save & Close");
        assert_eq!(label("a_b"), "a__b");
        assert_eq!(plain("&Recipients:"), "Recipients:");
        assert_eq!(plain("Save && Close"), "Save & Close");
        assert_eq!(name("&Recipients:"), "Recipients");
    }
}
