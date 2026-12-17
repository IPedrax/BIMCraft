//! The family window driven as a person drives it, headless: Rune's `Runtime` on the app's real state and view. A document replaces the
//! project's window, the strip brings the project back, the document's keys reach its own history, and the questions it asks are
//! answered by their buttons.

use std::time::Duration;

use bimcraft_core::family::Category;
use bimcraft_core::family::select::Picked;
use bimcraft_core::family::views::{Side, Which};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::json;

use crate::app::App;
use crate::context::Action;
use crate::family::ribbon::{self, Tab};
use crate::ui::{on_key, view};

fn window() -> Runtime<App> {
    let mut app = App::sample();
    app.families.favorites = Some(std::env::temp_dir().join(format!("rune-family-ui-{}-favorites.json", std::process::id())));
    let mut rt = Runtime::new(app, view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.on_key = Some(on_key);
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

/// Shows the ribbon tab that holds the button keyed `key` (the one shown stays when it has it), so a test finds or taps a button of any
/// tab. A key the ribbon does not hold leaves the tab as it is.
pub(super) fn ribbon_to(rt: &mut Runtime<App>, key: &str) {
    let Some(tab) = rt.state.families.active_doc().and_then(|d| ribbon::tab_of(key, d)) else { return };
    // A member of a list (Void Forms, Connector...) is a row of its menu, which a button of the list opens.
    let list = rt.state.families.active_doc().and_then(|d| ribbon::list_of(key, d));
    rt.update(move |s, _| {
        s.family_ribbon_tab(tab);
        if let Some(list) = list {
            s.family_ribbon_list(list);
        }
    });
    for _ in 0..2 {
        rt.frame(0.0);
    }
}

/// The middle of the element keyed `key`, with the ribbon showing the tab that holds it.
pub(super) fn find_on_ribbon(rt: &mut Runtime<App>, key: &str) -> Option<(f32, f32)> {
    ribbon_to(rt, key);
    rt.find(key)
}

/// A press on an element keyed `key`; a dialog takes presses once it has come to rest.
fn tap(rt: &mut Runtime<App>, key: &str) {
    settle(rt);
    let at = find_on_ribbon(rt, key).unwrap_or_else(|| panic!("an element keyed {key}"));
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    for _ in 0..2 {
        rt.frame(0.0);
    }
}

fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    for _ in 0..2 {
        rt.frame(0.0);
    }
}

fn text_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text)
}

fn frames(rt: &mut Runtime<App>) {
    for _ in 0..3 {
        rt.frame(0.0);
    }
}

fn new_family(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        s.new_family(Category::Furniture);
    });
    frames(rt);
}

#[test]
fn a_document_replaces_the_projects_window_and_the_strip_brings_the_project_back() {
    let mut rt = window();
    assert!(rt.find("topbar").is_some() && rt.find("family-root").is_none());
    new_family(&mut rt);
    assert!(rt.find("family-root").is_some() && rt.find("topbar").is_none(), "the document takes the whole window");
    assert!(rt.find("family-tab-1").is_some() && rt.find("family-project").is_some() && rt.find("family-canvas").is_some());
    assert_eq!(text_of(&rt, "family-name-value").as_deref(), Some("Family1"));
    assert_eq!(text_of(&rt, "family-forms-value").as_deref(), Some("1"));
    tap(&mut rt, "family-project");
    assert!(rt.find("topbar").is_some() && rt.find("family-root").is_none());
    assert_eq!(rt.state.families.docs().len(), 1, "the document stays open");
    // Edit Family on a family again brings the document back.
    let id = rt.state.families.docs()[0].id;
    rt.update(move |s, _| {
        s.show_family(id);
    });
    frames(&mut rt);
    assert!(rt.find("family-root").is_some());
}

