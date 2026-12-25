//! The project's Detail Line and sketched regions in the Family Editor (`editor/line_tool.rs`, `editor/sketch.rs`): Line
//! (an annotation family's) and Symbolic Line (a component's) draw the Draw panel's shapes into the family's symbols, each
//! made as its points are clicked, in the Line Style chosen; Filled Region and Masking Region sketch closed loops that Finish
//! makes one region.
use super::family_drag_copy::copy_drag;
use super::family_drag_move::drag;
use super::family_views::{click_family, editor, view};
use super::*;
use bimcraft_core::family::views::{Side, Which};
use bimcraft_core::family::{Category, Expr, Symbol};
use egui_kittest::kittest::NodeT;

fn family(category: Category) -> Harness<'static, BimApp> {
    let mut h = app("line_style {\"name\": \"Blue Lines\", \"pen\": 2, \"color\": [0, 0, 255]}");
    h.set_size(vec2(1600., 1000.));
    h.state_mut().new_family(category);
    h.run();
    h
}

fn shape(h: &mut Harness<BimApp>, label: &str) {
    h.get_all_by_label(label).find(|n| n.accesskit_node().role() == Role::Button).expect("the shape's button").click();
    h.run();
}

fn symbols(h: &Harness<BimApp>) -> Vec<Symbol> {
    editor(h).draft_family().unwrap().symbols
}

fn num(e: &Expr) -> f64 {
    match e {
        Expr::Number(x) => *x,
        _ => f64::NAN,
    }
}

/// Line on a 2D family's Create tab; Symbolic Line on a component's Annotate tab.
fn line_tool(h: &mut Harness<BimApp>, label: &str) {
    press(h, if label == "Line" { "Create" } else { "Annotate" });
    h.get_all_by_label(label).find(|n| n.accesskit_node().role() == Role::Button).expect("the tool's button").click();
    h.run();
}

#[test]
fn an_annotation_familys_line_draws_the_draw_panels_shapes_in_the_style_chosen() {
    let mut h = family(Category::Annotation);
    line_tool(&mut h, "Line");
    assert!(editor(&h).drawing_lines());
    assert!(h.query_all_by_label("Modify | Place Lines").count() > 0, "its contextual tab");
    assert!(h.query_by_label("Arc").is_none(), "no Arc button of its own: the Draw panel's arcs");
    assert!(h.query_by_label("Annotate").is_none(), "a 2D family has no Annotate tab: its tools are on Create");
    // Line Style, from the project's.
    h.get_by_label("Line Style").click();
    h.run();
    h.get_all_by_label("Blue Lines").last().unwrap().click();
    h.run();
    // Lines chain: two clicks a line, the third another from where it ended; Enter ends the chain.
    click_family(&mut h, [0.0, 0.0, 0.0]);
    click_family(&mut h, [40.0, 0.0, 0.0]);
    click_family(&mut h, [40.0, 30.0, 0.0]);
    key(&mut h, egui::Key::Enter);
    let made = symbols(&h);
    assert_eq!(made.len(), 2, "a line for each two points");
    assert!(made.iter().all(|y| y.style.as_deref() == Some("Blue Lines")), "in the style chosen");
    assert_eq!(made[1].line.first().map(|p| [num(&p[0]), num(&p[1])]), Some([40.0, 0.0]), "chained");
    // A rectangle is four lines.
    shape(&mut h, "Rectangle");
    click_family(&mut h, [60.0, 0.0, 0.0]);
    click_family(&mut h, [100.0, 20.0, 0.0]);
    assert_eq!(symbols(&h).len(), 6);
    // A circle, with Radius on the Options Bar: one click, an arc all the way round.
    shape(&mut h, "Circle");
    h.get_by_role_and_label(Role::CheckBox, "Radius").click();
    h.run();
    click_family(&mut h, [20.0, 50.0, 0.0]);
    let all = symbols(&h);
    let c = all.last().and_then(|y| y.arc.clone()).expect("an arc");
    assert_eq!((num(&c.centre[0]), num(&c.centre[1]), num(&c.radius), num(&c.to) - num(&c.from)), (20.0, 50.0, 50.0, 360.0));
    // Start-End-Radius Arc: start, end, then a point it passes through.
    shape(&mut h, "Start-End-Radius Arc");
    click_family(&mut h, [100.0, 50.0, 0.0]);
    click_family(&mut h, [140.0, 50.0, 0.0]);
    click_family(&mut h, [120.0, 70.0, 0.0]);
    let a = symbols(&h).last().and_then(|y| y.arc.clone()).expect("an arc");
    assert!((num(&a.radius) - 20.0).abs() < 0.5, "a half circle: {}", num(&a.radius));
    // Escape ends the chain, then puts the tool down.
    key(&mut h, egui::Key::Escape);
    key(&mut h, egui::Key::Escape);
    assert!(!editor(&h).drawing_lines());
}

