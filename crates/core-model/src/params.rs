//! The one way a command's error is worded: its id, a colon, and the reason, capped so a hostile value cannot fill a log.

/// The most characters an error keeps before it is cut.
const MAX_MESSAGE: usize = 2000;

/// `cmd`'s error: `cmd: msg`, cut at [`MAX_MESSAGE`] with a count of what is left.
pub fn bad(cmd: &str, msg: impl std::fmt::Display) -> String {
    let text = format!("{cmd}: {msg}");
    match text.char_indices().nth(MAX_MESSAGE) {
        Some((cut, _)) => format!("{}… ({} more characters)", &text[..cut], text[cut..].chars().count()),
        None => text,
    }
}
