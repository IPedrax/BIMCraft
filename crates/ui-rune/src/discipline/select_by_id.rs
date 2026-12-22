//! Manage > Inquiry > Select by ID (egui's `inquiry.rs`): elements found by their id, GUID or IFC GlobalId, as many as
//! are typed or pasted at once, replaced or added to the selection, and with `Show` the plan that draws them opened and
//! framed on their extent. The core's `inquiry` does the reading; the dialog only remembers what is typed and what it found,
//! so the project is not cloned and nothing here is a command or a step of the undo history.

use bimcraft_core::inquiry::{self, Found};
use bimcraft_core::model::Model;
use rune::TextEdit;

use super::{Cell, Discipline, Foot, Host, Outcome, Section};
use crate::forms::cut;
use crate::lang::{t, tf};

/// The most characters of a status message kept when a hostile list names thousands of things.
const MAX_SAID: usize = 4_000;

/// Select by ID: what is typed, whether it adds to the selection, whether the plan is shown, and the last search.
pub struct SelectById {
    edit: TextEdit,
    add: bool,
    show: bool,
    found: Found,
    last_text: String,
}

impl SelectById {
    pub fn open() -> SelectById {
        let mut edit = TextEdit::new("");
        // The box takes the keys when the dialog opens.
        edit.focused = true;
        SelectById { edit, add: false, show: true, found: Found::default(), last_text: String::new() }
    }

    /// Searches again when the text changed since the last search.
    fn sync(&mut self, model: &Model) -> bool {
        if self.last_text == self.edit.text {
            return false;
        }
        self.last_text.clone_from(&self.edit.text);
        self.found = inquiry::find(model, &self.edit.text);
        true
    }

    /// The line under the field as it is typed.
    fn summary(&self) -> String {
        let found = &self.found;
        let n = found.ids.len().to_string();
        match (found.ids.len(), found.missing.is_empty()) {
            (0, true) if !found.library.is_empty() => tf("Finds {} in the library, not elements.", &[&found.library.len().to_string()]),
            (0, true) => String::new(),
            (_, true) => tf("Finds {}.", &[&n]),
            (_, false) => tf("Finds {}; nothing has these: {}", &[&n, &found.missing.join(", ")]),
        }
    }

    /// What the library entries of the last search are, as egui says them: category, name and id.
    fn library_names(&self, model: &Model) -> Vec<String> {
        self.found
            .library
            .iter()
            .filter_map(|id| inquiry::names(model, *id))
            .map(|n| format!("{} {} ({})", t(&n.category), n.name, n.id))
            .collect()
    }

    /// OK: select what was found, show it, and say what happened. Nothing found stays open and changes nothing.
    fn confirm(&mut self, host: &mut dyn Host) -> Outcome {
        self.sync(host.model());
        if self.found.ids.is_empty() {
            let said = if !self.found.library.is_empty() {
                let names = self.library_names(host.model());
                tf("In the library, not elements to select: {}", &[&names.join(", ")])
            } else if self.found.missing.is_empty() {
                t("Type or paste an ID, a GUID or an IFC GlobalId.").to_string()
            } else {
                tf("Nothing has that ID or GUID: {}", &[&self.found.missing.join(", ")])
            };
            host.say(cut(&said, MAX_SAID));
            return Outcome::Keep;
        }
        let ids = self.found.ids.clone();
        let selected = if self.add {
            let mut all = host.selection().to_vec();
            for id in &ids {
                if !all.contains(id) {
                    all.push(*id);
                }
            }
            all
        } else {
            ids.clone()
        };
        host.keep_selected(selected);
        if self.show
            && let Some((level, [lo, hi])) = inquiry::shown(host.model(), &ids)
        {
            host.show_plan_extent(level, [[lo.0, lo.1], [hi.0, hi.1]]);
        }
        let n = ids.len().to_string();
        let said = if self.found.missing.is_empty() {
            tf("Selected {}.", &[&n])
        } else {
            tf("Selected {}; nothing has these: {}", &[&n, &self.found.missing.join(", ")])
        };
        host.say(cut(&said, MAX_SAID));
        Outcome::Close
    }
}

impl Discipline for SelectById {
    fn title(&self) -> String {
        t("Select by ID").to_string()
    }

    fn width(&self) -> f32 {
        440.0
    }

    fn opened(&mut self, host: &mut dyn Host) {
        self.last_text.clone_from(&self.edit.text);
        self.found = inquiry::find(host.model(), &self.edit.text);
    }

