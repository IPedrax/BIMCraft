//! The family window's Properties, browser and ribbon on `App`, with no window: an edit of a row is one step of the draft's own history and
//! the palette follows it, a refusal is said and changes nothing, Associate Family Parameter ties and unties through its own handlers, the
//! browser moves, selects and deletes, and a button of the ribbon does what its `Act` says.

use bimcraft_core::family::{Category, Expr};
use rune::{Key, KeyEvent, Mods};
use serde_json::json;

use super::*;
use crate::family::FamilyDoc;
use crate::family::ribbon::{Act, Tab};

fn app(category: Category) -> App {
    let mut app = App::sample();
    assert!(app.new_family(category), "{:?}", app.message);
    app.sync_family_props();
    app
}

fn doc(a: &App) -> &FamilyDoc {
    a.families.active_doc().expect("a document")
}

fn form_of(a: &App, i: usize) -> bimcraft_core::family::Form {
    doc(a).family().and_then(|f| f.forms.get(i)).cloned().expect("a form")
}

fn escape() -> KeyEvent {
    KeyEvent { key: Key::Escape, mods: Mods::default() }
}

#[test]
fn an_edit_goes_to_the_draft_in_one_step_and_the_palette_follows_it() {
    let mut a = app(Category::Furniture);
    assert_eq!(doc(&a).props.panel.heading, "Family: Furniture");
    a.family_browse(Picked::Form(0));
    assert_eq!(doc(&a).props.panel.heading, "Extrusion", "a click on a browser row selects it and the palette shows it");
    assert!(a.family_prop_check(&Field::FormVisible, false));
    assert_eq!(form_of(&a, 0).visible, Some(Expr::Number(0.0)));
    assert!(matches!(doc(&a).props.panel.row("formvisible").map(|r| &r.editor), Some(Editor::Check(_, false))));
    assert!(a.family_undo(), "one step takes it back");
    assert!(a.sync_family_props(), "and the palette is made again");
    assert!(matches!(doc(&a).props.panel.row("formvisible").map(|r| &r.editor), Some(Editor::Check(_, true))));
}

#[test]
fn a_typed_box_commits_with_enter_a_box_left_as_it_was_makes_no_step_and_a_refusal_is_said() {
    let mut a = app(Category::Furniture);
    a.family_browse(Picked::Form(0));
    let g = form_of(&a, 0).guid;
    a.families.active_doc_mut().expect("a document").edit(json!({"form": {"guid": g, "from": 100, "to": 500}})).expect("numbers");
    a.sync_family_props();
    let i = doc(&a).props.field("formto").expect("a box for the number");
    assert_eq!(a.family_prop_edit(i).text, "500");
    assert!(!a.family_prop_commit(i), "Enter on what it showed asks nothing of the draft");
    *a.family_prop_edit(i) = TextEdit::new("600");
    assert!(a.family_prop_commit(i));
    assert_eq!(form_of(&a, 0).to, Expr::Number(600.0));
    assert!(a.message.is_none());
    // A text that is no length: said in the palette and the status bar, and the draft is as it was.
    let i = doc(&a).props.field("formto").expect("the box, made again");
    assert_eq!(a.family_prop_edit(i).text, "600");
    *a.family_prop_edit(i) = TextEdit::new("abc");
    assert!(!a.family_prop_commit(i));
    assert!(doc(&a).props.refusal.as_deref().is_some_and(|why| why.contains("abc")));
    assert!(a.message.as_deref().is_some_and(|why| why.contains("abc")));
    assert_eq!(form_of(&a, 0).to, Expr::Number(600.0));
}

#[test]
fn an_edit_for_what_is_no_longer_selected_is_refused() {
    let mut a = app(Category::Furniture);
    a.family_browse(Picked::Form(0));
    a.families.active_doc_mut().expect("a document").selection.clear();
    assert!(!a.family_prop_check(&Field::FormVisible, false), "nothing is selected: it is the family's rows that apply");
    assert!(a.message.is_some());
    assert_eq!(form_of(&a, 0).visible, None);
}

