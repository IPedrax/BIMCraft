//! The list is whole (no empty message, none twice, sorted), and every message in it is a message of the interface template, which is what
//! keeps its translations.

use std::collections::BTreeSet;

use super::ALL;

/// A quoted string of a `.pot` file, as the text it stands for.
fn unquote(line: &str) -> String {
    let inner = line.trim().strip_prefix('"').and_then(|l| l.strip_suffix('"')).unwrap_or_else(|| panic!("not a quoted string: {line}"));
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(c @ ('"' | '\\')) => out.push(c),
            other => panic!("an escape this test does not know, {other:?}, in {line}"),
        }
    }
    out
}

/// The template's `(context, msgid)` entries, read from the file on disk. An obsolete entry (`#~`) is a comment here, so it does not count.
fn template() -> BTreeSet<(String, String)> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../translations/ui/bimcraft-ui.pot");
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut entries = BTreeSet::new();
    let (mut context, mut id) = (String::new(), String::new());
    // Which string a continuation line adds to: Some(true) the context, Some(false) the msgid, None a msgstr.
    let mut field = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("msgctxt ") {
            context = unquote(rest);
            field = Some(true);
        } else if let Some(rest) = line.strip_prefix("msgid ") {
            id = unquote(rest);
            field = Some(false);
        } else if line.starts_with("msgstr") {
            entries.insert((std::mem::take(&mut context), std::mem::take(&mut id)));
            field = None;
        } else if line.starts_with('"') {
            match field {
                Some(true) => context.push_str(&unquote(line)),
                Some(false) => id.push_str(&unquote(line)),
                None => {}
            }
        }
    }
    assert!(entries.len() > 1000, "the template was read as {} entries: the parser lost its way", entries.len());
    entries
}

#[test]
fn the_list_has_no_empty_message_and_none_twice_and_is_sorted() {
    assert!(!ALL.is_empty(), "the list is empty");
    let mut seen = BTreeSet::new();
    for message in ALL {
        assert!(!message.is_empty(), "an empty message in the list");
        assert!(seen.insert(*message), "{message:?} is in the list twice");
    }
    assert!(ALL.windows(2).all(|pair| pair[0] < pair[1]), "the list is not sorted by text");
}

#[test]
fn every_message_of_the_list_is_a_message_of_the_template_with_no_context() {
    let template = template();
    let missing: Vec<_> = ALL.iter().filter(|&&message| !template.contains(&(String::new(), message.to_owned()))).collect();
    assert!(
        missing.is_empty(),
        "not a message of translations/ui/bimcraft-ui.pot (no context), so its translations would not reach Rune: {missing:?}"
    );
}
