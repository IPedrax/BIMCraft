//! Shaped curtain walls in the desktop: Edit Profile with straight lines only, Tab to a border mullion, the pattern staggered and
//! turned in Edit Pattern, a curtain wall slanted from Properties and attached to a floor.

use super::*;
use bimcraft_core::curtain::{self, Address};

const FACADE: &str = r#"type {"category":"wall","name":"CW","curtain":{"columns":{"segments":[1000]},"rows":{"segments":[1000]}}}
wall {"points": [[0, 0], [3000, 0]], "type": "CW", "height": 3000}
section {"start": [-1000, -3000], "end": [4000, -3000]}"#;

fn the_wall(h: &Harness<BimApp>) -> Id {
    let m = &h.state().session.model;
    m.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).unwrap_or_else(|| panic!("no wall"))
}

fn the_section(h: &Harness<BimApp>) -> Id {
    let m = &h.state().session.model;
    m.elements.iter().find_map(|(k, e)| matches!(e, Element::Section(_)).then_some(*k)).unwrap_or_else(|| panic!("no section"))
}

/// The curtain wall selected in its section, Edit Profile pressed.
fn sketching(h: &mut Harness<BimApp>) -> Id {
    let (id, view) = (the_wall(h), the_section(h));
    h.state_mut().open_sheet(Sheet::Section(view));
    h.run();
    h.state_mut().selection = vec![id];
    h.run();
    press(h, "Modify | Walls");
    press(h, "Edit Profile");
    assert!(h.state().sketch.is_some(), "sketching: {}", h.state().status.text);
    h.run();
    id
}

#[test]
fn edit_profile_on_a_curtain_wall_offers_straight_lines_only_and_cuts_its_grid() {
    let mut h = app(FACADE);
    let id = sketching(&mut h);
    assert_eq!(h.state().sketch.as_ref().map(|sk| sk.lines.len()), Some(4), "its rectangle");
    // Straight lines only: no arc, circle or spline in the Draw panel.
    for shape in ["Line", "Rectangle", "Polyline"] {
        assert!(h.query_by_label(shape).is_some(), "{shape} is offered");
    }
    for shape in ["Circle", "Spline", "Ellipse", "Fillet Arc", "Pick Walls"] {
        assert!(h.query_by_label(shape).is_none(), "{shape} isn't");
    }
    h.state_mut().set_shape(crate::draw::Target::Sketch, bimcraft_core::draw::Shape::Circle);
    assert!(h.state().status.error, "a circle is refused: {}", h.state().status.text);
    assert_eq!(h.state().drawing.sketch, bimcraft_core::draw::Shape::Line);
    // A gable: the top edge goes, two slopes up to a ridge take its place.
    let lines = |h: &Harness<BimApp>| h.state().sketch.as_ref().map(|sk| sk.lines.clone()).unwrap_or_default();
    let top = lines(&h).iter().position(|l| l.curve.start().1 > 2999.0 && l.curve.end().1 > 2999.0).expect("the top edge");
    if let Some(sk) = h.state_mut().sketch.as_mut() {
        sk.lines.remove(top);
        sk.lines.push(bimcraft_core::sketch::SketchLine::new(P2(3000.0, 3000.0), P2(1500.0, 4500.0)));
        sk.lines.push(bimcraft_core::sketch::SketchLine::new(P2(1500.0, 4500.0), P2(0.0, 3000.0)));
    }
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let m = &h.state().session.model;
    let w = m.wall(id).unwrap_or_else(|| panic!("no wall"));
    assert_eq!(w.profile.first().map(Vec::len), Some(5), "{:?}", w.profile);
    let l = curtain::layout(m, w);
    assert!(l.parts.iter().any(|p| p.address == Address::Edge { column: 0, row: 3 }), "a border along a slope");
}

