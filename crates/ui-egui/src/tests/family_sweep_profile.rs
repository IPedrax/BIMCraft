//! Select Profile in the family document: a Sweep's (or a Void Sweep's) profile taken from a profile family instead of drawn.
//! The drop-down beside Edit Profile lists <By Sketch>, the profiles the family nests and the project's, one of which Finish
//! copies into the family; Properties place and size it, each number tied to a family parameter by "="; Edit Profile opens the
//! profile's own document over the family's; what was drawn waits until Finish.
use super::family_views::{editor, view};
use super::*;
use crate::editor::sketch::Part;
use bimcraft_core::family::Expr;
use bimcraft_core::family::forms::FormKind;
use bimcraft_core::family::views::{Side, Which};
use egui::accesskit::Role;

/// A casing profile of two types, a board standing out `Depth` from its host and `Width` wide.
const CASING: &str = r#"family {"name": "Casing", "category": "profile", "parameters": [{"name": "Depth", "value": 20}, {"name": "Width", "value": 90}], "types": {"Narrow": {}, "Wide": {"Width": 140}}, "profile": [{"start": [0, 0], "end": ["Depth", 0]}, {"start": ["Depth", 0], "end": ["Depth", "Width"]}, {"start": ["Depth", "Width"], "end": [0, "Width"]}, {"start": [0, "Width"], "end": [0, 0]}]}"#;
const CAP: &str = r#"family {"name": "Cap", "category": "profile", "types": {"Square": {}}, "profile": [{"start": [0, 0], "end": [50, 0]}, {"start": [50, 0], "end": [50, 50]}, {"start": [50, 50], "end": [0, 50]}, {"start": [0, 50], "end": [0, 0]}]}"#;
const BOX: &str = r#"family {"name": "Box", "category": "generic", "parameters": [{"name": "Trim", "value": 200}], "types": {"T": {}}, "forms": [{"profile": [[2000, 2000], [2400, 2000], [2400, 2300], [2000, 2300]], "from": 0, "to": 300}]}"#;

fn open() -> Harness<'static, BimApp> {
    let mut h = app(&format!("{CASING}\n{CAP}\n{BOX}"));
    h.set_size(vec2(1600.0, 1000.0));
    h.state_mut().edit_family("Box");
    for _ in 0..3 {
        h.run();
    }
    view(&mut h, Some(Which::Plan));
    h
}

fn button(h: &mut Harness<BimApp>, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run();
    h.run();
}

fn title(h: &Harness<BimApp>) -> &'static str {
    editor(h).sketch_title().unwrap_or("")
}

fn status(h: &Harness<BimApp>) -> String {
    h.state().status.text.clone()
}

/// A click at point `q` of the plane being sketched on, in the view shown.
fn click_plane(h: &mut Harness<BimApp>, q: P2) {
    let ed = editor(h);
    let p = ed.sketch_frame().expect("sketching on a plane").point(q, 0.0);
    let at = ed.views.screen_of(p).expect("a view shown");
    click_at(h, at);
    h.run();
}

/// `tool` begun and its path drawn, an L: east 1000, then north 800.
fn path(h: &mut Harness<BimApp>, tool: &str) {
    if tool == "Void Sweep" {
        h.state_mut().active_family_mut().unwrap().create_form(FormKind::Sweep, true);
        h.run();
    } else {
        button(h, tool);
    }
    button(h, "Sketch Path");
    button(h, "Line");
    for q in [P2(0.0, 0.0), P2(1000.0, 0.0), P2(1000.0, 800.0)] {
        click_plane(h, q);
    }
    h.key_press(Key::Escape);
    h.run();
    button(h, "Finish Edit Mode");
}

/// The drop-down named `list` opened, scrolled to first.
fn drop_down(h: &mut Harness<BimApp>, list: &str) {
    h.get_by_role_and_label(Role::ComboBox, list).scroll_to_me();
    h.run();
    h.get_by_role_and_label(Role::ComboBox, list).click();
    h.run();
    h.run();
}

