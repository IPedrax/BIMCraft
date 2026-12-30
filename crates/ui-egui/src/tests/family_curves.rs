//! Splines and ellipses in a form's sketch: drawn with the Draw panel's buttons, ended by Enter, a double click, their first
//! point or Finish Edit Mode; an oval's side aligned and locked to a reference plane, which then sizes it; and what a drag of
//! that plane writes.
use super::family_sketch::{boxes, button, click_plane, double_click_at, frame, open, screen, view};
use super::family_views::{click_family, editor};
use super::*;
use bimcraft_core::curves::Curve;
use bimcraft_core::family::sketch::FormCurve;
use bimcraft_core::family::views::{Side, Which};
use bimcraft_core::family::{DimRef, Expr, Spot};

fn curves(h: &Harness<BimApp>) -> Vec<Curve> {
    editor(h).sketch.as_ref().unwrap().sketch.lines.iter().map(|l| l.curve.clone()).collect()
}

fn status(h: &Harness<BimApp>) -> String {
    h.state().status.text.clone()
}

#[test]
fn an_ellipse_is_three_clicks_and_finishes_as_a_solid() {
    let mut h = open();
    view(&mut h, Some(Which::Plan));
    button(&mut h, "Extrusion");
    button(&mut h, "Ellipse");
    for p in [P2(-1300.0, -500.0), P2(-900.0, -500.0), P2(-1300.0, -250.0)] {
        click_plane(&mut h, p);
    }
    assert!(matches!(curves(&h).as_slice(), [Curve::Ellipse { span: None, .. }]), "{:?}", curves(&h));
    button(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching(), "{}", status(&h));
    let f = editor(&h).draft_family().unwrap();
    assert!(matches!(f.forms[1].sketch[0].curve, FormCurve::Ellipse { .. }), "kept as an ellipse, not its chords");
    let (lo, hi) = boxes(&h)[1];
    assert!((hi[0] - lo[0] - 800.0).abs() < 40.0 && (hi[1] - lo[1] - 500.0).abs() < 40.0, "{lo:?} {hi:?}");
    // Edit Extrusion opens it as the same ellipse, and Finish leaves it as it was.
    editor_mut(&mut h).edit_form_sketch(1).unwrap();
    h.run();
    assert!(matches!(curves(&h).as_slice(), [Curve::Ellipse { .. }]));
    button(&mut h, "Finish Edit Mode");
    assert_eq!(editor(&h).draft_family().unwrap().forms[1], f.forms[1]);
}

fn editor_mut<'a>(h: &'a mut Harness<'_, BimApp>) -> &'a mut crate::editor::FamilyEditor {
    h.state_mut().active_family_mut().unwrap()
}

#[test]
fn an_elliptical_arch_closes_with_lines() {
    let mut h = open();
    view(&mut h, Some(Which::Elevation(Side::Front)));
    button(&mut h, "Extrusion");
    button(&mut h, "Partial Ellipse");
    for p in [P2(1400.0, 500.0), P2(800.0, 500.0), P2(1100.0, 700.0)] {
        click_plane(&mut h, p);
    }
    button(&mut h, "Line");
    for p in [P2(800.0, 500.0), P2(800.0, 0.0), P2(1400.0, 0.0), P2(1400.0, 500.0)] {
        click_plane(&mut h, p);
    }
    button(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching(), "{}", status(&h));
    let (lo, hi) = boxes(&h)[1];
    assert!((hi[0] - lo[0] - 600.0).abs() < 25.0 && (hi[2] - 700.0).abs() < 25.0, "{lo:?} {hi:?}");
}