#[test]
fn a_group_folds_and_a_list_opens_in_place_and_picking_closes_it() {
    let mut a = app(Category::Furniture);
    a.family_prop_fold("Other");
    assert!(doc(&a).props.folded.contains("Other"));
    a.family_prop_fold("Other");
    assert!(doc(&a).props.folded.is_empty());
    a.family_browse(Picked::Form(0));
    a.family_prop_open("formmaterial");
    assert_eq!(doc(&a).props.open.as_deref(), Some("formmaterial"));
    a.family_prop_open("formmaterial");
    assert_eq!(doc(&a).props.open, None);
    a.family_prop_open("formsolid");
    assert!(a.family_prop_choose(&Field::FormSolid, 1), "{:?}", a.message);
    assert_eq!(doc(&a).props.open, None, "picking closes the list");
    assert!(form_of(&a, 0).void);
}

#[test]
fn associate_family_parameter_unties_ties_and_says_what_it_refuses_inside_itself() {
    let mut a = app(Category::Furniture);
    a.family_browse(Picked::Form(0));
    let tie = doc(&a).props.panel.row("formto").and_then(|r| r.tie.clone()).expect("a row with its =");
    assert!(tie.bound, "Extrusion End is tied to Height");
    a.family_assoc_open(&tie, "Extrusion End");
    assert!(a.family_assoc_active());
    assert_eq!(doc(&a).props.associating.as_ref().and_then(|x| x.chosen.clone()).as_deref(), Some("Height"));
    // <None>: untied, it keeps what it came to.
    a.family_assoc_choose(None);
    assert!(a.family_assoc_ok());
    assert!(!a.family_assoc_active());
    assert_eq!(form_of(&a, 0).to, Expr::Number(750.0));
    assert!(
        doc(&a).props.panel.row("formto").is_some_and(|r| matches!(r.editor, Editor::Text(_)) && r.tie.as_ref().is_some_and(|t| !t.bound))
    );
    // New Parameter: a name the family has is refused, said inside the dialog, which stays.
    a.family_assoc_open(&tie, "Extrusion End");
    a.family_assoc_new();
    *a.family_assoc_name() = TextEdit::new("Width");
    assert!(!a.family_assoc_ok());
    assert!(a.family_assoc_active());
    assert!(doc(&a).props.associating.as_ref().is_some_and(|x| x.error.is_some() && x.new == Some(false)));
    a.family_assoc_instance(true);
    assert_eq!(doc(&a).props.associating.as_ref().and_then(|x| x.new), Some(true));
    *a.family_assoc_name() = TextEdit::new("Lift");
    assert!(a.family_assoc_ok(), "{:?}", doc(&a).props.associating.as_ref().and_then(|x| x.error.clone()));
    assert_eq!(form_of(&a, 0).to, Expr::Formula("Lift".to_string()));
    // Escape: New Parameter's page goes back to the list, then the dialog closes.
    a.family_assoc_open(&tie, "Extrusion End");
    a.family_assoc_new();
    assert!(a.family_key(&escape()));
    assert!(a.family_assoc_active() && doc(&a).props.associating.as_ref().is_some_and(|x| x.new.is_none()));
    assert!(a.family_key(&escape()));
    assert!(!a.family_assoc_active());
}

#[test]
fn the_browser_selects_moves_and_deletes_and_each_is_a_step_of_the_documents_history() {
    let mut a = app(Category::Door);
    let guids = |a: &App| doc(a).family().map(|f| f.forms.iter().map(|x| x.guid).collect::<Vec<_>>()).unwrap_or_default();
    let before = guids(&a);
    assert_eq!(before.len(), 3);
    a.family_browse(Picked::Form(0));
    assert_eq!(doc(&a).selection.only(), Some(Picked::Form(0)));
    assert!(a.family_browse_move(1));
    assert_eq!(guids(&a), [before[1], before[0], before[2]], "every GUID stays with its form");
    assert_eq!(doc(&a).selection.only(), Some(Picked::Form(1)), "and the selection follows");
    assert!(a.family_browse_move(-1));
    assert_eq!(guids(&a), before);
    assert!(!a.family_browse_move(-1), "the first has no place above");
    assert!(a.family_browse_delete());
    assert_eq!(guids(&a), before[1..]);
    assert!(a.family_undo());
    assert_eq!(guids(&a), before);
    // A symbol is listed, selected and deleted as a form is.
    a.families
        .active_doc_mut()
        .expect("a document")
        .edit(json!({"symbols": [{"dot": {"centre": [0, 0], "radius": 20}}]}))
        .expect("a symbol");
    a.sync_family_props();
    a.family_browse(Picked::Symbol(0));
    assert_eq!(doc(&a).props.panel.heading, "1. Dot");
    assert!(a.family_browse_delete());
    assert!(doc(&a).family().is_some_and(|f| f.symbols.is_empty()));
}