/// `item` picked in the drop-down named `list`, the last of that name (the ribbon's, or Properties').
fn pick(h: &mut Harness<BimApp>, list: &str, item: &str) {
    drop_down(h, list);
    // The list holds the built-in profiles too, so the one picked may lie below its fold.
    h.get_by_role_and_label(Role::Button, item).scroll_to_me();
    h.run();
    h.get_by_role_and_label(Role::Button, item).click();
    h.run();
    h.run();
}

const RIBBON: &str = "Select Profile";

/// Form 2's use of a profile family, in the draft.
fn used(h: &Harness<BimApp>) -> bimcraft_core::family::profile::ProfileUse {
    let f = editor(h).draft_family().unwrap();
    f.forms[1].sweep.clone().expect("a sweep").family.expect("of a profile family")
}

fn bounds(h: &Harness<BimApp>) -> ([f64; 3], [f64; 3]) {
    let f = editor(h).draft_family().unwrap();
    let values = f.values("T", &Default::default()).unwrap();
    let s = f.shapes(&values).into_iter().find(|s| s.index == 1).expect("the sweep builds");
    (s.min, s.max)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 5.0
}

#[test]
fn a_sweep_takes_a_profile_of_the_project_which_finish_copies_into_the_family() {
    let mut h = open();
    path(&mut h, "Sweep");
    pick(&mut h, RIBBON, "Casing : Wide");
    assert_eq!(title(&h), "Modify | Sweep");
    assert_eq!(h.get_by_role_and_label(Role::ComboBox, RIBBON).value().as_deref(), Some("Casing : Wide"));
    // Its outline is there to be seen before Finish; nothing is in the family yet.
    assert_eq!(h.state_mut().active_family_mut().unwrap().picked_outlines()[0].as_ref().expect("drawn").0.len(), 1);
    assert!(editor(&h).nested.is_empty());
    let steps = editor(&h).steps();
    button(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching(), "{}", status(&h));
    assert_eq!(editor(&h).nested.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(), ["Casing"], "the one used, not the others");
    let u = used(&h);
    assert_eq!((u.family.as_str(), u.type_name.as_str()), ("Casing", "Wide"));
    let f = editor(&h).draft_family().unwrap();
    assert!(f.forms[1].sweep.as_ref().unwrap().profile.is_empty());
    // As wide as its type, and out to the right of the path.
    let (lo, hi) = bounds(&h);
    assert!(near(hi[2] - lo[2], 140.0) && near(lo[1], -20.0), "{lo:?} {hi:?}");
    // One step of the history, the profile with it; and it goes into the project.
    assert_eq!(editor(&h).steps(), steps + 1);
    h.state_mut().family_undo();
    h.run();
    assert!(editor(&h).nested.is_empty() && editor(&h).draft_family().unwrap().forms.len() == 1);
    h.state_mut().family_redo();
    h.run();
    press(&mut h, "Load into Project");
    press(&mut h, "Overwrite the existing version");
    assert_eq!(h.state().session.model.families["Box"].nested.len(), 1, "{}", status(&h));
}

#[test]
fn a_void_sweep_takes_one_too_and_cancel_leaves_nothing() {
    let mut h = open();
    path(&mut h, "Void Sweep");
    pick(&mut h, RIBBON, "Cap : Square");
    button(&mut h, "Cancel Edit Mode");
    assert!(!editor(&h).sketching());
    assert!(editor(&h).nested.is_empty() && editor(&h).draft_family().unwrap().forms.len() == 1);
    path(&mut h, "Void Sweep");
    pick(&mut h, RIBBON, "Cap : Square");
    button(&mut h, "Finish Edit Mode");
    let f = editor(&h).draft_family().unwrap();
    assert!(f.forms[1].void && f.forms[1].kind() == FormKind::Sweep, "{}", status(&h));
    assert_eq!(used(&h).family, "Cap");
}