#[test]
fn a_spline_ends_with_enter_a_double_click_its_first_point_or_finish() {
    let points = [P2(-1500.0, -900.0), P2(-1200.0, -600.0), P2(-900.0, -900.0)];
    let started = |label: &str| {
        let mut h = open();
        view(&mut h, Some(Which::Plan));
        button(&mut h, "Extrusion");
        button(&mut h, label);
        for p in points {
            click_plane(&mut h, p);
        }
        assert!(curves(&h).is_empty(), "still being drawn");
        h
    };
    let mut h = started("Spline Through Points");
    key(&mut h, Key::Enter);
    assert!(matches!(curves(&h).as_slice(), [Curve::Fit { points, .. }] if points.len() == 3), "{:?}", curves(&h));
    let mut h = started("Spline");
    let at = screen(&h, frame(&h).point(P2(-600.0, -400.0), 0.0));
    double_click_at(&mut h, at);
    assert!(matches!(curves(&h).as_slice(), [Curve::Spline { control, .. }] if control.len() == 4), "{:?}", curves(&h));
    // Its first point again closes it: a profile of its own, kept through Finish.
    let mut h = started("Spline Through Points");
    click_plane(&mut h, points[0]);
    assert_eq!(curves(&h).len(), 1);
    button(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching(), "{}", status(&h));
    assert_eq!(boxes(&h).len(), 2);
    // Finish Edit Mode ends one still being drawn: here open, so it says what is wrong and the spline is there to go on with.
    let mut h = started("Spline Through Points");
    button(&mut h, "Finish Edit Mode");
    assert!(editor(&h).sketching());
    assert_eq!(curves(&h).len(), 1);
    // Escape lets the points go.
    let mut h = started("Spline");
    key(&mut h, Key::Escape);
    key(&mut h, Key::Enter);
    assert!(curves(&h).is_empty());
}

/// An oval on Ref. Level between planes Left and Right, labelled Width and equal about the centre.
const OVAL: &str = r#"family {"name": "Oval", "category": "generic", "parameters": [{"name": "Width", "value": 1000}], "types": {"T": {}, "Wide": {"Width": 1600}}, "ref_planes": [{"guid": "11111111-1111-4111-8111-000000000001", "name": "Left", "start": [-500, -1000, 0], "end": [-500, 1000, 0], "up": [0, 0, 1]}, {"guid": "11111111-1111-4111-8111-000000000002", "name": "Right", "start": [500, -1000, 0], "end": [500, 1000, 0], "up": [0, 0, 1]}], "forms": [{"guid": "33333333-3333-4333-8333-000000000001", "sketch": [{"guid": "33333333-3333-4333-8333-000000000002", "centre": [0, 0], "radii": [400, 250]}], "from": 0, "to": 100}], "dimensions": [{"refs": [{"plane": "11111111-1111-4111-8111-000000000001"}, {"plane": "11111111-1111-4111-8111-000000000002"}], "at": [0, -900, 0], "label": "Width"}, {"refs": [{"plane": "11111111-1111-4111-8111-000000000001"}, {"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a3"}, {"plane": "11111111-1111-4111-8111-000000000002"}], "at": [0, -1100, 0], "equal": true}]}"#;

#[test]
fn an_ovals_sides_align_and_lock_to_planes_that_then_size_it() {
    let (mut h, _) = super::family_views::open(OVAL, "Oval");
    super::family_views::view(&mut h, Some(Which::Plan));
    for (plane, side, spot) in [(500.0, 400.0, Spot::Q0), (-500.0, -400.0, Spot::Q180)] {
        shortcut(&mut h, "AL");
        click_family(&mut h, [plane, 800.0, 0.0]);
        // The oval's own side, wherever the first alignment left it.
        let at = if spot == Spot::Q0 { side } else { oval(&h, "T").0 };
        click_family(&mut h, [at, 0.0, 0.0]);
        let lock = editor(&h).views.offer_shown.unwrap_or_else(|| panic!("a padlock: {}", status(&h)));
        click_at(&mut h, lock);
        key(&mut h, Key::Escape);
        let last = editor(&h).dimensions.last().unwrap();
        assert!(matches!(last.refs[1], DimRef::Point(_, _, s) if s == spot), "{:?}", last.refs);
    }
    assert_eq!(oval(&h, "T"), (-500.0, 500.0));
    assert_eq!(oval(&h, "Wide"), (-800.0, 800.0));
}

/// Where the oval's sides are in type `t`.
fn oval(h: &Harness<BimApp>, t: &str) -> (f64, f64) {
    let f = editor(h).draft_family().unwrap();
    let v = f.values(t, &std::collections::BTreeMap::new()).unwrap();
    let flexed = f.flexed(&v).unwrap().into_owned();
    let c = flexed.forms[0].sketch[0].curve(&mut |e| Ok(crate::adaptive_editor::worth(e, &v).unwrap())).unwrap().curve;
    let Curve::Ellipse { centre, radii, .. } = c else { panic!("{c:?}") };
    ((centre.0 - radii[0]).round(), (centre.0 + radii[0]).round())
}

