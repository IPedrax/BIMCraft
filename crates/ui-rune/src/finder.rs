//! Find (Ctrl+K), the pure part: every tool of the palette, every command of the core's table and every view (the levels) that has
//! the words typed in its name, its id or its Revit-style shortcut, best matches first. egui's `find.rs` is the model for it; the
//! dialog (`ui/find.rs`) draws the list and `App::pick_found` does what a row says.

use bimcraft_core::engine;
use bimcraft_core::ids::Id;

use crate::family::DocId;
use crate::lang::t;
use crate::library::{self, Source};
use crate::tools;

/// The most rows Find lists.
pub const MOST: usize = 18;

/// What a row of Find does.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    /// Puts the tool in hand (`App::set_tool`).
    Tool(&'static str),
    /// Opens the command's form.
    Command(&'static str),
    /// Shows the level's plan.
    Level(Id),
    /// Opens the Settings dialog.
    Settings,
    /// Shows the Assistant's panel.
    Assistant,
    /// Opens Type Properties on the selected element's type.
    TypeProperties,
    /// Opens the manager of a kind of library entry (Materials, Line Styles, Phases…).
    Manage(Source),
    /// Opens the Start dialog: New, Open, the recent files and the templates.
    Start,
    /// Opens the Co-Work dialog.
    CoWork,
    /// Opens a discipline dialog (Reinforce, Quantities and the rest).
    Discipline(crate::discipline::Kind),
    /// Runs a plugin's function, by its command id (`plugin:<plugin>:<function>`).
    Plugin(String),
    /// Opens the Start dialog on its list of categories, to begin a New Family.
    NewFamily,
    /// Shows an open family document.
    Family(DocId),
}

/// A function of a plugin that is loaded, as Find lists it: its command id, the label it has and the plugin's name.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginFn {
    pub id: String,
    pub label: String,
    pub plugin: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub label: String,
    /// What kind of row it is, or the shortcut a command has, said beside the label.
    pub note: String,
    pub found: Found,
}

/// Whether `text` has every word of `query` in it, whatever their case. Nothing typed matches nothing.
pub fn matches(text: &str, query: &str) -> bool {
    let text = text.to_lowercase();
    let mut words = query.split_whitespace().peekable();
    words.peek().is_some() && words.all(|w| text.contains(&w.to_lowercase()))
}

/// 0 for a label that is the first word typed, 1 for one that starts with it, 2 for one with a word that does, else 3.
fn rank(label: &str, first: &str) -> u8 {
    let label = label.to_lowercase();
    if label == first {
        0
    } else if label.starts_with(first) {
        1
    } else if label.split_whitespace().any(|w| w.starts_with(first)) {
        2
    } else {
        3
    }
}

/// What Find lists of the Family Editor: New Family, and each open family document by its name. Not in [`MOST`]: they come after the rest.
pub fn family_hits(query: &str, docs: &[(DocId, String)]) -> Vec<Hit> {
    let mut hits = Vec::new();
    let new = t("New Family");
    if matches(new, query) {
        hits.push(Hit { label: new.to_string(), note: t("Dialog").to_string(), found: Found::NewFamily });
    }
    for (id, name) in docs {
        if matches(name, query) {
            hits.push(Hit { label: name.clone(), note: t("Family").to_string(), found: Found::Family(*id) });
        }
    }
    hits
}

/// What Find lists for `query`: [`ranked`], [`MOST`] rows at most.
pub fn find(query: &str, levels: &[(Id, String)]) -> Vec<Hit> {
    find_with(query, levels, &[])
}

/// [`find`], and the functions of the plugins that are loaded.
pub fn find_with(query: &str, levels: &[(Id, String)], plugins: &[PluginFn]) -> Vec<Hit> {
    let mut hits = ranked(query, levels, plugins);
    hits.truncate(MOST);
    hits
}

