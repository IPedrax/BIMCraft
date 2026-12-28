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

#[test]
fn a_tool_with_nothing_of_its_own_leaves_the_ribbon_on_the_tab_it_was_started_from() {
    // Text has its options on the Options Bar and nothing for a tab: the Annotate tab stays, its next tool a click away.
    let mut h = wide(BOX);
    h.state_mut().tab = Tab::Annotate;
    h.state_mut().set_tool(Tool::Text);
    h.run();
    assert_eq!(h.state().tab, Tab::Annotate, "no green tab came up");
    assert!(h.state().context_tab().is_none(), "and none is listed in the tab row");
    assert!(h.query_by_label("Modify | Place Text").is_some(), "the Options Bar still names the tool");
}

#[test]
fn a_tool_with_choices_of_its_own_still_raises_its_green_tab() {
    let mut h = wide(BOX);
    h.state_mut().tab = Tab::Architecture;
    h.state_mut().set_tool(Tool::Wall(Vec::new()));
    h.run();
    assert_eq!(h.state().tab, Tab::Context);
    // From it to a tool with none: back to the tab the wall was started from.
    h.state_mut().set_tool(Tool::Room);
    h.run();
    assert_eq!(h.state().tab, Tab::Architecture);
}

#[test]
fn a_selection_and_a_sketch_keep_their_green_tabs() {
    let mut h = wide(BOX);
    let wall = ids(&h, "wall")[0];
    h.state_mut().selection = vec![wall];
    h.run();
    assert!(h.state().context_tab().is_some_and(|n| n.ends_with("Walls")));
    h.state_mut().selection.clear();
    h.state_mut().set_tool(Tool::Floor);
    h.run();
    assert!(h.state().context_tab().is_some(), "a sketch is a mode to finish");
}

#[test]
fn grid_picks_a_wall_to_run_along_beside_it_by_the_offset() {
    let mut h = wide(BOX);
    let before = h.state().session.model.elements.values().filter(|e| matches!(e, Element::Grid(_))).count();
    h.state_mut().set_tool(Tool::Grid(None));
    h.run();
    assert_eq!(h.state().tab, Tab::Context, "Grid has its Draw panel, so its green tab");
    press(&mut h, "Pick Lines");
    h.state_mut().drawing.offset = "500".into();
    h.run();
    click(&mut h, P2(4000.0, -90.0));
    let m = &h.state().session.model;
    let grids: Vec<_> = m.elements.values().filter_map(|e| if let Element::Grid(g) = e { Some(g) } else { None }).collect();
    assert_eq!(grids.len(), before + 1, "one click, one grid: {:?}", h.state().status);
    let made = grids.iter().find(|g| g.start.1 < -500.0 && g.start.1 > -800.0).expect("500 outside the wall's face");
    assert!((made.start.1 - made.end.1).abs() < 1e-6, "along the wall");
    assert!(matches!(h.state().tool, Tool::Grid(None)), "the tool stays in hand");
}

#[test]
fn room_separator_picks_a_wall_to_run_along() {
    let mut h = wide(BOX);
    h.state_mut().set_tool(Tool::RoomSeparator(None));
    h.run();
    press(&mut h, "Pick Lines");
    h.state_mut().drawing.offset = "1000".into();
    h.run();
    // Clicked on the south wall's inner side: the line runs 1000 inside the room.
    click(&mut h, P2(4000.0, 90.0));
    let m = &h.state().session.model;
    let lines: Vec<_> = m.elements.values().filter_map(|e| if let Element::RoomSeparator(s) = e { Some(s) } else { None }).collect();
    assert_eq!(lines.len(), 1, "{:?}", h.state().status);
    assert!(lines[0].start.1 > 1000.0 && (lines[0].start.1 - lines[0].end.1).abs() < 1e-6, "{:?}", lines[0]);
}

#[test]
fn level_keeps_the_tab_it_was_started_from() {
    // A level is typed on the Options Bar: nothing of its own for a tab.
    let mut h = wide(BOX);
    h.state_mut().tab = Tab::Architecture;
    h.state_mut().set_tool(Tool::Level);
    h.run();
    assert_eq!(h.state().tab, Tab::Architecture);
}

#[test]
fn door_window_and_column_tick_tag_on_placement_for_the_plan_they_are_in() {
    for (tool, kind) in [(Tool::Door, "door"), (Tool::Window, "window"), (Tool::Column, "column")] {
        let mut h = wide(BOX);
        h.state_mut().set_tool(tool);
        h.run();
        assert_eq!(h.state().tab, Tab::Context, "{kind}");
        assert!(h.query_by_label("Load Family").is_some(), "{kind}: a family to bring in is on the tab");
        let Sheet::Plan(view) = h.state().sheet else { panic!("a plan") };
        let ticked =
            |h: &Harness<BimApp>| bimcraft_core::tag_drawn::ticks_of(&h.state().session.model, view).is_some_and(|t| t.contains_key(kind));
        assert!(!ticked(&h));
        if !h.state().session.model.tag_defaults.contains_key(kind) {
            // No tag type to take: the button says so and waits.
            assert!(h.get_by_label("Tag on Placement").accesskit_node().is_disabled(), "{kind}");
            continue;
        }
        press(&mut h, "Tag on Placement");
        assert!(ticked(&h), "{kind}: the plan tags them as they are placed: {:?}", h.state().status);
        press(&mut h, "Tag on Placement");
        assert!(!ticked(&h), "{kind}: and stops");
    }
}

#[test]
fn the_dimension_kinds_stand_on_the_dimension_tools_green_tab() {
    let mut h = wide(BOX);
    h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
    h.run();
    assert_eq!(h.state().tab, Tab::Context);
    press(&mut h, "Angular");
    assert!(matches!(h.state().tool, Tool::Angular(_)), "another kind without going back to Annotate");
    assert_eq!(h.state().tab, Tab::Context);
}

/// More screenshots for a look: each small tool's tab, and a tool with none. `BIMCRAFT_SHOTS=/dir … tool_tab_more_shots -- --ignored`.
#[test]
#[ignore]
fn tool_tab_more_shots() {
    use crate::style::{Profile, Scheme};
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    type Start = (&'static str, Tab, fn() -> Tool);
    let tools: [Start; 5] = [
        ("grid", Tab::Architecture, || Tool::Grid(None)),
        ("door", Tab::Architecture, || Tool::Door),
        ("column", Tab::Architecture, || Tool::Column),
        ("dimension", Tab::Annotate, || Tool::Dimension(DimMode::Aligned, Vec::new())),
        ("text-no-tab", Tab::Annotate, || Tool::Text),
    ];
    for (look, profile, black, width) in [("ribbon-black", Profile::Rev, true, 1600.0), ("tools-dark", Profile::BimCraft, false, 1280.0)] {
        for (name, from, tool) in tools {
            let mut h = super::software::drawn(&format!("units {{\"length\": \"ft-in\"}}\n{BOX}"), profile, true, false);
            if black {
                h.state_mut().scheme = Scheme::Amoled;
            }
            h.set_size(vec2(width, 800.0));
            h.state_mut().tab = from;
            h.run();
            h.state_mut().set_tool(tool());
            h.run();
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}-{look}.png"))).unwrap();
        }
    }
}
