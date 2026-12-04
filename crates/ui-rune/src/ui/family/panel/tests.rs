//! The family window's ribbon, Properties column and browser driven as a person drives them, headless: Rune's `Runtime` on the app's real
//! state and view, with the window's poll (which keeps the palette up to date), a tap on a button by its key, and what the document says
//! afterwards. A dialog and a row take presses once they have come to rest.

use bimcraft_core::family::{Category, Expr};
use rune::{Env, Runtime, TextEdit};

use crate::app::App;
use crate::family::select::Picked;
use crate::ui::{on_key, poll, view};

fn window() -> Runtime<App> {
    let mut rt = Runtime::new(App::sample(), view, (1280.0, 1400.0), Env::new(true, 1.0));
    rt.on_key = Some(on_key);
    rt.poll = Some(poll);
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt.update(|s, _| {
        s.new_family(Category::Door);
    });
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

/// A press on the element keyed `key`.
fn tap(rt: &mut Runtime<App>, key: &str) {
    settle(rt);
    let at = rt.find(key).unwrap_or_else(|| panic!("an element keyed {key}"));
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    for _ in 0..2 {
        rt.frame(0.0);
    }
    settle(rt);
}

fn text_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text)
}

fn form_guids(rt: &Runtime<App>) -> Vec<bimcraft_core::ids::Guid> {
    rt.state.families.active_doc().and_then(|d| d.family()).map(|f| f.forms.iter().map(|x| x.guid).collect()).unwrap_or_default()
}

#[test]
fn the_window_has_a_ribbon_and_the_properties_of_the_family_itself() {
    let rt = window();
    for key in
        ["family-ribbon-tab-create", "family-ribbon-tab-manage", "family-create-extrusion", "family-dialog-types", "family-ribbon-load"]
    {
        assert!(rt.find(key).is_some(), "{key}");
    }
    assert!(rt.find("family-ribbon-tab-context").is_none(), "nothing is selected: no contextual tab");
    assert_eq!(text_of(&rt, "family-heading").as_deref(), Some("Family: Door"));
    for key in ["fprop-name", "fprop-workplanebased", "fprop-alwaysvertical", "fprop-omninumber"] {
        assert!(rt.find(key).is_some(), "{key}");
    }
    // What the column showed before the palette is still at its foot.
    assert_eq!(text_of(&rt, "family-name-value").as_deref(), Some("Family1"));
    assert_eq!(text_of(&rt, "family-forms-value").as_deref(), Some("3"));
}

#[test]
fn a_tab_shows_its_panels_and_a_button_opens_its_dialog_and_a_greyed_one_does_nothing() {
    let mut rt = window();
    // Model Text is Revit's own, which BIMCraft has not: greyed, it does nothing.
    tap(&mut rt, "family-ribbon-model-text");
    assert!(
        rt.state.message.is_none() && !rt.state.families.active_doc().is_some_and(|d| d.unsaved()),
        "a button with no feature behind it is greyed"
    );
    tap(&mut rt, "family-ribbon-tab-manage");
    assert!(rt.find("family-create-extrusion").is_none() && rt.find("family-dialog-purge").is_some());
    tap(&mut rt, "family-dialog-purge");
    assert!(rt.state.family_dialog_open(), "Purge Unused opens over the window");
    rt.update(|s, _| {
        s.family_dialog_close();
    });
    settle(&mut rt);
    assert!(!rt.state.family_dialog_open());
    // Create has Properties and Family Types, which open the family's own dialog.
    tap(&mut rt, "family-ribbon-tab-create");
    tap(&mut rt, "family-dialog-types");
    assert!(rt.state.family_dialog_open());
}

#[test]
fn a_list_button_drops_its_menu_down_and_a_row_does_the_work_its_button_did() {
    let mut rt = window();
    assert!(rt.find("family-create-void-extrusion").is_none(), "a list is up: its rows are not on the ribbon");
    assert!(rt.find("family-ribbon-list-void-forms").is_some() && rt.find("family-ribbon-list-connectors").is_some());
    tap(&mut rt, "family-ribbon-list-void-forms");
    assert_eq!(rt.state.families.active_doc().and_then(|d| d.ribbon.list), Some("void-forms"));
    for key in ["family-create-void-extrusion", "family-create-void-blend", "family-create-void-swept-blend"] {
        assert!(rt.find(key).is_some(), "{key} is a row of the list that is down");
    }
    assert!(rt.find("family-tool-connector-pipe").is_none(), "only the list that is down shows its rows");
    // A list that is down goes up when asked (a press outside it, a row chosen), and another tab takes it up too.
    rt.update(|s, _| s.family_ribbon_list_close());
    settle(&mut rt);
    assert!(rt.find("family-create-void-blend").is_none());
    rt.update(|s, _| s.family_ribbon_list("connectors"));
    settle(&mut rt);
    assert!(rt.find("family-tool-connector-pipe").is_some());
    rt.update(|s, _| s.family_ribbon_tab(crate::family::ribbon::Tab::Annotate));
    settle(&mut rt);
    assert!(rt.state.families.active_doc().is_some_and(|d| d.ribbon.list.is_none()));
    // A row does what the button did, and the list goes up.
    tap(&mut rt, "family-ribbon-tab-create");
    tap(&mut rt, "family-ribbon-list-void-forms");
    tap(&mut rt, "family-create-void-extrusion");
    assert!(rt.state.families.active_doc().is_some_and(|d| d.sketching() && d.ribbon.list.is_none()), "a void is sketched");
}

