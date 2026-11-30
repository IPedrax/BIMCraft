//! Manage Links (egui's `manage_links.rs`), as Revit's dialog: a tab for each kind of file the project reads from elsewhere, a row for each
//! file with its status, how many instances place it and where it is, and Reload and Unload. What it lists is the core's `links`; what
//! its buttons do, `reload`, `unload`, `reload_cad`, `reload_mesh` and `reload_image`. Reload From (another file in its place) and the
//! saved path's relative or absolute form are left to the commands' forms, which Find opens; Link Model opens its own.

use rune::TextEdit;
use serde_json::{Value, json};

use super::{Cell, Discipline, Foot, Host, Outcome, Section};
use crate::lang::{t, tf};

/// The tabs: the kind `links` names each, and what the dialog calls it.
const TABS: [(&str, &str); 7] = [
    ("projects", "BIMCraft"),
    ("ifc", "IFC"),
    ("cad", "CAD Formats"),
    ("pdf", "PDFs"),
    ("images", "Images"),
    ("clouds", "Point Clouds"),
    ("models", "3D Models"),
];
/// The most rows of a tab listed.
const MAX_ROWS: usize = 300;

/// What a status is called in the dialog.
fn status_label(status: &str) -> String {
    match status {
        "loaded" => t("Loaded").to_string(),
        "not loaded" => t("Not Loaded").to_string(),
        "unloaded" => t("Unloaded").to_string(),
        "not found" => t("Not Found").to_string(),
        "imported" => t("Imported").to_string(),
        other => other.to_string(),
    }
}

/// The command that reads a row's file again and its parameters, or none for a kind that cannot be.
fn reload_of(kind: &str, row: &Value) -> Option<(&'static str, Value)> {
    let first = row["ids"][0].clone();
    match kind {
        "projects" | "ifc" => Some(("reload", json!({"id": first}))),
        "cad" if row["path"].is_string() => Some(("reload_cad", json!({"cad": row["name"]}))),
        "models" => Some(("reload_mesh", json!({"path": row["path"]}))),
        "images" | "pdf" if row["path"].is_string() => Some(("reload_image", json!({"id": first}))),
        _ => None,
    }
}

pub struct LinkSet {
    tab: usize,
    /// What `links` said when the dialog last asked.
    listed: Value,
    error: Option<String>,
}

impl LinkSet {
    pub fn open() -> LinkSet {
        LinkSet { tab: 0, listed: Value::Null, error: None }
    }

    fn rows(&self) -> Vec<Value> {
        TABS.get(self.tab).and_then(|(kind, _)| self.listed[*kind].as_array()).cloned().unwrap_or_default()
    }

    fn relist(&mut self, host: &mut dyn Host) {
        match host.execute("links", &json!({})) {
            Ok(v) => self.listed = v,
            Err(why) => self.error = Some(crate::forms::cut(&why, 2_000)),
        }
    }
}

impl Discipline for LinkSet {
    fn title(&self) -> String {
        t("Manage Links").to_string()
    }

    fn width(&self) -> f32 {
        860.0
    }

    fn tabs(&self) -> Vec<String> {
        let n = |kind: &str| self.listed[kind].as_array().map_or(0, Vec::len);
        TABS.iter().map(|(kind, label)| format!("{} ({})", t(label), n(kind))).collect()
    }

    fn tab(&self) -> usize {
        self.tab
    }

    fn opened(&mut self, host: &mut dyn Host) {
        self.relist(host);
    }