/// An arched panel on Ref. Level: a sill, two jambs and half an ellipse over them, 1000 by 600.
const PANEL: &str = r#"family {"name": "Arch", "category": "generic", "types": {"T": {}}, "forms": [{"guid": "33333333-3333-4333-8333-000000000001", "sketch": [{"start": [-500, -300], "end": [500, -300]}, {"start": [500, -300], "end": [500, 100]}, {"centre": [0, 100], "radii": [500, 200], "span": [0, 180]}, {"start": [-500, 100], "end": [-500, -300]}], "from": 0, "to": 100}]}"#;

/// From family point `a` to `b` on Ref. Level, dragged.
fn drag_plane(h: &mut Harness<BimApp>, a: [f64; 2], b: [f64; 2]) {
    let at = |h: &Harness<BimApp>, p: [f64; 2]| editor(h).views.screen_of([p[0], p[1], 0.0]).unwrap();
    let (a, b) = (at(h, a), at(h, b));
    drag_screen(h, a, b, PointerButton::Primary);
}

fn arch(h: &Harness<BimApp>) -> (P2, [f64; 2]) {
    let f = editor(h).draft_family().unwrap();
    let c = f.forms[0].sketch[2].curve(&mut |e| Ok(crate::adaptive_editor::worth(e, &Default::default()).unwrap())).unwrap().curve;
    let Curve::Ellipse { centre, radii, .. } = c else { panic!("{c:?}") };
    (centre, radii)
}

#[test]
fn an_arch_drags_by_its_crown_and_undo_takes_it_back() {
    let (mut h, _) = super::family_views::open(PANEL, "Arch");
    super::family_views::view(&mut h, Some(Which::Plan));
    super::family_views::select_form(&mut h, 1);
    let crown = editor(&h).views.shapes_shown.iter().find(|(_, s)| s.side.line == 2).cloned().expect("a handle at the crown");
    assert_eq!((crown.1.side.spot, crown.1.at.0.round(), crown.1.blocked), (Some(1), 0.0, None));
    drag_plane(&mut h, [0.0, 300.0], [40.0, 450.0]);
    let (centre, radii) = arch(&h);
    assert!(
        centre.dist(P2(0.0, 100.0)) < 1e-6 && radii[0] == 500.0 && (radii[1] - 350.0).abs() < 8.0,
        "{centre:?} {radii:?} {}",
        status(&h)
    );
    h.state_mut().family_undo();
    h.run();
    assert_eq!(arch(&h), (P2(0.0, 100.0), [500.0, 200.0]));
}

#[test]
fn in_a_sketch_an_arch_widens_from_its_springing_point_and_its_jamb_goes_with_it() {
    let (mut h, _) = super::family_views::open(PANEL, "Arch");
    super::family_views::view(&mut h, Some(Which::Plan));
    editor_mut(&mut h).edit_form_sketch(0).unwrap();
    h.run();
    editor_mut(&mut h).sketch.as_mut().unwrap().set_tool(None, false);
    h.run();
    click_family(&mut h, [0.0, 300.0, 0.0]);
    assert_eq!(editor(&h).sketch.as_ref().unwrap().sketch.picked.iter().copied().collect::<Vec<_>>(), [2]);
    drag_plane(&mut h, [500.0, 100.0], [700.0, 130.0]);
    let c = curves(&h);
    assert!((c[2].start().0 - 700.0).abs() < 8.0 && (c[2].start().1 - 100.0).abs() < 1e-6, "level still: {:?}", c[2]);
    assert!(c[1].end().dist(c[2].start()) < 1e-6 && c[3].start().dist(P2(-500.0, 100.0)) < 1e-6, "{c:?}");
    button(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching(), "{}", status(&h));
}

#[test]
fn trim_extend_cuts_an_arch_at_a_line_and_says_why_a_whole_ellipse_isnt_trimmed() {
    use crate::editor::modify::Tool as M;
    let (mut h, _) = super::family_views::open(PANEL, "Arch");
    super::family_views::view(&mut h, Some(Which::Plan));
    editor_mut(&mut h).edit_form_sketch(0).unwrap();
    let line = |c: Curve| bimcraft_core::sketch::SketchLine::from(c);
    {
        let sk = &mut editor_mut(&mut h).sketch.as_mut().unwrap().sketch;
        sk.lines.push(line(Curve::line(P2(300.0, -200.0), P2(300.0, 500.0))));
        sk.lines.push(line(Curve::Ellipse { centre: P2(-900.0, 0.0), radii: [200.0, 100.0], angle: 0.0, span: None }));
    }
    h.run();
    editor_mut(&mut h).modify_tool_on(M::TrimTo { boundary: None, many: true }).unwrap();
    h.run();
    click_family(&mut h, [300.0, 400.0, 0.0]);
    click_family(&mut h, [-900.0, 100.0, 0.0]);
    assert!(status(&h).contains("no end to trim"), "{}", status(&h));
    click_family(&mut h, [0.0, 300.0, 0.0]);
    let c = &curves(&h)[2];
    assert!(c.start().dist(P2(300.0, 260.0)) < 1e-6 && c.end().dist(P2(-500.0, 100.0)) < 1e-6, "{c:?} {}", status(&h));
}