#[test]
fn a_button_says_its_name_and_shortcut_for_a_tooltip_and_a_greyed_one_says_why() {
    let rt = window();
    let help = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.help);
    assert!(help("family-tool-plane").is_some_and(|h| h.contains("Reference Plane")), "{:?}", help("family-tool-plane"));
    assert!(help("family-ribbon-modify").is_some_and(|h| h.contains("Modify")));
    assert!(help("family-create-extrusion").is_none(), "no shortcut: a tooltip that only repeats the name says nothing");
    assert!(
        help("family-ribbon-model-text").is_some_and(|h| h.ends_with("is not in this window yet")),
        "{:?}",
        help("family-ribbon-model-text")
    );
}

#[test]
fn a_form_picked_in_the_browser_shows_its_rows_and_brings_up_the_contextual_tab() {
    let mut rt = window();
    tap(&mut rt, "family-browse-forms-0");
    assert_eq!(rt.state.families.active_doc().and_then(|d| d.selection.only()), Some(Picked::Form(0)));
    assert_eq!(text_of(&rt, "family-heading").as_deref(), Some("Extrusion"));
    assert_eq!(text_of(&rt, "family-selected-value").as_deref(), Some("1"));
    assert_eq!(text_of(&rt, "family-ribbon-tab-context-label").as_deref(), Some("Modify | Extrusion"));
    for key in ["fprop-formto", "fprop-formfrom", "fprop-formvisible", "fprop-formsolid", "family-dialog-workplane"] {
        assert!(rt.find(key).is_some(), "{key}");
    }
    assert!(rt.find("fprop-name").is_none(), "only what is selected");
    // Edit Work Plane on the contextual tab opens the Work Plane dialog for the form.
    tap(&mut rt, "family-dialog-workplane");
    assert!(rt.state.family_dialog_open());
}

#[test]
fn the_browsers_buttons_move_a_form_down_and_delete_it_and_every_guid_stays_with_its_form() {
    let mut rt = window();
    let before = form_guids(&rt);
    assert_eq!(before.len(), 3);
    tap(&mut rt, "family-browse-forms-0");
    assert!(rt.find("family-browse-up").is_none(), "the first has no place above");
    tap(&mut rt, "family-browse-down");
    assert_eq!(form_guids(&rt), [before[1], before[0], before[2]]);
    tap(&mut rt, "family-browse-up");
    assert_eq!(form_guids(&rt), before);
    tap(&mut rt, "family-browse-delete");
    assert_eq!(form_guids(&rt), before[1..]);
}

#[test]
fn an_equals_opens_associate_family_parameter_and_none_unties_the_row() {
    let mut rt = window();
    tap(&mut rt, "family-browse-forms-0");
    tap(&mut rt, "fprop-eq-formto");
    assert!(rt.state.family_assoc_active());
    assert!(rt.find("family-associate-none").is_some() && rt.find("family-associate-2").is_some(), "<None> and the lengths of a door");
    tap(&mut rt, "family-associate-none");
    tap(&mut rt, "family-associate-ok");
    assert!(!rt.state.family_assoc_active());
    let to = rt.state.families.active_doc().and_then(|d| d.family()).map(|f| f.forms[0].to.clone());
    assert_eq!(to, Some(Expr::Number(2100.0)), "untied, End keeps what it came to");
    // Typed now, and its "=" is no longer lit.
    assert!(rt.find("fprop-formto").is_some());
}

#[test]
fn a_box_typed_in_commits_and_the_name_follows_through_the_window() {
    let mut rt = window();
    rt.update(|s, _| {
        let Some(i) = s.families.active_doc().and_then(|d| d.props.field("name")) else { return };
        *s.family_prop_edit(i) = TextEdit::new("Gate");
        s.family_prop_commit(i);
    });
    settle(&mut rt);
    assert_eq!(text_of(&rt, "family-name-value").as_deref(), Some("Gate"));
    assert_eq!(text_of(&rt, "family-heading").as_deref(), Some("Family: Door"));
    assert!(rt.state.message.is_none());
}

#[test]
fn the_properties_button_hides_the_column_and_shows_it_again() {
    let mut rt = window();
    assert!(rt.find("family-panel").is_some());
    tap(&mut rt, "family-ribbon-properties");
    assert!(rt.find("family-panel").is_none() && rt.find("family-panel-hidden").is_some());
    tap(&mut rt, "family-ribbon-properties");
    assert!(rt.find("family-panel").is_some());
}
