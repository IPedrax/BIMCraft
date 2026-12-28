//! A tool's green tab: the Modify tab's own panels stay where they are, and a tool with choices of its own adds its panel
//! after them. Reference Plane draws a line or picks one, beside it by an offset.

use super::*;

fn planes(h: &Harness<BimApp>) -> Vec<(P2, P2)> {
    let m = &h.state().session.model;
    m.elements
        .values()
        .filter_map(|e| match e {
            Element::RefPlane(p) => Some((P2(p.start[0], p.start[1]), P2(p.end[0], p.end[1]))),
            _ => None,
        })
        .collect()
}

#[test]
fn reference_plane_adds_its_draw_panel_after_the_modify_tabs_own() {
    let mut h = wide(BOX);
    h.state_mut().set_tool(Tool::ReferencePlane(None));
    h.run();
    let line = h.get_by_label("Line").rect();
    let pick = h.get_by_label("Pick Lines").rect();
    let cut = h.get_by_label("Cut").rect();
    assert!(line.left() > cut.right() && pick.left() > cut.right(), "after Geometry, in the room the tab had left: {line:?} {cut:?}");
    assert!(h.query_by_label("Rectangle").is_none(), "a plane is straight: no other shape");
}

#[test]
fn reference_plane_still_draws_by_two_clicks() {
    let mut h = wide(BOX);
    h.state_mut().set_tool(Tool::ReferencePlane(None));
    h.run();
    click(&mut h, P2(2000.0, 3000.0));
    click(&mut h, P2(6000.0, 3000.0));
    assert_eq!(planes(&h).len(), 1);
}

#[test]
fn pick_lines_lays_a_reference_plane_along_a_wall_beside_it_by_the_offset() {
    let mut h = wide(BOX);
    h.state_mut().set_tool(Tool::ReferencePlane(None));
    h.run();
    press(&mut h, "Pick Lines");
    h.state_mut().drawing.offset = "500".into();
    h.run();
    // The south wall, clicked on its outer side: the plane runs along it, 500 beyond that face.
    click(&mut h, P2(4000.0, -90.0));
    let made = planes(&h);
    assert_eq!(made.len(), 1, "one click, one plane: {:?}", h.state().status);
    let (a, b) = made[0];
    assert!((a.1 - b.1).abs() < 1e-6 && (a.0 - b.0).abs() > 7000.0, "along the wall: {a:?} {b:?}");
    assert!(a.1 < -500.0 && a.1 > -800.0, "500 outside the wall's face: {a:?}");
    assert!(matches!(h.state().tool, Tool::ReferencePlane(None)), "the tool stays in hand for the next");
}

#[test]
fn the_offset_box_shows_only_while_picking_lines() {
    let mut h = wide(BOX);
    h.state_mut().set_tool(Tool::ReferencePlane(None));
    h.run();
    assert!(h.query_by_label("Offset:").is_none(), "drawn by two clicks: nothing to offset from");
    press(&mut h, "Pick Lines");
    assert!(h.query_by_label("Offset:").is_some());
}

/// Screenshots for a look (not a check): `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui tool_tab_shots -- --ignored`.
#[test]
#[ignore]
fn tool_tab_shots() {
    use crate::style::{Profile, Scheme};
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let looks = [
        ("ribbon-light", Profile::Rev, false, false),
        ("ribbon-dark", Profile::Rev, true, false),
        ("ribbon-black", Profile::Rev, true, true),
        ("tools-light", Profile::BimCraft, false, false),
        ("tools-dark", Profile::BimCraft, true, false),
    ];
    for (name, profile, dark, black) in looks {
        for width in [1600.0, 1280.0] {
            let mut h = super::software::drawn(&format!("units {{\"length\": \"ft-in\"}}\n{BOX}"), profile, dark, false);
            if black {
                h.state_mut().scheme = Scheme::Amoled;
            }
            h.set_size(vec2(width, 800.0));
            h.run();
            h.state_mut().set_tool(Tool::ReferencePlane(None));
            h.state_mut().drawing.datum = crate::draw::Shape::PickLines;
            h.state_mut().drawing.offset = "1' 0\"".into();
            h.run();
            let at = h.state().screen(P2(4000.0, -90.0));
            h.hover_at(at);
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("reference-plane-{name}-{width}.png"))).unwrap();
        }
    }
}

#[test]
fn in_a_narrow_window_the_tools_own_panel_stays_whole() {
    // At 1280 the Modify tab folds panels into lists: the tool's own is the last to go.
    let mut h = app(BOX);
    h.state_mut().set_tool(Tool::ReferencePlane(None));
    h.run();
    h.run();
    assert!(h.query_by_label("Pick Lines").is_some(), "Draw is not folded away");
}

#[test]
fn down_the_tools_palette_the_tools_choices_come_before_the_modify_rows() {
    let mut h = bimcraft(BOX);
    h.state_mut().set_tool(Tool::ReferencePlane(None));
    h.run();
    let pick = h.get_by_label("Pick Lines").rect();
    let paste = h.get_by_label("Paste").rect();
    assert!(pick.top() < paste.top(), "in sight at the top: {pick:?} {paste:?}");
}