/// A component family with a line whose length is a parameter, an arc and half an ellipse as symbolic lines.
const MARKS: &str = r#"family {"name": "Marks", "category": "generic", "parameters": [{"name": "Width", "value": 800}], "types": {"T": {}}, "symbols": [{"line": [[0, 0], ["Width", 0]], "color": [200, 0, 0]}, {"arc": {"centre": [0, 0], "radius": 300, "from": 0, "to": 90}}, {"curve": {"centre": [0, -600], "radii": ["Width / 2", 200], "span": [0, 180]}}]}"#;

/// The names of the symbols' curves of family `h` edits, in order: none for a line or an arc.
fn shapes_of(h: &Harness<BimApp>) -> Vec<&'static str> {
    let name = |y: &bimcraft_core::family::Symbol| match y.curve.as_ref().map(|c| c.shape()) {
        Some(FormCurve::Ellipse { span: None, .. }) => "ellipse",
        Some(FormCurve::Ellipse { .. }) => "part",
        Some(FormCurve::Spline { .. }) => "spline",
        Some(FormCurve::Fit { .. }) => "fit",
        _ => "",
    };
    editor(h).draft_family().unwrap().symbols.iter().map(name).collect()
}

#[test]
fn the_line_tool_draws_ellipses_and_splines_among_its_shapes() {
    let (mut h, _) = super::family_views::open(MARKS, "Marks");
    super::family_views::view(&mut h, Some(Which::Plan));
    topmost(&mut h, "Annotate");
    topmost(&mut h, "Symbolic Line");
    assert!(editor(&h).drawing_lines() && !editor(&h).sketching(), "the one line tool, no sketch: {}", status(&h));
    assert!(h.state().prompt().contains("where the line starts"), "{}", h.state().prompt());
    button(&mut h, "Ellipse");
    for p in [P2(-1300.0, 500.0), P2(-900.0, 500.0), P2(-1300.0, 750.0)] {
        click_family(&mut h, [p.0, p.1, 0.0]);
    }
    assert_eq!(shapes_of(&h)[3..], ["ellipse"], "made at its third click");
    assert!(h.query_by_label("Edit Lines").is_none(), "what is drawn is selected, the ribbon kept for the shapes");
    // A spline is made by Enter, by a double-click, and closed by its first point again; Escape lets one go.
    button(&mut h, "Spline Through Points");
    for p in [P2(-1500.0, -900.0), P2(-1200.0, -600.0), P2(-900.0, -900.0)] {
        click_family(&mut h, [p.0, p.1, 0.0]);
    }
    assert_eq!(shapes_of(&h).len(), 4, "still taking points");
    assert!(h.state().prompt().contains("Enter finishes it"), "{}", h.state().prompt());
    key(&mut h, egui::Key::Enter);
    assert_eq!(shapes_of(&h)[4..], ["fit"]);
    button(&mut h, "Spline");
    for p in [P2(900.0, 300.0), P2(1300.0, 300.0), P2(1300.0, 700.0), P2(900.0, 300.0)] {
        click_family(&mut h, [p.0, p.1, 0.0]);
    }
    assert_eq!(shapes_of(&h)[5..], ["spline"]);
    let c = editor(&h).draft_family().unwrap().symbols[5].curve.clone().unwrap();
    let points = c.points().unwrap();
    assert_eq!((points.len(), &points[0]), (4, &points[3]), "closed on its first point");
    click_family(&mut h, [900.0, -300.0, 0.0]);
    click_family(&mut h, [1300.0, -300.0, 0.0]);
    key(&mut h, egui::Key::Escape);
    assert!(editor(&h).drawing_lines(), "the spline let go, the tool still on");
    key(&mut h, egui::Key::Escape);
    assert!(!editor(&h).drawing_lines());
    assert_eq!(shapes_of(&h), ["", "", "part", "ellipse", "fit", "spline"]);
    let f = editor(&h).draft_family().unwrap();
    assert!(f.symbols.iter().enumerate().all(|(i, y)| f.symbols[..i].iter().all(|x| x.guid != y.guid)), "each its own GUID");
}

