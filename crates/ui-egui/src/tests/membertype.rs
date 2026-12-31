//! A column's and a beam's types in Type Properties: the kind first, the segments drawn and picked, the steel lists the
//! building code offers, a finish; and a stacked column's segments held to levels in Properties.

use super::*;
use bimcraft_core::segments::Build;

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
type {"category": "structural_column", "name": "Stack", "segments": [{"width": 500, "depth": 400, "material": "Concrete", "finish": {"thickness": 25, "material": "Gypsum"}, "length": 3000}, {"width": 350, "round": true, "material": "Concrete"}, {"profile": "HEB 300"}]}
type {"category": "beam", "name": "Two", "segments": [{"width": 300, "depth": 600, "length": 2000, "material": "Concrete", "finish": {"thickness": 20}}, {"profile": "IPN 300"}]}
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
                h.get_by_role_and_label(Role::RadioButton, "Segment 2: IPN 300").click();
                h.run();
                save(&mut h, "steel");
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