#[test]
fn a_profile_drawn_waits_while_one_is_picked_and_ctrl_z_takes_the_pick_back() {
    let mut h = open();
    path(&mut h, "Sweep");
    button(&mut h, "Edit Profile");
    button(&mut h, "Elevation: Right");
    button(&mut h, "Open View");
    assert_eq!(editor(&h).views.shown, Some(Which::Elevation(Side::Right)));
    button(&mut h, "Rectangle");
    click_plane(&mut h, P2(-100.0, 0.0));
    click_plane(&mut h, P2(100.0, 200.0));
    button(&mut h, "Finish Edit Mode");
    let drawn = |h: &Harness<BimApp>| editor(h).sketch.as_ref().unwrap().part_lines(Part::Profile).len();
    let picked = |h: &Harness<BimApp>| editor(h).sketch.as_ref().unwrap().profiles[0].is_some();
    pick(&mut h, RIBBON, "Casing : Narrow");
    assert_eq!((drawn(&h), picked(&h)), (4, true));
    h.state_mut().family_undo();
    h.run();
    assert_eq!((drawn(&h), picked(&h)), (4, false), "the pick taken back alone");
    pick(&mut h, RIBBON, "Casing : Narrow");
    pick(&mut h, RIBBON, "<By Sketch>");
    assert_eq!((drawn(&h), picked(&h)), (4, false));
    button(&mut h, "Finish Edit Mode");
    let f = editor(&h).draft_family().unwrap();
    let sweep = f.forms[1].sweep.clone().unwrap();
    assert!(sweep.profile.len() == 4 && sweep.family.is_none(), "{}", status(&h));
    assert!(editor(&h).nested.is_empty());
    // Edit Sweep changes it over: the lines drawn go at Finish.
    button(&mut h, "Edit Sweep");
    pick(&mut h, RIBBON, "Casing : Narrow");
    button(&mut h, "Finish Edit Mode");
    let f = editor(&h).draft_family().unwrap();
    assert!(f.forms[1].sweep.as_ref().unwrap().profile.is_empty(), "{}", status(&h));
    assert_eq!(used(&h).type_name, "Narrow");
    // And back into Edit Sweep, it is the one shown.
    button(&mut h, "Edit Sweep");
    assert_eq!(h.get_by_role_and_label(Role::ComboBox, RIBBON).value().as_deref(), Some("Casing : Narrow"));
}

#[test]
fn properties_place_and_size_the_profile_and_tie_it_to_a_parameter() {
    let mut h = open();
    path(&mut h, "Sweep");
    pick(&mut h, RIBBON, "Casing : Narrow");
    // While it is made: placed, turned over, sized.
    type_into(&mut h, "Vertical Offset", "30");
    h.get_by_role_and_label(Role::CheckBox, "Flip").click();
    h.run();
    type_into(&mut h, "Depth", "25");
    press(&mut h, "Associate Family Parameter: Width");
    press(&mut h, "Trim");
    press(&mut h, "OK");
    button(&mut h, "Finish Edit Mode");
    let u = used(&h);
    assert_eq!(u.offset, [Expr::Number(0.0), Expr::Number(30.0)], "{}", status(&h));
    assert!(u.flip);
    assert_eq!((u.params.get("Depth"), u.params.get("Width")), (Some(&Expr::Number(25.0)), Some(&Expr::Formula("Trim".into()))));
    let (lo, hi) = bounds(&h);
    assert!(near(lo[2], 30.0) && near(hi[2], 230.0) && near(lo[1], 0.0), "Trim is 200: {lo:?} {hi:?}");
    // Finished and selected: the same rows, another type picked, untied.
    assert_eq!(editor(&h).selected_form(), Some(1));
    type_into(&mut h, "Horizontal Offset", "10");
    assert_eq!(used(&h).offset[0], Expr::Number(10.0));
    pick(&mut h, "Profile", "Casing : Wide");
    let u = used(&h);
    assert_eq!((u.type_name.as_str(), u.params.len(), u.flip), ("Wide", 2, true), "what was set of it is kept");
    // Another family's: the sizes it hasn't go, and it comes into the family.
    pick(&mut h, "Profile", "Cap : Square");
    let u = used(&h);
    assert!(u.family == "Cap" && u.params.is_empty() && u.offset[0] == Expr::Number(10.0));
    assert_eq!(editor(&h).nested.len(), 2);
    assert!(editor(&h).draft_family().unwrap().check(&|_| true).is_ok());
}