#[test]
fn an_elevation_takes_an_ellipse_or_a_spline_on_its_work_plane_and_model_line_neither() {
    use super::super::editor::select_box::Picked;
    use bimcraft_core::family::views::Side;
    use bimcraft_core::family::{CENTER_FRONT_BACK, PlaneRef};
    let mut h = app("");
    h.set_size(vec2(1600., 1000.));
    h.state_mut().new_family(bimcraft_core::family::Category::Generic);
    h.run();
    let drawn = |h: &Harness<BimApp>| -> Vec<[f64; 3]> {
        let f = editor(h).draft_family().unwrap();
        let v = f.values(f.types.keys().next().unwrap(), &std::collections::BTreeMap::new()).unwrap();
        f.facing_lines(&v).unwrap().iter().flat_map(|l| l.ends).collect()
    };
    // Seen from the front and from behind, right and left changed over: each time drawn where it was clicked, to a few pixels.
    for (side, by) in [(Side::Front, 0.0), (Side::Back, 700.0)] {
        super::family_views::view(&mut h, Some(Which::Elevation(side)));
        topmost(&mut h, "Annotate");
        topmost(&mut h, "Symbolic Line");
        button(&mut h, "Ellipse");
        let was = drawn(&h).len();
        for p in [[by - 100.0, 0.0, 500.0], [by + 200.0, 0.0, 500.0], [by - 100.0, 0.0, 650.0]] {
            click_family(&mut h, p);
        }
        let now = drawn(&h);
        assert!(now.len() > was + 40, "{side:?}: {} then {}: {}", was, now.len(), status(&h));
        let off = |p: &[f64; 3]| ((p[0] - by + 100.0) / 300.0).hypot((p[2] - 500.0) / 150.0) - 1.0;
        assert!(
            now[was..].iter().all(|p| p[1].abs() < 1e-9 && off(p).abs() < 0.15),
            "{side:?}: {:?}",
            now[was..].iter().map(off).fold(0.0, |a: f64, b| a.max(b.abs()))
        );
        button(&mut h, "Spline Through Points");
        let spline = [[by - 200.0, 0.0, 900.0], [by, 0.0, 1100.0], [by + 250.0, 0.0, 950.0]];
        for p in spline {
            click_family(&mut h, p);
        }
        key(&mut h, egui::Key::Enter);
        let now = drawn(&h);
        for q in spline {
            assert!(now.iter().any(|p| (p[0] - q[0]).hypot(p[2] - q[2]) < 25.0), "{side:?}: near {q:?}");
        }
        key(&mut h, egui::Key::Escape);
        key(&mut h, egui::Key::Escape);
    }
    let f = editor(&h).draft_family().unwrap();
    assert_eq!(f.symbols.len(), 4);
    assert!(f.symbols.iter().all(|y| y.host == PlaneRef::Plane(CENTER_FRONT_BACK) && y.curve.is_some()));
    // Edit Lines is the plan's.
    editor_mut(&mut h).select_only(Picked::Symbol(0));
    assert!(editor(&h).selected_linework().is_empty());
    // A model line is straight.
    editor_mut(&mut h).start_model_line_tool();
    h.run();
    assert!(h.query_by_label("Ellipse").is_none() && h.query_by_label("Spline").is_none());
    assert!(h.query_by_label("Rectangle").is_some());
}

#[test]
fn create_similar_on_a_curve_starts_the_line_tool_on_its_shape() {
    let (mut h, _) = super::family_views::open(MARKS, "Marks");
    super::family_views::view(&mut h, Some(Which::Plan));
    editor_mut(&mut h).select_symbol(2);
    editor_mut(&mut h).create_similar().unwrap();
    assert!(editor(&h).drawing_lines());
    assert_eq!(editor(&h).views.lines.shape, bimcraft_core::draw::Shape::PartialEllipse);
}