#[test]
fn edit_family_from_the_menu_opens_the_window_on_the_selected_instance() {
    let mut rt = window();
    rt.update(|s, _| {
        s.new_family(Category::Furniture);
        let id = s.families.active.expect("a document");
        assert!(s.load_family(id, true));
        let placed = s.session.execute("component", &json!({"family": "Family1", "type": "1000 x 600", "at": [0, 0]}));
        assert!(placed.is_ok(), "{placed:?}");
        let component =
            s.session.model.elements.iter().find(|(_, e)| e.family().is_some_and(|(f, _)| f == "Family1")).map(|(id, _)| *id).expect("it");
        s.select(vec![component]);
        s.act(Action::EditFamily);
    });
    frames(&mut rt);
    assert!(rt.find("family-root").is_some());
    assert_eq!(text_of(&rt, "family-name-value").as_deref(), Some("Family1"));
}

#[test]
fn ctrl_z_reaches_the_documents_own_history_and_not_the_projects() {
    let mut rt = window();
    new_family(&mut rt);
    let project = std::sync::Arc::clone(&rt.state.session.model);
    rt.update(|s, _| {
        let id = s.families.active.expect("a document");
        s.families.get_mut(id).expect("open").edit(json!({"rename": "Table"})).expect("a rename");
    });
    frames(&mut rt);
    assert_eq!(text_of(&rt, "family-name-value").as_deref(), Some("Table"));
    assert_eq!(text_of(&rt, "family-tab-1-label").as_deref(), Some("Table *"), "the tab says it has changes");
    press(&mut rt, Key::Command('z'), Mods { cmd: true, ..Mods::default() });
    assert_eq!(text_of(&rt, "family-name-value").as_deref(), Some("Family1"));
    press(&mut rt, Key::Command('y'), Mods { cmd: true, ..Mods::default() });
    assert_eq!(text_of(&rt, "family-name-value").as_deref(), Some("Table"));
    tap(&mut rt, "family-undo");
    assert_eq!(text_of(&rt, "family-name-value").as_deref(), Some("Family1"));
    assert!(std::sync::Arc::ptr_eq(&project, &rt.state.session.model), "the project was never touched");
}

#[test]
fn closing_a_changed_document_asks_and_its_buttons_answer() {
    let mut rt = window();
    new_family(&mut rt);
    rt.update(|s, _| {
        let id = s.families.active.expect("a document");
        s.families.get_mut(id).expect("open").edit(json!({"rename": "Table"})).expect("a rename");
    });
    frames(&mut rt);
    tap(&mut rt, "family-close");
    assert!(rt.find("family-unsaved-load").is_some() && rt.find("family-unsaved-discard").is_some());
    tap(&mut rt, "family-unsaved-cancel");
    assert!(rt.find("family-unsaved-load").is_none() && rt.state.families.docs().len() == 1);
    tap(&mut rt, "family-close");
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.find("family-unsaved-load").is_none(), "Escape says no too");
    tap(&mut rt, "family-close");
    tap(&mut rt, "family-unsaved-discard");
    assert!(rt.state.families.is_empty());
    assert!(rt.find("topbar").is_some() && rt.find("family-root").is_none(), "the project is the window again");
}

#[test]
fn load_into_project_asks_family_already_exists_and_a_button_picks_the_answer() {
    let mut rt = window();
    new_family(&mut rt);
    tap(&mut rt, "family-load");
    assert!(rt.state.session.model.families.contains_key("Family1"), "{:?}", rt.state.message);
    rt.update(|s, _| {
        let id = s.families.active.expect("a document");
        s.families.get_mut(id).expect("open").edit(json!({"types": {"1200 x 600": {"Width": 1200.0}}})).expect("a type added");
    });
    frames(&mut rt);
    tap(&mut rt, "family-load");
    assert!(rt.find("family-overwrite").is_some() && rt.find("family-exists-cancel").is_some());
    tap(&mut rt, "family-exists-cancel");
    assert_eq!(rt.state.session.model.families.get("Family1").map(|f| f.types.len()), Some(1));
    tap(&mut rt, "family-load");
    tap(&mut rt, "family-overwrite");
    assert!(rt.find("family-overwrite").is_none());
    assert_eq!(rt.state.session.model.families.get("Family1").map(|f| f.types.len()), Some(2), "{:?}", rt.state.message);
}

