//! Revit's tabs as a table, with no window: the contextual tab's name for what is selected, when it comes up and goes back, the panels of
//! each tab (the one chrome of the window: every tool and dialog is a button), the keys the buttons keep from the rows they replaced, and
//! which buttons are lit.

use bimcraft_core::adaptive::Definition;
use bimcraft_core::engine::Session;
use bimcraft_core::family::forms::FormKind;
use bimcraft_core::family::{Category, PlaneRef, REF_LEVEL};
use serde_json::json;

use super::*;
use crate::family::DocId;
use crate::family::select::{How, Picked};

fn doc(category: Category) -> FamilyDoc {
    FamilyDoc::blank(DocId(1), &Session::new().model, category, "Family1").unwrap_or_else(|e| panic!("a blank {category:?} family: {e}"))
}

fn pick(d: &mut FamilyDoc, items: &[Picked]) {
    d.selection.apply(items, How::Replace);
}

fn names(panels: &[Panel]) -> Vec<&str> {
    panels.iter().map(|p| p.name).collect()
}

const ALL_TABS: [Tab; 7] = [Tab::Create, Tab::Insert, Tab::Annotate, Tab::View, Tab::Manage, Tab::Modify, Tab::Context];

/// Every button of every tab, as (tab, button).
fn buttons(d: &FamilyDoc) -> Vec<(Tab, Button)> {
    ALL_TABS.into_iter().flat_map(|t| panels(t, d).into_iter().flat_map(move |p| p.buttons.into_iter().map(move |b| (t, b)))).collect()
}

/// Every tool id a button of any tab names.
fn tools(d: &FamilyDoc) -> Vec<&'static str> {
    buttons(d)
        .into_iter()
        .filter_map(|(_, b)| match b.act {
            Act::Tool(id) => Some(id),
            _ => None,
        })
        .collect()
}

/// A family with a form, a reference plane that turns (West) and a dot symbol, from the project's `family` command.
fn ell() -> FamilyDoc {
    let mut base = Session::new();
    let made = base.execute(
        "family",
        &json!({"name": "Ell", "category": "generic", "types": {"T": {}},
            "ref_planes": [{"guid": "55555555-5555-4555-8555-000000000002", "name": "West", "start": [0, -2000, 0], "end": [0, 2000, 0], "up": [0, 0, 1]}],
            "forms": [{"profile": [[0, 0], [1000, 0], [1000, 500], [0, 500]], "from": 0, "to": 300}]}),
    );
    assert!(made.is_ok(), "{made:?}");
    let mut d = FamilyDoc::from_project(DocId(1), &base.model, "Ell").unwrap_or_else(|e| panic!("a document: {e}"));
    d.edit(json!({"symbols": [{"dot": {"centre": [0, 0], "radius": 20}}]})).expect("a symbol");
    d
}

/// An adaptive family with two points and a line between them, its modelling view ({3D}) shown.
fn adaptive() -> (FamilyDoc, String, String) {
    let mut d = doc(Category::Generic);
    let mut definition = Definition::default();
    let (a, b) = (definition.add_point([0.0, 0.0, 0.0]), definition.add_point([1000.0, 0.0, 0.0]));
    let line = definition.add_chain(&[a.clone(), b], false).unwrap_or_else(|e| panic!("a line: {e}"));
    d.set_adaptive(&definition).unwrap_or_else(|e| panic!("made adaptive: {e}"));
    d.adaptive.modeller.resize(900.0, 600.0);
    d.scene.on = true;
    d.refresh_adaptive();
    (d, a, line)
}

#[test]
fn the_contextual_tab_is_named_for_what_is_selected_as_revit_names_it() {
    let mut d = doc(Category::Door);
    assert_eq!(context(&d), None);
    pick(&mut d, &[Picked::Form(0)]);
    assert_eq!(context(&d), Some("Modify | Extrusion"));
    let g = d.family().map(|f| f.forms[0].guid).expect("a form");
    d.edit(json!({"form": {"guid": g, "void": true}})).expect("a void");
    assert_eq!(context(&d), Some("Modify | Void Extrusion"));
    pick(&mut d, &[Picked::Form(0), Picked::Form(1)]);
    assert_eq!(context(&d), Some("Modify | Multi-Select"));
    d.edit(json!({"symbols": [{"dot": {"centre": [0, 0], "radius": 20}}]})).expect("a symbol");
    pick(&mut d, &[Picked::Symbol(0)]);
    assert_eq!(context(&d), Some("Modify | Symbols"));
    pick(&mut d, &[Picked::Plane(bimcraft_core::family::REF_LEVEL)]);
    assert_eq!(context(&d), Some("Modify | Reference Planes"));
    d.selection.clear();
    assert_eq!(context(&d), None);
}