#[test]
fn a_region_with_an_ellipse_round_it_is_sketched_and_sketched_again() {
    let mut h = app("");
    h.set_size(vec2(1600., 1000.));
    h.state_mut().new_family(bimcraft_core::family::Category::Annotation);
    h.run();
    press(&mut h, "Create");
    press(&mut h, "Filled Region");
    button(&mut h, "Ellipse");
    for p in [[20.0, 10.0, 0.0], [50.0, 10.0, 0.0], [20.0, 25.0, 0.0]] {
        click_family(&mut h, p);
    }
    button(&mut h, "Finish Edit Mode");
    let sketch = |h: &Harness<BimApp>| editor(h).draft_family().unwrap().symbols[0].fill.clone().unwrap().sketch;
    assert!(!editor(&h).sketching(), "{}", status(&h));
    let was = sketch(&h);
    assert!(matches!(was.as_slice(), [l] if matches!(l.curve, FormCurve::Ellipse { .. })), "kept as an ellipse: {was:?}");
    button(&mut h, "Edit Boundary");
    button(&mut h, "Finish Edit Mode");
    assert_eq!(sketch(&h), was);
}

#[test]
fn edit_lines_changes_what_moved_and_keeps_the_formulas_of_what_didnt() {
    use super::super::editor::select_box::{How, Picked};
    let (mut h, _) = super::family_views::open(MARKS, "Marks");
    super::family_views::view(&mut h, Some(Which::Plan));
    let was = editor(&h).draft_family().unwrap().symbols;
    editor_mut(&mut h).selection.apply(&[Picked::Symbol(0), Picked::Symbol(1), Picked::Symbol(2)], How::Replace);
    h.run();
    button(&mut h, "Edit Lines");
    assert_eq!(curves(&h).len(), 3, "{}", status(&h));
    // Finished as opened, every symbol is as it was.
    button(&mut h, "Finish Edit Mode");
    assert_eq!(editor(&h).draft_family().unwrap().symbols, was);
    button(&mut h, "Edit Lines");
    // The half ellipse picked and its crown dragged up; the arc taken out; a line drawn.
    click_family(&mut h, [0.0, -400.0, 0.0]);
    drag_plane(&mut h, [0.0, -400.0], [0.0, -300.0]);
    {
        let sk = &mut editor_mut(&mut h).sketch.as_mut().unwrap().sketch;
        sk.lines.remove(1);
        sk.lines.push(bimcraft_core::sketch::SketchLine::from(Curve::line(P2(0.0, 0.0), P2(0.0, 400.0))));
    }
    button(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching(), "{}", status(&h));
    assert!(status(&h).contains("formulas are now numbers: 1"), "{}", status(&h));
    let now = editor(&h).draft_family().unwrap().symbols;
    assert_eq!((now.len(), &now[0]), (3, &was[0]), "its formula kept");
    let FormCurve::Ellipse { radii: [_, Expr::Number(b)], .. } = now[1].curve.as_ref().unwrap().shape() else { panic!("{:?}", now[1]) };
    assert!((b - 300.0).abs() < 8.0 && now[1].guid == was[2].guid, "{b}");
    assert_eq!((now[2].line.len(), now[2].color), (2, Some([200, 0, 0])), "drawn as the first is");
}

#[test]
fn an_annotation_familys_ellipse_is_drawn_and_drags_by_its_grips() {
    let mut h = app("");
    h.set_size(vec2(1600., 1000.));
    h.state_mut().new_family(bimcraft_core::family::Category::Annotation);
    h.run();
    press(&mut h, "Create");
    button(&mut h, "Line");
    button(&mut h, "Ellipse");
    for p in [[20.0, 10.0, 0.0], [50.0, 10.0, 0.0], [20.0, 25.0, 0.0]] {
        click_family(&mut h, p);
    }
    key(&mut h, egui::Key::Escape);
    let radii = |h: &Harness<BimApp>| {
        let f = editor(h).draft_family().unwrap();
        let FormCurve::Ellipse { radii: [Expr::Number(a), Expr::Number(b)], .. } = f.symbols[0].curve.as_ref().unwrap().shape() else {
            panic!("{:?}", f.symbols[0])
        };
        [*a, *b]
    };
    let [a, b] = radii(&h);
    assert!((a - 30.0).abs() < 1.0 && (b - 15.0).abs() < 1.0, "{a} {b} {}", status(&h));
    drag_plane(&mut h, [20.0, 25.0], [20.0, 35.0]);
    let [c, d] = radii(&h);
    assert!((c - a).abs() < 1e-6 && (d - 25.0).abs() < 1.0, "{c} {d}");
    // Its numbers are its Properties'.
    type_into(&mut h, "First Radius 1", "40");
    assert_eq!(radii(&h)[0], 40.0);
}

