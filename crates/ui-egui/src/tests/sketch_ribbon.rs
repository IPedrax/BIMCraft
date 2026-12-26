//! The sketch tab's ribbon, as Revit's: the Draw gallery of five columns by three rows in a well, with its scroll.
use super::*;

fn top_left(h: &Harness<BimApp>, label: &str) -> egui::Pos2 {
    h.get_by_label(label).rect().left_top()
}

#[test]
fn the_draw_gallery_is_five_across_and_three_down_with_the_rest_a_scroll_away() {
    let mut h = wide(BOX);
    tool(&mut h, "Floor");
    assert!(h.state().sketch.is_some());
    let rows = [
        ["Line", "Rectangle", "Inscribed Polygon", "Circumscribed Polygon", "Circle"],
        ["Start-End-Radius Arc", "Center-ends Arc", "Tangent End Arc", "Fillet Arc", "Spline"],
        ["Ellipse", "Partial Ellipse", "Pick Lines", "Pick Walls", "Pick Walls"],
    ];
    let first = top_left(&h, "Line");
    for (k, row) in rows.iter().enumerate() {
        let at: Vec<egui::Pos2> = row.iter().map(|l| top_left(&h, l)).collect();
        assert!(at.iter().all(|p| (p.y - at[0].y).abs() < 0.5), "row {k} is one row: {at:?}");
        assert!((at[0].x - first.x).abs() < 0.5, "row {k} starts under Line: {at:?}");
        assert!(at.windows(2).all(|w| w[0].x <= w[1].x), "row {k} runs left to right: {at:?}");
        assert!(k == 0 || at[0].y > top_left(&h, rows[k - 1][0]).y, "row {k} is under the one before");
    }
    // Three rows stand in the height of a big button.
    let tall = top_left(&h, "Ellipse").y + h.get_by_label("Ellipse").rect().height() - first.y;
    assert!(tall <= 60.5, "{tall}");
    // The rest are a scroll away, and a shape picked there draws.
    assert!(h.query_by_label("Polyline").is_none() && h.query_by_label("Spline Through Points").is_none());
    press(&mut h, "Scroll the Draw gallery down");
    assert!(h.query_by_label("Line").is_none(), "the first row scrolled off");
    press(&mut h, "Polyline");
    assert_eq!(h.state().drawing.sketch, bimcraft_core::draw::Shape::Polyline);
    press(&mut h, "Scroll the Draw gallery up");
    assert!(h.query_by_label("Line").is_some());
}

#[test]
fn mode_stands_before_draw_with_cancel_over_finish() {
    // As Revit's sketch tabs: Mode first, a red X over a green check, then Draw.
    let mut h = wide(BOX);
    tool(&mut h, "Floor");
    let (cancel, finish) = (h.get_by_label("Cancel Edit Mode").rect(), h.get_by_label("Finish Edit Mode").rect());
    let line = h.get_by_label("Line").rect();
    assert!(cancel.bottom() <= finish.top() + 0.5, "the X over the check: {cancel:?} {finish:?}");
    assert!((cancel.left() - finish.left()).abs() < 0.5);
    assert!(finish.right() < line.left(), "Mode before Draw: {finish:?} {line:?}");
    press(&mut h, "Cancel Edit Mode");
    assert!(h.state().sketch.is_none());
}

const HOUSE: &str = r#"wall {"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000], [0, 0]], "height": 3000}
roof {"boundary": [[-600, -600], [8600, -600], [8600, 6600], [-600, 6600]], "slope": 30, "level": "Level 1", "offset": 3000}"#;

#[test]
fn a_soffits_pick_walls_brings_set_offset_to_the_ribbon_and_pick_roof_edges_nothing() {
    // As Revit's Modify | Create Roof Soffit Boundary: Pick Walls adds the Set Offset panel, Extend Into Wall (to the core)
    // and the Offset from that face; Pick Roof Edges adds no panel.
    let mut h = wide(HOUSE);
    h.state_mut().set_tool(Tool::Soffit);
    h.run();
    assert!(h.query_by_label("Extend Into Wall").is_none(), "not before Pick Walls");
    press(&mut h, "Pick Walls");
    let (extend, line) = (h.get_by_label("Extend Into Wall").rect(), h.get_by_label("Line").rect());
    assert!(extend.left() > line.right(), "after Draw: {extend:?}");
    assert!(h.query_by_label("Extend into wall (to core)").is_none(), "the ribbon has it, not the Options Bar too");
    let was = h.state().pick_core;
    press(&mut h, "Extend Into Wall");
    assert_eq!(h.state().pick_core, !was);
    type_into(&mut h, "Offset:", "150");
    assert_eq!(h.state().pick_offset, "150");
    press(&mut h, "Pick Roof Edges");
    assert!(h.query_by_label("Extend Into Wall").is_none() && h.query_by_label("Offset:").is_none());
}