#[test]
fn the_contextual_tab_comes_up_with_the_selection_and_goes_back_to_the_tab_it_came_from() {
    let mut r = Ribbon::default();
    assert_eq!((r.tab, r.properties), (Tab::Create, true));
    r.show(Tab::Manage);
    r.follow(None);
    assert_eq!(r.tab, Tab::Manage);
    // A selection: its tab comes up, and Manage is where it goes back to.
    r.follow(Some("Modify | Extrusion"));
    assert_eq!((r.tab, r.back), (Tab::Context, Tab::Manage));
    // Another selection of another kind changes its name and leaves it shown, still going back to Manage.
    r.follow(Some("Modify | Symbols"));
    assert_eq!((r.tab, r.back, r.seen), (Tab::Context, Tab::Manage, Some("Modify | Symbols")));
    // A tab clicked while it is up is shown until the contextual one changes or goes.
    r.show(Tab::View);
    r.follow(Some("Modify | Symbols"));
    assert_eq!(r.tab, Tab::View);
    r.follow(Some("Modify | Extrusion"));
    assert_eq!((r.tab, r.back), (Tab::Context, Tab::View));
    r.follow(None);
    assert_eq!(r.tab, Tab::View);
    // The window draws the tab it came from while there is no contextual one to show.
    r.show(Tab::Context);
    assert_eq!(r.shown(None), Tab::View);
    assert_eq!(r.shown(Some("Modify | Symbols")), Tab::Context);
}

#[test]
fn every_tab_has_its_panels_and_ends_with_the_familys_way_back_into_the_project() {
    let mut d = doc(Category::Furniture);
    for tab in Tab::PLAIN {
        let panels = panels(tab, &d);
        assert!(!panels.is_empty(), "{tab:?}");
        assert_eq!(panels.last().map(|p| p.name), Some("Family Editor"), "{tab:?}");
    }
    assert_eq!(
        names(&panels(Tab::Create, &d)),
        ["Select", "Properties", "Forms", "Void Forms", "Model", "Datum", "Dimension", "Work Plane", "Connectors", "Family Editor"]
    );
    assert_eq!(names(&panels(Tab::Manage, &d)), ["Settings", "Inquiry", "Adaptive Component", "Family Editor"]);
    assert_eq!(names(&panels(Tab::Insert, &d)), ["Family", "Import", "Family Editor"]);
    assert_eq!(names(&panels(Tab::Annotate, &d)), ["Detail", "Family Editor"]);
    assert_eq!(names(&panels(Tab::View, &d)), ["Graphics", "Detail Level", "Temporary Hide/Isolate", "Windows", "Family Editor"]);
    assert_eq!(names(&panels(Tab::Modify, &d)), ["Select", "Properties", "Clipboard", "Modify", "Measure", "Family Editor"]);
    // Filter joins Select only while several are selected.
    let filter = |d: &FamilyDoc| panels(Tab::Modify, d).iter().flat_map(|p| p.buttons.iter()).any(|b| b.act == Act::Dialog(Kind::Filter));
    assert!(!filter(&d));
    pick(&mut d, &[Picked::Form(0), Picked::Form(0)]);
    assert!(!filter(&d), "one form, twice, is one");
}

