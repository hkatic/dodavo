//! Access keys for the labels of one window or dialog: each label gets a
//! letter of its own, underlined, that Alt reaches it by. The texts of
//! Linux's table have none of their own, since which letters are free depends
//! on what else is in the window.

/// The access keys given out so far in one window, dialog or menu.
#[derive(Debug, Default)]
pub struct Keys {
    taken: Vec<char>,
}

impl Keys {
    /// `text` with one of its letters marked as its access key: the first
    /// letter of a word that is free, or else the first free letter. A text
    /// whose letters are all taken stays without one.
    pub fn label(&mut self, text: &str) -> String {
        let escaped = text.replace('_', "__");
        let free = |c: char, taken: &[char]| c.is_alphanumeric() && !taken.contains(&lower(c));
        let mut at_word_start = true;
        let mut first_in_word = None;
        let mut first_anywhere = None;
        for (index, c) in escaped.char_indices() {
            if free(c, &self.taken) {
                if at_word_start && first_in_word.is_none() {
                    first_in_word = Some((index, c));
                }
                if first_anywhere.is_none() {
                    first_anywhere = Some((index, c));
                }
            }
            at_word_start = !c.is_alphanumeric();
        }
        match first_in_word.or(first_anywhere) {
            Some((index, c)) => {
                self.taken.push(lower(c));
                format!("{}_{}", &escaped[..index], &escaped[index..])
            }
            None => escaped,
        }
    }

    /// Notes the access key that `label` has already (after its "_"), so that
    /// no other label gets it.
    pub fn keep(&mut self, label: &str) {
        let mut chars = label.chars();
        while let Some(c) = chars.next() {
            if c == '_' {
                match chars.next() {
                    Some('_') | None => {}
                    Some(key) => {
                        self.taken.push(lower(key));
                        return;
                    }
                }
            }
        }
    }
}

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_label_gets_a_letter_of_its_own() {
        let mut keys = Keys::default();
        assert_eq!(keys.label("Cancel"), "_Cancel");
        assert_eq!(keys.label("Copy"), "C_opy");
        assert_eq!(keys.label("Cancel Transfer"), "Cancel _Transfer");
        assert_eq!(keys.label("co"), "co");
        assert_eq!(keys.label("Čekaj"), "_Čekaj");
        assert_eq!(keys.label("čas"), "č_as");
    }

    #[test]
    fn a_key_that_a_label_has_is_kept() {
        let mut keys = Keys::default();
        keys.keep("Send _File…");
        keys.keep("a__b");
        assert_eq!(keys.label("Folder"), "F_older");
        assert_eq!(keys.label("a_b"), "_a__b");
    }
}