#[test]
fn a_component_familys_symbolic_line_draws_in_its_plan() {
    let mut h = family(Category::Generic);
    line_tool(&mut h, "Symbolic Line");
    assert!(editor(&h).drawing_lines());
    assert_eq!(editor(&h).views.shown, Some(Which::Plan), "drawn in the plan");
    assert!(h.query_all_by_label("Modify | Place Symbolic Lines").count() > 0);
    click_family(&mut h, [0.0, 0.0, 0.0]);
    click_family(&mut h, [600.0, 0.0, 0.0]);
    let made = symbols(&h);
    assert_eq!(made.len(), 1);
    let ends: Vec<[f64; 2]> = made[0].line.iter().map(|p| [num(&p[0]), num(&p[1])]).collect();
    assert_eq!(ends.len(), 2);
    assert!((ends[1][0] - ends[0][0] - 600.0).abs() < 15.0, "{ends:?}");
}

/// Symbolic Line in an elevation: drawn there on its work plane, a line and an arc where they were clicked, from the front and
/// from the back, where the plane's x runs the other way.
#[test]
fn a_component_familys_symbolic_line_draws_in_its_elevations() {
    use bimcraft_core::family::{CENTER_FRONT_BACK, PlaneRef};
    for side in [Side::Front, Side::Back] {
        let mut h = family(Category::Generic);
        view(&mut h, Some(Which::Elevation(side)));
        line_tool(&mut h, "Symbolic Line");
        assert_eq!(editor(&h).views.shown, Some(Which::Elevation(side)), "the elevation stays");
        // A casement's opening lines, at one go, clear of the planes' traces.
        for p in [[-300.0, 0.0, 200.0], [300.0, 0.0, 700.0], [-300.0, 0.0, 1200.0]] {
            click_family(&mut h, p);
        }
        key(&mut h, egui::Key::Escape);
        // An arc through (450, 850) from (300, 700) to (300, 1000).
        shape(&mut h, "Start-End-Radius Arc");
        for p in [[300.0, 0.0, 700.0], [300.0, 0.0, 1000.0], [450.0, 0.0, 850.0]] {
            click_family(&mut h, p);
        }
        let made = symbols(&h);
        assert!(made.iter().all(|y| y.host == PlaneRef::Plane(CENTER_FRONT_BACK)), "{side:?}: {made:?}");
        assert_eq!(made.len(), 3, "{side:?}");
        // Where they stand in the family, whichever side they were drawn from.
        let f = editor(&h).draft_family().unwrap();
        let lines = f.own_facing_lines(&editor(&h).values(), &|_| false);
        let near = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 15.0);
        assert!(
            near(lines[0].1.ends[0], [-300.0, 0.0, 200.0]) && near(lines[0].1.ends[1], [300.0, 0.0, 700.0]),
            "{side:?}: {:?}",
            lines[0]
        );
        let arc: Vec<[f64; 3]> = lines.iter().filter(|(i, _)| *i == 2).flat_map(|(_, l)| l.ends).collect();
        assert!(arc.iter().any(|p| near(*p, [450.0, 0.0, 850.0])), "{side:?}: bulging where it was clicked: {arc:?}");
        assert!(arc.iter().all(|p| p[0] > 285.0), "{side:?}: and nowhere else: {arc:?}");
    }
}

/// Symbolic Line from the left and from the right, on the plane whose x is the family's y; and where the work plane is seen edge
/// on, on the centre plane the view looks at.
#[test]
fn symbolic_line_draws_from_both_ends_and_where_the_work_plane_is_edge_on() {
    use bimcraft_core::family::{CENTER_FRONT_BACK, CENTER_LEFT_RIGHT, PlaneRef};
    for (side, edge_on) in [(Side::Left, false), (Side::Right, false), (Side::Left, true)] {
        let mut h = family(Category::Generic);
        view(&mut h, Some(Which::Elevation(side)));
        if edge_on {
            let ed = h.state_mut().active_family_mut().unwrap();
            ed.views.set_work_plane(PlaneRef::Plane(CENTER_FRONT_BACK));
        }
        line_tool(&mut h, "Symbolic Line");
        click_family(&mut h, [0.0, -300.0, 200.0]);
        click_family(&mut h, [0.0, 250.0, 900.0]);
        let f = editor(&h).draft_family().unwrap();
        assert_eq!(f.symbols.len(), 1, "{side:?}: {}", h.state().status.text);
        assert_eq!(f.symbols[0].host, PlaneRef::Plane(CENTER_LEFT_RIGHT));
        let ends = f.own_facing_lines(&editor(&h).values(), &|_| false)[0].1.ends;
        let near = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 15.0);
        assert!(near(ends[0], [0.0, -300.0, 200.0]) && near(ends[1], [0.0, 250.0, 900.0]), "{side:?}: {ends:?}");
    }
}