#[test]
fn a_form_selected_adds_its_work_plane_mode_and_visibility_panels_to_the_contextual_tab() {
    let mut d = doc(Category::Furniture);
    pick(&mut d, &[Picked::Form(0)]);
    let tab = panels(Tab::Context, &d);
    let all: Vec<&Panel> = tab.iter().collect();
    let names: Vec<&str> = all.iter().map(|p| p.name).collect();
    assert_eq!(names, ["Select", "Properties", "Clipboard", "Modify", "Measure", "Work Plane", "Mode", "Visibility", "Family Editor"]);
    let button = |panel: &str, id: &str| all.iter().find(|p| p.name == panel).and_then(|p| p.buttons.iter().find(|b| b.id == id)).cloned();
    assert_eq!(button("Work Plane", "edit-work-plane").map(|b| b.act), Some(Act::Dialog(Kind::WorkPlane)));
    assert_eq!(button("Visibility", "visibility").map(|b| b.act), Some(Act::Dialog(Kind::Visibility)));
    assert_eq!(button("Mode", "edit-form").map(|b| b.label), Some("Edit Extrusion"));
    assert_eq!(button("Mode", "edit-form").map(|b| b.key), Some("family-edit-form".to_string()));
    // Several selected: Filter, and none of the form's own.
    pick(&mut d, &[Picked::Form(0)]);
    d.edit(json!({"symbols": [{"dot": {"centre": [0, 0], "radius": 20}}]})).expect("a symbol");
    pick(&mut d, &[Picked::Form(0), Picked::Symbol(0)]);
    let tab = panels(Tab::Context, &d);
    assert!(tab.iter().any(|p| p.buttons.iter().any(|b| b.act == Act::Dialog(Kind::Filter))));
    assert!(!tab.iter().any(|p| p.name == "Work Plane"));
}

#[test]
fn a_symbol_has_its_visibility_settings_and_a_plane_that_turns_its_pivot() {
    let mut d = ell();
    pick(&mut d, &[Picked::Symbol(0)]);
    assert!(names(&panels(Tab::Context, &d)).contains(&"Visibility"), "a symbol takes only the detail levels");
    assert!(!names(&panels(Tab::Context, &d)).contains(&"Rotation"));
    let west = d.family().and_then(|f| f.planes.iter().find(|p| !p.datum()).map(|p| p.guid)).expect("a plane of its own");
    pick(&mut d, &[Picked::Plane(west)]);
    assert_eq!(d.pivot_candidate(), Some(west));
    let rotation = panels(Tab::Context, &d).into_iter().find(|p| p.name == "Rotation").expect("a Rotation panel");
    assert_eq!(
        rotation.buttons.iter().map(|b| b.key.as_str()).collect::<Vec<_>>(),
        ["family-tool-pivot"],
        "no Remove Pivot until it has one"
    );
}

#[test]
fn which_buttons_are_lit_and_every_button_has_a_name_an_id_and_a_place_of_its_own() {
    let mut d = doc(Category::Furniture);
    assert!(!enabled(&Act::Delete, &d), "nothing to delete");
    pick(&mut d, &[Picked::Form(0)]);
    assert!(enabled(&Act::Delete, &d));
    for lit in [
        Act::Select,
        Act::Properties,
        Act::Save,
        Act::Favorites,
        Act::Load { close: true },
        Act::Dialog(Kind::Types),
        Act::Manage(Manage::Materials),
        Act::Tool("extrusion"),
        Act::Tool("detail-fine"),
        Act::Tool("adaptive-point"),
    ] {
        assert!(enabled(&lit, &d), "{lit:?}");
    }
    for dark in [Act::Never, Act::Tool("work-plane-show"), Act::Tool("edit-nested"), Act::Tool("adaptive-move")] {
        assert!(!enabled(&dark, &d), "{dark:?}");
    }
    for tab in ALL_TABS {
        let mut seen = Vec::new();
        for panel in panels(tab, &d) {
            assert!(!panel.name.is_empty() && !panel.buttons.is_empty(), "{tab:?} {}", panel.name);
            for b in panel.buttons {
                assert!(!b.label.is_empty() && !b.id.is_empty());
                assert!(!seen.contains(&b.id), "{tab:?}: {} twice", b.id);
                seen.push(b.id);
            }
        }
    }
}

#[test]
fn every_wired_tool_is_a_button_somewhere_and_only_the_two_without_a_feature_are_greyed() {
    let mut plain = doc(Category::Furniture);
    let mut all = tools(&plain);
    pick(&mut plain, &[Picked::Form(0)]);
    all.extend(tools(&plain));
    let mut ell = ell();
    let west = ell.family().and_then(|f| f.planes.iter().find(|p| !p.datum()).map(|p| p.guid)).expect("a plane of its own");
    pick(&mut ell, &[Picked::Plane(west)]);
    all.extend(tools(&ell));
    let (mut modelling, point, line) = adaptive();
    modelling.adaptive.modeller.selection = vec![point, line];
    modelling.refresh_adaptive();
    modelling.adaptive.source = Some(100_000);
    modelling.adaptive.replay = Some(100_000);
    all.extend(tools(&modelling));
    // Remove Pivot waits for a pivot, which none of these documents has.
    for id in WIRED.iter().filter(|id| **id != "remove-pivot") {
        assert!(all.contains(id), "{id} is wired and has no button");
    }
    let mut greyed: Vec<&str> = all.iter().copied().filter(|id| !WIRED.contains(id)).collect();
    greyed.sort_unstable();
    greyed.dedup();
    assert_eq!(greyed, ["work-plane-show"], "Edit Family on a nested instance needs a nested instance to show");
}

