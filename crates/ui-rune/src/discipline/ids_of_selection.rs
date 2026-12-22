//! Manage > Inquiry > IDs of Selection (egui's `inquiry.rs`): what names each element selected, its category and name, its
//! id, GUID and IFC GlobalId, to read and copy. The selection is the window's, so nothing here changes the model, the
//! undo history or the project's modified state; the rows are looked up with the core's `inquiry::names`.

use bimcraft_core::ids::Id;
use bimcraft_core::inquiry::{self, Names};
use bimcraft_core::model::Model;
use rune::TextEdit;

use super::{Cell, Discipline, Foot, Host, Outcome, Section};
use crate::lang::{t, tf};
use crate::props::names::category;

/// The text copied by Copy All: the columns egui writes, with the raw category key a spreadsheet reads.
const HEADER: &str = "Category\tName\tID\tGUID\tIFC GlobalId";

/// IDs of Selection: the selected elements and what was copied last.
pub struct Ids {
    rows: Vec<Names>,
    said: Option<String>,
}

impl Ids {
    pub fn open(model: &Model, selection: &[Id]) -> Result<Ids, String> {
        if selection.is_empty() {
            return Err(t("Select something to see its IDs.").to_string());
        }
        let rows: Vec<Names> = selection.iter().filter_map(|id| inquiry::names(model, *id)).collect();
        if rows.is_empty() {
            return Err(t("Select something to see its IDs.").to_string());
        }
        Ok(Ids { rows, said: None })
    }

    fn ids(&self) -> Vec<String> {
        self.rows.iter().map(|n| n.id.to_string()).collect()
    }

    fn guids(&self) -> Vec<String> {
        self.rows.iter().map(|n| n.guid.to_string()).collect()
    }

    fn ifcs(&self) -> Vec<String> {
        self.rows.iter().map(|n| n.ifc.clone()).collect()
    }

    fn all_text(&self) -> String {
        let lines = self.rows.iter().map(|n| format!("{}\t{}\t{}\t{}\t{}", n.category, n.name, n.id, n.guid, n.ifc));
        std::iter::once(HEADER.to_string()).chain(lines).collect::<Vec<_>>().join("\n")
    }

    fn copy_ids_text(&self) -> String {
        self.ids().join("\n")
    }

    fn copy_guids_text(&self) -> String {
        self.guids().join("\n")
    }

    fn copy_ifcs_text(&self) -> String {
        self.ifcs().join("\n")
    }

    fn row_text(&self, i: usize) -> Option<String> {
        let n = self.rows.get(i)?;
        Some(format!("{}\t{}\t{}", n.id, n.guid, n.ifc))
    }

    fn copy_ids(&mut self, host: &mut dyn Host) {
        let n = self.rows.len().to_string();
        self.said = Some(tf("Copied {} IDs.", &[&n]));
        host.copy_text(self.copy_ids_text());
    }

    fn copy_guids(&mut self, host: &mut dyn Host) {
        let n = self.rows.len().to_string();
        self.said = Some(tf("Copied {} GUIDs.", &[&n]));
        host.copy_text(self.copy_guids_text());
    }

    fn copy_ifcs(&mut self, host: &mut dyn Host) {
        let n = self.rows.len().to_string();
        self.said = Some(tf("Copied {} IFC GlobalIds.", &[&n]));
        host.copy_text(self.copy_ifcs_text());
    }

    fn copy_all(&mut self, host: &mut dyn Host) {
        let n = self.rows.len().to_string();
        let text = self.all_text();
        self.said = Some(tf("Copied {} rows, tab-separated.", &[&n]));
        host.copy_text(text);
    }

    fn copy_row(&mut self, arg: usize, host: &mut dyn Host) {
        let Some(text) = self.row_text(arg) else { return };
        let Some(n) = self.rows.get(arg) else { return };
        self.said = Some(tf("Copied the names of {} {}.", &[&category(&n.category, false), &n.id.to_string()]));
        host.copy_text(text);
    }
}

impl Discipline for Ids {
    fn title(&self) -> String {
        t("IDs of Selection").to_string()
    }

    fn width(&self) -> f32 {
        860.0
    }

