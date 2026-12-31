//! The extensions of BIMCraft's files: what a save writes, and what an open still reads (discussion 310).
//!
//! A project is a `.bimc`, its backup a `.bimb`, a template a `.bimt`, a family a `.bimf` and a set of assets a `.bima`; a template and a backup hold the
//! same JSON as a project. They are short because a long extension eats into a path where systems limit its length. What
//! earlier versions wrote still opens: a project's `.bimcraft` (and the `.revcraft` before it), and a family's `.json`.
use std::path::{Path, PathBuf};

/// A project's, which Save As offers first.
pub const PROJECT: &str = "bimc";
/// A project's backup, the recovery copy autosave keeps.
pub const BACKUP: &str = "bimb";
pub const TEMPLATE: &str = "bimt";
pub const FAMILY: &str = "bimf";
/// A project's assets taken out to share: materials, fill types and patterns, line patterns and styles, and pictures
/// (`bima.rs`).
pub const ASSETS: &str = "bima";
/// A technical standard of the project's, taken out to share or brought back (`standards.rs`).
pub const STANDARD: &str = "bimstd";

/// A project before the short names, and before that.
pub const OLD_PROJECT: &str = "bimcraft";
pub const OLDER_PROJECT: &str = "revcraft";
/// A family before the short names.
pub const OLD_FAMILY: &str = "json";

/// Every extension a project is read under, the default first.
pub const PROJECTS: [&str; 5] = [PROJECT, TEMPLATE, BACKUP, OLD_PROJECT, OLDER_PROJECT];
/// What Save As offers: a project or a template.
pub const SAVED: [&str; 2] = [PROJECT, TEMPLATE];
/// What a family dialog lists, the one Save Family writes first.
pub const FAMILIES: [&str; 2] = [FAMILY, OLD_FAMILY];

/// Read a standalone family definition using the same byte limit for project commands and the desktop editor.
pub fn read_family_text(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let limit = crate::commands::MAX_FILE;
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    let file = std::fs::File::open(path).map_err(err)?;
    let size = file.metadata().map_err(err)?.len();
    let too_large = |bytes: u64| format!("{} is too large ({bytes} bytes)", path.display());
    if size >= limit {
        return Err(too_large(size));
    }
    let mut text = String::new();
    let read = file.take(limit).read_to_string(&mut text).map_err(err)? as u64;
    if read == limit {
        return Err(too_large(read));
    }
    Ok(text)
}

fn has<S: AsRef<str>>(path: &Path, extensions: &[S]) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| extensions.iter().any(|x| e.eq_ignore_ascii_case(x.as_ref())))
}

/// Whether `path` is named as a project of any of its names.
pub fn is_project(path: &Path) -> bool {
    has(path, &PROJECTS)
}

/// Whether `path` is named as a family at sight. A `.json` is not: it may be anything, and one that holds a project opens as one.
pub fn is_family(path: &Path) -> bool {
    has(path, &[FAMILY])
}

/// The file name a dialog offers for `stem`: no path in it, and `.ext`.
pub fn file_name(stem: &str, ext: &str) -> String {
    format!("{}.{ext}", stem.replace(['/', '\\'], "-"))
}

/// The file name a report dialog offers for `title`: characters a file name may not hold are
/// replaced with `-`, spaces and dots at the ends are dropped, the stem is capped at 80 characters
/// (never splitting one), an empty result is `report`, and `.ext` is added.
pub fn report_name(title: &str, ext: &str) -> String {
    let invalid = |c: char| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|');
    // A title of only forbidden characters, spaces or dots has no name of its own.
    let meaningful = title.chars().any(|c| !invalid(c) && c != ' ' && c != '.');
    let stem: String = if meaningful { title.chars().map(|c| if invalid(c) { '-' } else { c }).collect() } else { String::new() };
    let stem = stem.trim_matches(|c| c == ' ' || c == '.');
    let stem: String = stem.chars().take(80).collect();
    let stem = stem.trim_matches(|c| c == ' ' || c == '.').to_string();
    let stem = if stem.is_empty() { "report".to_string() } else { stem };
    let ext = ext.trim_start_matches('.');
    if ext.is_empty() { stem } else { format!("{stem}.{ext}") }
}

/// `path` as typed in a save dialog: kept if it ends in one of `extensions`, else with the first.
pub fn named<S: AsRef<str>>(path: PathBuf, extensions: &[S]) -> PathBuf {
    match extensions.first() {
        Some(first) if !has(&path, extensions) => path.with_extension(first.as_ref()),
        _ => path,
    }
}