#[test]
fn the_start_dialog_lists_the_categories_and_one_opens_a_new_family() {
    let mut rt = window();
    rt.update(|s, _| s.open_start());
    frames(&mut rt);
    assert!(rt.find("start-new-family").is_some() && rt.find("start-open-family").is_some() && rt.find("start-category-0").is_none());
    tap(&mut rt, "start-new-family");
    assert!(rt.find("start-category-0").is_some() && rt.find("start-category-19").is_some(), "one button for each category");
    tap(&mut rt, "start-category-0");
    assert!(rt.find("family-root").is_some() && rt.state.dialogs.start.is_none());
    assert_eq!(rt.state.families.active_doc().and_then(|d| d.family()).map(|f| f.category), Some(Category::Furniture));
}

/// Frames, with the window's poll, until the view shown is made: the thread answers between them.
fn made(rt: &mut Runtime<App>) {
    rt.poll = Some(crate::ui::poll);
    for _ in 0..1000 {
        rt.frame(0.05);
        if rt.state.families.active_doc().is_some_and(|d| d.views.current().is_some()) {
            for _ in 0..3 {
                rt.frame(0.05);
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the view was never made: {:?}", rt.state.families.active_doc().and_then(|d| d.views.error.clone()));
}

/// The canvas point `q` as a window point: the canvas's middle is what `find` gives, and its size is what the layout told the document.
fn on_canvas(rt: &Runtime<App>, q: (f32, f32)) -> (f32, f32) {
    let (cx, cy) = rt.find("family-canvas").expect("the canvas");
    let (w, h) = rt.state.families.active_doc().map_or((0.0, 0.0), |d| d.views.size);
    (cx - w / 2.0 + q.0, cy - h / 2.0 + q.1)
}

#[test]
fn the_canvas_shows_the_view_and_a_click_on_the_piece_selects_it() {
    let mut rt = window();
    new_family(&mut rt);
    assert!(rt.find("family-note").is_some(), "the view is being made");
    tap(&mut rt, "family-view-3");
    assert_eq!(rt.state.families.active_doc().map(|d| d.views.shown), Some(Which::Elevation(Side::Front)));
    made(&mut rt);
    assert!(rt.find("family-note").is_none() && rt.find("family-world").is_some());
    let at = {
        let m = rt.state.families.active_doc().and_then(|d| d.views.current()).expect("a view");
        m.lines.view.px(m.staged.to_view(m.which, [250.0, 0.0, 375.0]))
    };
    let (x, y) = on_canvas(&rt, at);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    frames(&mut rt);
    assert_eq!(rt.state.families.active_doc().map(|d| d.selection.items().to_vec()), Some(vec![Picked::Form(0)]));
    assert_eq!(text_of(&rt, "family-selected-value").as_deref(), Some("1"));
    let (x, y) = on_canvas(&rt, (2.0, 2.0));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    frames(&mut rt);
    assert_eq!(text_of(&rt, "family-selected-value").as_deref(), Some("0"), "a click on nothing lets go");
    // Escape lets go of a selection too.
    let (x, y) = on_canvas(&rt, at);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    frames(&mut rt);
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(text_of(&rt, "family-selected-value").as_deref(), Some("0"));
}

#[test]
fn the_views_bar_has_a_button_for_each_view_and_zoom_to_fit_fits_afresh() {
    let mut rt = window();
    new_family(&mut rt);
    for i in 0..6 {
        assert!(rt.find(&format!("family-view-{i}")).is_some(), "view {i}");
    }
    assert!(rt.find("family-view-6").is_none());
    made(&mut rt);
    rt.update(|s, _| s.family_zoom(100.0, 100.0, 2.0));
    assert_eq!(rt.state.families.active_doc().map(|d| d.views.frame().0), Some(2.0));
    tap(&mut rt, "family-fit");
    assert_eq!(rt.state.families.active_doc().map(|d| d.views.frame().0), Some(1.0));
    tap(&mut rt, "family-previous");
    assert_eq!(rt.state.families.active_doc().map(|d| d.views.frame().0), Some(2.0));
    tap(&mut rt, "family-view-1");
    assert_eq!(rt.state.families.active_doc().map(|d| d.views.shown), Some(Which::Ceiling));
}

const DIALOGS_CABINET: &str = r#"{"name": "Cabinet", "category": "generic", "parameters": [{"name": "Width", "value": 1000}, {"name": "Depth", "value": 600}], "types": {"A": {}, "B": {"Width": 600}}, "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", "Depth"], [0, "Depth"]], "to": 500}]}"#;

/// The project with a Cabinet family and its document open.
fn cabinet(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let definition: serde_json::Value = serde_json::from_str(DIALOGS_CABINET).expect("JSON");
        assert!(s.session.execute("family", &definition).is_ok());
        assert!(s.edit_family("Cabinet"));
    });
    frames(rt);
}

#[test]
fn the_dialogs_bar_opens_family_types_over_the_window_and_its_buttons_answer() {
    let mut rt = window();
    cabinet(&mut rt);
    assert!(rt.find("family-dialog-types").is_some() && rt.find("family-dialog-category").is_some());
    assert!(rt.find("discipline-foot-ok").is_none());
    tap(&mut rt, "family-dialog-types");
    assert!(rt.state.family_dialog_open());
    assert!(
        rt.find("discipline-foot-ok").is_some()
            && rt.find("discipline-foot-cancel").is_some()
            && rt.find("discipline-foot-apply").is_some()
    );
    assert!(rt.find("discipline-new_type-0").is_some() && rt.find("discipline-new_param-0").is_some(), "the table's buttons are there");
    // A value typed in a box, then OK: the draft has it and the dialog is gone.
    let width = rt.state.families.active_doc().and_then(|d| d.dialogs.open.as_ref()).map(|o| {
        o.dialog.sections().into_iter().flat_map(|s| s.rows).flatten().find_map(|c| match c {
            crate::discipline::Cell::Field { edit, name, .. } if name == "Parameter Value Depth" => Some(edit),
            _ => None,
        })
    });
    let Some(Some(depth)) = width else { panic!("a box for Depth's value") };
    assert!(rt.find(&format!("discipline-edit-{depth}")).is_some());
    rt.update(move |s, _| {
        s.family_dialog_edit(depth).replace_text("450".to_string());
    });
    tap(&mut rt, "discipline-foot-ok");
    assert!(!rt.state.family_dialog_open() && rt.find("discipline-foot-ok").is_none());
    let value =
        rt.state.families.active_doc().and_then(|d| d.family().and_then(|f| f.types.get("A").and_then(|t| t.get("Depth")).cloned()));
    assert_eq!(value, Some(json!(450.0)));
}

#[test]
fn escape_closes_a_family_dialog_and_the_document_keeps_its_keys_after() {
    let mut rt = window();
    cabinet(&mut rt);
    tap(&mut rt, "family-dialog-category");
    assert!(rt.state.family_dialog_open());
    press(&mut rt, Key::Escape, Mods::default());
    assert!(!rt.state.family_dialog_open() && rt.find("discipline-foot-ok").is_none());
    tap(&mut rt, "family-dialog-types");
    tap(&mut rt, "discipline-foot-cancel");
    assert!(!rt.state.family_dialog_open());
    assert!(rt.find("family-root").is_some(), "the document is still the window");
}

/// The height of the element keyed `key`, as the layout drew it.
fn height_of(rt: &Runtime<App>, key: &str) -> f32 {
    rt.presented(key).map_or(0.0, |(rect, _)| rect[3])
}

#[test]
fn the_one_chrome_stacks_under_400_points_and_leaves_the_canvas_240_or_more_in_an_800_point_window() {
    let mut rt = window();
    new_family(&mut rt);
    // The rows the window stacks over the canvas in the common case (no tool, no sketch), as the layout reports them.
    let rows = ["family-strip", "family-ribbon", "family-bar", "family-views"];
    let above: f32 = rows.iter().map(|key| height_of(&rt, key)).sum();
    let canvas = height_of(&rt, "family-canvas");
    assert!(above > 200.0 && above < 400.0, "the rows over the canvas add up to {above} points");
    assert!(canvas >= 240.0, "the canvas is {canvas} points high with {above} over it");
    assert!((above + canvas - 800.0).abs() < 1.5, "nothing else is stacked: {above} + {canvas} fill 800");
    // A tool in hand adds its Options Bar and nothing more.
    rt.update(|s, _| {
        assert!(s.family_datum_tool(false), "{:?}", s.message);
    });
    frames(&mut rt);
    let options = height_of(&rt, "family-tools-options");
    let with_tool = height_of(&rt, "family-canvas");
    assert!(options > 0.0, "the Options Bar is there");
    assert!(with_tool >= 240.0 && (with_tool + options - canvas).abs() < 1.5, "the canvas gave up what the Options Bar took: {with_tool}");
    // None of the older rows is there: the ribbon has what they had.
    for key in ["family-controls", "family-temp", "family-dialogs", "family-dialogs-more", "family-tools-create", "family-tools-modify"] {
        assert!(rt.find(key).is_none(), "the row {key} is gone");
    }
}

#[test]
fn every_button_of_every_tab_is_inside_the_ribbon_and_the_window_so_a_click_reaches_it() {
    let mut rt = window();
    new_family(&mut rt);
    for tab in Tab::PLAIN {
        rt.update(move |s, _| s.family_ribbon_tab(tab));
        frames(&mut rt);
        let keys: Vec<String> = rt
            .state
            .families
            .active_doc()
            .map(|d| ribbon::panels(tab, d).into_iter().flat_map(|p| p.buttons).map(|b| b.drawn_key()).collect())
            .unwrap_or_default();
        assert!(!keys.is_empty(), "{tab:?}");
        let (chrome, _) = rt.presented("family-ribbon").expect("the ribbon");
        for key in keys {
            let (r, _) = rt.presented(&key).unwrap_or_else(|| panic!("{tab:?}: no button keyed {key}"));
            assert!(
                r[0] >= 0.0 && r[1] >= chrome[1] && r[0] + r[2] <= 1280.0 && r[1] + r[3] <= chrome[1] + chrome[3] + 0.5,
                "{tab:?}: {key} at {r:?} is outside the ribbon {chrome:?}"
            );
        }
    }
}

#[test]
fn no_key_of_a_button_appears_twice_in_the_window_whatever_tab_is_shown() {
    let mut rt = window();
    new_family(&mut rt);
    // The tool first: putting a Datum tool in hand lets go of the selection, and the contextual tab needs one.
    rt.update(|s, _| {
        assert!(s.family_datum_tool(false), "{:?}", s.message);
        let doc = s.families.active_doc_mut().expect("a document");
        doc.selection.apply(&[Picked::Form(0)], crate::family::select::How::Replace);
    });
    frames(&mut rt);
    assert!(rt.state.families.active_doc().and_then(ribbon::context).is_some(), "a form is selected: the contextual tab is there");
    for tab in Tab::PLAIN.into_iter().chain([Tab::Context]) {
        rt.update(move |s, _| s.family_ribbon_tab(tab));
        frames(&mut rt);
        let mut seen: Vec<String> = Vec::new();
        // Only the window's own keys: a kit widget has keys of its own (a collapsible's header is `trigger`, one for each group).
        for e in rt.elements().into_iter().filter(|e| e.role == "button") {
            if let Some(key) = e.key.filter(|k| k.starts_with("family-")) {
                assert!(!seen.contains(&key), "{tab:?}: {key} is the key of two buttons");
                seen.push(key);
            }
        }
        assert!(seen.len() > 12, "{tab:?}: only {} buttons", seen.len());
    }
}