#[test]
fn a_floors_pick_walls_brings_set_offset_to_the_ribbon_as_a_soffits_does() {
    // As Revit's Modify | Create Floor Boundary with Pick Walls: the Set Offset panel, Extend Into Wall and Offset.
    let mut h = wide(BOX);
    tool(&mut h, "Floor");
    assert!(h.query_by_label("Extend Into Wall").is_none(), "not before Pick Walls");
    press(&mut h, "Pick Walls");
    assert!(h.query_by_label("Extend into wall (to core)").is_none(), "the ribbon has it, not the Options Bar too");
    let was = h.state().pick_core;
    press(&mut h, "Extend Into Wall");
    assert_eq!(h.state().pick_core, !was);
    type_into(&mut h, "Offset:", "150");
    assert_eq!(h.state().pick_offset, "150");
}

#[test]
fn a_roof_footprints_pick_walls_brings_define_slope_extend_into_wall_and_overhang() {
    // As Revit's Modify | Create Roof Footprint with Pick Walls: the Slope panel's Define Slope, then Create Roof's Extend
    // Into Wall and Overhang, measured from the wall's finish face or, extended into the wall, its core's.
    let mut h = wide(BOX);
    tool(&mut h, "Roof");
    assert!(h.state().sketch.is_some());
    assert!(h.query_by_label("Define Slope").is_none(), "not before Pick Walls");
    press(&mut h, "Pick Walls");
    let at = |h: &Harness<BimApp>, l: &str| h.get_by_label(l).rect().left();
    assert!(at(&h, "Line") < at(&h, "Define Slope") && at(&h, "Define Slope") < at(&h, "Extend Into Wall"));
    assert!(h.query_by_label("Extend into wall (to core)").is_none());
    type_into(&mut h, "Overhang:", "300");
    assert_eq!(h.state().pick_offset, "300");
    // Define Slope off: the wall picked next gives a line that doesn't slope its roof.
    assert!(h.state().pick_slope, "on, as Revit's starts");
    press(&mut h, "Define Slope");
    assert!(!h.state().pick_slope);
    click(&mut h, P2(4000.0, 0.0));
    let sk = h.state().sketch.as_ref().unwrap();
    assert_eq!(sk.lines.len(), 1, "the south wall's line");
    assert_eq!(sk.lines[0].defines_slope, Some(false));
}

/// Screenshots for a look (not a check): `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui sketch_ribbon_shots -- --ignored`.
#[test]
#[ignore]
fn sketch_ribbon_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let looks = [
        ("rev-light", Profile::Rev, false, false),
        ("rev-dark", Profile::Rev, true, false),
        ("rev-dark-light-canvas", Profile::Rev, true, true),
        ("bimcraft-light", Profile::BimCraft, false, false),
        ("bimcraft-dark", Profile::BimCraft, true, false),
    ];
    for (name, profile, dark, light_canvas) in looks {
        for (what, tool) in [("soffit", Tool::Soffit), ("roof", Tool::Roof)] {
            let mut h = super::software::drawn(HOUSE, profile, dark, light_canvas);
            h.state_mut().set_tool(tool);
            h.run();
            press(&mut h, "Pick Walls");
            h.hover_at(egui::pos2(700.0, 600.0));
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{what}-pick-walls-{name}.png"))).unwrap();
        }
    }
}

#[test]
fn a_tools_tooltip_is_its_name_in_bold_over_what_it_does() {
    // As Revit's tooltips are laid out (the words are BIMCraft's own): a title line, then a line of description.
    let mut h = wide(BOX);
    tool(&mut h, "Floor");
    let at = h.get_by_label("Pick Walls").rect().center();
    for _ in 0..8 {
        h.hover_at(at);
        h.run();
    }
    assert!(h.query_by_label("A boundary line along each wall clicked").is_some(), "the description, a line of its own");
    assert!(h.query_by_label("Pick Walls: a boundary line along each wall clicked").is_none(), "not one run-on line");
}