#[test]
fn a_plain_walls_profile_keeps_every_draw_tool() {
    let mut h = app(r#"wall {"points": [[0, 0], [3000, 0]], "height": 3000}
section {"start": [-1000, -3000], "end": [4000, -3000]}"#);
    sketching(&mut h);
    assert!(h.query_by_label("Circle").is_some());
}

#[test]
fn the_sketch_of_a_curtain_walls_profile_snaps_to_its_grid_lines() {
    let h = app(FACADE);
    let id = the_wall(&h);
    let traces = crate::profile::traces(&h.state().session.model, id);
    // Its inner grid lines, at 1000 and 2000 each way.
    for at in [1000.0, 2000.0] {
        assert!(traces.iter().any(|(a, b)| (a.0 - at).abs() < 1e-6 && (b.0 - at).abs() < 1e-6), "the vertical at {at}");
        assert!(traces.iter().any(|(a, b)| (a.1 - at).abs() < 1e-6 && (b.1 - at).abs() < 1e-6), "the horizontal at {at}");
    }
}

#[test]
fn tab_on_a_gables_slope_picks_its_border_mullion_and_properties_names_it() {
    let mut h =
        app(&format!("{FACADE}\nmodify {{\"id\": 100002, \"profile\": [[[0, 0], [3000, 0], [3000, 3000], [1500, 4500], [0, 3000]]]}}"));
    let id = the_wall(&h);
    let m = h.state().session.model.clone();
    let l = curtain::layout(&m, m.wall(id).unwrap_or_else(|| panic!("no wall")));
    let first = l.at(500.0, 3500.0, 10.0).first().copied();
    assert_eq!(first, Some(Address::Edge { column: 0, row: 3 }));
    h.state_mut().selection = vec![id];
    h.state_mut().curtain_part = Some((id, Address::Edge { column: 0, row: 3 }));
    h.run();
    assert!(h.query_by_label_contains("Border Mullion").is_some(), "Properties names it");
    // None there: the slope's border goes, and the panels reach the edge.
    h.state_mut().set_curtain_part_type(None);
    let m = &h.state().session.model;
    let l = curtain::layout(m, m.wall(id).unwrap_or_else(|| panic!("no wall")));
    assert!(!l.parts.iter().any(|p| p.address == Address::Edge { column: 0, row: 3 }));
}

/// Types `text` into the offset beside the `nth` segment of Edit Pattern, its columns' first, then its rows'.
fn offset_into(h: &mut Harness<BimApp>, nth: usize, text: &str) {
    let mut fields: Vec<egui::Rect> = h.get_all_by_role_and_label(egui::accesskit::Role::TextInput, "Offset").map(|n| n.rect()).collect();
    fields.sort_by(|a, b| a.top().total_cmp(&b.top()));
    let at = fields.get(nth).unwrap_or_else(|| panic!("no offset {nth} of {}", fields.len())).center();
    click_at(h, at);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(egui::Event::Text(text.into()));
    h.run();
}

#[test]
fn edit_pattern_offsets_each_row_and_turns_the_pattern() {
    let mut h = app(FACADE);
    h.set_size(vec2(1600., 1000.));
    h.state_mut().open_curtain_editor("CW");
    h.run();
    assert!(h.query_by_label("Row Offset").is_none() && h.query_by_label("Column Offset").is_none(), "no offset for the whole pattern");
    // A second row, its columns half a module along: a brick bond.
    press(&mut h, "Add Row");
    offset_into(&mut h, 2, "500");
    type_into(&mut h, "Pattern Angle", "45");
    press(&mut h, "OK");
    let l = h.state().session.model.types.wall["CW"].curtain.clone().unwrap_or_else(|| panic!("no pattern"));
    assert_eq!((l.rows.offsets.clone(), l.columns.offsets.clone(), l.angle), (vec![0.0, 500.0], vec![], 45.0), "{}", h.state().status.text);
    // A column offset too is no grid: refused, and the dialog says so.
    h.state_mut().open_curtain_editor("CW");
    h.run();
    offset_into(&mut h, 0, "200");
    press(&mut h, "OK");
    assert!(h.state().curtain_editor.is_some(), "it stays open");
    assert!(h.state().session.model.types.wall["CW"].curtain.as_ref().is_some_and(|l| l.columns.offsets.is_empty()));
}

#[test]
fn edit_patterns_justification_says_what_centre_and_centre_line_each_do() {
    for (justify, says) in [("centre", "Whole modules are centred"), ("centre-line", "A grid line stands at the middle")] {
        let mut h =
            app(&FACADE.replace(r#""columns":{"segments":[1000]}"#, &format!(r#""columns":{{"segments":[1000],"justify":"{justify}"}}"#)));
        h.set_size(vec2(1600., 1000.));
        h.state_mut().open_curtain_editor("CW");
        h.run();
        let at = h.get_by_label("Column Justification").rect().center();
        h.hover_at(at);
        for _ in 0..30 {
            h.step();
        }
        assert!(h.query_by_label_contains(says).is_some(), "{justify}: its hover says {says:?}");
    }
}

#[test]
fn a_curtain_wall_slants_from_properties_and_attaches_to_a_floor() {
    // Rows fit evenly: leaning, the face grows longer than its rows, which a fixed grid would ask about.
    let mut h = app(&FACADE.replace(r#""rows":{"segments":[1000]}"#, r#""rows":{"segments":[1000],"fit":"evenly"}"#));
    let id = the_wall(&h);
    h.state_mut().selection = vec![id];
    h.run();
    type_into(&mut h, "Angle From Vertical (°)", "10");
    key(&mut h, Key::Enter);
    let slant = h.state().session.model.wall(id).map(|w| w.slant);
    assert_eq!(slant, Some(10.0), "{}", h.state().status.text);
    type_into(&mut h, "Angle From Vertical (°)", "0");
    key(&mut h, Key::Enter);
    assert_eq!(h.state().session.model.wall(id).map(|w| w.slant), Some(0.0), "{}", h.state().status.text);
    // A floor over it, rising east: Attach Top/Base's pick attaches its top.
    let floor = h
        .state_mut()
        .run(
            "floor",
            serde_json::json!({"boundary": [[-1000, -1000], [4000, -1000], [4000, 1000], [-1000, 1000]], "offset": 3500, "slope": 10, "arrow": [[0, 0], [3000, 0]]}),
        )
        .and_then(|v| v["id"].as_u64())
        .unwrap_or_else(|| panic!("no floor: {}", h.state().status.text));
    h.state_mut().selection = vec![id];
    h.state_mut().attach_to(floor);
    let m = &h.state().session.model;
    let w = m.wall(id).unwrap_or_else(|| panic!("no wall"));
    assert!(w.attach_top.is_some(), "{}", h.state().status.text);
    assert!(!curtain::layout(m, w).region.is_empty(), "its grid follows the floor");
}

#[test]
fn in_the_3d_view_a_curtain_walls_profile_snaps_to_its_grid_lines() {
    let mut h = app(FACADE);
    let id = the_wall(&h);
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    h.state_mut().selection = vec![id];
    h.run();
    press(&mut h, "Modify | Walls");
    press(&mut h, "Edit Profile");
    let sk = h.state().sketch.clone().unwrap_or_else(|| panic!("sketching: {}", h.state().status.text));
    assert_eq!((sk.of, sk.plan), (crate::sketch::Of::Profile(id), Sheet::View3D));
    h.run_steps(4);
    let face = h.state().sketch_surface().unwrap_or_else(|| panic!("no face"));
    let on_face = |h: &Harness<BimApp>, q: P2| h.state().screen3(face.world(q));
    // A few millimetres off where the grid lines cross, clicked: on the crossing.
    let near = on_face(&h, P2(1012.0, 1990.0));
    click_at(&mut h, near);
    let far = on_face(&h, P2(2400.0, 2600.0));
    click_at(&mut h, far);
    key(&mut h, Key::Escape);
    let line = h.state().sketch.as_ref().and_then(|sk| sk.lines.last().cloned()).unwrap_or_else(|| panic!("no line"));
    assert!(line.curve.start().dist(P2(1000.0, 2000.0)) < 1e-6, "on the crossing: {:?}", line.curve.start());
}

/// Edit Pattern's offsets and angle, and a curtain wall's Edit Profile in the 3D view, in the three looks, to look at: run with
/// `BIMCRAFT_CURTAIN_SHAPES_DUMP` a folder.
#[test]
fn curtain_shapes_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_CURTAIN_SHAPES_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap_or_else(|e| panic!("{e}"));
    let gable = format!("{FACADE}\nmodify {{\"id\": 100002, \"profile\": [[[0, 0], [3000, 0], [3000, 3000], [1500, 4500], [0, 3000]]]}}");
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let save = |h: &mut Harness<BimApp>, what: &str| {
            let picture = h.render().unwrap_or_else(|e| panic!("{e}"));
            picture.save(std::path::Path::new(&folder).join(format!("{what}-{name}.png"))).unwrap_or_else(|e| panic!("{e}"));
        };
        let mut h = app(&gable);
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.set_size(vec2(1600., 1000.));
        h.state_mut().open_curtain_editor("CW");
        h.run();
        press(&mut h, "Add Row");
        offset_into(&mut h, 2, "500");
        save(&mut h, "edit-pattern");
        press(&mut h, "Cancel");
        let id = the_wall(&h);
        h.state_mut().open_sheet(Sheet::View3D);
        h.run();
        h.state_mut().selection = vec![id];
        h.run();
        press(&mut h, "Modify | Walls");
        press(&mut h, "Edit Profile");
        h.run_steps(6);
        save(&mut h, "edit-profile-3d");
    }
}