#[test]
fn a_button_keeps_the_key_the_row_it_replaces_gave_it_and_no_key_repeats_in_a_tab() {
    let d = doc(Category::Furniture);
    let keys: Vec<(Tab, String)> = buttons(&d).into_iter().map(|(t, b)| (t, b.key)).collect();
    let has = |tab: Tab, key: &str| keys.iter().any(|(t, k)| *t == tab && k == key);
    // slice 3's rows: Detail Level, Preview Visibility, Temporary Hide/Isolate.
    for key in [
        "family-detail-coarse",
        "family-detail-medium",
        "family-detail-fine",
        "family-preview",
        "family-hide-element",
        "family-hide-category",
        "family-isolate-element",
        "family-isolate-category",
        "family-temp-reset",
    ] {
        assert!(has(Tab::View, key), "{key}");
    }
    // slice 5's rows: the dialogs and Manage.
    for key in ["family-dialog-types", "family-dialog-category", "family-dialog-workplane"] {
        assert!(has(Tab::Create, key), "{key}");
    }
    for key in ["family-dialog-purge", "family-dialog-byid", "family-dialog-ids", "family-manage-materials", "family-manage-objectstyles"] {
        assert!(has(Tab::Manage, key), "{key}");
    }
    assert!(
        has(Tab::Manage, "family-manage-projectunits")
            && has(Tab::Manage, "family-adaptive-make")
            && has(Tab::Manage, "family-adaptive-panel")
    );
    // slice 6 to 8's rows.
    for key in [
        "family-create-extrusion",
        "family-create-swept-blend",
        "family-create-void-extrusion",
        "family-create-void-swept-blend",
        "family-tool-plane",
        "family-tool-ref-line",
        "family-tool-component",
        "family-tool-dimension",
        "family-tool-angular",
        "family-tool-radial",
        "family-tool-diameter",
        "family-tool-connector-pipe",
        "family-tool-connector-earthing",
    ] {
        assert!(has(Tab::Create, key), "{key}");
    }
    assert!(has(Tab::Insert, "family-tool-load"));
    for key in ["family-tool-symbol-line", "family-tool-symbol-arc", "family-tool-symbol-text", "family-tool-symbol-dot"] {
        assert!(has(Tab::Annotate, key), "{key}");
    }
    for key in [
        "family-clip-copy",
        "family-clip-cut",
        "family-clip-paste",
        "family-clip-same",
        "family-clip-view",
        "family-tool-align",
        "family-tool-move",
        "family-tool-copy",
        "family-tool-rotate",
        "family-tool-mirror-pick",
        "family-tool-mirror-draw",
        "family-tool-scale",
        "family-tool-offset",
        "family-tool-measure",
    ] {
        assert!(has(Tab::Modify, key), "{key}");
    }
    // None twice inside one tab, whatever is selected.
    let mut selected = doc(Category::Furniture);
    pick(&mut selected, &[Picked::Form(0)]);
    for d in [&d, &selected, &adaptive().0] {
        for tab in ALL_TABS {
            let mut seen: Vec<String> = Vec::new();
            for panel in panels(tab, d) {
                for b in panel.buttons {
                    assert!(!seen.contains(&b.key), "{tab:?}: {} twice", b.key);
                    seen.push(b.key);
                }
            }
        }
    }
}