/// Model Line in an elevation: lines on its work plane, a rectangle's four, picked, dragged, copied and deleted there.
#[test]
fn model_line_draws_on_the_work_plane_and_its_lines_are_picked_dragged_copied_and_deleted() {
    use crate::editor::select_box::Picked;
    use bimcraft_core::family::{CENTER_FRONT_BACK, PlaneRef};
    let mut h = family(Category::Generic);
    view(&mut h, Some(Which::Elevation(Side::Back)));
    // Wide enough for the Model panel whole: narrower, its last tools are in its list.
    h.set_size(vec2(2200., 1000.));
    press(&mut h, "Create");
    h.get_all_by_label("Model Line").find(|n| n.accesskit_node().role() == Role::Button).expect("the tool's button").click();
    h.run();
    assert!(editor(&h).drawing_model_lines());
    assert!(h.query_all_by_label("Modify | Place Model Lines").count() > 0);
    assert_eq!(editor(&h).views.shown, Some(Which::Elevation(Side::Back)), "the elevation stays");
    shape(&mut h, "Rectangle");
    click_family(&mut h, [-300.0, 0.0, 200.0]);
    click_family(&mut h, [300.0, 0.0, 900.0]);
    key(&mut h, egui::Key::Escape);
    key(&mut h, egui::Key::Escape);
    assert!(!editor(&h).drawing_lines());
    let lines = |h: &Harness<BimApp>| editor(h).draft_family().unwrap().model_lines;
    let made = lines(&h);
    assert_eq!(made.len(), 4);
    assert!(symbols(&h).is_empty(), "no symbols");
    assert!(made.iter().all(|l| l.host == PlaneRef::Plane(CENTER_FRONT_BACK) && l.start[1].abs() < 1e-9 && l.end[1].abs() < 1e-9));
    let near = |a: f64, b: f64| (a - b).abs() < 15.0;
    let top = made.iter().find(|l| near(l.start[2], 900.0) && near(l.end[2], 900.0)).expect("its top").guid;
    // The top picked away from the planes' traces, and dragged up: the rest stay.
    let on_top = [150.0, 0.0, 900.0];
    click_family(&mut h, [-1000.0, 0.0, 1500.0]);
    click_family(&mut h, on_top);
    assert_eq!(editor(&h).selection.items().to_vec(), [Picked::ModelLine(top)], "{}", h.state().status.text);
    drag(&mut h, on_top, [0.0, 0.0, 200.0], Modifiers::NONE);
    let after = lines(&h);
    let moved = after.iter().find(|l| l.guid == top).unwrap();
    assert!(near(moved.start[2], 1100.0) && near(moved.end[2], 1100.0), "{moved:?}");
    assert_eq!(after.iter().filter(|l| made.contains(l)).count(), 3, "the rest where they were");
    // Ctrl and a drag leaves it and moves a copy.
    copy_drag(&mut h, [150.0, 0.0, 1100.0], [0.0, 0.0, 200.0]);
    assert_eq!(lines(&h).len(), 5);
    assert!(editor(&h).selected_model_line().is_some_and(|g| g != top), "the copy is selected");
    key(&mut h, egui::Key::Delete);
    assert_eq!(lines(&h).len(), 4);
    assert!(lines(&h).iter().any(|l| l.guid == top));
    // In a plan it draws on Ref. Level.
    view(&mut h, Some(Which::Plan));
    h.state_mut().active_family_mut().unwrap().start_model_line_tool();
    h.run();
    shape(&mut h, "Line");
    click_family(&mut h, [100.0, 300.0, 0.0]);
    click_family(&mut h, [500.0, 300.0, 0.0]);
    let last = lines(&h).pop().unwrap();
    assert!(last.host.is_ref_level() && last.start[2].abs() < 1e-9 && near(last.end[0], 500.0) && near(last.end[1], 300.0), "{last:?}");
}