    fn sections(&self) -> Vec<Section> {
        let name = t("IDs, GUIDs or IFC GlobalIds, as many as you like:").to_string();
        let summary = self.summary();
        vec![Section::new(
            "",
            vec![
                vec![Cell::text(name.clone(), 400.0)],
                vec![Cell::Area { edit: 0, name, hint: "100005, 3f2a…".to_string(), width: 400.0, rows: 4 }],
                vec![Cell::text(summary, 400.0)],
                vec![Cell::Check { action: "add", arg: 0, label: t("Add to the selection").to_string(), on: self.add, enabled: true }],
                vec![Cell::Check {
                    action: "show",
                    arg: 0,
                    label: t("Show: open the plan they are in, zoomed to them").to_string(),
                    on: self.show,
                    enabled: true,
                }],
            ],
        )]
    }

    fn edit(&self, i: usize) -> Option<&TextEdit> {
        (i == 0).then_some(&self.edit)
    }

    fn edit_mut(&mut self, i: usize) -> Option<&mut TextEdit> {
        (i == 0).then_some(&mut self.edit)
    }

    fn tick(&mut self, host: &mut dyn Host) -> bool {
        let changed = self.last_text != self.edit.text;
        if changed {
            self.last_text.clone_from(&self.edit.text);
            self.found = inquiry::find(host.model(), &self.edit.text);
        }
        changed
    }