/// The families of the pictures: an oval window, a cased opening with an elliptical arch, a scrolled bracket.
const WINDOW: &str = r#"family {"name": "Oval Window", "category": "generic", "parameters": [{"name": "Width", "value": 600}, {"name": "Height", "value": 900}, {"name": "Frame", "value": 60}], "types": {"T": {}, "Wide": {"Width": 1100}}, "forms": [
 {"host": {"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2"}, "sketch": [{"centre": [0, "Height / 2"], "radii": ["Width / 2", "Height / 2"]}, {"centre": [0, "Height / 2"], "radii": ["Width / 2 - Frame", "Height / 2 - Frame"]}], "from": -50, "to": 50},
 {"host": {"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2"}, "sketch": [{"start": [-12, "Frame / 2"], "end": [12, "Frame / 2"]}, {"start": [12, "Frame / 2"], "end": [12, "Height - Frame / 2"]}, {"start": [12, "Height - Frame / 2"], "end": [-12, "Height - Frame / 2"]}, {"start": [-12, "Height - Frame / 2"], "end": [-12, "Frame / 2"]}], "from": -15, "to": 15},
 {"host": {"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2"}, "sketch": [{"start": ["-Width / 2 + Frame / 2", "Height / 2 - 12"], "end": ["Width / 2 - Frame / 2", "Height / 2 - 12"]}, {"start": ["Width / 2 - Frame / 2", "Height / 2 - 12"], "end": ["Width / 2 - Frame / 2", "Height / 2 + 12"]}, {"start": ["Width / 2 - Frame / 2", "Height / 2 + 12"], "end": ["-Width / 2 + Frame / 2", "Height / 2 + 12"]}, {"start": ["-Width / 2 + Frame / 2", "Height / 2 + 12"], "end": ["-Width / 2 + Frame / 2", "Height / 2 - 12"]}], "from": -15, "to": 15}]}"#;
const ARCH: &str = r#"family {"name": "Arched Opening", "category": "generic", "parameters": [{"name": "Width", "value": 1200}, {"name": "Spring", "value": 1900}, {"name": "Rise", "value": 350}], "types": {"T": {}, "Wide": {"Width": 2400}}, "forms": [
 {"host": {"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2"}, "sketch": [{"start": ["Width / 2", 0], "end": ["Width / 2 + 120", 0]}, {"start": ["Width / 2 + 120", 0], "end": ["Width / 2 + 120", "Spring"]}, {"centre": [0, "Spring"], "radii": ["Width / 2 + 120", "Rise + 120"], "span": [0, 180]}, {"start": ["-Width / 2 - 120", "Spring"], "end": ["-Width / 2 - 120", 0]}, {"start": ["-Width / 2 - 120", 0], "end": ["-Width / 2", 0]}, {"start": ["-Width / 2", 0], "end": ["-Width / 2", "Spring"]}, {"centre": [0, "Spring"], "radii": ["Width / 2", "Rise"], "span": [0, 180]}, {"start": ["Width / 2", "Spring"], "end": ["Width / 2", 0]}], "from": -80, "to": 80}]}"#;
const BRACKET: &str = r#"family {"name": "Scrolled Bracket", "category": "generic", "types": {"T": {}}, "forms": [
 {"host": {"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2"}, "sketch": [{"start": [0, 0], "end": [0, 600]}, {"start": [0, 600], "end": [420, 600]}, {"start": [420, 600], "end": [420, 540]}, {"fit": [[420, 540], [330, 470], [345, 380], [240, 330], [130, 290], [135, 170], [70, 90], [0, 0]], "start_tangent": [-1, 0]}], "from": -45, "to": 45},
 {"host": {"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2"}, "sketch": [{"centre": [190, 455], "radii": [85, 50], "angle": 25}], "from": 45, "to": 60}]}"#;