#[test]
fn an_adaptive_family_has_the_modelling_views_tools_in_its_ribbon_where_they_apply() {
    let (mut d, point, line) = adaptive();
    let keys = |tab: Tab, d: &FamilyDoc| -> Vec<String> { panels(tab, d).into_iter().flat_map(|p| p.buttons).map(|b| b.key).collect() };
    assert_eq!(names(&panels(Tab::Create, &d)), ["Select", "Properties", "Draw", "Work Plane", "Test Placement", "Family Editor"]);
    let create = keys(Tab::Create, &d);
    for key in ["family-adaptive-modify", "family-adaptive-line", "family-adaptive-point", "family-adaptive-set", "family-adaptive-show"] {
        assert!(create.iter().any(|k| k == key), "{key}");
    }
    assert!(!create.iter().any(|k| k == "family-ribbon-modify"), "Modify is the modelling view's tool here");
    assert!(!create.iter().any(|k| k == "family-adaptive-adaptive" || k == "family-adaptive-solid"), "nothing is selected");
    assert!(!create.iter().any(|k| k == "family-adaptive-replay" || k == "family-adaptive-apply"), "no instance to replay");
    assert!(!keys(Tab::Manage, &d).iter().any(|k| k == "family-adaptive-make"), "it is adaptive already");
    // A point selected: Make Adaptive; a line too: Create Form.
    d.adaptive.modeller.selection = vec![point.clone()];
    d.refresh_adaptive();
    assert!(keys(Tab::Create, &d).iter().any(|k| k == "family-adaptive-adaptive"));
    assert!(!keys(Tab::Create, &d).iter().any(|k| k == "family-adaptive-solid"));
    d.adaptive.modeller.selection = vec![point, line];
    d.refresh_adaptive();
    for key in ["family-adaptive-adaptive", "family-adaptive-solid", "family-adaptive-void"] {
        assert!(keys(Tab::Create, &d).iter().any(|k| k == key), "{key}");
    }
    // The instance the document was opened on: Replay Instance, then Apply to Instance once it is replayed.
    d.adaptive.source = Some(100_000);
    assert!(keys(Tab::Create, &d).iter().any(|k| k == "family-adaptive-replay"));
    d.adaptive.replay = Some(100_000);
    assert!(keys(Tab::Create, &d).iter().any(|k| k == "family-adaptive-apply"));
    assert!(lit(&Act::Tool("adaptive-replay"), &d));
    assert_eq!(names(&panels(Tab::Modify, &d)), ["Select", "Properties", "Modify", "Family Editor"]);
    assert!(enabled(&Act::Tool("adaptive-move"), &d), "something is selected");
    d.adaptive.modeller.selection.clear();
    assert!(!enabled(&Act::Tool("adaptive-delete"), &d));
}

#[test]
fn an_adaptive_familys_plan_has_the_ordinary_create_and_modify_tabs_and_only_its_3d_has_the_modelling_ones() {
    let (mut d, ..) = adaptive();
    let has = |tab: Tab, key: &str, d: &FamilyDoc| panels(tab, d).iter().any(|p| p.buttons.iter().any(|b| b.key == key));
    // {3D} shown: the modelling view's Create and Modify, and none of the plan's tools.
    assert!(d.modelling());
    assert!(has(Tab::Create, "family-adaptive-point", &d) && !has(Tab::Create, "family-tool-plane", &d));
    assert!(has(Tab::Modify, "family-adaptive-move", &d) && !has(Tab::Modify, "family-tool-move", &d));
    // A plan shown: the family is adaptive still, and Create and Modify are the ordinary ones, whose tools work there.
    d.scene.on = false;
    assert!(d.is_adaptive() && !d.modelling());
    assert!(has(Tab::Create, "family-tool-plane", &d) && has(Tab::Create, "family-tool-dimension", &d));
    assert!(!has(Tab::Create, "family-adaptive-point", &d) && !has(Tab::Create, "family-adaptive-modify", &d));
    assert!(has(Tab::Modify, "family-ribbon-modify", &d) && has(Tab::Modify, "family-tool-move", &d));
    assert!(!has(Tab::Modify, "family-adaptive-move", &d));
    assert!(!has(Tab::Manage, "family-adaptive-make", &d), "Manage holds Make Family Adaptive only while the family is not adaptive");
}

#[test]
fn the_tool_in_hand_and_the_view_settings_in_force_are_lit() {
    let mut d = doc(Category::Furniture);
    assert!(lit(&Act::Tool("detail-fine"), &d) && !lit(&Act::Tool("detail-coarse"), &d), "Fine is the default Detail Level");
    d.scene.display.detail = bimcraft_core::graphics::Detail::Coarse;
    assert!(lit(&Act::Tool("detail-coarse"), &d) && !lit(&Act::Tool("detail-fine"), &d));
    assert!(!lit(&Act::Tool("preview"), &d));
    d.scene.display.preview = true;
    assert!(lit(&Act::Tool("preview"), &d));
    assert!(!lit(&Act::Tool("ref-plane"), &d) && !lit(&Act::Tool("move"), &d));
    d.tool_datum_on(false).expect("Reference Plane in hand");
    assert!(lit(&Act::Tool("ref-plane"), &d) && !lit(&Act::Tool("ref-line"), &d));
    assert!(!lit(&Act::Dialog(Kind::Types), &d), "only a tool is ever shown as in use");
}

