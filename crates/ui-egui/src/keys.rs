//! How a shortcut is written for the system the window runs on. The app's words, its tips and its saved shortcuts say
//! `Ctrl+S` everywhere; a Mac's keyboard has Command there, and Option where others have Alt. So what is shown goes
//! through [`shown`], which leaves the text as it is on Windows and Linux and names the Mac's keys on a Mac: `Cmd+S`,
//! `Option+Enter`. The keys are words, not the signs `⌘` and `⌥`: the fonts the window carries (Plex, and egui's behind
//! it) have neither, and a missing sign is an empty box in every menu. The saved form (`shortcuts::display_binding`) is
//! never changed.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Whether the window runs on a Mac.
pub fn mac() -> bool {
    cfg!(target_os = "macos")
}

/// `text` as this system names its keys.
pub fn shown(text: &str) -> Cow<'_, str> {
    shown_on(text, mac())
}

/// `text` with a Mac's names for the keys when `mac`, and as it is otherwise: `Ctrl+Shift+S` is `Cmd+Shift+S`,
/// `Alt+Enter` is `Option+Enter`, and so are the keys named alone in a sentence. A key is read only as a word of its
/// own, so `Controls`, `Alternate` and `AltGr+Ą` stay. Where a text says what Alt is on a Mac itself, in brackets after it
/// (`Alt (Option on a Mac)`, in any language), the brackets go: there it is Option once.
pub fn shown_on(text: &str, mac: bool) -> Cow<'_, str> {
    if !mac || !(text.contains("Ctrl") || text.contains("Alt")) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 8);
    let mut rest = text;
    let mut word_before = false;
    while let Some(c) = rest.chars().next() {
        let found = if word_before {
            None
        } else {
            [("Ctrl", "Cmd"), ("Alt", "Option")].into_iter().find_map(|(key, mac)| {
                let after = rest.strip_prefix(key)?;
                (!after.chars().next().is_some_and(char::is_alphanumeric)).then_some((key, mac, after))
            })
        };
        if let Some((key, mac, after)) = found {
            out.push_str(mac);
            rest = if key == "Alt" { without_mac_note(after) } else { after };
            word_before = true;
        } else {
            out.push(c);
            word_before = c.is_alphanumeric();
            rest = &rest[c.len_utf8()..];
        }
    }
    Cow::Owned(out)
}

/// `after` an Alt, without the brackets that follow it when they are about the Mac: ` (Option on a Mac)`, or the full-width
/// ones Chinese writes. Every language names the Mac in Latin letters.
fn without_mac_note(after: &str) -> &str {
    let open = after.trim_start();
    let note = open.strip_prefix('(').or_else(|| open.strip_prefix('（'));
    match note.and_then(|n| n.split_once([')', '）'])) {
        Some((note, rest)) if note.contains("Mac") => rest,
        _ => after,
    }
}

/// [`shown`] for a text that lives as long as the app, as the interface's words do: on a Mac the rewritten text is
/// kept, one for each text that names a key, so the same words come back each frame without being written again.
pub fn kept(text: &str) -> &str {
    kept_on(text, mac())
}

fn kept_on(text: &str, mac: bool) -> &str {
    let Cow::Owned(written) = shown_on(text, mac) else { return text };
    static KEPT: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    let Ok(mut kept) = KEPT.get_or_init(Default::default).lock() else { return text };
    if let Some(found) = kept.get(text) {
        return found;
    }
    let leaked: &'static str = Box::leak(written.into_boxed_str());
    kept.insert(text.to_string(), leaked);
    leaked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_and_linux_keep_ctrl_as_it_is_written() {
        for text in [
            "Ctrl+X",
            "Ctrl+Shift+S",
            "Paste (Ctrl+V): the copied elements follow the cursor",
            "Ctrl adds, Shift takes away",
            "Hold Alt to copy",
        ] {
            assert!(matches!(shown_on(text, false), Cow::Borrowed(t) if t == text), "{text}");
        }
        assert_eq!(kept_on("Paste (Ctrl+V)", false), "Paste (Ctrl+V)");
    }

    #[test]
    fn a_mac_names_command_for_ctrl_and_option_for_alt() {
        assert_eq!(shown_on("Ctrl+X", true), "Cmd+X");
        assert_eq!(shown_on("Ctrl+,", true), "Cmd+,");
        assert_eq!(shown_on("Ctrl+Shift+S", true), "Cmd+Shift+S");
        assert_eq!(shown_on("Ctrl+Shift+Alt+K", true), "Cmd+Shift+Option+K");
        assert_eq!(shown_on("Alt+Enter", true), "Option+Enter");
        assert_eq!(shown_on("Ctrl+Z (Ctrl+Y)", true), "Cmd+Z (Cmd+Y)");
        assert_eq!(shown_on("Ctrl K", true), "Cmd K");
    }

    #[test]
    fn a_mac_rewrites_the_keys_inside_a_sentence_and_in_other_languages() {
        assert_eq!(
            shown_on("Paste (Ctrl+V): the copied elements follow the cursor", true),
            "Paste (Cmd+V): the copied elements follow the cursor"
        );
        assert_eq!(shown_on("Move (Ctrl+D, MV)", true), "Move (Cmd+D, MV)");
        assert_eq!(shown_on("Click to select, Ctrl adds, Shift takes away.", true), "Click to select, Cmd adds, Shift takes away.");
        assert_eq!(shown_on("Вставить (Ctrl+V)", true), "Вставить (Cmd+V)");
        assert_eq!(shown_on("Hold Alt to copy", true), "Hold Option to copy");
    }

    #[test]
    fn a_mac_says_option_once_where_a_text_names_it_beside_alt() {
        assert_eq!(shown_on("Alt (Option on a Mac) and a drag pan", true), "Option and a drag pan");
        assert_eq!(shown_on("Alt (Wahltaste auf dem Mac) und", true), "Option und");
        assert_eq!(shown_on("Alt (Mac'te Option) ve", true), "Option ve");
        assert_eq!(shown_on("Alt（Mac 上为 Option）和", true), "Option和");
        assert_eq!(shown_on("Hold Alt (or Shift) to copy", true), "Hold Option (or Shift) to copy");
        assert_eq!(shown_on("Alt (Option on a Mac", true), "Option (Option on a Mac");
        assert_eq!(shown_on("Alt (Option on a Mac) and a drag pan", false), "Alt (Option on a Mac) and a drag pan");
    }

    #[test]
    fn a_mac_leaves_what_only_looks_like_a_key() {
        for text in ["F8", "WA", "Shift+F8", "Controls", "Alternate", "AltGr+Ą", "Del", "Shift takes away", "MyCtrl+X", "Ctrlx"] {
            assert_eq!(shown_on(text, true), text, "{text}");
        }
        assert_eq!(shown_on("Ctrl+A (AltGr+Ą)", true), "Cmd+A (AltGr+Ą)");
    }

    #[test]
    fn a_kept_text_is_written_once_and_handed_back() {
        let first = kept_on("Find a tool, a view or a setting (Ctrl+K)", true);
        assert_eq!(first, "Find a tool, a view or a setting (Cmd+K)");
        let again = kept_on("Find a tool, a view or a setting (Ctrl+K)", true);
        assert!(std::ptr::eq(first, again), "the same text comes back, not a new one");
    }
}