#[test]
fn an_annotation_familys_filled_and_masking_regions_are_sketched() {
    let mut h = family(Category::Annotation);
    press(&mut h, "Create");
    press(&mut h, "Masking Region");
    assert!(editor(&h).sketching(), "sketch mode");
    assert_eq!(editor(&h).sketch.as_ref().unwrap().region_type, "Masking");
    shape(&mut h, "Rectangle");
    click_family(&mut h, [0.0, 0.0, 0.0]);
    click_family(&mut h, [50.0, 30.0, 0.0]);
    h.get_by_role_and_label(Role::Button, "Finish Edit Mode").click();
    h.run();
    assert!(!editor(&h).sketching(), "{}", h.state().status.text);
    let made = symbols(&h);
    let fill = made[0].fill.as_ref().expect("a region");
    assert_eq!(fill.type_name.as_deref(), Some("Masking"));
    assert_eq!(fill.sketch.len(), 4, "the rectangle's four lines");
    // Filled Region: its type picked in Properties while it is sketched.
    press(&mut h, "Create");
    press(&mut h, "Filled Region");
    assert_eq!(editor(&h).sketch.as_ref().unwrap().region_type, "");
    shape(&mut h, "Rectangle");
    click_family(&mut h, [100.0, 0.0, 0.0]);
    click_family(&mut h, [150.0, 30.0, 0.0]);
    h.get_by_role_and_label(Role::Button, "Finish Edit Mode").click();
    h.run();
    let made = symbols(&h);
    assert_eq!(made.len(), 2);
    assert_eq!(made[1].fill.as_ref().unwrap().type_name, None, "the default type");
    let filled = made[1].guid;
    let outline: Vec<_> = made[1].fill.as_ref().unwrap().sketch.iter().map(|l| l.guid).collect();
    assert!(outline.iter().all(|g| !g.is_nil()), "each line has a GUID");
    press(&mut h, "Edit Boundary");
    let s = editor(&h).sketch.as_ref().expect("the existing region in sketch mode");
    assert_eq!(s.sketch.lines.len(), 4, "the original boundary is editable");
    shape(&mut h, "Rectangle");
    click_family(&mut h, [110.0, 8.0, 0.0]);
    click_family(&mut h, [130.0, 22.0, 0.0]);
    press(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching(), "{}", h.state().status.text);
    let made = symbols(&h);
    assert_eq!(made.len(), 2);
    assert_eq!(made[1].guid, filled);
    assert_eq!(made[1].fill.as_ref().unwrap().sketch.len(), 8, "the edit adds a hole to the same filled region");
    // Its first four lines kept their GUIDs, as a drafting region's do when its boundary is edited.
    let after: Vec<_> = made[1].fill.as_ref().unwrap().sketch.iter().map(|l| l.guid).collect();
    assert!(outline.iter().all(|g| after.contains(g)), "{outline:?} in {after:?}");
}

#[test]
fn a_component_region_uses_the_type_edited_during_placement() {
    let mut h = family(Category::Generic);
    press(&mut h, "Annotate");
    press(&mut h, "Filled Region");
    press(&mut h, "Edit Type");
    assert!(h.query_by_label("Type Properties").is_some());
    press(&mut h, "Duplicate…");
    type_into(&mut h, "New type", "Family hatch");
    press_near(&mut h, "Create", "New type");
    choose(&mut h, "Foreground Pattern", "Diagonal Up");
    choose(&mut h, "Background Pattern", "Solid fill");
    press(&mut h, "OK");
    assert_eq!(editor(&h).sketch.as_ref().unwrap().region_type, "Family hatch");
    let ty = &editor(&h).styles.region_types["Family hatch"];
    assert_eq!(ty.foreground.as_deref(), Some("Diagonal Up"));
    assert_eq!(ty.background.as_deref(), Some("Solid fill"));
    assert!(!h.state().session.model.region_types.contains_key("Family hatch"));
    shape(&mut h, "Rectangle");
    click_family(&mut h, [400.0, 400.0, 0.0]);
    click_family(&mut h, [950.0, 700.0, 0.0]);
    press(&mut h, "Finish Edit Mode");
    assert_eq!(symbols(&h)[0].fill.as_ref().unwrap().type_name.as_deref(), Some("Family hatch"));
    press(&mut h, "Edit Type");
    assert!(h.query_by_label("Type Properties").is_some());
}

#[test]
fn a_line_along_a_guide_ends_where_clicked_with_snap_to_coordinates_off() {
    let mut h = family(Category::Annotation);
    line_tool(&mut h, "Line");
    // Level from its start, on the horizontal guide: its end where the pointer is, not on a hidden 10 mm grid.
    click_family(&mut h, [0.0, 60.0, 0.0]);
    click_family(&mut h, [37.0, 60.0, 0.0]);
    let made = symbols(&h);
    let end = made[0].line.last().map(|p| num(&p[0])).unwrap();
    assert!((end - 37.0).abs() < 0.5, "{end}");
}