    fn sections(&self) -> Vec<Section> {
        let mut rows = vec![vec![
            Cell::head(t("Category"), 100.0),
            Cell::head(t("Name"), 160.0),
            Cell::head(t("ID"), 65.0),
            Cell::head(t("GUID"), 240.0),
            Cell::head(t("IFC GlobalId"), 120.0),
            Cell::head("", 60.0),
        ]];
        rows.extend(self.rows.iter().enumerate().map(|(i, n)| {
            vec![
                Cell::text(category(&n.category, false), 100.0),
                Cell::text(n.name.clone(), 160.0),
                Cell::text(n.id.to_string(), 65.0),
                Cell::text(n.guid.to_string(), 240.0),
                Cell::text(n.ifc.clone(), 120.0),
                Cell::button("copy_row", i, t("Copy"), true),
            ]
        }));
        vec![Section::new("", rows)]
    }

    fn edit(&self, _i: usize) -> Option<&TextEdit> {
        None
    }

    fn edit_mut(&mut self, _i: usize) -> Option<&mut TextEdit> {
        None
    }

    fn press(&mut self, action: &str, arg: usize, host: &mut dyn Host) -> Outcome {
        match action {
            "copy_ids" => self.copy_ids(host),
            "copy_guids" => self.copy_guids(host),
            "copy_ifc" => self.copy_ifcs(host),
            "copy_all" => self.copy_all(host),
            "copy_row" => self.copy_row(arg, host),
            "close" | "cancel" | "escape" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        let on = !self.rows.is_empty();
        let mut ids = Foot::new("copy_ids", t("Copy IDs"), false);
        ids.on = on;
        let mut guids = Foot::new("copy_guids", t("Copy GUIDs"), false);
        guids.on = on;
        let mut ifcs = Foot::new("copy_ifc", t("Copy IFC GlobalIds"), false);
        ifcs.on = on;
        let mut all = Foot::new("copy_all", t("Copy All"), false);
        all.on = on;
        vec![ids, guids, ifcs, all, Foot::new("close", t("Close"), true)]
    }

    fn notes(&self) -> Vec<String> {
        let mut notes = vec![tf("{} selected.", &[&self.rows.len().to_string()])];
        if let Some(said) = &self.said {
            notes.push(said.clone());
        }
        notes
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bimcraft_core::ids::Id;
    use bimcraft_core::model::Element;

    use super::*;
    use crate::app::App;
    use crate::discipline::Kind;

    fn walls(app: &App) -> Vec<Id> {
        app.session.model.elements.iter().filter_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).collect()
    }

    fn open(app: &mut App) {
        assert!(app.open_discipline(Kind::Ids), "{:?}", app.message);
    }

    fn cells(app: &App) -> Vec<Cell> {
        app.dialogs.discipline.as_ref().expect("the dialog").dialog.sections().into_iter().flat_map(|s| s.rows).flatten().collect()
    }

    fn has_text(app: &App, words: &str) -> bool {
        cells(app).iter().any(|c| matches!(c, Cell::Text { text, .. } if text == words))
    }

    fn notes(app: &App) -> Vec<String> {
        app.dialogs.discipline.as_ref().expect("the dialog").dialog.notes()
    }

    #[test]
    fn ids_of_selection_needs_a_selection_and_opens_on_nothing_otherwise() {
        let mut app = App::sample();
        assert!(!app.open_discipline(Kind::Ids));
        assert!(app.dialogs.discipline.is_none());
        assert_eq!(app.message.as_deref(), Some("Select something to see its IDs."));
    }

    #[test]
    fn ids_of_selection_shows_the_category_name_id_guid_and_ifc_globalid_of_each_selected_element() {
        let mut app = App::sample();
        let walls = walls(&app);
        let (a, b) = (walls[0], walls[1]);
        app.select(vec![a, b]);
        let na = inquiry::names(&app.session.model, a).expect("the first wall");
        let nb = inquiry::names(&app.session.model, b).expect("the second wall");
        open(&mut app);
        let dialog = &app.dialogs.discipline.as_ref().expect("the dialog").dialog;
        assert_eq!((dialog.title().as_str(), dialog.width()), ("IDs of Selection", 860.0));
        assert!(notes(&app).contains(&"2 selected.".to_string()), "{:?}", notes(&app));
        for text in [
            "Category".to_string(),
            "Name".to_string(),
            "ID".to_string(),
            "GUID".to_string(),
            "IFC GlobalId".to_string(),
            category(&na.category, false),
            na.name.clone(),
            na.id.to_string(),
            na.guid.to_string(),
            na.ifc.clone(),
            nb.name.clone(),
            nb.id.to_string(),
            nb.guid.to_string(),
            nb.ifc.clone(),
        ] {
            assert!(has_text(&app, &text), "{text} is shown");
        }
    }

    #[test]
    fn every_copy_button_copies_the_expected_text_and_says_what_it_copied() {
        let mut app = App::sample();
        let walls = walls(&app);
        let (a, b) = (walls[0], walls[1]);
        app.select(vec![a, b]);
        let na = inquiry::names(&app.session.model, a).expect("the first wall");
        let nb = inquiry::names(&app.session.model, b).expect("the second wall");
        open(&mut app);
        let (steps, model) = (app.session.history().len(), app.session.model.as_ref().clone());

        assert!(app.discipline_press("copy_ids", 0));
        let ids = format!("{a}\n{b}");
        assert_eq!(app.clip_out.as_deref(), Some(ids.as_str()));
        assert!(notes(&app).contains(&"Copied 2 IDs.".to_string()), "{:?}", notes(&app));

        assert!(app.discipline_press("copy_guids", 0));
        let guids = format!("{}\n{}", na.guid, nb.guid);
        assert_eq!(app.clip_out.as_deref(), Some(guids.as_str()));
        assert!(notes(&app).contains(&"Copied 2 GUIDs.".to_string()), "{:?}", notes(&app));

        assert!(app.discipline_press("copy_ifc", 0));
        let ifcs = format!("{}\n{}", na.ifc, nb.ifc);
        assert_eq!(app.clip_out.as_deref(), Some(ifcs.as_str()));
        assert!(notes(&app).contains(&"Copied 2 IFC GlobalIds.".to_string()), "{:?}", notes(&app));

        assert!(app.discipline_press("copy_all", 0));
        let all = app.clip_out.clone().unwrap_or_default();
        let lines: Vec<&str> = all.lines().collect();
        assert_eq!(lines.first().copied(), Some(HEADER), "{all}");
        let first = format!("{}\t{}\t{}\t{}\t{}", na.category, na.name, na.id, na.guid, na.ifc);
        assert_eq!(lines.get(1).copied(), Some(first.as_str()), "{all}");
        assert_eq!(lines.len(), 3, "{all}");
        assert!(notes(&app).contains(&"Copied 2 rows, tab-separated.".to_string()), "{:?}", notes(&app));

        assert!(app.discipline_press("copy_row", 1));
        let row = format!("{}\t{}\t{}", nb.id, nb.guid, nb.ifc);
        assert_eq!(app.clip_out.as_deref(), Some(row.as_str()));
        let named = format!("Copied the names of {} {}.", category("wall", false), nb.id);
        assert!(notes(&app).contains(&named), "{:?}", notes(&app));
        app.clip_out = None;
        assert!(app.discipline_press("copy_row", 99), "a row that is not there does nothing");
        assert!(app.clip_out.is_none());

        assert_eq!(app.selection, [a, b], "copying keeps the selection");
        assert_eq!(app.session.history().len(), steps, "copying is no undo step");
        assert_eq!(app.session.model.as_ref(), &model, "copying changes nothing in the model");
        assert!(app.dialogs.discipline.is_some());
        assert!(app.session.model.elements.contains_key(&a));
    }

    #[test]
    fn close_cancel_and_escape_close_without_changing_model_history_or_unsaved_state() {
        let mut app = App::sample();
        let walls = walls(&app);
        app.select(vec![walls[0], walls[1]]);
        let saved = Arc::clone(&app.saved_model);
        let steps = app.session.history().len();
        for action in ["close", "cancel", "escape"] {
            open(&mut app);
            assert!(!app.discipline_press(action, 0), "{action} closes it");
            assert!(app.dialogs.discipline.is_none());
            assert_eq!(app.selection, [walls[0], walls[1]]);
            assert_eq!(app.session.history().len(), steps);
            assert!(Arc::ptr_eq(&saved, &app.saved_model) && !app.dirty());
        }
    }
}
