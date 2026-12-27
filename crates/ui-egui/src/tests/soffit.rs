//! Roof: Soffit, as Revit's: under Roof in the Build panel, it opens Create Soffit Boundary at once in a plan. Pick Roof Edges
//! lights the roof's edge under the pointer along its length (no halftone line) and puts a line on it; Pick Walls takes the
//! walls' faces; the Options Bar has the Height Offset From Level; Finish makes the soffit, its picked lines locked.
use super::*;

const HOUSE: &str = r#"wall {"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000], [0, 0]], "height": 3000}
roof {"boundary": [[-600, -600], [8600, -600], [8600, 6600], [-600, 6600]], "slope": 30, "level": "Level 1", "offset": 3000}"#;

fn soffits(h: &Harness<BimApp>) -> Vec<bimcraft_core::soffit::Soffit> {
    h.state()
        .session
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Soffit(so) => Some(so.clone()),
            _ => None,
        })
        .collect()
}

/// Roof: Soffit, as its row under Roof's drop-down picks it.
fn soffit_tool(h: &mut Harness<BimApp>) {
    h.state_mut().set_tool(Tool::Soffit);
    h.run();
}

#[test]
fn roof_soffit_is_listed_under_roof_and_opens_its_boundary_sketch() {
    let mut h = bimcraft(HOUSE);
    press(&mut h, "Roof: Soffit");
    assert!(h.state().sketching_soffit(), "{}", h.state().status.text);
    assert_eq!(h.state().status.text, "", "nothing is wrong");
}

/// The plan's view as drawn last.
fn plan_view(h: &Harness<BimApp>) -> bimcraft_core::render::View {
    let app = h.state();
    app.plan_level().and_then(|l| app.canvas.view(l)).expect("a plan shown")
}

/// The pointer kept over model point `p` for a few frames.
fn hover_plan(h: &mut Harness<BimApp>, p: P2) {
    let at = h.state().screen(p);
    for _ in 0..3 {
        h.hover_at(at);
        h.run();
    }
}

#[test]
fn roof_soffit_sketches_its_boundary_picking_roof_edges_and_walls() {
    let mut h = app(HOUSE);
    soffit_tool(&mut h);
    assert!(h.state().sketching_soffit(), "Create Soffit Boundary opens at once");
    type_into(&mut h, "Height Offset From Level:", "2800");
    press(&mut h, "Pick Roof Edges");
    assert_eq!(h.state().tool, Tool::SketchPickRoof);
    // The edge under the pointer lights along its whole length.
    hover_plan(&mut h, P2(4000.0, -590.0));
    let view = plan_view(&h);
    let lit = h.state().roof_edge_lit(&view, view.px(P2(4000.0, -590.0)));
    assert_eq!(lit, Some([P2(-600.0, -600.0), P2(8600.0, -600.0)]), "the south edge, end to end");
    for p in [P2(4000.0, -600.0), P2(8600.0, 3000.0), P2(4000.0, 6600.0), P2(-600.0, 3000.0)] {
        click(&mut h, p);
    }
    // Pick Walls on the walls' outer faces: the hole the house makes.
    press(&mut h, "Pick Walls");
    for p in [P2(4000.0, -20.0), P2(8020.0, 3000.0), P2(4000.0, 6020.0), P2(-20.0, 3000.0)] {
        click(&mut h, p);
    }
    press(&mut h, "Finish Edit Mode");
    let made = soffits(&h);
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    let so = &made[0];
    assert_eq!(so.offset, 2800.0);
    assert_eq!(so.openings.len(), 1);
    assert!(so.locks.iter().filter(|k| k.edge.is_some()).count() == 4, "the roof's edges locked: {:?}", so.locks);
    assert!(so.locks.iter().filter(|k| k.face.is_some()).count() == 4, "the walls' faces locked: {:?}", so.locks);
}

