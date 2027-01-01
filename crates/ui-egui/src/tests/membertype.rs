//! A column's and a beam's types in Type Properties: the kind first, the segments in rows with grips and names and drawn, the
//! steel sections the building code offers, a finish; and a stacked column's segments held to levels in Properties.

use super::*;
use bimcraft_core::segments::Build;
use egui::Rect;

const COLUMN: &str = r#"type {"category": "structural_column", "name": "Plain", "width": 400, "depth": 300}
structural_column {"at": [2000, 2000], "type": "Plain", "height": 6000}"#;

fn opened(script: &str, category: &str) -> (Harness<'static, BimApp>, Id) {
    let mut h = app_wide_tall(&format!("{BOX}\n{script}"));
    let id = ids(&h, category)[0];
    h.state_mut().select_and_edit_type(id);
    h.run();
    (h, id)
}

fn ok(h: &mut Harness<BimApp>) {
    press(h, "OK");
    let s = h.state();
    assert!(s.type_dialog.is_none(), "{:?}", s.type_dialog.as_ref().map(|d| d.error.clone()));
}

fn pick(h: &mut Harness<BimApp>, row: &str, to: &str) {
    // The row may lie under the fold of its dialog or its palette: scrolled to, as a user would.
    h.get_by_role_and_label(Role::ComboBox, row).scroll_to_me();
    h.run();
    h.get_by_role_and_label(Role::ComboBox, row).click();
    h.run();
    press(h, to);
}

#[test]
fn a_column_type_opens_on_its_kind_and_adds_segments_picked_in_the_drawing() {
    let (mut h, id) = opened(COLUMN, "structuralcolumn");
    let kind = h.get_by_role_and_label(Role::ComboBox, "Kind").rect();
    let shape = h.get_by_role_and_label(Role::ComboBox, "Shape").rect();
    assert!(kind.top() < shape.top(), "the kind comes first");
    press(&mut h, "Add Segment");
    // The one added is picked, and is the last: the first is given a length, the second a size of its own.
    type_into(&mut h, "Width", "250");
    h.get_by_role_and_label(Role::RadioButton, "Segment 1: 400 × 300").click();
    h.run();
    type_into(&mut h, "Length", "3500");
    type_into(&mut h, "Finish Thickness", "20");
    ok(&mut h);
    let m = &h.state().session.model;
    let t = &m.types.structural_column["Plain"];
    assert_eq!((t.width, t.length, t.segments.len()), (400.0, 3500.0, 1));
    assert_eq!((t.segments[0].width, t.segments[0].depth), (250.0, 300.0));
    assert_eq!(t.finish.as_ref().map(|f| f.thickness), Some(20.0));
    let e = m.elements.get(id).expect("the column");
    let at = m.column_joints(e);
    assert_eq!(at[1] - at[0], 3500.0);
}

/// The rows of the segment table, as they are listed: what each says, and where it is.
fn rows(h: &Harness<BimApp>) -> Vec<(String, Rect)> {
    let mut out: Vec<(String, Rect)> = h
        .get_all_by_role(Role::RadioButton)
        .filter_map(|n| n.accesskit_node().label().map(|l| (l, n.rect())))
        .filter(|(l, _)| l.contains(": "))
        .collect();
    out.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    out
}

const STACK: &str = r#"type {"category": "structural_column", "name": "Stack", "segments": [{"name": "Base", "width": 600, "depth": 600, "length": 1000}, {"name": "Shaft", "width": 400, "depth": 400, "length": 3000}, {"name": "Head", "width": 500, "depth": 500}]}
structural_column {"at": [2000, 2000], "type": "Stack", "height": 6000}"#;