#[test]
fn edit_profile_opens_the_picked_profile_over_the_sweep_being_made() {
    let mut h = open();
    path(&mut h, "Sweep");
    pick(&mut h, RIBBON, "Casing : Narrow");
    button(&mut h, "Edit Profile");
    assert_eq!(editor(&h).title(), "Casing");
    assert!(editor(&h).into_host, "it loads back into the family");
    press(&mut h, "Family Types");
    type_into(&mut h, "Parameter Value Depth", "35");
    press(&mut h, "OK");
    press(&mut h, "Load into Family and Close");
    press(&mut h, "Overwrite the existing version and its parameter values");
    assert_eq!((editor(&h).title(), title(&h)), ("Box", "Modify | Sweep"), "back at the sweep, as it was");
    button(&mut h, "Finish Edit Mode");
    let (lo, _) = bounds(&h);
    assert!(near(lo[1], -35.0), "as edited: {lo:?}");
}

/// `family` changed in the project by a script line.
fn project(h: &mut Harness<BimApp>, change: Value) {
    h.state_mut().run("family", change).expect("changed");
    h.run();
}

#[test]
fn edit_profile_opens_a_copy_leaves_the_projects_alone_and_cancel_takes_it_out() {
    let mut h = open();
    let before = h.state().session.model.families["Casing"].clone();
    path(&mut h, "Sweep");
    pick(&mut h, RIBBON, "Casing : Narrow");
    button(&mut h, "Edit Profile");
    press(&mut h, "Family Types");
    type_into(&mut h, "Parameter Value Depth", "35");
    press(&mut h, "OK");
    press(&mut h, "Load into Family and Close");
    press(&mut h, "Overwrite the existing version and its parameter values");
    assert_eq!(h.state().session.model.families["Casing"], before);
    assert_eq!(editor(&h).nested.len(), 1);
    button(&mut h, "Cancel Edit Mode");
    assert!(!editor(&h).sketching() && editor(&h).nested.is_empty(), "the unused copy out again");
}

#[test]
fn a_copy_opened_and_loaded_back_unchanged_is_still_the_projects() {
    let mut h = open();
    path(&mut h, "Sweep");
    pick(&mut h, RIBBON, "Casing : Wide");
    button(&mut h, "Edit Profile");
    press(&mut h, "Load into Family and Close");
    let overwrite = "Overwrite the existing version and its parameter values";
    if h.query_by_label(overwrite).is_some() {
        press(&mut h, overwrite);
    }
    // The script's sizes are whole numbers, the editor's have a point: 140 and 140.0.
    let width = |f: &bimcraft_core::family::Family| serde_json::to_value(f).unwrap()["types"]["Wide"]["Width"].clone();
    assert_ne!(width(&editor(&h).nested[0].family), width(&h.state().session.model.families["Casing"]));
    assert!(h.query_by_label_contains("differs from this family's copy").is_none());
    drop_down(&mut h, RIBBON);
    assert_eq!(h.query_all_by_role_and_label(Role::Button, "Casing : Wide").count(), 1);
}

#[test]
fn the_projects_profile_changed_since_says_so_and_takes_the_copys_place_once_asked() {
    let mut h = open();
    path(&mut h, "Sweep");
    pick(&mut h, RIBBON, "Casing : Wide");
    button(&mut h, "Finish Edit Mode");
    press(&mut h, "Load into Project");
    press(&mut h, "Overwrite the existing version");
    h.state_mut().active_family_mut().unwrap().select_form(1);
    h.run();
    assert!(h.query_by_label_contains("differs from this family's copy").is_none(), "a fresh copy is the same");
    project(&mut h, json!({"name": "Casing", "types": {"Wide": {"Width": 160}}}));
    assert!(h.query_by_label_contains("differs from this family's copy").is_some());
    // Two rows of the name now, the project's the lower; picking it asks, counting the sweeps.
    drop_down(&mut h, "Profile");
    h.get_all_by_role_and_label(Role::Button, "Casing : Wide").last().unwrap().click();
    h.run();
    h.run();
    assert!(h.query_by_label_contains("change with it: 1").is_some(), "{}", status(&h));
    press(&mut h, "Overwrite the existing version and its parameter values");
    let (lo, hi) = bounds(&h);
    assert!(near(hi[2] - lo[2], 160.0), "{lo:?} {hi:?}");
    assert_eq!(editor(&h).nested.len(), 1);
    assert!(h.query_by_label_contains("differs from this family's copy").is_none());
}