/// Every tool, command and level with all the words of `query`: the label that is the word first, then one that starts with it, and
/// within each rank tools, then commands, then views.
fn ranked(query: &str, levels: &[(Id, String)], plugins: &[PluginFn]) -> Vec<Hit> {
    let first = query.split_whitespace().next().map(str::to_lowercase).unwrap_or_default();
    // (rank, group, row)
    let mut rows: Vec<(u8, u8, Hit)> = Vec::new();
    for info in &library::ALL {
        let label = t(info.title);
        if matches(&format!("{label} manage {}", info.command), query) {
            // The word Manage lists the managers first, before the commands whose own label has it (Manage Links).
            let r = if first == "manage" { 0 } else { rank(label, &first) };
            rows.push((r, 0, Hit { label: label.to_string(), note: t("Manage").to_string(), found: Found::Manage(info.source) }));
        }
    }
    let every = tools::TOOLS.iter().flat_map(|(_, list)| list.iter()).chain(tools::MODIFY.iter());
    for &(id, english) in every {
        let label = t(english);
        if matches(&format!("{label} {id}"), query) {
            rows.push((rank(label, &first), 0, Hit { label: label.to_string(), note: t("Tool").to_string(), found: Found::Tool(id) }));
        }
    }
    // Before the commands: a dialog of its own is what a row of the same name should open, not the generic form.
    for kind in crate::discipline::Kind::ALL {
        let label = t(kind.label());
        let shortcut = kind.shortcut();
        let command = kind.command().unwrap_or("");
        let menu = if command.is_empty() { None } else { engine::find(command).and_then(|c| c.menu) };
        let menu = menu.unwrap_or("");
        if matches(&format!("{label} {shortcut} {command} {menu}"), query) {
            // The word Manage names the Inquiry dialogs beside the managers, before Manage Links and the commands.
            let in_manage = matches!(kind, crate::discipline::Kind::ById | crate::discipline::Kind::Ids);
            let r = if first == "manage" && in_manage { 0 } else { rank(label, &first) };
            let note = if shortcut.is_empty() { t("Dialog").to_string() } else { shortcut.to_string() };
            rows.push((r, 1, Hit { label: label.to_string(), note, found: Found::Discipline(kind) }));
        }
    }
    for cmd in engine::commands() {
        // The dialog above is this command's row: the command's own form is not offered beside it.
        if crate::discipline::Kind::of_command(cmd.id).is_some() {
            continue;
        }
        let label = t(cmd.label);
        let shortcuts = cmd.aliases.join(", ");
        if matches(&format!("{label} {} {} {}", cmd.id, shortcuts, cmd.menu.unwrap_or_default()), query) {
            let note = if shortcuts.is_empty() { cmd.id.to_string() } else { shortcuts };
            rows.push((rank(label, &first), 1, Hit { label: label.to_string(), note, found: Found::Command(cmd.id) }));
        }
    }
    let settings = t("Settings");
    if matches(settings, query) {
        rows.push((rank(settings, &first), 1, Hit { label: settings.to_string(), note: t("Dialog").to_string(), found: Found::Settings }));
    }
    let assistant = t("Assistant");
    if matches(&format!("{assistant} AI"), query) {
        rows.push((rank(assistant, &first), 1, Hit { label: assistant.to_string(), note: "AI".to_string(), found: Found::Assistant }));
    }
    let start = t("Start");
    if matches(start, query) {
        rows.push((rank(start, &first), 1, Hit { label: start.to_string(), note: t("Dialog").to_string(), found: Found::Start }));
    }
    let cowork = t("Co-Work");
    if matches(cowork, query) {
        rows.push((rank(cowork, &first), 1, Hit { label: cowork.to_string(), note: t("Dialog").to_string(), found: Found::CoWork }));
    }
    let types = t("Type Properties");
    if matches(types, query) {
        rows.push((rank(types, &first), 1, Hit { label: types.to_string(), note: t("Dialog").to_string(), found: Found::TypeProperties }));
    }
    // A plugin's functions are its own words, not translated.
    for f in plugins {
        if matches(&format!("{} {}", f.label, f.plugin), query) {
            rows.push((
                rank(&f.label, &first),
                1,
                Hit { label: f.label.clone(), note: f.plugin.clone(), found: Found::Plugin(f.id.clone()) },
            ));
        }
    }
    for (id, name) in levels {
        if matches(name, query) {
            rows.push((rank(name, &first), 2, Hit { label: name.clone(), note: t("View").to_string(), found: Found::Level(*id) }));
        }
    }
    rows.sort_by_key(|(r, g, _)| (*r, *g));
    rows.into_iter().map(|(_, _, hit)| hit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn levels() -> Vec<(Id, String)> {
        vec![(100_001, "Podium".to_string()), (100_002, "Roof deck".to_string())]
    }

    #[test]
    fn new_family_and_the_open_documents_are_found_by_their_words() {
        let docs = [(DocId(1), "Table".to_string()), (DocId(2), "Chair".to_string())];
        let hits = family_hits("new fam", &docs);
        assert_eq!(hits.iter().map(|h| &h.found).collect::<Vec<_>>(), [&Found::NewFamily]);
        let hits = family_hits("chair", &docs);
        assert_eq!(hits, [Hit { label: "Chair".into(), note: "Family".into(), found: Found::Family(DocId(2)) }]);
        assert!(family_hits("", &docs).is_empty() && family_hits("sofa", &docs).is_empty());
    }

    #[test]
    fn every_word_typed_must_be_in_the_text_and_nothing_typed_matches_nothing() {
        assert!(matches("Curtain Wall", "wall curt"));
        assert!(matches("Curtain Wall", "  WALL "));
        assert!(!matches("Curtain Wall", "wall door"));
        assert!(!matches("Curtain Wall", ""));
        assert!(!matches("Curtain Wall", "   "));
    }

    #[test]
    fn a_tool_a_command_and_a_view_are_each_found_and_the_best_label_comes_first() {
        let hits = find("wall", &levels());
        assert_eq!(hits.first().map(|h| &h.found), Some(&Found::Tool("wall")), "the label that is the word, a tool before a command");
        assert!(hits.iter().any(|h| h.found == Found::Command("wall")), "the command of the same name is there too: {hits:?}");
        assert!(hits.len() <= MOST);

        let hits = find("podium", &levels());
        assert_eq!(hits, [Hit { label: "Podium".into(), note: "View".into(), found: Found::Level(100_001) }]);

        let hits = ranked("roof", &levels(), &[]);
        assert!(hits.iter().any(|h| h.found == Found::Tool("roof")) && hits.iter().any(|h| h.found == Found::Level(100_002)));
    }

    #[test]
    fn a_shortcut_or_an_id_finds_its_command() {
        let hits = ranked("wa", &[], &[]);
        let wall = hits.iter().find(|h| h.found == Found::Command("wall")).expect("WA is Wall's shortcut");
        assert!(wall.note.contains("WA"), "the shortcut is said beside it: {}", wall.note);
        assert!(ranked("adaptive_move", &[], &[]).iter().any(|h| h.found == Found::Command("adaptive_move")), "by id");
    }

    #[test]
    fn the_managers_are_found_by_name_and_by_the_word_manage_and_come_before_the_command_of_the_same_name() {
        let hits = ranked("materials", &[], &[]);
        assert_eq!(hits.first().map(|h| &h.found), Some(&Found::Manage(Source::Materials)), "{hits:?}");
        assert!(hits.iter().any(|h| h.found == Found::Command("material")), "the command is there too");
        let manage = ranked("manage", &[], &[]);
        for info in &library::ALL {
            assert!(manage.iter().any(|h| h.found == Found::Manage(info.source)), "{} is listed under Manage", info.title);
        }
        assert!(
            manage.iter().take(library::ALL.len()).all(|h| matches!(h.found, Found::Manage(_))),
            "and they come first, before Manage Links"
        );
        assert_eq!(manage.first().map(|h| &h.found), Some(&Found::Manage(Source::Materials)));
        assert!(
            manage.iter().any(|h| h.found == Found::Discipline(crate::discipline::Kind::ById)),
            "Select by ID is listed under Manage beside the managers: {manage:?}"
        );
        assert!(
            manage.iter().any(|h| h.found == Found::Discipline(crate::discipline::Kind::Ids)),
            "IDs of Selection is listed under Manage beside the managers: {manage:?}"
        );
        assert!(!manage.iter().any(|h| h.found == Found::Command("select_by_id")), "its command form is not listed beside it: {manage:?}");
        assert!(!manage.iter().any(|h| h.found == Found::Command("ids_of")), "its command form is not listed beside it: {manage:?}");
    }

    #[test]
    fn select_by_id_is_one_dialog_row_found_by_name_and_by_command_id() {
        use crate::discipline::Kind;
        let by_name = ranked("select by id", &[], &[]);
        assert!(by_name.iter().any(|h| h.found == Found::Discipline(Kind::ById)), "{by_name:?}");
        assert!(!by_name.iter().any(|h| h.found == Found::Command("select_by_id")), "{by_name:?}");
        let by_id = ranked("select_by_id", &[], &[]);
        assert!(by_id.iter().any(|h| h.found == Found::Discipline(Kind::ById)), "{by_id:?}");
        assert!(!by_id.iter().any(|h| h.found == Found::Command("select_by_id")), "{by_id:?}");
    }

    #[test]
    fn ids_of_selection_is_one_dialog_row_found_by_name_and_by_command_id() {
        use crate::discipline::Kind;
        let by_name = ranked("ids of selection", &[], &[]);
        assert!(by_name.iter().any(|h| h.found == Found::Discipline(Kind::Ids)), "{by_name:?}");
        assert!(!by_name.iter().any(|h| h.found == Found::Command("ids_of")), "{by_name:?}");
        let by_id = ranked("ids_of", &[], &[]);
        assert!(by_id.iter().any(|h| h.found == Found::Discipline(Kind::Ids)), "{by_id:?}");
        assert!(!by_id.iter().any(|h| h.found == Found::Command("ids_of")), "{by_id:?}");
    }

    #[test]
    fn settings_are_found_by_name() {
        let hits = ranked("settings", &[], &[]);
        assert_eq!(hits.first().map(|h| &h.found), Some(&Found::Settings), "its label is the word");
        assert!(ranked("sett", &levels(), &[]).iter().any(|h| h.found == Found::Settings));
    }

    #[test]
    fn the_dialogs_of_round_four_are_found_by_name_before_the_command_of_the_same_name() {
        use crate::discipline::Kind;
        for kind in [Kind::Snaps, Kind::SelectionFilter, Kind::TechnicalStandards, Kind::BuildingCodes, Kind::ManageLinks] {
            let hits = ranked(kind.label(), &[], &[]);
            assert_eq!(hits.first().map(|h| &h.found), Some(&Found::Discipline(kind)), "{kind:?}: {hits:?}");
        }
    }

    #[test]
    fn a_dialog_that_stands_in_for_a_command_is_one_row_and_no_two_rows_of_dialogs_are_named_alike() {
        use crate::discipline::Kind;
        for kind in Kind::ALL {
            let hits = ranked(kind.label(), &[], &[]);
            let own = hits.iter().filter(|h| h.found == Found::Discipline(kind)).count();
            assert_eq!(own, 1, "{kind:?}: {hits:?}");
            if let Some(id) = kind.command() {
                assert!(!hits.iter().any(|h| h.found == Found::Command(id)), "{kind:?} stands in for {id}: {hits:?}");
            }
            for code in kind.shortcut().split(", ").filter(|c| !c.is_empty()) {
                let hits = ranked(code, &[], &[]);
                assert!(hits.iter().any(|h| h.found == Found::Discipline(kind)), "{code} finds {kind:?}: {hits:?}");
                assert!(kind.command().is_none_or(|id| !hits.iter().any(|h| h.found == Found::Command(id))), "{code}: {hits:?}");
            }
        }
        // DD is one row, the dialog's; Materials is Manage > Materials and the command, and the Quantities dialog is not called by it.
        let dd = ranked("dd", &[], &[]);
        assert_eq!(dd.iter().filter(|h| h.note.contains("DD")).count(), 1, "{dd:?}");
        assert_eq!(dd.iter().filter(|h| h.found == Found::Discipline(Kind::RebarDetail)).count(), 1, "{dd:?}");
        let materials = ranked("materials", &[], &[]);
        assert!(!materials.iter().any(|h| matches!(h.found, Found::Discipline(_))), "{materials:?}");
        assert_eq!(ranked("quantities", &[], &[]).first().map(|h| &h.found), Some(&Found::Discipline(Kind::Materials)));
    }

    #[test]
    fn nothing_found_is_an_empty_list_and_a_short_word_is_cut_to_the_most() {
        assert!(find("", &levels()).is_empty());
        assert!(find("zzzzqqqq", &levels()).is_empty());
        assert_eq!(find("e", &levels()).len(), MOST);
        let hostile = "é\u{301}\u{0}".repeat(10_000);
        assert!(find(&hostile, &levels()).is_empty());
    }
}