#[test]
fn pick_roof_edges_lights_nothing_off_the_roofs_edges_and_a_click_there_says_so() {
    let mut h = app(HOUSE);
    soffit_tool(&mut h);
    press(&mut h, "Pick Roof Edges");
    let view = plan_view(&h);
    assert_eq!(h.state().roof_edge_lit(&view, view.px(P2(4000.0, 3000.0))), None);
    click(&mut h, P2(4000.0, 3000.0));
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert!(h.state().sketch.as_ref().is_some_and(|sk| sk.lines.is_empty()));
}

/// Only Pick Roof Edges locks a line to the roof, as in Revit: a line drawn along a roof's edge stays where it is drawn.
#[test]
fn a_line_drawn_along_a_roof_edge_is_not_locked_only_a_picked_one_is() {
    let mut h = app(HOUSE);
    soffit_tool(&mut h);
    press(&mut h, "Pick Roof Edges");
    click(&mut h, P2(4000.0, -600.0));
    // The other three edges drawn with Line, end to end on the roof's corners.
    let corners = [P2(8600.0, -600.0), P2(8600.0, 6600.0), P2(-600.0, 6600.0), P2(-600.0, -600.0)];
    if let Some(sk) = h.state_mut().sketch.as_mut() {
        for w in corners.windows(2) {
            sk.add(bimcraft_core::sketch::SketchLine::new(w[0], w[1]));
        }
    }
    h.run();
    press(&mut h, "Finish Edit Mode");
    let made = soffits(&h);
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    assert_eq!(made[0].locks.len(), 1, "only the picked edge: {:?}", made[0].locks);
}