#[test]
fn a_columns_segments_are_rows_top_first_named_and_dragged_by_a_grip() {
    let (mut h, _) = opened(STACK, "structuralcolumn");
    let said: Vec<String> = rows(&h).into_iter().map(|r| r.0).collect();
    assert_eq!(said, ["Head: 500 × 500", "Shaft: 400 × 400", "Base: 600 × 600"], "as they stand");
    // The drawing stands beside the rows, far taller than it is wide, its base segment at its foot.
    let drawn = |h: &Harness<BimApp>, l: &str| h.get_by_role_and_label(Role::Button, l).rect();
    let (base, head) = (drawn(&h, "Pick Base in the Drawing"), drawn(&h, "Pick Head in the Drawing"));
    assert!(head.top() < base.top() && base.right() < rows(&h)[0].1.left(), "{base:?} {head:?}");
    assert!(base.bottom() - head.top() > 1.5 * base.width(), "{base:?} {head:?}");
    // The shaft is dragged by its grip under the base.
    let grips: Vec<Rect> = h.get_all_by_role_and_label(Role::Button, "Drag to Reorder").map(|n| n.rect()).collect();
    assert_eq!(grips.len(), 3);
    let (from, to) = (grips[1].center(), rows(&h)[2].1.center_bottom() + egui::vec2(-200.0, 2.0));
    drag_screen(&mut h, from, to, PointerButton::Primary);
    let said: Vec<String> = rows(&h).into_iter().map(|r| r.0).collect();
    assert_eq!(said, ["Head: 500 × 500", "Base: 600 × 600", "Shaft: 400 × 400"]);
    // The one dragged is picked: its own rows say so, and change it.
    type_into(&mut h, "Width", "450");
    ok(&mut h);
    let t = h.state().session.model.types.structural_column["Stack"].clone();
    assert_eq!((t.segment_name.as_str(), t.width, t.length), ("Shaft", 450.0, 3000.0));
    assert_eq!((t.segments[0].segment_name.as_str(), t.segments[0].length), ("Base", 1000.0));
    assert_eq!(t.segments[1].segment_name, "Head");
}

#[test]
fn a_segment_goes_in_between_two_is_named_and_taken_away() {
    let (mut h, _) = opened(STACK, "structuralcolumn");
    // The place between the base and the shaft: the third from the top.
    let places: Vec<Rect> = h.get_all_by_role_and_label(Role::Button, "Insert Segment Here").map(|n| n.rect()).collect();
    assert_eq!(places.len(), 4);
    click_at(&mut h, places[2].center());
    let said: Vec<String> = rows(&h).into_iter().map(|r| r.0).collect();
    assert_eq!(said, ["Head: 500 × 500", "Shaft: 400 × 400", "Segment 2: 600 × 600", "Base: 600 × 600"]);
    let names = |h: &Harness<BimApp>| h.get_all_by_role_and_label(Role::TextInput, "Name").map(|n| n.rect()).collect::<Vec<_>>();
    let at = names(&h)[2].center();
    click_at(&mut h, at);
    h.event(egui::Event::Text("Plinth".into()));
    h.run();
    assert_eq!(rows(&h)[2].0, "Plinth: 600 × 600");
    // The shaft's cross.
    let crosses: Vec<Rect> = h
        .get_all_by_role_and_label(Role::Button, "Delete")
        .map(|n| n.rect())
        .filter(|r| rows(&h).iter().any(|(_, b)| b.contains(r.center())))
        .collect();
    click_at(&mut h, crosses[1].center());
    ok(&mut h);
    let t = h.state().session.model.types.structural_column["Stack"].clone();
    let names: Vec<&str> = std::iter::once(&t).chain(&t.segments).map(|s| s.segment_name.as_str()).collect();
    assert_eq!(names, ["Base", "Plinth", "Head"]);
}

#[test]
fn steel_is_picked_by_series_from_the_codes_region_and_from_the_projects_own_sections() {
    let code = r#"building_code {"discipline": "structural", "rules": {"steel": {"lists": ["JP"], "sections": [{"name": "PG 900", "shape": "i", "width": 300, "depth": 900, "web": 12, "flange": 25}]}}}"#;
    let (mut h, _) = opened(&format!("{code}\n{COLUMN}"), "structuralcolumn");
    pick(&mut h, "Kind", "Standard Steel Section");
    assert!(h.query_by_label("Japan").is_some(), "the region the code picks");
    assert!(h.query_by_role_and_label(Role::ComboBox, "Section List").is_none());
    pick(&mut h, "Series", "Project Sections");
    ok(&mut h);
    let t = h.state().session.model.types.structural_column["Plain"].clone();
    assert_eq!((t.width, t.depth, t.profile.unwrap().name.as_str()), (300.0, 900.0, "PG 900"));
}