#[test]
fn in_the_tools_layout_a_roofs_pick_walls_offset_is_named_its_overhang() {
    // No ribbon there: the Options Bar keeps Pick Walls' options, and a roof's distance from the wall is its overhang.
    let mut h = bimcraft(BOX);
    tool(&mut h, "Roof");
    h.state_mut().tool = Tool::SketchPick;
    h.run();
    assert!(h.query_by_label("Extend into wall (to core)").is_some());
    type_into(&mut h, "Overhang:", "300");
    assert_eq!(h.state().pick_offset, "300");
}

/// A roof's sketch by Pick Walls on the box's four walls from outside, each line 500 out.
fn picked_roof() -> Harness<'static, BimApp> {
    let mut h = wide(BOX);
    tool(&mut h, "Roof");
    press(&mut h, "Pick Walls");
    type_into(&mut h, "Overhang:", "500");
    for at in [P2(4000.0, -60.0), P2(8060.0, 3000.0), P2(4000.0, 6060.0), P2(-60.0, 3000.0)] {
        click(&mut h, at);
    }
    // Lines run on to each other at the corners are still their walls' picks.
    assert_eq!(h.state().sketch.as_ref().unwrap().picks.len(), 4);
    h
}

#[test]
fn a_roof_picked_with_an_overhang_has_its_base_height_at_its_walls() {
    // As Revit's Pick Walls with an Overhang: the roof meets the wall at its base height, and its eave, 500 out, is lower by
    // 500 x tan(slope). The lines sent hold their walls and the overhang, so the roof follows them (#971).
    let mut h = picked_roof();
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let m = &h.state().session.model;
    let roofs = ids(&h, "roof");
    let Some(Element::Roof(r)) = m.elements.get(roofs[0]) else { panic!("{}", h.state().status.text) };
    let base = m.elevation(r.level) + r.offset;
    assert!(r.sketch.iter().all(|l| l.picked.is_some_and(|p| p.offset == 500.0)), "{:?}", r.sketch);
    for k in 0..4 {
        let eave = m.eave_height(r, k);
        assert!((eave - (base - 500.0 * r.slope.to_radians().tan())).abs() < 1e-6, "edge {k}: {eave}, the base height {base}");
    }
    // Its eaves are where the sketch's lines were: 500 out from the walls' outer faces, 100 from their centre lines.
    let (lo, hi) = r.boundary.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.0), hi.max(p.0)));
    assert!((lo + 600.0).abs() < 1.0 && (hi - 8600.0).abs() < 1.0, "{lo} {hi}");
}

#[test]
fn a_roof_picked_with_overhangs_that_differ_keeps_its_lines_as_its_eaves_and_says_so() {
    // One overhang is the roof's; several are not yet (a plate offset for each edge): the lines stay its edges at base height.
    let mut h = picked_roof();
    if let Some(p) = h.state_mut().sketch.as_mut().and_then(|sk| sk.picks.get_mut(&1)) {
        p.offset = 300.0;
    }
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let m = &h.state().session.model;
    let roofs = ids(&h, "roof");
    let Some(Element::Roof(r)) = m.elements.get(roofs[0]) else { panic!("{}", h.state().status.text) };
    assert_eq!(r.overhang, 0.0);
    assert!(h.state().status.text.contains("different overhangs"), "{}", h.state().status.text);
}

#[test]
fn a_roof_picked_with_an_overhang_round_a_round_wall_has_its_base_height_at_its_walls_too() {
    // No edge bears on a round wall's face, so all its eaves are set down together; it follows the walls all the same.
    let mut h = wide(
        r#"wall {"points": [[0, 0], [0, 6000]], "height": 3000}
wall {"points": [[0, 6000], [8000, 6000]], "height": 3000}
wall {"points": [[8000, 6000], [8000, 0]], "height": 3000}
wall {"points": [[8000, 0], [0, 0]], "arc": -180, "height": 3000}"#,
    );
    tool(&mut h, "Roof");
    press(&mut h, "Pick Walls");
    type_into(&mut h, "Overhang:", "500");
    for at in [P2(-60.0, 3000.0), P2(4000.0, 6060.0), P2(8060.0, 3000.0), P2(4000.0, -4060.0)] {
        click(&mut h, at);
    }
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let m = &h.state().session.model;
    let roofs = ids(&h, "roof");
    let Some(Element::Roof(r)) = m.elements.get(roofs[0]) else { panic!("{}", h.state().status.text) };
    let base = m.elevation(r.level);
    let eave = base - 500.0 * r.slope.to_radians().tan();
    assert!((0..r.edges().count()).all(|k| (m.eave_height(r, k) - eave).abs() < 1e-6), "{} under {base}", m.eave_height(r, 0));
    assert!(r.sketch.iter().all(|l| l.picked.is_some()), "{:?}", r.sketch);
}