/// Two roofs in a row, their south eaves on one line: an edge picked on the second is locked to the second, not to the first
/// one in line with it.
#[test]
fn pick_roof_edges_locks_to_the_roof_picked_when_another_lines_up_with_it() {
    let mut h = app(r#"roof {"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "slope": 30, "level": "Level 1", "offset": 3000}
roof {"boundary": [[6000, 0], [10000, 0], [10000, 4000], [6000, 4000]], "slope": 30, "level": "Level 1", "offset": 3000}"#);
    soffit_tool(&mut h);
    press(&mut h, "Pick Roof Edges");
    click(&mut h, P2(8000.0, 0.0));
    let corners = [P2(10000.0, 0.0), P2(10000.0, 600.0), P2(6000.0, 600.0), P2(6000.0, 0.0)];
    if let Some(sk) = h.state_mut().sketch.as_mut() {
        for w in corners.windows(2) {
            sk.add(bimcraft_core::sketch::SketchLine::new(w[0], w[1]));
        }
    }
    h.run();
    press(&mut h, "Finish Edit Mode");
    let made = soffits(&h);
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    let m = &h.state().session.model;
    let second = m.elements.iter().filter(|(_, e)| matches!(e, Element::Roof(_))).map(|(id, _)| *id).max().expect("two roofs");
    assert_eq!(made[0].locks.iter().map(|k| k.host).collect::<Vec<_>>(), vec![m.guid(second)], "{:?}", made[0].locks);
}

/// The soffit's sketch has Revit's Boundary Line and Slope Arrow: the arrow is drawn tail then head, at the Options Bar's
/// slope, and Finish makes a soffit sloping along it; Boundary Line draws lines again.
#[test]
fn a_soffits_sketch_draws_a_slope_arrow_and_finish_slopes_it() {
    let mut h = app(HOUSE);
    soffit_tool(&mut h);
    press(&mut h, "Pick Roof Edges");
    for p in [P2(4000.0, -600.0), P2(8600.0, 3000.0), P2(4000.0, 6600.0), P2(-600.0, 3000.0)] {
        click(&mut h, p);
    }
    press(&mut h, "Slope Arrow");
    assert!(matches!(h.state().tool, Tool::SlopeArrow(None)), "{:?}: {}", h.state().tool, h.state().status.text);
    assert!(h.state().sketching_soffit(), "the sketch stays open");
    type_into(&mut h, "Slope:", "10");
    click(&mut h, P2(4000.0, -300.0));
    click(&mut h, P2(4000.0, 1000.0));
    assert_eq!(h.state().sketch.as_ref().and_then(|sk| sk.arrow), Some([P2(4000.0, -300.0), P2(4000.0, 1000.0)]));
    press(&mut h, "Boundary Line");
    assert!(matches!(h.state().tool, Tool::SketchLine(_)), "{:?}", h.state().tool);
    press(&mut h, "Finish Edit Mode");
    let made = soffits(&h);
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    assert_eq!(made[0].arrow, Some([P2(4000.0, -300.0), P2(4000.0, 1000.0)]));
    assert_eq!(made[0].slope, 10.0);
}

/// Revit's sketch padlocks: a line along a roof's edge or a wall's face shows one when just picked or selected, shut on a picked
/// line and open on a drawn one, with what it lies along dashed; a click opens or shuts it, and Finish locks the shut ones.
/// Pick with the Options Bar's Lock off comes in open.
#[test]
fn a_soffits_sketch_lines_show_padlocks_that_a_click_opens_and_shuts() {
    let mut h = app(HOUSE);
    soffit_tool(&mut h);
    press(&mut h, "Pick Roof Edges");
    click(&mut h, P2(4000.0, -600.0));
    // Lock off: the east edge comes in open.
    h.state_mut().pick_lock = false;
    click(&mut h, P2(8600.0, 3000.0));
    h.state_mut().pick_lock = true;
    let rest = [P2(8600.0, 6600.0), P2(-600.0, 6600.0), P2(-600.0, -600.0)];
    if let Some(sk) = h.state_mut().sketch.as_mut() {
        for w in rest.windows(2) {
            sk.add(bimcraft_core::sketch::SketchLine::new(w[0], w[1]));
        }
    }
    h.run();
    // As Revit shows them: on the line just picked, and on the lines selected; nothing selected in Modify, none.
    assert_eq!(h.state().soffit_padlocks().len(), 1, "the line last picked");
    h.state_mut().tool = Tool::Modify;
    assert!(h.state().soffit_padlocks().is_empty());
    assert!(h.state().soffit_references().is_empty());
    if let Some(sk) = h.state_mut().sketch.as_mut() {
        sk.picked = (0..4).collect();
    }
    h.run();
    // Each selected line's reference, the roof edge it lies along, shown dashed.
    assert_eq!(h.state().soffit_references().len(), 4);
    let locks = h.state().soffit_padlocks();
    let shut: Vec<bool> = locks.iter().map(|k| k.shut).collect();
    assert_eq!(shut, vec![true, false, false, false], "picked shut, Lock off and drawn open: {locks:?}");
    // The north line's padlock clicked shut, the south's clicked open.
    let at = |h: &Harness<BimApp>, i: usize| h.state().soffit_padlocks().iter().find(|k| k.line == i).map(|k| k.at).unwrap();
    // Off the loop, away from the building: the south eave's below it on the screen, the north eave's above.
    assert!(at(&h, 0).y > h.state().screen(P2(4000.0, -600.0)).y && at(&h, 2).y < h.state().screen(P2(4000.0, 6600.0)).y);
    let north = at(&h, 2);
    click_at(&mut h, north);
    let south = at(&h, 0);
    click_at(&mut h, south);
    let shut: Vec<bool> = h.state().soffit_padlocks().iter().map(|k| k.shut).collect();
    assert!(h.state().soffit_padlocks().iter().all(|k| k.roof), "each along a roof's edge");
    assert_eq!(shut, vec![false, false, true, false]);
    assert!(h.state().sketch.as_ref().is_some_and(|sk| sk.lines.len() == 4), "a padlock's click draws nothing");
    press(&mut h, "Finish Edit Mode");
    let made = soffits(&h);
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    assert_eq!(made[0].locks.iter().map(|k| (k.line, k.edge.is_some())).collect::<Vec<_>>(), vec![(2, true)], "{:?}", made[0].locks);
}

/// One eave's soffit takes no trims and no typed height: the eave, the edges at its ends and the wall, and the wall's line runs
/// on to both edges, which are cut there; the Options Bar has the height from the first pick, the board under the eave.
#[test]
fn one_eaves_soffit_closes_itself_and_starts_under_the_eave() {
    for order in [[0, 1, 2, 3], [3, 0, 1, 2], [1, 3, 2, 0]] {
        let mut h = app(HOUSE);
        soffit_tool(&mut h);
        for k in order {
            press(&mut h, if k == 3 { "Pick Walls" } else { "Pick Roof Edges" });
            click(&mut h, [P2(4000.0, -600.0), P2(8600.0, 3000.0), P2(-600.0, 3000.0), P2(4000.0, -20.0)][k]);
        }
        assert_eq!(h.state().soffit_offset, "2981", "the board's thickness under the eave, shown");
        press(&mut h, "Finish Edit Mode");
        let made = soffits(&h);
        assert_eq!(made.len(), 1, "{order:?}: {}", h.state().status.text);
        assert_eq!(made[0].offset, 2981.0);
        let north = made[0].boundary.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
        assert!(north < 1.0 && made[0].boundary.len() == 4, "the strip in front of the wall: {:?}", made[0].boundary);
        assert_eq!(made[0].locks.len(), 4, "every line still locked: {:?}", made[0].locks);
    }
}

/// A height typed before or after picking is kept; the next soffit starts at its own eave again.
#[test]
fn a_soffits_typed_height_is_kept_and_only_for_its_own_sketch() {
    let mut h = app(HOUSE);
    soffit_tool(&mut h);
    press(&mut h, "Pick Roof Edges");
    click(&mut h, P2(4000.0, -600.0));
    type_into(&mut h, "Height Offset From Level:", "2750");
    click(&mut h, P2(8600.0, 3000.0));
    assert_eq!(h.state().soffit_offset, "2750");
    click(&mut h, P2(4000.0, 6600.0));
    click(&mut h, P2(-600.0, 3000.0));
    press(&mut h, "Finish Edit Mode");
    assert_eq!(soffits(&h).iter().map(|so| so.offset).collect::<Vec<_>>(), [2750.0], "{}", h.state().status.text);
    soffit_tool(&mut h);
    press(&mut h, "Pick Roof Edges");
    click(&mut h, P2(4000.0, -600.0));
    assert_eq!(h.state().soffit_offset, "2981");
}

/// The height an eave gave is not the next soffit's: a sketch begun after it starts at the level again.
#[test]
fn a_new_soffit_does_not_keep_the_last_ones_eave_height() {
    let mut h = app(HOUSE);
    soffit_tool(&mut h);
    press(&mut h, "Pick Roof Edges");
    click(&mut h, P2(4000.0, -600.0));
    assert_eq!(h.state().soffit_offset, "2981");
    h.state_mut().cancel_sketch();
    h.run();
    soffit_tool(&mut h);
    assert_eq!(h.state().soffit_offset, "0");
    press(&mut h, "Pick Walls");
    for p in [P2(4000.0, -20.0), P2(8020.0, 3000.0), P2(4000.0, 6020.0), P2(-20.0, 3000.0)] {
        click(&mut h, p);
    }
    press(&mut h, "Finish Edit Mode");
    assert_eq!(soffits(&h).iter().map(|so| so.offset).collect::<Vec<_>>(), [0.0], "{}", h.state().status.text);
}

/// Eaves at two heights: the first picked has the soffit's height, and picking the other says so.
#[test]
fn an_eave_at_another_height_says_the_first_one_has_the_soffit() {
    let mut h = app(r#"roof {"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "slope": 30, "level": "Level 1", "offset": 3000}
roof {"boundary": [[6000, 0], [10000, 0], [10000, 4000], [6000, 4000]], "slope": 30, "level": "Level 1", "offset": 2500}"#);
    soffit_tool(&mut h);
    press(&mut h, "Pick Roof Edges");
    click(&mut h, P2(2000.0, 0.0));
    assert_eq!(h.state().status.text, "");
    click(&mut h, P2(8000.0, 0.0));
    let said = h.state().status.clone();
    assert!(!said.error && said.text.contains("2500") && said.text.contains("3000"), "{said:?}");
    assert_eq!(h.state().soffit_offset, "2981");
}

/// The height an eave gives follows the type picked after it and the slope drawn: the board's top stays at the eave.
#[test]
fn a_soffits_eave_height_follows_its_type_and_its_slope() {
    let mut h = app(&format!("{HOUSE}\ntype {{\"category\": \"soffit\", \"name\": \"Thick\", \"thickness\": 100}}"));
    soffit_tool(&mut h);
    press(&mut h, "Pick Roof Edges");
    for p in [P2(4000.0, -600.0), P2(8600.0, 3000.0), P2(-600.0, 3000.0)] {
        click(&mut h, p);
    }
    press(&mut h, "Pick Walls");
    click(&mut h, P2(4000.0, -20.0));
    h.state_mut().types.insert("soffit", "Thick".into());
    h.run();
    assert_eq!(h.state().soffit_offset, "2900");
    h.state_mut().floor_slope = "30".into();
    if let Some(sk) = h.state_mut().sketch.as_mut() {
        sk.arrow = Some([P2(4000.0, -600.0), P2(4000.0, 0.0)]);
    }
    h.run();
    assert_eq!(h.state().soffit_offset, "2885");
    press(&mut h, "Finish Edit Mode");
    let made = soffits(&h);
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    assert!((made[0].offset - (3000.0 - 100.0 / 30f64.to_radians().cos())).abs() < 1e-6, "{}", made[0].offset);
}

/// Started in the 3D view, the tool says in the box over the view where it sketches; choosing another tool takes it away.
#[test]
fn roof_soffit_in_the_3d_view_says_to_open_a_plan() {
    let mut h = app(HOUSE);
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    soffit_tool(&mut h);
    assert!(h.state().status.text.contains("floor plan") && h.state().status.error, "{:?}", h.state().status);
    h.get_by_label("Dismiss");
    assert_eq!(h.state().tool, Tool::Modify, "nothing started, so Properties doesn't speak of a new soffit");
    h.state_mut().set_tool(Tool::Modify);
    h.run();
    assert_eq!(h.state().status.text, "");
}

/// With a roof to go round, the tool starts on Pick Roof Edges, and the status bar says so; with none, on Line.
#[test]
fn roof_soffit_starts_on_pick_roof_edges_where_there_is_a_roof() {
    let mut h = app(HOUSE);
    soffit_tool(&mut h);
    assert_eq!(h.state().tool, Tool::SketchPickRoof);
    assert!(h.state().prompt().starts_with("Pick Roof Edges"), "{}", h.state().prompt());
    press(&mut h, "Slope Arrow");
    assert!(h.state().prompt().contains("tail"), "{}", h.state().prompt());
    let mut h = app(r#"wall {"points": [[0, 0], [8000, 0]], "height": 3000}"#);
    soffit_tool(&mut h);
    assert!(matches!(h.state().tool, Tool::SketchLine(_)), "{:?}", h.state().tool);
}

/// The Type Selector's card has the soffit's own icon, the Roof drop-down's.
#[test]
fn the_soffits_type_card_has_the_tools_icon() {
    assert_eq!(crate::properties::icon("soffit"), crate::icons::Icon::Soffit);
}

/// A soffit over the plan's cut isn't drawn there: Finish says where to look. One in the plan's range says nothing.
#[test]
fn finish_says_where_a_soffit_the_plan_does_not_show_is() {
    for (height, seen) in [(None, false), (Some("500"), true)] {
        let mut h = app(HOUSE);
        soffit_tool(&mut h);
        if let Some(z) = height {
            type_into(&mut h, "Height Offset From Level:", z);
        }
        for p in [P2(4000.0, -600.0), P2(8600.0, 3000.0), P2(4000.0, 6600.0), P2(-600.0, 3000.0)] {
            click(&mut h, p);
        }
        press(&mut h, "Finish Edit Mode");
        assert_eq!(soffits(&h).len(), 1, "{}", h.state().status.text);
        let said = &h.state().status;
        assert!(!said.error && said.text.contains("3D view") != seen, "{height:?}: {}", said.text);
    }
}

/// What Finish found wrong goes away with the Undo that takes back the line it was about.
#[test]
fn undo_in_a_sketch_takes_the_error_away() {
    let mut h = app(HOUSE);
    soffit_tool(&mut h);
    press(&mut h, "Pick Roof Edges");
    click(&mut h, P2(4000.0, -600.0));
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().status.error, "one line closes nothing");
    h.state_mut().unsketch();
    h.run();
    assert_eq!(h.state().status.text, "");
}

/// A value Properties refused leaves no error behind an Undo, from the keyboard or the button.
#[test]
fn undo_takes_away_what_properties_refused() {
    for keys in [true, false] {
        let mut h = app(HOUSE);
        let made = h.state_mut().run("soffit", json!({"boundary": [[0, -600], [8000, -600], [8000, 0], [0, 0]], "offset": 2800}));
        h.state_mut().selection = made.iter().filter_map(|v| v["id"].as_u64()).collect();
        h.run();
        type_into(&mut h, "Slope", "7' 3\"");
        key(&mut h, Key::Enter);
        assert!(h.state().status.error, "refused");
        if keys {
            h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
            h.run();
        } else {
            press(&mut h, "Undo");
        }
        assert_eq!(h.state().status.text, "", "keys {keys}");
    }
}

/// Screenshots of Roof: Soffit's sketch for a look (not a check), in Rev and BIMCraft, light and dark and Dark UI with a Light
/// Canvas: `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui soffit_shots -- --ignored`.
#[test]
#[ignore]
fn soffit_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let looks = [
        ("rev-light", Profile::Rev, false, false),
        ("rev-dark", Profile::Rev, true, false),
        ("bimcraft-dark", Profile::BimCraft, true, false),
        ("bimcraft-dark-light-canvas", Profile::BimCraft, true, true),
        ("bimcraft-light", Profile::BimCraft, false, false),
    ];
    for (name, profile, dark, light_canvas) in looks {
        let mut h = super::software::drawn(HOUSE, profile, dark, light_canvas);
        for _ in 0..4 {
            h.run();
        }
        soffit_tool(&mut h);
        // The Tools palette may list Pick Roof Edges under its fold: the tool as its button sets it.
        h.state_mut().tool = Tool::SketchPickRoof;
        h.run();
        for p in [P2(4000.0, -600.0), P2(8600.0, 3000.0)] {
            click(&mut h, p);
        }
        hover_plan(&mut h, P2(4000.0, 6590.0));
        let shot = h.render().unwrap();
        let _ = shot.save(std::path::Path::new(&folder).join(format!("soffit-sketch-{name}.png")));
        for p in [P2(4000.0, 6600.0), P2(-600.0, 3000.0)] {
            click(&mut h, p);
        }
        // Two lines selected: the south one picked, its padlock shut; the east one opened, as a drawn line comes in. Each
        // with the roof edge it lies along dashed.
        h.state_mut().tool = Tool::Modify;
        if let Some(sk) = h.state_mut().sketch.as_mut() {
            if let Some(g) = sk.lines.get(1).map(|l| l.guid) {
                sk.locked.remove(&g);
            }
            sk.picked = [0, 1].into();
        }
        hover_plan(&mut h, P2(4000.0, 2000.0));
        let shot = h.render().unwrap();
        let _ = shot.save(std::path::Path::new(&folder).join(format!("soffit-padlock-{name}.png")));
        if let Some(sk) = h.state_mut().sketch.as_mut() {
            if let Some(g) = sk.lines.get(1).map(|l| l.guid) {
                sk.locked.insert(g);
            }
            sk.picked.clear();
        }
        h.state_mut().tool = Tool::SketchPick;
        h.run();
        for p in [P2(4000.0, -20.0), P2(8020.0, 3000.0), P2(4000.0, 6020.0), P2(-20.0, 3000.0)] {
            click(&mut h, p);
        }
        // Pick Walls: the line just picked on the west wall's outer face, its padlock shut, the face dashed; Lock on the
        // Options Bar.
        hover_plan(&mut h, P2(-1500.0, 1500.0));
        let shot = h.render().unwrap();
        let _ = shot.save(std::path::Path::new(&folder).join(format!("soffit-pickwalls-{name}.png")));
        type_into(&mut h, "Height Offset From Level:", "2800");
        // A slope arrow drawn across the west eave: Boundary Line / Slope Arrow at the head of Draw.
        h.state_mut().tool = Tool::SlopeArrow(None);
        h.run();
        click(&mut h, P2(-600.0, 2000.0));
        click(&mut h, P2(-100.0, 2000.0));
        h.state_mut().tool = Tool::SlopeArrow(None);
        hover_plan(&mut h, P2(-1500.0, 1000.0));
        let shot = h.render().unwrap();
        let _ = shot.save(std::path::Path::new(&folder).join(format!("soffit-arrow-{name}.png")));
        // The 3D shot is of a level soffit.
        if let Some(sk) = h.state_mut().sketch.as_mut() {
            sk.arrow = None;
        }
        h.state_mut().tool = Tool::SketchLine(Vec::new());
        h.run();
        h.state_mut().finish_sketch();
        h.run();
        press(&mut h, "Default 3D View");
        for _ in 0..4 {
            h.run();
        }
        if let Some(cam) = h.state().orbit.camera {
            h.state_mut().orbit.camera = Some(bimcraft_core::view3d::Camera { elevation: -12.0, ..cam });
        }
        h.run();
        let shot = h.render().unwrap();
        let _ = shot.save(std::path::Path::new(&folder).join(format!("soffit-3d-{name}.png")));
    }
}

/// Screenshots of one eave's soffit, in feet and inches: the four picks closing the strip with the eave's height in the Options
/// Bar, the soffit made in 3D, and the box the tool answers with there. `soffit_shots` says how.
#[test]
#[ignore]
fn one_eave_soffit_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    for (name, profile, dark) in [("rev-light", Profile::Rev, false), ("bimcraft-dark", Profile::BimCraft, true)] {
        let mut h = super::software::drawn(HOUSE, profile, dark, false);
        h.state_mut().run("units", json!({"length": "ft-in"}));
        h.run();
        let save = |h: &mut Harness<BimApp>, what: &str| {
            let _ = h.render().unwrap().save(std::path::Path::new(&folder).join(format!("one-eave-{what}-{name}.png")));
        };
        soffit_tool(&mut h);
        h.state_mut().tool = Tool::SketchPickRoof;
        h.run();
        for p in [P2(4000.0, -600.0), P2(8600.0, 3000.0), P2(-600.0, 3000.0)] {
            click(&mut h, p);
        }
        h.state_mut().tool = Tool::SketchPick;
        h.run();
        click(&mut h, P2(4000.0, -20.0));
        hover_plan(&mut h, P2(4000.0, 2000.0));
        save(&mut h, "plan");
        h.state_mut().finish_sketch();
        h.run();
        press(&mut h, "Default 3D View");
        for _ in 0..4 {
            h.run();
        }
        if let Some(cam) = h.state().orbit.camera {
            h.state_mut().orbit.camera = Some(bimcraft_core::view3d::Camera { elevation: -12.0, ..cam });
        }
        h.run();
        save(&mut h, "3d");
        soffit_tool(&mut h);
        save(&mut h, "refused");
    }
}