#[test]
fn building_codes_picks_the_region_and_makes_sections_of_the_projects_own() {
    let mut h = app_wide_tall(BOX);
    let m = h.state().session.model.clone();
    h.state_mut().codes_dialog = Some(crate::codes::CodesDialog::at_section(&m, bimcraft_core::codes::Discipline::Structural, "steel"));
    h.run();
    h.get_by_role_and_label(Role::ComboBox, "Region").click();
    h.run();
    press(&mut h, "United Kingdom: UB, UC, PFC");
    press(&mut h, "Add Section");
    type_into(&mut h, "Name", "Girder");
    // A second one, and back to the first by its row: its own sizes are under it.
    press(&mut h, "Duplicate");
    h.get_by_role_and_label(Role::RadioButton, "Girder 2: 300 × 150");
    h.get_by_role_and_label(Role::RadioButton, "Girder: 300 × 150").click();
    h.run();
    assert!(h.query_by_role_and_label(Role::SpinButton, "Web Thickness").is_some());
    press(&mut h, "OK");
    let m = &h.state().session.model;
    assert_eq!(m.steel_lists().iter().map(|l| l.key).collect::<Vec<_>>(), ["UK"], "{}", h.state().status.text);
    let own = m.own_steel();
    assert_eq!((own.len(), own[0].name.as_str(), own[1].name.as_str(), own[0].depth), (2, "Girder", "Girder 2", 300.0));
}

#[test]
fn a_column_type_says_in_what_line_a_plan_shows_it_over_the_cut() {
    let (mut h, _) = opened(COLUMN, "structuralcolumn");
    let said = |h: &Harness<BimApp>| h.state().session.model.types.structural_column["Plain"].above_cut.clone();
    assert_eq!(h.get_by_role_and_label(Role::ComboBox, "Above Cut Plane").accesskit_node().value().as_deref(), Some("Hidden"));
    pick(&mut h, "Above Cut Plane", "Not Shown");
    press(&mut h, "Apply");
    assert_eq!(said(&h).as_deref(), Some("none"));
    pick(&mut h, "Above Cut Plane", "Long Dash");
    press(&mut h, "Apply");
    assert_eq!(said(&h).as_deref(), Some("Long Dash"));
    pick(&mut h, "Above Cut Plane", "Hidden");
    ok(&mut h);
    assert_eq!(said(&h), None);
}

#[test]
fn a_steel_kind_picks_from_the_lists_and_goes_back_to_a_plain_section() {
    let (mut h, _) = opened(COLUMN, "structuralcolumn");
    pick(&mut h, "Kind", "Standard Steel Section");
    let first = h.state().type_dialog.as_ref().and_then(|d| d.member.as_ref()).map(|m| m.section_name());
    assert!(first.is_some_and(|n| !n.is_empty()), "a size of the first list offered");
    pick(&mut h, "Series", "HEB");
    pick(&mut h, "Size", "HEB 300");
    assert!(h.query_by_label("Finish Thickness").is_none(), "a steel section has no finish");
    ok(&mut h);
    let t = h.state().session.model.types.structural_column["Plain"].clone();
    assert_eq!((t.width, t.depth), (300.0, 300.0));
    assert_eq!(t.profile.as_ref().map(|p| p.name.as_str()), Some("HEB 300"));
    let id = ids(&h, "structuralcolumn")[0];
    h.state_mut().select_and_edit_type(id);
    h.run();
    pick(&mut h, "Kind", "Rectangular or Circular");
    ok(&mut h);
    assert!(h.state().session.model.types.structural_column["Plain"].profile.is_none());
}