/// What the curves make and how they are drawn, saved where `BIMCRAFT_SHOTS` says (only then).
#[test]
#[ignore]
fn family_curve_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let save = |h: &mut Harness<BimApp>, name: &str| {
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}.png"))).unwrap();
    };
    // The Draw gallery's two rows in a narrow window.
    let mut h = app(&BRACKET.replace('\n', ""));
    h.set_size(vec2(1280.0, 800.0));
    h.state_mut().edit_family("Scrolled Bracket");
    h.run();
    super::family_views::view(&mut h, Some(Which::Elevation(Side::Front)));
    editor_mut(&mut h).edit_form_sketch(0).unwrap();
    save(&mut h, "bracket-sketch-1280");
    // The bracket's sketch in the other looks: dark, and the Tools palette's layout light and dark.
    for (look, dark, profile) in [
        ("dark", true, crate::style::Profile::Rev),
        ("palette", false, crate::style::Profile::BimCraft),
        ("palette-dark", true, crate::style::Profile::BimCraft),
    ] {
        let mut h = super::harness(&BRACKET.replace('\n', ""), 0.25, profile);
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.set_size(vec2(1600.0, 1000.0));
        h.state_mut().edit_family("Scrolled Bracket");
        h.run();
        super::family_views::view(&mut h, Some(Which::Elevation(Side::Front)));
        editor_mut(&mut h).edit_form_sketch(0).unwrap();
        save(&mut h, &format!("bracket-sketch-{look}"));
    }
    for (script, name, file) in
        [(WINDOW, "Oval Window", "oval"), (ARCH, "Arched Opening", "arch"), (BRACKET, "Scrolled Bracket", "bracket")]
    {
        let mut h = app(&script.replace('\n', ""));
        h.set_size(vec2(1600.0, 1000.0));
        h.state_mut().edit_family(name);
        h.run();
        super::family_views::view(&mut h, None);
        save(&mut h, &format!("{file}-3d"));
        super::family_views::view(&mut h, Some(Which::Elevation(Side::Front)));
        editor_mut(&mut h).edit_form_sketch(0).unwrap();
        save(&mut h, &format!("{file}-sketch"));
        if file == "bracket" {
            button(&mut h, "Spline Through Points");
            for p in [P2(500.0, 100.0), P2(620.0, 260.0), P2(700.0, 120.0)] {
                click_plane(&mut h, p);
            }
            let at = screen(&h, frame(&h).point(P2(820.0, 300.0), 0.0));
            h.hover_at(at);
            save(&mut h, "spline-drawing");
        }
    }
    // An arched panel selected: its handles, the crown's among them; and the linework sketch, each in every look.
    for (look, dark, profile) in [
        ("light", false, crate::style::Profile::Rev),
        ("dark", true, crate::style::Profile::Rev),
        ("palette", false, crate::style::Profile::BimCraft),
        ("palette-dark", true, crate::style::Profile::BimCraft),
    ] {
        let opened = |script: &str, name: &str| {
            let mut h = super::harness(&script.replace('\n', ""), 0.25, profile);
            h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
            h.set_size(vec2(1600.0, 1000.0));
            h.state_mut().edit_family(name);
            h.run();
            super::family_views::view(&mut h, Some(Which::Plan));
            h
        };
        let mut h = opened(PANEL, "Arch");
        editor_mut(&mut h).select_form(0);
        save(&mut h, &format!("arch-handles-{look}"));
        let mut h = opened(SINK, "Oval Basin");
        save(&mut h, &format!("linework-{look}"));
        // The line tool, a spline half drawn.
        editor_mut(&mut h).start_line_tool();
        editor_mut(&mut h).views.lines.shape = bimcraft_core::draw::Shape::FitSpline;
        h.run();
        for p in [[-300.0, 450.0, 0.0], [-100.0, 560.0, 0.0], [100.0, 450.0, 0.0]] {
            click_family(&mut h, p);
        }
        save(&mut h, &format!("line-tool-{look}"));
        key(&mut h, egui::Key::Escape);
        key(&mut h, egui::Key::Escape);
        editor_mut(&mut h).select_symbol(0);
        save(&mut h, &format!("linework-properties-{look}"));
        editor_mut(&mut h)
            .selection
            .apply(&[0, 1, 2, 3].map(crate::editor::select_box::Picked::Symbol), crate::editor::select_box::How::Replace);
        editor_mut(&mut h).edit_linework().unwrap();
        editor_mut(&mut h).sketch.as_mut().unwrap().sketch.picked = [3].into();
        save(&mut h, &format!("linework-sketch-{look}"));
    }
}

/// A basin drawn by its linework: two ovals, a back edge and a spline along its front.
const SINK: &str = r#"family {"name": "Oval Basin", "category": "generic", "parameters": [{"name": "Width", "value": 600}], "types": {"T": {}}, "symbols": [
 {"curve": {"centre": [0, 0], "radii": ["Width / 2", 200]}},
 {"curve": {"centre": [0, 0], "radii": ["Width / 2 - 40", 160]}},
 {"line": [[-450, 260], [450, 260]]},
 {"curve": {"fit": [[-450, 260], [-380, -120], [0, -280], [380, -120], [450, 260]]}}]}"#;