    fn press(&mut self, action: &str, _arg: usize, host: &mut dyn Host) -> Outcome {
        match action {
            "add" => self.add = !self.add,
            "show" => self.show = !self.show,
            "ok" => return self.confirm(host),
            "cancel" | "escape" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    /// Enter or Cmd/Ctrl+Enter in the field confirms only when OK is available.
    fn submit(&mut self, host: &mut dyn Host) -> Outcome {
        self.sync(host.model());
        if self.found.ids.is_empty() {
            return Outcome::Keep;
        }
        self.confirm(host)
    }

    fn foot(&self) -> Vec<Foot> {
        let mut ok = Foot::new("ok", t("OK"), true);
        ok.on = !self.found.ids.is_empty();
        vec![Foot::new("cancel", t("Cancel"), false), ok]
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bimcraft_core::geom::P2;
    use bimcraft_core::ids::Id;
    use bimcraft_core::library::Kind as LibraryKind;
    use bimcraft_core::model::Element;
    use serde_json::json;

    use super::*;
    use crate::app::App;
    use crate::discipline::Kind;
    use crate::views::ViewKind;

    fn walls(app: &App) -> Vec<Id> {
        app.session.model.elements.iter().filter_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).collect()
    }

    fn open(app: &mut App) {
        assert!(app.open_discipline(Kind::ById));
    }

    fn type_text(app: &mut App, text: &str) {
        app.dialogs.discipline_edit(0).replace_text(text.to_string());
        app.discipline_tick();
    }

    fn summary(app: &App) -> String {
        app.dialogs
            .discipline
            .as_ref()
            .and_then(|o| {
                o.dialog
                    .sections()
                    .into_iter()
                    .flat_map(|s| s.rows)
                    .flatten()
                    .filter_map(|c| match c {
                        Cell::Text { text, .. } => Some(text),
                        _ => None,
                    })
                    .nth(1)
            })
            .unwrap_or_default()
    }

    fn foot_on(app: &App, action: &str) -> bool {
        app.dialogs.discipline.as_ref().and_then(|o| o.dialog.foot().into_iter().find(|f| f.action == action)).is_some_and(|f| f.on)
    }

    #[test]
    fn an_empty_dialog_is_focused_has_ok_off_and_says_what_to_type_on_a_direct_ok() {
        let mut app = App::sample();
        open(&mut app);
        let dialog = &app.dialogs.discipline.as_ref().expect("the dialog").dialog;
        assert_eq!((dialog.title().as_str(), dialog.width()), ("Select by ID", 440.0));
        assert!(dialog.edit(0).is_some_and(|e| e.focused && e.text.is_empty()));
        assert!(!foot_on(&app, "ok") && summary(&app).is_empty());
        let (selection, view, camera) = (app.selection.clone(), app.view, app.camera);
        assert!(app.discipline_press("ok", 0), "nothing found keeps the dialog open");
        assert_eq!(app.selection, selection);
        assert_eq!((app.view, app.camera), (view, camera));
        assert_eq!(app.message.as_deref(), Some("Type or paste an ID, a GUID or an IFC GlobalId."));
    }

    #[test]
    fn an_existing_id_selects_that_element_and_changes_neither_the_model_nor_history() {
        let mut app = App::sample();
        let id = walls(&app)[0];
        let steps = app.session.history().len();
        let saved = Arc::clone(&app.saved_model);
        let model = app.session.model.as_ref().clone();
        open(&mut app);
        type_text(&mut app, &id.to_string());
        assert_eq!(summary(&app), "Finds 1.");
        assert!(foot_on(&app, "ok"));
        assert!(!app.discipline_press("ok", 0), "OK closes the dialog");
        assert!(app.dialogs.discipline.is_none());
        assert_eq!(app.selection, [id]);
        assert_eq!(app.palette.panel.ids, [id], "Properties follows the selection");
        assert_eq!(app.message.as_deref(), Some("Selected 1."));
        assert_eq!(app.session.history().len(), steps, "selecting is no undo step");
        assert_eq!(app.session.model.as_ref(), &model, "the model is untouched");
        assert!(Arc::ptr_eq(&saved, &app.saved_model) && !app.dirty(), "the project is not modified");
    }

    #[test]
    fn add_keeps_what_was_selected_and_appends_without_duplicates() {
        let mut app = App::sample();
        let walls = walls(&app);
        let (first, second, third) = (walls[0], walls[1], walls[2]);
        app.select(vec![second]);
        open(&mut app);
        app.discipline_press("add", 0);
        type_text(&mut app, &format!("{third} {first} {second}"));
        assert_eq!(summary(&app), "Finds 3.");
        assert!(!app.discipline_press("ok", 0));
        assert_eq!(app.selection, [second, third, first], "old first, new in the order named, no duplicate");
        assert!(app.message.as_deref().is_some_and(|m| m.starts_with("Selected 3")));
    }

    #[test]
    fn mixed_ids_guids_and_ifc_globalids_are_found_in_order_and_the_missing_are_named() {
        let mut app = App::sample();
        let walls = walls(&app);
        let (w0, w1, w2, w3) = (walls[0], walls[1], walls[2], walls[3]);
        let (g1, g2) = (app.session.model.guid(w1).to_string(), app.session.model.guid(w2).to_string());
        let braced = format!("{{{}}}", g1.to_uppercase());
        let bare = g2.replace('-', "").to_uppercase();
        let ifc = bimcraft_core::ifc::compress(app.session.model.guid(w3).as_u128());
        let list = format!("{w0}, {braced}; {bare}\n{ifc} nope 999999");
        open(&mut app);
        type_text(&mut app, &list);
        assert_eq!(summary(&app), "Finds 4; nothing has these: nope, 999999");
        assert!(foot_on(&app, "ok"));
        assert!(!app.discipline_press("ok", 0));
        assert_eq!(app.selection, [w0, w1, w2, w3]);
        assert_eq!(app.message.as_deref(), Some("Selected 4; nothing has these: nope, 999999"));
    }

    #[test]
    fn a_library_id_is_not_an_element_and_says_what_it_is_without_selecting() {
        let mut app = App::sample();
        let brick = app.session.model.library.id(&LibraryKind::Material, "Brick").expect("the sample's Brick material");
        let wall = walls(&app)[0];
        app.select(vec![wall]);
        open(&mut app);
        type_text(&mut app, &brick.to_string());
        assert_eq!(summary(&app), "Finds 1 in the library, not elements.");
        assert!(!foot_on(&app, "ok"), "OK is off: no element was found");
        assert!(app.discipline_press("ok", 0), "a direct OK stays open and changes nothing");
        assert_eq!(app.selection, [wall]);
        let said = app.message.clone().unwrap_or_default();
        assert!(
            said.starts_with("In the library, not elements to select:") && said.contains(&format!("material Brick ({brick})")),
            "{said}"
        );
    }

    #[test]
    fn only_missing_ids_say_nothing_has_them_and_leave_the_selection_alone() {
        let mut app = App::sample();
        let wall = walls(&app)[0];
        app.select(vec![wall]);
        open(&mut app);
        type_text(&mut app, "999999");
        assert_eq!(summary(&app), "Finds 0; nothing has these: 999999");
        assert!(!foot_on(&app, "ok"));
        assert!(app.discipline_press("ok", 0));
        assert_eq!(app.selection, [wall]);
        assert_eq!(app.message.as_deref(), Some("Nothing has that ID or GUID: 999999"));
    }

    #[test]
    fn cancel_and_escape_close_without_changing_the_selection_or_the_view() {
        let mut app = App::sample();
        let walls = walls(&app);
        let (kept, other) = (walls[0], walls[1]);
        app.select(vec![kept]);
        let (view, camera) = (app.view, app.camera);
        open(&mut app);
        type_text(&mut app, &other.to_string());
        assert!(!app.discipline_press("cancel", 0));
        assert!(app.dialogs.discipline.is_none());
        assert_eq!((app.selection.clone(), app.view, app.camera), (vec![kept], view, camera));
        open(&mut app);
        type_text(&mut app, &other.to_string());
        assert!(!app.discipline_press("escape", 0));
        assert!(app.dialogs.discipline.is_none());
        assert_eq!((app.selection, app.view, app.camera), (vec![kept], view, camera));
    }

    #[test]
    fn show_opens_the_plan_of_its_level_and_frames_its_extent_with_room() {
        let mut app = App::sample();
        let level = app.session.model.levels().into_iter().find(|(_, l)| l.name == "Level 2").map(|(id, _)| id).expect("Level 2");
        let made = app.session.execute("wall", &json!({"points": [[20000, 20000], [26000, 20000]], "level": "Level 2"}));
        let id = made.ok().and_then(|r| r["ids"][0].as_u64()).expect("the wall");
        let (_, [lo, hi]) = inquiry::shown(&app.session.model, &[id]).expect("drawn in its plan");
        open(&mut app);
        type_text(&mut app, &id.to_string());
        assert!(!app.discipline_press("ok", 0));
        assert_eq!(app.view, ViewKind::Plan(level), "the wall's level plan opens");
        let (w, h) = (f64::from(app.size.0), f64::from(app.size.1));
        let (dx, dy) = ((hi.0 - lo.0).max(2000.0), (hi.1 - lo.1).max(2000.0));
        let want = (0.7 * (w / dx).min(h / dy)).clamp(crate::camera::MIN_SCALE, crate::camera::MAX_SCALE);
        assert!((app.camera.scale - want).abs() < 1e-9, "{} vs {want}", app.camera.scale);
        assert!((app.camera.cx - (lo.0 + hi.0) / 2.0).abs() < 1e-6 && (app.camera.cy - (lo.1 + hi.1) / 2.0).abs() < 1e-6);
        assert_eq!(app.selection, [id]);
        let drawn = app.drawing.as_ref().is_some_and(|d| d.owners.iter().any(|o| *o == Some(id)));
        assert!(drawn, "the selected wall is in the shown drawing");

        // Already on that plan: the view stays and only the camera comes back to the extent.
        app.zoom_by(0.25);
        assert_ne!(app.camera.scale, want);
        open(&mut app);
        type_text(&mut app, &id.to_string());
        assert!(!app.discipline_press("ok", 0));
        assert_eq!(app.view, ViewKind::Plan(level));
        assert!((app.camera.scale - want).abs() < 1e-9);
    }

    #[test]
    fn with_show_off_or_nothing_drawn_in_a_plan_the_view_and_camera_stay() {
        let mut app = App::sample();
        let wall = walls(&app)[0];
        app.open_view(ViewKind::Ceiling(app.level.expect("a level")));
        let (view, camera) = (app.view, app.camera);
        open(&mut app);
        app.discipline_press("show", 0);
        type_text(&mut app, &wall.to_string());
        assert!(!app.discipline_press("ok", 0));
        assert_eq!(app.selection, [wall]);
        assert_eq!((app.view, app.camera), (view, camera), "Show off: the view and camera are untouched");

        // A sheet is no element the plan draws: the core's `shown` is None and only the selection changes.
        let sheet = app.session.execute("sheet", &json!({})).ok().and_then(|r| r["id"].as_u64()).expect("a sheet");
        open(&mut app);
        type_text(&mut app, &sheet.to_string());
        assert!(!app.discipline_press("ok", 0));
        assert_eq!(app.selection, [sheet]);
        assert_eq!(app.message.as_deref(), Some("Selected 1."));
        assert_eq!((app.view, app.camera), (view, camera));
    }

    #[test]
    fn the_found_element_lands_where_the_camera_looks() {
        let mut app = App::sample();
        let wall = walls(&app)[0];
        let (_, [lo, hi]) = inquiry::shown(&app.session.model, &[wall]).expect("drawn");
        open(&mut app);
        type_text(&mut app, &wall.to_string());
        assert!(!app.discipline_press("ok", 0));
        let view = app.camera.view(app.size.0, app.size.1);
        let p = view.px(P2((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0));
        assert!((p.0 - app.size.0 / 2.0).abs() < 0.01 && (p.1 - app.size.1 / 2.0).abs() < 0.01, "{p:?}");
    }
}