#[test]
fn a_custom_family_is_picked_among_those_loaded_and_has_no_segments() {
    let family = r#"family {"name": "Post", "category": "structuralcolumn", "parameters": [{"name": "Height", "kind": "length", "value": 3000, "instance": true}], "types": {"One": {}, "Two": {}}, "forms": [{"profile": [[-100, -100], [100, -100], [100, 100], [-100, 100]], "from": "0", "to": "Height"}]}"#;
    let (mut h, _) = opened(&format!("{family}\n{COLUMN}"), "structuralcolumn");
    pick(&mut h, "Kind", "Custom Family");
    assert!(h.query_by_label("Add Segment").is_none());
    pick(&mut h, "Family", "Post : Two");
    ok(&mut h);
    let t = h.state().session.model.types.structural_column["Plain"].clone();
    assert_eq!(t.family.map(|f| (f.family, f.type_name)), Some(("Post".to_string(), "Two".to_string())));
}

#[test]
fn with_no_family_loaded_custom_family_says_so_and_changes_nothing() {
    let (mut h, _) = opened(COLUMN, "structuralcolumn");
    let m = h.state().session.model.clone();
    let mut d = h.state_mut().type_dialog.take().expect("open");
    d.member.as_mut().expect("a column's").pick_kind(&m, Build::Family);
    h.state_mut().type_dialog = Some(d);
    h.run();
    press(&mut h, "OK");
    assert!(h.state().type_dialog.is_some(), "it stays open");
    assert_eq!(h.state().session.model.to_json().unwrap(), m.to_json().unwrap());
}

#[test]
fn a_beam_type_has_segments_too_and_a_duplicate_keeps_them() {
    let beam = r#"type {"category": "beam", "name": "Two", "segments": [{"width": 300, "depth": 600, "length": 2000, "finish": {"thickness": 15}}, {"profile": "IPE 300"}]}
beam {"points": [[0, 5000], [6000, 5000]], "type": "Two"}"#;
    let (mut h, id) = opened(beam, "beam");
    let before = h.state().session.model.types.runs["beam"]["Two"].clone();
    assert!(h.query_by_role_and_label(Role::RadioButton, "Segment 2: IPE 300").is_some());
    ok(&mut h);
    let m = h.state().session.model.clone();
    let after = &m.types.runs["beam"]["Two"];
    assert_eq!(
        (&after.segments, &after.finish, after.length),
        (&before.segments, &before.finish, before.length),
        "OK alone changes nothing"
    );
    assert_eq!(m.beam_joints(m.elements.get(id).expect("the beam")), [0.0, 2000.0, 6000.0]);
    h.state_mut().select_and_edit_type(id);
    h.run();
    press(&mut h, "Duplicate…");
    type_into(&mut h, "New type", "Three");
    press(&mut h, "Create");
    ok(&mut h);
    let copy = h.state().session.model.types.runs["beam"]["Three"].clone();
    assert_eq!((&copy.segments, &copy.finish, copy.length), (&before.segments, &before.finish, before.length));
    assert_eq!(field(&h, id, "type"), json!("Three"));
}

#[test]
fn a_stacked_column_holds_a_segment_to_a_level_from_properties() {
    let stack = r#"type {"category": "structural_column", "name": "Stack", "segments": [{"width": 400, "depth": 400}, {"width": 300, "depth": 300}]}
structural_column {"at": [2000, 2000], "type": "Stack", "height": 7000}"#;
    let mut h = app_wide_tall(&format!("{BOX}\n{stack}"));
    let id = ids(&h, "structuralcolumn")[0];
    h.state_mut().selection = vec![id];
    h.run();
    let (up, name, z) = {
        let m = &h.state().session.model;
        let (id, l) = m.levels()[1];
        (id, l.name.clone(), l.elevation)
    };
    let joint = |h: &Harness<BimApp>| {
        let m = &h.state().session.model;
        m.column_joints(m.elements.get(id).expect("the column"))[1]
    };
    assert_eq!(joint(&h), 3500.0, "by its type, half of it");
    assert_ne!(z, 3500.0);
    pick(&mut h, "Segment 1 Top", &name);
    assert_eq!(joint(&h), z, "{}", h.state().status.text);
    type_into(&mut h, "Segment 1 Top Offset", "-200");
    key(&mut h, Key::Enter);
    assert_eq!(joint(&h), z - 200.0);
    // The level moves, and the segment stretches with it.
    h.state_mut().run("modify", json!({"id": up, "elevation": z + 500.0}));
    h.run();
    assert_eq!(joint(&h), z + 300.0);
    pick(&mut h, "Segment 1 Top", "Unconnected");
    type_into(&mut h, "Segment 1 Height", "1800");
    key(&mut h, Key::Enter);
    assert_eq!(joint(&h), 1800.0);
}