    fn sections(&self) -> Vec<Section> {
        let kind = TABS.get(self.tab).map_or("", |(kind, _)| *kind);
        let rows = self.rows();
        if rows.is_empty() {
            return vec![Section::new("", vec![vec![Cell::text(t("Nothing is linked here"), 600.0)]])];
        }
        let head =
            vec![Cell::head(t("Name"), 170.0), Cell::head(t("Status"), 90.0), Cell::head(t("Used"), 50.0), Cell::head(t("Path"), 280.0)];
        let mut table = vec![head];
        for (i, row) in rows.iter().enumerate().take(MAX_ROWS) {
            let text = |key: &str| row[key].as_str().unwrap_or_default().to_string();
            let status = text("status");
            let can_unload = matches!(kind, "projects" | "ifc") && status != "unloaded";
            table.push(vec![
                Cell::text(text("name"), 170.0),
                Cell::text(status_label(&status), 90.0),
                Cell::text(row["instances"].as_u64().unwrap_or(0).to_string(), 50.0),
                Cell::text(text("path"), 280.0),
                Cell::button("reload", i, t("Reload"), reload_of(kind, row).is_some()),
                Cell::button("unload", i, t("Unload"), can_unload),
            ]);
        }
        let mut sections = vec![Section::new("", table)];
        if rows.len() > MAX_ROWS {
            sections.push(Section::new("", vec![vec![Cell::text(tf("and {} more", &[&(rows.len() - MAX_ROWS).to_string()]), 300.0)]]));
        }
        sections
    }

    fn edit(&self, _i: usize) -> Option<&TextEdit> {
        None
    }

    fn edit_mut(&mut self, _i: usize) -> Option<&mut TextEdit> {
        None
    }

    fn press(&mut self, action: &str, arg: usize, host: &mut dyn Host) -> Outcome {
        let kind = TABS.get(self.tab).map_or("", |(kind, _)| *kind);
        let row = self.rows().get(arg).cloned();
        match (action, row) {
            ("tab", _) => {
                self.tab = arg.min(TABS.len() - 1);
                self.error = None;
            }
            ("reload", Some(row)) => {
                if let Some((command, params)) = reload_of(kind, &row) {
                    match host.execute(command, &params) {
                        // `reload` says what it could not read rather than failing.
                        Ok(v) => {
                            self.error = v["failed"][0]["error"].as_str().map(|e| crate::forms::cut(e, 2_000));
                            self.relist(host);
                        }
                        Err(why) => self.error = Some(crate::forms::cut(&why, 2_000)),
                    }
                }
            }
            ("unload", Some(row)) => match host.execute("unload", &json!({"id": row["ids"][0]})) {
                Ok(_) => {
                    self.error = None;
                    self.relist(host);
                }
                Err(why) => self.error = Some(crate::forms::cut(&why, 2_000)),
            },
            ("link", _) => {
                host.open_form("link");
                return Outcome::Close;
            }
            ("close", _) => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        vec![Foot::new("link", t("Link Model"), false), Foot::new("close", t("Close"), true)]
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::discipline::Kind;

    #[test]
    fn a_project_with_no_links_lists_none_and_every_tab_reads() {
        let mut app = App::sample();
        assert!(app.open_discipline(Kind::ManageLinks));
        let tabs = app.dialogs.discipline.as_ref().map(|o| o.dialog.tabs()).unwrap_or_default();
        assert_eq!(tabs.len(), TABS.len());
        assert!(tabs[0].ends_with("(0)"), "{tabs:?}");
        for (i, name) in tabs.iter().enumerate() {
            app.discipline_press("tab", i);
            let o = app.dialogs.discipline.as_ref().expect("open");
            assert!(!o.dialog.sections().is_empty() && o.dialog.error().is_none(), "{name}");
        }
        app.discipline_press("reload", 7);
        app.discipline_press("unload", 7);
        assert!(app.dialogs.discipline.is_some(), "a row that is not there does nothing");
    }

    #[test]
    fn a_row_is_reloaded_or_unloaded_by_its_commands_and_link_model_opens_its_form() {
        let row = json!({"name": "tower", "ids": [100_005], "status": "loaded", "path": "tower.bimc", "instances": 1});
        assert_eq!(reload_of("projects", &row), Some(("reload", json!({"id": 100_005}))));
        assert_eq!(reload_of("clouds", &row), None);
        assert_eq!(reload_of("cad", &json!({"name": "plan", "path": null})), None, "an imported drawing has no file to read");
        assert_eq!(reload_of("cad", &json!({"name": "plan", "path": "plan.dxf"})), Some(("reload_cad", json!({"cad": "plan"}))));
        assert_eq!(status_label("not found"), "Not Found");

        let mut app = App::sample();
        app.open_discipline(Kind::ManageLinks);
        assert!(!app.discipline_press("link", 0), "the form replaces it");
        assert!(app.dialogs.discipline.is_none() && app.dialogs.form.is_some());
    }
}
