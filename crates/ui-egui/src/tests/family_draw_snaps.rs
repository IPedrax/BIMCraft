//! Point placement and preview for the Family Editor's Reference Plane and Reference Line tools.
use super::family_drag_move::{ed, plan};
use super::family_views::{click_family, editor};
use super::*;

/// A click at (x, y) of the plan's work plane (Ref. Level), then the frame after it.
fn click(h: &mut Harness<BimApp>, x: f64, y: f64) {
    click_family(h, [x, y, 0.0]);
    h.run();
}

/// Within 0.01 mm: a point snapped lands exactly, one as clicked where the pixel under it is.
fn near(a: [f64; 3], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-2 && (a[1] - b[1]).abs() < 1e-2
}

#[test]
fn reference_plane_points_snap_to_a_plane_and_to_where_two_cross() {
    let mut h = plan();
    let before = editor(&h).planes.len();
    shortcut(&mut h, "RP");
    click(&mut h, 1015.0, 15.0);
    click(&mut h, 1620.0, 700.0);
    assert_eq!(editor(&h).planes.len(), before + 1, "{}", h.state().status.text);
    let p = editor(&h).planes.last().unwrap().clone();
    assert!(near(p.start, [1000.0, 0.0]), "from where Edge crosses Center (Front/Back): {:?}", p.start);
    assert!(near(p.end, [1620.0, 700.0]), "to where it was clicked, nothing near: {:?}", p.end);
    // The second point snaps too: onto Edge.
    let mut h = plan();
    shortcut(&mut h, "RP");
    click(&mut h, 1620.0, 700.0);
    click(&mut h, 1020.0, 400.0);
    let p = editor(&h).planes.last().unwrap().clone();
    assert!(near(p.end, [1000.0, 400.0]), "onto Edge: {:?}", p.end);
}

#[test]
fn reference_line_points_snap_and_a_snap_override_governs_the_next() {
    let mut h = plan();
    ed(&mut h).reference_line_tool();
    h.run();
    let before = editor(&h).lines.len();
    click(&mut h, 1015.0, 15.0);
    click(&mut h, 1620.0, 700.0);
    assert_eq!(editor(&h).lines.len(), before + 1, "{}", h.state().status.text);
    let l = editor(&h).lines.last().unwrap().clone();
    assert!(near(l.start, [1000.0, 0.0]) && near(l.end, [1620.0, 700.0]), "{:?} {:?}", l.start, l.end);
    // The override applies to one point. The following line snaps to Edge.
    let mut h = plan();
    ed(&mut h).reference_line_tool();
    h.run();
    shortcut(&mut h, "SO");
    click(&mut h, 1015.0, 15.0);
    assert_eq!(h.state().snap_once, None, "the first point took it");
    click(&mut h, 1620.0, 420.0);
    click(&mut h, 1620.0, 900.0);
    click(&mut h, 1020.0, 420.0);
    let lines = &editor(&h).lines;
    assert_eq!(lines.len(), before + 2);
    let first = &lines[before];
    assert!(near(first.start, [1015.0, 15.0]), "SO: as clicked: {:?}", first.start);
    let second = lines.last().unwrap();
    assert!(near(second.end, [1000.0, 420.0]), "the next line snaps again: {:?}", second.end);
}

fn reference_line(h: &mut Harness<BimApp>, a: [f64; 2], b: [f64; 2]) {
    ed(h).lines.push(bimcraft_core::family::RefLine {
        guid: bimcraft_core::ids::Guid::new(),
        start: [a[0], a[1], 0.0],
        end: [b[0], b[1], 0.0],
        ..Default::default()
    });
    h.run();
}

#[test]
fn reference_plane_points_snap_to_a_reference_line() {
    let mut h = plan();
    shortcut(&mut h, "RP");
    shortcut(&mut h, "SN");
    click(&mut h, 80.0, 1220.0);
    click(&mut h, -400.0, 1800.0);
    let p = editor(&h).planes.last().unwrap();
    assert!(near(p.start, [80.0, 1200.0]), "{:?}", p.start);
}