#[test]
fn define_slope_off_makes_every_line_of_a_chain_picked_a_gables_edge() {
    // Tab's chain of walls (#958) with the Slope panel (#960): the one click gives every wall its line, none of them sloping
    // the roof; the two picked after and set to slope are the roof's eaves, the others its gables.
    let mut h = wide(BOX);
    tool(&mut h, "Roof");
    press(&mut h, "Pick Walls");
    type_into(&mut h, "Overhang:", "500");
    press(&mut h, "Define Slope");
    assert!(!h.state().pick_slope);
    let at = P2(4000.0, -60.0);
    h.hover_at(h.state().screen(at));
    h.run();
    key(&mut h, Key::Tab);
    assert_eq!(h.state().sketch.as_ref().map_or(0, |s| s.pick_chain.len()), 4, "the box's four walls light");
    click(&mut h, at);
    let sk = h.state().sketch.as_ref().unwrap();
    assert_eq!((sk.lines.len(), sk.picks.len()), (4, 4));
    assert!(sk.lines.iter().all(|l| l.defines_slope == Some(false)), "{:?}", sk.lines);
    // The two long sides slope.
    let long = |l: &bimcraft_core::sketch::SketchLine| (l.start().1 - l.end().1).abs() < 1e-6;
    let sides: Vec<usize> = sk.lines.iter().enumerate().filter(|(_, l)| long(l)).map(|(i, _)| i).collect();
    assert_eq!(sides.len(), 2);
    if let Some(sk) = h.state_mut().sketch.as_mut() {
        sk.picked = sides.iter().copied().collect();
    }
    h.run();
    press(&mut h, "Define Slope");
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let roofs = ids(&h, "roof");
    let Some(Element::Roof(r)) = h.state().session.model.elements.get(roofs[0]) else { panic!("{}", h.state().status.text) };
    let gables: Vec<bool> = r.edges().map(|(a, b)| (a.0 - b.0).abs() < 1e-6).collect();
    assert_eq!(r.gables, gables.iter().enumerate().filter(|(_, g)| **g).map(|(k, _)| k).collect::<Vec<_>>(), "the short ends stand");
    assert!(r.sketch.iter().all(|l| l.picked.is_some_and(|p| p.offset == 500.0)), "each line still its wall's, 500 out: {:?}", r.sketch);
}

/// A sketch's own tab is no tab to hide: with Modify's box cleared by a preset, Mode, Draw and Pick Walls' panels are all there.
#[test]
fn a_sketch_keeps_its_panels_with_the_modify_tab_hidden_by_its_box() {
    let mut h = wide(BOX);
    h.state_mut().tabs_hidden.insert("Modify".into());
    h.run();
    tool(&mut h, "Roof");
    for name in ["Cancel Edit Mode", "Finish Edit Mode", "Line"] {
        assert!(h.query_by_label(name).is_some(), "{name}");
    }
    press(&mut h, "Pick Walls");
    assert!(h.query_by_label("Define Slope").is_some() && h.query_by_label("Extend Into Wall").is_some());
}

/// The Archicad-style workspace has no ribbon: its Design menu lists what runs along a roof's eaves, and the toolbox holds the
/// sketch's Mode panel. Pick Walls' face and overhang are on the Info Box, as on the Options Bar in the other look without a ribbon.
#[test]
fn the_archicad_workspace_has_the_eave_tools_and_the_sketchs_panels() {
    let mut h = bimcraft(HOUSE);
    h.state_mut().change_profile(crate::style::Profile::Archicad);
    h.run();
    // The menu at the top, not the toolbox's group of the same name under it.
    let menus: Vec<_> = h.query_all_by_label("Design").collect();
    let top = menus.iter().min_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).expect("the Design menu");
    top.click_accesskit();
    h.run();
    for name in ["Roof: Soffit", "Roof: Fascia", "Roof: Gutter", "Roof: Downspout"] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    key(&mut h, Key::Escape);
    h.state_mut().set_tool(Tool::Roof);
    h.run();
    assert!(h.state().sketch.is_some());
    h.state_mut().set_tool(Tool::SketchPick);
    h.run();
    for name in ["Extend into wall (to core)", "Overhang:", "Finish Edit Mode"] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    press(&mut h, "Cancel Edit Mode");
    assert!(h.state().sketch.is_none());
}