/// An elevation's lines are in its picture, and it stays under the tool: what was drawn is there while more is.
#[test]
fn what_an_elevation_draws_stays_in_sight_while_the_line_tool_draws_more() {
    let mut h = family(Category::Generic);
    view(&mut h, Some(Which::Elevation(Side::Front)));
    line_tool(&mut h, "Symbolic Line");
    shape(&mut h, "Rectangle");
    click_family(&mut h, [-300.0, 0.0, 200.0]);
    click_family(&mut h, [300.0, 0.0, 900.0]);
    h.hover_at(egui::pos2(5.0, 5.0));
    h.run();
    assert!(editor(&h).drawing_lines(), "the tool still draws");
    let Ok(shown) = h.render() else { return };
    // Its right side, away from the clicks.
    let at = editor(&h).views.screen_of([300.0, 0.0, 550.0]).unwrap();
    let dark = (-3..=3).any(|dx| {
        let p = shown.get_pixel((at.x.round() as i32 + dx) as u32, at.y.round() as u32);
        p.0[..3].iter().all(|c| *c < 128)
    });
    assert!(dark, "the rectangle's side");
}

/// A chain drawn past the family's edge in an elevation: the view holds under the pointer, and each line starts where the last
/// one ended, though the family grows and with it where the elevation measures from.
#[test]
fn a_chain_past_the_familys_edge_joins_and_the_elevation_holds_still() {
    for (side, out) in [(Side::Front, -1.0), (Side::Back, 1.0)] {
        for model in [false, true] {
            let mut h = family(Category::Generic);
            view(&mut h, Some(Which::Elevation(side)));
            let ed = h.state_mut().active_family_mut().unwrap();
            if model {
                ed.start_model_line_tool()
            } else {
                ed.start_line_tool()
            }
            h.run();
            shape(&mut h, "Line");
            click_family(&mut h, [out * 300.0, 0.0, 200.0]);
            let edge = [out * 1700.0, 0.0, 600.0];
            let at = editor(&h).views.screen_of(edge).unwrap();
            click_family(&mut h, edge);
            h.run();
            let now = editor(&h).views.screen_of(edge).unwrap();
            assert!(at.distance(now) < 1.0, "{side:?} {model}: held under the pointer, {at:?} {now:?}");
            click_family(&mut h, [out * 1700.0, 0.0, 1100.0]);
            click_family(&mut h, [out * 900.0, 0.0, 1300.0]);
            let f = editor(&h).draft_family().unwrap();
            let lines: Vec<[[f64; 3]; 2]> = if model {
                f.model_lines.iter().map(|l| [l.start, l.end]).collect()
            } else {
                f.own_facing_lines(&editor(&h).values(), &|_| false).iter().map(|(_, l)| l.ends).collect()
            };
            assert_eq!(lines.len(), 3, "{side:?} {model}");
            for w in lines.windows(2) {
                assert!(w[0][1].iter().zip(w[1][0]).all(|(a, b)| (a - b).abs() < 0.01), "{side:?} {model}: {w:?}");
            }
            assert!((lines[0][1][0] - edge[0]).abs() < 15.0, "{side:?} {model}: {:?}", lines[0]);
        }
    }
}

/// Another tool picked while lines are drawn puts the line tool down, and the line tool puts a Modify tool down.
#[test]
fn the_line_tool_and_the_other_tools_put_each_other_down() {
    let mut h = family(Category::Generic);
    view(&mut h, Some(Which::Elevation(Side::Front)));
    line_tool(&mut h, "Symbolic Line");
    let ed = h.state_mut().active_family_mut().unwrap();
    ed.align_tool();
    assert!(!ed.drawing_lines(), "Align");
    ed.start_model_line_tool();
    assert!(ed.views.aligning.is_none());
    ed.measure_tool();
    assert!(!ed.drawing_lines() && ed.measuring(), "Measure");
    ed.start_line_tool();
    assert!(ed.drawing_lines() && !ed.measuring());
    ed.select_only(crate::editor::select_box::Picked::Form(0));
    ed.modify_tool_on(crate::editor::modify::Tool::Move { copy: false, from: None }).unwrap();
    assert!(!ed.drawing_lines() && ed.views.modify.is_some(), "Move");
    ed.start_line_tool();
    assert!(ed.drawing_lines() && ed.views.modify.is_none());
}