#[test]
fn a_reload_that_loses_a_size_a_sweep_sets_says_so() {
    let mut h = open();
    path(&mut h, "Sweep");
    pick(&mut h, RIBBON, "Casing : Wide");
    type_into(&mut h, "Depth", "25");
    button(&mut h, "Finish Edit Mode");
    let casing = editor(&h).nested[0].family.clone();
    let ed = h.state_mut().active_family_mut().unwrap();
    let text = serde_json::to_string(&casing).unwrap().replace("Depth", "Thickness");
    ed.nest("Casing", serde_json::from_str(&text).unwrap(), Some(false), &Default::default()).unwrap();
    assert!(ed.notice.take().is_some_and(|n| n.contains("Depth") && n.contains("(1)")));
    assert!(used(&h).params.is_empty());
}

#[test]
fn a_size_tied_to_the_hosts_parameter_follows_its_types() {
    let mut h = open();
    path(&mut h, "Sweep");
    pick(&mut h, RIBBON, "Casing : Narrow");
    press(&mut h, "Associate Family Parameter: Width");
    press(&mut h, "Trim");
    press(&mut h, "OK");
    button(&mut h, "Finish Edit Mode");
    let mut f = editor(&h).draft_family().unwrap();
    f.types.insert("Big".into(), [("Trim".to_string(), json!(300))].into());
    let tall = |ty: &str| {
        let s = f.shapes(&f.values(ty, &Default::default()).unwrap()).into_iter().find(|s| s.index == 1).unwrap();
        s.max[2] - s.min[2]
    };
    assert!(near(tall("T"), 200.0) && near(tall("Big"), 300.0));
}

#[test]
fn load_profile_picks_a_profile_file_and_refuses_another() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str, script: &str| {
        let p = dir.path().join(format!("{name}.bimf"));
        std::fs::write(&p, script.trim_start_matches("family ").replace("Casing", name)).unwrap();
        p
    };
    let (crown, block) = (file("Crown", CASING), file("Block", BOX));
    let mut h = open();
    path(&mut h, "Sweep");
    let doc = h.state().active_doc().unwrap();
    h.state_mut().load_profile_file(doc, &block);
    h.run();
    assert!(h.state().status.error && status(&h).contains("isn't a profile"), "{}", status(&h));
    assert!(editor(&h).nested.is_empty());
    h.state_mut().load_profile_file(doc, &crown);
    h.run();
    assert_eq!(h.get_by_role_and_label(Role::ComboBox, RIBBON).value().as_deref(), Some("Crown : Narrow"));
    button(&mut h, "Finish Edit Mode");
    assert_eq!(used(&h).family, "Crown", "{}", status(&h));
}

#[test]
fn a_nested_profile_is_swept_not_placed_and_stays_while_a_sweep_uses_it() {
    let mut h = open();
    path(&mut h, "Sweep");
    pick(&mut h, RIBBON, "Casing : Narrow");
    button(&mut h, "Finish Edit Mode");
    let ed = h.state_mut().active_family_mut().unwrap();
    assert!(ed.delete_nested_family("Casing").is_err(), "a sweep uses it");
    ed.component_tool();
    assert!(ed.placing.is_none(), "a profile isn't placed");
    h.run();
    h.key_press(Key::Delete);
    h.run();
    let ed = h.state_mut().active_family_mut().unwrap();
    assert!(ed.delete_nested_family("Casing").is_ok());
}

#[test]
fn a_long_list_is_filtered_by_what_is_typed() {
    let mut h = open();
    let types: serde_json::Map<String, Value> = (1..=14).map(|i| (format!("No {i}"), json!({"Width": 50 + i}))).collect();
    project(&mut h, json!({"name": "Casing", "types": types}));
    path(&mut h, "Sweep");
    drop_down(&mut h, RIBBON);
    assert!(h.query_by_role_and_label(Role::Button, "Cap : Square").is_some());
    h.event(egui::Event::Text("no 13".into()));
    h.run();
    h.run();
    assert!(h.query_by_role_and_label(Role::Button, "Cap : Square").is_none());
    h.get_by_role_and_label(Role::Button, "Casing : No 13").click();
    h.run();
    h.run();
    assert_eq!(h.get_by_role_and_label(Role::ComboBox, RIBBON).value().as_deref(), Some("Casing : No 13"));
}