/// Type Properties of a stacked column and beam in the three looks, to look at:
/// `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui member_type_shots -- --ignored`.
#[test]
#[ignore]
fn member_type_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let script = r#"material {"name": "Gypsum", "color": [230, 226, 218]}
type {"category": "structural_column", "name": "Stack", "segments": [{"name": "Base", "width": 500, "depth": 400, "material": "Concrete", "finish": {"thickness": 25, "material": "Gypsum"}, "length": 3000}, {"name": "Shaft", "width": 350, "round": true, "material": "Concrete"}, {"profile": "HEB 300"}]}
type {"category": "beam", "name": "Two", "segments": [{"width": 300, "depth": 600, "length": 2000, "material": "Concrete", "finish": {"thickness": 20}}, {"profile": "IPN 300"}]}
building_code {"discipline": "structural", "rules": {"steel": {"lists": ["EN"], "sections": [{"name": "PG 900", "shape": "i", "width": 300, "depth": 900, "web": 12, "flange": 25}]}}}
structural_column {"at": [2000, 2000], "type": "Stack", "height": 7000}
beam {"points": [[0, 5000], [6000, 5000]], "type": "Two"}"#;
    for (name, profile, dark, light_canvas) in
        [("light", Profile::Rev, false, false), ("dark", Profile::Rev, true, false), ("dark-light-canvas", Profile::BimCraft, true, true)]
    {
        for category in ["structuralcolumn", "beam"] {
            let mut h = super::software::drawn(script, profile, dark, light_canvas);
            let of = ids(&h, category)[0];
            h.state_mut().selection = vec![of];
            h.run();
            let save = |h: &mut Harness<BimApp>, what: &str| {
                h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{category}-{what}-{name}.png"))).unwrap();
            };
            save(&mut h, "panel");
            h.state_mut().select_and_edit_type(of);
            h.run();
            save(&mut h, "type");
            if category == "beam" {
                h.get_by_role_and_label(Role::RadioButton, "Segment 2: IPN 300").scroll_to_me();
                h.run();
                h.get_by_role_and_label(Role::RadioButton, "Segment 2: IPN 300").click();
                h.run();
                save(&mut h, "steel");
            } else {
                let code = bimcraft_core::codes::Discipline::Structural;
                let m = h.state().session.model.clone();
                // Building Codes' search icon is in no font the tests have.
                h.ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
                h.state_mut().type_dialog = None;
                h.state_mut().codes_dialog = Some(crate::codes::CodesDialog::at_section(&m, code, "steel"));
                h.run();
                h.run();
                save(&mut h, "codes");
            }
        }
    }
}

#[test]
fn a_stacked_column_is_split_by_its_segments_from_properties() {
    let mut h = app_wide_tall(
        r#"type {"category": "structural_column", "name": "Stack", "segments": [{"width": 500, "depth": 500, "length": 2000}, {"width": 300, "depth": 300}]}
structural_column {"at": [2000, 2000], "type": "Stack", "height": 5000}"#,
    );
    let id = ids(&h, "structuralcolumn")[0];
    h.state_mut().selection = vec![id];
    h.run();
    h.get_by_role_and_label(Role::Button, "Split by Segments").scroll_to_me();
    h.run();
    press(&mut h, "Split by Segments");
    h.run();
    let now = ids(&h, "structuralcolumn");
    assert_eq!((now.len(), h.state().selection.len()), (2, 2), "{}", h.state().status.text);
    assert!(h.state().selection.contains(&id));
    // One of a single section has nothing to split.
    h.state_mut().selection = vec![id];
    h.run();
    assert!(h.query_by_role_and_label(Role::Button, "Split by Segments").is_none());
}