#[test]
fn while_a_form_is_sketched_the_ribbon_keeps_select_and_properties_alone() {
    let mut d = doc(Category::Furniture);
    d.start_sketch(FormKind::Extrusion, false, PlaneRef::Plane(REF_LEVEL)).expect("sketch mode");
    for tab in ALL_TABS {
        assert_eq!(names(&panels(tab, &d)), ["Select", "Properties"], "{tab:?}");
    }
    assert!(buttons(&d).iter().all(|(_, b)| !b.key.starts_with("family-create-")), "the Create forms give way to the sketch's bars");
}

#[test]
fn the_runs_of_a_list_are_one_slot_each_and_every_button_is_in_a_slot_once() {
    let d = doc(Category::Furniture);
    let lists = |tab: Tab| -> Vec<(&'static str, usize)> {
        panels(tab, &d)
            .iter()
            .flat_map(slots)
            .filter_map(|s| match s {
                Slot::List { id, items, .. } => Some((id, items.len())),
                Slot::One(_) => None,
            })
            .collect()
    };
    assert_eq!(lists(Tab::Create), [("void-forms", 5), ("connectors", 5)]);
    assert_eq!(lists(Tab::Annotate), [("symbolic", 4)]);
    assert_eq!(lists(Tab::Modify), [("paste-aligned", 2)]);
    for tab in [Tab::Insert, Tab::View, Tab::Manage] {
        assert!(lists(tab).is_empty(), "{tab:?}");
    }
    for tab in ALL_TABS {
        for panel in panels(tab, &d) {
            let drawn: usize = slots(&panel)
                .iter()
                .map(|s| match s {
                    Slot::One(_) => 1,
                    Slot::List { items, .. } => items.len(),
                })
                .sum();
            assert_eq!(drawn, panel.buttons.len(), "{tab:?} {}", panel.name);
        }
    }
    // A member is drawn as its list's button; the others as themselves; and the list is found for a member's key.
    let create = panels(Tab::Create, &d);
    let members: Vec<&Button> = create.iter().flat_map(|p| &p.buttons).filter(|b| b.list.is_some()).collect();
    assert_eq!(members.len(), 10);
    assert!(members.iter().any(|b| b.drawn_key() == "family-ribbon-list-void-forms" && b.key == "family-create-void-extrusion"));
    assert!(create.iter().flat_map(|p| &p.buttons).filter(|b| b.list.is_none()).all(|b| b.drawn_key() == b.key));
    assert_eq!(list_of("family-tool-connector-pipe", &d), Some("connectors"));
    assert_eq!(list_of("family-create-extrusion", &d), None);
    assert_eq!(list_of("no such key", &d), None);
}

#[test]
fn a_list_goes_up_when_a_tab_is_shown_and_down_when_its_button_is_pressed_again() {
    let mut r = Ribbon::default();
    assert_eq!(r.list, None);
    r.list = Some("void-forms");
    r.show(Tab::Modify);
    assert_eq!(r.list, None, "another tab: the list is up");
    r.list = Some("paste-aligned");
    r.follow(Some("Modify | Extrusion"));
    assert_eq!(r.list, None, "the contextual tab came up");
}

#[test]
fn a_hint_is_a_shortcut_of_the_core_and_every_tool_and_panel_that_has_one_is_hinted() {
    let d = doc(Category::Furniture);
    let mut codes: Vec<(&str, &'static str)> =
        buttons(&d).into_iter().filter_map(|(_, b)| shortcut(&b).map(|code| (b.label, code))).collect();
    codes.sort_unstable();
    codes.dedup();
    for (label, code) in &codes {
        assert!(bimcraft_core::shortcuts::target(code).is_some(), "{label}: {code} is no shortcut of the core");
    }
    let mut only: Vec<&str> = codes.iter().map(|(_, c)| *c).collect();
    only.sort_unstable();
    only.dedup();
    assert_eq!(
        only,
        ["AL", "CM", "CO", "DI", "DM", "HC", "HH", "HI", "HR", "IC", "MD", "ME", "MM", "MV", "OF", "PP", "RE", "RO", "RP"],
        "one code for each button, and no two buttons the same"
    );
}