#[test]
fn long_names_are_shown_whole_and_the_status_line_says_what_is_left() {
    let mut h = open();
    let long = "Traditional Casing with Backband 1 x 6 and Bed Mold";
    let mut casing: Value = serde_json::from_str(CASING.strip_prefix("family ").unwrap()).unwrap();
    (casing["name"], casing["types"]) = (json!(long), json!({"5 1/2 by 1 1/16": {}, "5 1/2 by 1 3/16": {}}));
    project(&mut h, casing);
    path(&mut h, "Sweep");
    assert!(h.state().family_prompt().unwrap().contains("Edit Profile for the profile"));
    drop_down(&mut h, RIBBON);
    let closed = h.get_by_role_and_label(Role::ComboBox, RIBBON).rect().width();
    let second = format!("{long} : 5 1/2 by 1 3/16");
    let row = h.get_by_role_and_label(Role::Button, &second);
    assert!(row.rect().width() > closed + 100.0, "the list is as wide as its longest name");
    // The last of the list, below the starter profiles every project has.
    row.scroll_to_me();
    h.run();
    h.get_by_role_and_label(Role::Button, &second).click();
    h.run();
    h.run();
    let said = h.state().family_prompt().unwrap();
    assert!(!said.contains("Edit Profile for the profile") && said.contains("elevation"), "{said}");
}

#[test]
fn a_swept_blend_refuses_a_profile_of_several_outlines_at_the_pick() {
    // A square with a hole in it.
    let ring = |a: i32, b: i32| {
        let p = [[a, a], [b, a], [b, b], [a, b]];
        (0..4).map(|k| serde_json::json!({"start": p[k], "end": p[(k + 1) % 4]})).collect::<Vec<_>>()
    };
    let lines: Vec<_> = ring(0, 50).into_iter().chain(ring(10, 40)).collect();
    let pipe = serde_json::json!({"name": "Pipe", "category": "profile", "types": {"P": {}}, "profile": lines});
    let mut h = app(&format!("{CAP}\nfamily {pipe}\n{BOX}"));
    h.set_size(vec2(1600.0, 1000.0));
    h.state_mut().edit_family("Box");
    for _ in 0..3 {
        h.run();
    }
    button(&mut h, "Swept Blend");
    pick(&mut h, "Select Profile 2", "Cap : Square");
    pick(&mut h, "Select Profile 2", "Pipe : P");
    assert!(h.state().status.error && status(&h).contains("two single outlines"), "{}", status(&h));
    let now = editor(&h).sketch.as_ref().unwrap().profiles[1].clone().unwrap();
    assert_eq!(now.used.family, "Cap", "the last pick stays");
}

/// The sweep with a profile picked, its list open, and finished, in both looks and layouts, saved where
/// `BIMCRAFT_SWEEP_PROFILE_DUMP` says (only then).
#[test]
fn sweep_profile_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SWEEP_PROFILE_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (layout, look) in [("rev", "light"), ("rev", "dark"), ("bimcraft", "light"), ("bimcraft", "dark")] {
        let mut h = open();
        if layout == "bimcraft" {
            h.state_mut().profile = crate::style::Profile::BimCraft;
        }
        h.ctx.set_theme(if look == "dark" { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        let save = |h: &mut Harness<BimApp>, name: &str| {
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}-{layout}-{look}.png"))).unwrap();
        };
        path(&mut h, "Sweep");
        drop_down(&mut h, RIBBON);
        save(&mut h, "1-list");
        h.get_by_role_and_label(Role::Button, "Casing : Wide").click();
        h.run();
        view(&mut h, Some(Which::Elevation(Side::Right)));
        save(&mut h, "2-picked");
        button(&mut h, "Finish Edit Mode");
        view(&mut h, None);
        h.state_mut().active_family_mut().unwrap().zoom_to_fit();
        for _ in 0..4 {
            h.run();
        }
        save(&mut h, "3-made");
    }
}