#[test]
fn reference_plane_in_an_elevation_snaps_to_an_edge_on_plane() {
    use super::family_views::view;
    use bimcraft_core::family::views::{Side, Which};
    let mut h = plan();
    view(&mut h, Some(Which::Elevation(Side::Front)));
    shortcut(&mut h, "RP");
    click_family(&mut h, [1020.0, 0.0, 500.0]);
    h.run();
    click_family(&mut h, [1300.0, 0.0, 1500.0]);
    h.run();
    let p = editor(&h).planes.last().unwrap();
    assert!(near([p.start[0], p.start[2], 0.0], [1000.0, 500.0]), "{:?}", p.start);
}

#[test]
fn what_a_view_hides_is_no_snap_target() {
    use super::family_drag_move::{EDGE, g, pick};
    use crate::editor::select_box::Picked;
    // Edge hidden for now (HH): the point stays as clicked, 20 mm east of where Edge runs.
    let mut h = plan();
    pick(&mut h, &[Picked::Plane(g(EDGE))]);
    shortcut(&mut h, "HH");
    shortcut(&mut h, "RP");
    click(&mut h, 1020.0, 400.0);
    click(&mut h, 1620.0, 700.0);
    let p = editor(&h).planes.last().unwrap().clone();
    assert!(near(p.start, [1020.0, 400.0]), "Edge hidden, nothing to snap to: {:?}", p.start);
}

#[test]
fn with_shift_a_point_is_squared_then_snapped_along_its_square_line() {
    // The Shift-constrained point lies where the oblique reference line crosses y = 300.
    let mut h = plan();
    reference_line(&mut h, [1200.0, -1000.0], [2200.0, 1000.0]);
    shortcut(&mut h, "RP");
    click(&mut h, 2500.0, 300.0);
    let pos = editor(&h).views.screen_of([1860.0, 310.0, 0.0]).unwrap();
    h.event(egui::Event::ModifiersChanged(Modifiers::SHIFT));
    h.hover_at(pos);
    h.run();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::SHIFT });
    }
    h.run();
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    let p = editor(&h).planes.last().unwrap().clone();
    assert!(near(p.end, [1850.0, 300.0]), "on the line and on the square: {:?}", p.end);
}

#[test]
fn two_clicks_that_snap_to_one_point_keep_the_first_and_allow_retry() {
    let mut h = plan();
    shortcut(&mut h, "RP");
    let before = editor(&h).planes.len();
    // Both near where Edge crosses Center (Front/Back): both onto (1000, 0).
    click(&mut h, 1015.0, 15.0);
    click(&mut h, 1010.0, -10.0);
    assert_eq!(editor(&h).planes.len(), before, "no plane of no length");
    assert!(matches!(editor(&h).views.drawing, Some(Some(q)) if (q.0 - 1000.0).abs() < 1e-6 && q.1.abs() < 1e-6), "the first kept");
    let said = format!("{:?} {}", editor(&h).views.status, h.state().status.text);
    assert!(said.contains("away from the first"), "{said}");
    click(&mut h, 1620.0, 700.0);
    assert_eq!(editor(&h).planes.len(), before + 1);
}

/// Reference Plane's band from its first click to a point snapped onto Edge, its marker there, in the three looks, when
/// `BIMCRAFT_FE21B_DUMP` names a folder.
#[test]
fn draw_snap_marker_in_three_looks() {
    let Ok(dir) = std::env::var("BIMCRAFT_FE21B_DUMP") else { return };
    std::fs::create_dir_all(&dir).unwrap();
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let mut h = app(&super::family_drag_move::family_with(""));
        h.set_size(egui::vec2(1400.0, 900.0));
        h.state_mut().edit_family("Movers");
        h.run();
        super::family_views::view(&mut h, Some(bimcraft_core::family::views::Which::Plan));
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.run();
        shortcut(&mut h, "RP");
        click(&mut h, 1620.0, 700.0);
        let pos = editor(&h).views.screen_of([1020.0, 400.0, 0.0]).unwrap();
        h.hover_at(pos);
        for _ in 0..4 {
            h.run();
        }
        h.render().unwrap().save(std::path::Path::new(&dir).join(format!("fe21b-marker-{name}.png"))).unwrap();
    }
}