#[test]
fn a_button_of_the_ribbon_does_what_its_act_says() {
    let mut a = app(Category::Door);
    assert!(a.family_act(Act::Properties, "Properties"));
    assert!(!doc(&a).ribbon.properties);
    assert!(a.family_act(Act::Properties, "Properties"));
    assert!(doc(&a).ribbon.properties);
    assert!(a.family_act(Act::Dialog(Kind::Types), "Family Types"));
    assert!(a.family_dialog_open());
    a.family_dialog_close();
    assert!(!a.family_dialog_open());
    // A tool with no feature behind it says it is not in this window yet, and does nothing.
    assert!(!a.family_act(Act::Tool("work-plane-show"), "Show"));
    assert_eq!(a.message.as_deref(), Some("Show is not in this window yet"));
    assert!(!a.family_act(Act::Never, "Level"));
    // Delete with nothing selected does nothing; with a form selected it takes it, in one step.
    assert!(!a.family_act(Act::Delete, "Delete"));
    a.family_browse(Picked::Form(0));
    assert!(a.family_act(Act::Delete, "Delete"));
    assert_eq!(doc(&a).family().map(|f| f.forms.len()), Some(2));
    assert!(a.family_undo());
    assert_eq!(doc(&a).family().map(|f| f.forms.len()), Some(3));
    // Modify lets the selection go.
    a.family_browse(Picked::Form(0));
    assert!(a.family_act(Act::Select, "Modify"));
    assert!(doc(&a).selection.is_empty());
    // A wired tool runs the method the older row's button ran: Coarse sets the Detail Level, Extrusion starts a sketch.
    assert!(a.family_act(Act::Tool("detail-coarse"), "Coarse"));
    assert_eq!(doc(&a).scene.display.detail, bimcraft_core::graphics::Detail::Coarse);
    assert!(a.family_act(Act::Tool("extrusion"), "Extrusion"));
    assert!(doc(&a).sketching());
}

#[test]
fn the_contextual_tab_comes_up_with_the_selection_and_goes_back_unless_another_tab_was_clicked() {
    let mut a = app(Category::Furniture);
    assert_eq!(doc(&a).ribbon.tab, Tab::Create);
    a.family_browse(Picked::Form(0));
    assert_eq!((doc(&a).ribbon.tab, doc(&a).ribbon.seen), (Tab::Context, Some("Modify | Extrusion")));
    a.family_escape();
    assert!(a.sync_family_props());
    assert_eq!(doc(&a).ribbon.tab, Tab::Create, "back to the tab it came from");
    a.family_browse(Picked::Form(0));
    a.family_ribbon_tab(Tab::Manage);
    a.family_escape();
    a.sync_family_props();
    assert_eq!(doc(&a).ribbon.tab, Tab::Manage, "a tab clicked meanwhile stays");
}

#[test]
fn every_wired_tool_has_an_arm_in_family_tool_and_an_id_with_none_says_so() {
    let mut a = app(Category::Furniture);
    for &id in crate::family::ribbon::WIRED {
        a.message = None;
        a.family_tool(id, "Tool");
        assert_ne!(a.message.as_deref(), Some("Tool is not in this window yet"), "{id} is wired and has no arm");
    }
    assert!(!a.family_tool("edit-nested", "Edit Family"));
    assert_eq!(a.message.as_deref(), Some("Edit Family is not in this window yet"));
}
