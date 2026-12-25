//! F5: sketch mode in the family document. Create > Extrusion and Revolve (and Void Forms') sketch on the view's work plane,
//! in a plan, an elevation or {3D}, with the Draw panel's shapes; Finish Edit Mode refuses lines that don't make loops (or a
//! revolve without its axis), saying what to fix and leaving the draft as it was, and otherwise makes the form, one step of the
//! document's history; Cancel Edit Mode leaves the draft as it was. Edit Extrusion sketches a form again, keeping its lines'
//! ids, GUIDs and, where they didn't move, formulas. A selected extrusion's Start and End drag by their handles in an
//! elevation, unless tied to a parameter.
use super::preview_visibility::Pictures;
use super::*;
use bimcraft_core::family::views::{Side, Which};
use bimcraft_core::family::{CENTER_FRONT_BACK, Expr, Frame, PlaneRef, REF_LEVEL};
use egui::accesskit::Role;

/// A box from Ref. Level up to `Height`, its corners formulas of `Width`; and a plane of its own facing -x, `Back`.
const FAMILY: &str = r#"family {"name": "Box", "category": "generic", "parameters": [{"name": "Width", "value": 400}, {"name": "Height", "value": 600}], "types": {"T": {}}, "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", 300], [0, 300]], "from": 0, "to": "Height"}], "ref_planes": [{"name": "Back", "start": [-500, 2000, 0], "end": [-500, -2000, 0], "up": [0, 0, 1]}]}"#;

pub(super) fn open() -> Harness<'static, BimApp> {
    let mut s = Session::new();
    s.script(FAMILY).unwrap();
    let mut h = Harness::builder()
        .with_accessibility_check(false)
        .allow_missing_glyphs()
        .with_size([1600.0, 1200.0])
        .with_max_steps(32)
        .with_step_dt(0.05)
        .renderer(Pictures::default())
        .build_ui_state(|ui, app: &mut BimApp| app.show(ui), BimApp::new(s));
    h.run();
    h.state_mut().edit_family("Box");
    h.run();
    h
}

fn editor<'a>(h: &'a Harness<'_, BimApp>) -> &'a crate::editor::FamilyEditor {
    h.state().active_family().expect("a family open")
}

fn editor_mut<'a>(h: &'a mut Harness<'_, BimApp>) -> &'a mut crate::editor::FamilyEditor {
    h.state_mut().active_family_mut().expect("a family open")
}

/// The Project Browser's entry for `which` clicked.
pub(super) fn view(h: &mut Harness<BimApp>, which: Option<Which>) {
    let (label, nth) = match which {
        None => ("{3D}", 0),
        Some(Which::Plan) => ("Ref. Level", 0),
        Some(Which::Ceiling) => ("Ref. Level", 1),
        Some(Which::Elevation(s)) => (s.name(), 0),
    };
    if let Some(n) = h.get_all_by_label(label).nth(nth) {
        n.scroll_to_me();
    }
    h.run();
    let at = h.get_all_by_label(label).nth(nth).map(|n| n.rect().center()).expect("the browser's entry");
    click_at(h, at);
    h.run();
}

/// The ribbon's button `label` pressed (a label the Properties may show too).
pub(super) fn button(h: &mut Harness<BimApp>, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run();
}

/// The frame of the plane being sketched on.
pub(super) fn frame(h: &Harness<BimApp>) -> Frame {
    let ed = editor(h);
    ed.plane_set().frame(&ed.sketch.as_ref().expect("sketching").host).unwrap()
}

/// Where family point `p` is on screen, in the view shown.
pub(super) fn screen(h: &Harness<BimApp>, p: [f64; 3]) -> Pos2 {
    let ed = editor(h);
    match ed.views.shown {
        Some(_) => ed.views.screen_of(p).expect("a view shown"),
        None => ed.drawn_3d().expect("{3D} drawn").screen(h.state().view_rect, p),
    }
}

/// A click at point `q` of the plane being sketched on (its own axes).
pub(super) fn click_plane(h: &mut Harness<BimApp>, q: P2) {
    let at = screen(h, frame(h).point(q, 0.0));
    click_at(h, at);
    h.run();
}

/// Each form's solid, built for the type: its least and greatest corners in the family's axes.
pub(super) fn boxes(h: &Harness<BimApp>) -> Vec<([f64; 3], [f64; 3])> {
    let f = editor(h).draft_family().unwrap();
    let values = f.values("T", &std::collections::BTreeMap::new()).unwrap();
    f.shapes(&values).iter().map(|s| (s.min, s.max)).collect()
}

fn near<const N: usize>(a: [f64; N], b: [f64; N], tol: f64) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol)
}

/// A rectangle drawn with Rectangle from `a` to `b` on the plane.
fn rectangle(h: &mut Harness<BimApp>, a: P2, b: P2) {
    button(h, "Rectangle");
    click_plane(h, a);
    click_plane(h, b);
}

#[test]
fn an_extrusion_sketched_in_plan_is_one_form_and_one_step_of_the_history() {
    let mut h = open();
    view(&mut h, Some(Which::Plan));
    button(&mut h, "Extrusion");
    assert!(editor(&h).sketching());
    assert!(h.query_all_by_label("Modify | Create Extrusion").count() > 0, "its contextual tab");
    rectangle(&mut h, P2(-1000.0, -800.0), P2(-600.0, -500.0));
    assert_eq!(editor(&h).sketch.as_ref().unwrap().sketch.lines.len(), 4);
    assert_eq!(editor(&h).draft_family().unwrap().forms.len(), 1, "nothing in the draft until Finish");
    // Its Depth, typed in the Options Bar.
    type_into(&mut h, "Depth", "450");
    button(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching());
    let f = editor(&h).draft_family().unwrap();
    assert_eq!(f.forms.len(), 2);
    assert_eq!(f.forms[1].sketch.len(), 4);
    let b = boxes(&h)[1];
    assert!(near(b.0, [-1000.0, -800.0, 0.0], 15.0) && near(b.1, [-600.0, -500.0, 450.0], 15.0), "{b:?}");
    assert_eq!(editor(&h).selected_form(), Some(1), "the form made is selected");
    // One Ctrl+Z takes the whole sketch back.
    h.state_mut().family_undo();
    h.run();
    assert_eq!(editor(&h).draft_family().unwrap().forms.len(), 1);
}

#[test]
fn cancel_leaves_the_draft_and_its_unsaved_mark_as_they_were() {
    let mut h = open();
    view(&mut h, Some(Which::Plan));
    let before = editor(&h).draft_family().unwrap();
    assert!(!editor(&h).unsaved());
    button(&mut h, "Extrusion");
    rectangle(&mut h, P2(-1000.0, -800.0), P2(-600.0, -500.0));
    button(&mut h, "Cancel Edit Mode");
    assert!(!editor(&h).sketching());
    assert_eq!(editor(&h).draft_family().unwrap(), before);
    assert!(!editor(&h).unsaved(), "nothing to save");
    // Edit Extrusion cancelled: the form as it was.
    editor_mut(&mut h).edit_form_sketch(0).unwrap();
    h.run();
    let s = editor_mut(&mut h).sketch.as_mut().unwrap();
    s.sketch.lines.clear();
    button(&mut h, "Cancel Edit Mode");
    assert_eq!(editor(&h).draft_family().unwrap(), before);
    assert!(!editor(&h).unsaved());
}

#[test]
fn finish_refuses_an_open_loop_and_a_revolve_without_its_axis_saying_what_to_fix() {
    let mut h = open();
    view(&mut h, Some(Which::Plan));
    let before = editor(&h).draft_family().unwrap();
    button(&mut h, "Extrusion");
    button(&mut h, "Line");
    for q in [P2(-1000.0, -800.0), P2(-600.0, -800.0), P2(-600.0, -500.0)] {
        click_plane(&mut h, q);
    }
    button(&mut h, "Finish Edit Mode");
    assert!(editor(&h).sketching(), "still sketching");
    let status = h.state().status.text.clone();
    assert!(status.contains("open"), "{status}");
    assert!(!editor(&h).sketch.as_ref().unwrap().sketch.wrong.is_empty(), "the open lines in red");
    assert_eq!(editor(&h).draft_family().unwrap(), before, "the draft as it was");
    button(&mut h, "Cancel Edit Mode");
    // Two lines crossing.
    button(&mut h, "Extrusion");
    button(&mut h, "Line");
    for q in [P2(-1000.0, -800.0), P2(-600.0, -500.0), P2(-600.0, -800.0), P2(-1000.0, -500.0), P2(-1000.0, -800.0)] {
        click_plane(&mut h, q);
    }
    button(&mut h, "Finish Edit Mode");
    assert!(h.state().status.text.contains("intersect"), "{}", h.state().status.text);
    assert_eq!(editor(&h).draft_family().unwrap(), before);
    button(&mut h, "Cancel Edit Mode");
    // A revolve with no axis, then its axis drawn across the profile.
    view(&mut h, Some(Which::Elevation(Side::Front)));
    button(&mut h, "Revolve");
    rectangle(&mut h, P2(200.0, 0.0), P2(400.0, 500.0));
    button(&mut h, "Finish Edit Mode");
    assert!(h.state().status.text.contains("axis"), "{}", h.state().status.text);
    button(&mut h, "Axis Line");
    click_plane(&mut h, P2(300.0, 0.0));
    click_plane(&mut h, P2(300.0, 600.0));
    button(&mut h, "Finish Edit Mode");
    assert!(h.state().status.text.contains("crosses the axis"), "{}", h.state().status.text);
    assert_eq!(editor(&h).draft_family().unwrap(), before);
}

#[test]
fn a_revolve_sketched_in_an_elevation_turns_about_its_axis_line() {
    let mut h = open();
    view(&mut h, Some(Which::Elevation(Side::Front)));
    button(&mut h, "Revolve");
    assert_eq!(editor(&h).sketch.as_ref().unwrap().host, PlaneRef::Plane(CENTER_FRONT_BACK));
    rectangle(&mut h, P2(-1300.0, 0.0), P2(-1100.0, 500.0));
    button(&mut h, "Axis Line");
    click_plane(&mut h, P2(-1500.0, 0.0));
    click_plane(&mut h, P2(-1500.0, 700.0));
    button(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching(), "{}", h.state().status.text);
    let f = editor(&h).draft_family().unwrap();
    let form = &f.forms[1];
    assert!(form.revolves() && form.sketch.iter().filter(|l| l.axis).count() == 1);
    // A ring about the upright through x -1500: 400 out at most, from 0 to 500 high.
    let (lo, hi) = boxes(&h)[1];
    assert!(near(lo, [-1900.0, -400.0, 0.0], 20.0) && near(hi, [-1100.0, 400.0, 500.0], 20.0), "{lo:?} {hi:?}");
}

#[test]
fn edit_extrusion_keeps_the_forms_guid_and_its_lines_ids_guids_and_formulas() {
    let mut h = open();
    view(&mut h, Some(Which::Plan));
    let before = editor(&h).draft_family().unwrap();
    let (guid, lines) = (before.forms[0].guid, before.forms[0].sketch.clone());
    assert!(lines.iter().all(|l| l.id != 0));
    editor_mut(&mut h).select_form(0);
    h.run();
    button(&mut h, "Edit Extrusion");
    assert!(h.query_all_by_label("Modify | Edit Extrusion").count() > 0);
    // The far side moved out 100: the line along it and the two that meet it are drawn again; the near side is as it was.
    let s = editor_mut(&mut h).sketch.as_mut().unwrap();
    s.sketch.move_end(P2(400.0, 300.0), P2(400.0, 400.0));
    s.sketch.move_end(P2(0.0, 300.0), P2(0.0, 400.0));
    button(&mut h, "Finish Edit Mode");
    let f = editor(&h).draft_family().unwrap();
    assert_eq!(f.forms[0].guid, guid);
    let now = &f.forms[0].sketch;
    assert_eq!(now.iter().map(|l| l.guid).collect::<Vec<_>>(), lines.iter().map(|l| l.guid).collect::<Vec<_>>());
    assert_eq!(now[0], lines[0], "the near side unmoved, its formula `Width` kept");
    assert!(now[0].exprs().contains(&&Expr::Formula("Width".into())));
    let (_, hi) = boxes(&h)[0];
    assert!(near(hi, [400.0, 400.0, 600.0], 1e-6), "{hi:?}");
}

#[test]
fn a_sketch_in_3d_and_on_a_plane_facing_the_other_way_lands_where_clicked() {
    let mut h = open();
    // {3D}, on Ref. Level.
    view(&mut h, None);
    button(&mut h, "Extrusion");
    assert_eq!(editor(&h).sketch.as_ref().unwrap().host, PlaneRef::Plane(REF_LEVEL));
    rectangle(&mut h, P2(450.0, 50.0), P2(700.0, 250.0));
    assert_eq!(editor(&h).sketch.as_ref().unwrap().sketch.lines.len(), 4, "{}", h.state().status.text);
    button(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching(), "{}", h.state().status.text);
    let (lo, hi) = boxes(&h)[1];
    assert!(near(lo, [450.0, 50.0, 0.0], 20.0) && near(hi, [700.0, 250.0, 250.0], 20.0), "{lo:?} {hi:?}");
    // Back faces -x: in Left (looking +x) its own x runs the way the picture's does not; what is clicked is where it lands.
    view(&mut h, Some(Which::Elevation(Side::Left)));
    let back = editor(&h).planes.iter().find(|p| p.name == "Back").unwrap().guid;
    editor_mut(&mut h).views.set_work_plane(PlaneRef::Plane(back));
    editor_mut(&mut h).let_form_go();
    h.run();
    button(&mut h, "Extrusion");
    let f = frame(&h);
    assert!(f.z[0] < -0.99, "Back's normal is -x: {:?}", f.z);
    // Two corners clicked at family points (x -500, y 200 and 500, z 100 and 400), wherever they are in Back's own axes.
    let to_plane = |p: [f64; 3]| {
        let d: [f64; 3] = std::array::from_fn(|i| p[i] - f.origin[i]);
        P2(d[0] * f.x[0] + d[1] * f.x[1] + d[2] * f.x[2], d[0] * f.y[0] + d[1] * f.y[1] + d[2] * f.y[2])
    };
    rectangle(&mut h, to_plane([-500.0, 200.0, 100.0]), to_plane([-500.0, 500.0, 400.0]));
    type_into(&mut h, "Depth", "50");
    button(&mut h, "Finish Edit Mode");
    let (lo, hi) = boxes(&h)[2];
    assert!(near([lo[1], lo[2]], [200.0, 100.0], 15.0) && near([hi[1], hi[2]], [500.0, 400.0], 15.0), "{lo:?} {hi:?}");
    assert!(near([lo[0], hi[0]], [-550.0, -500.0], 1e-6), "50 along -x from Back: {lo:?} {hi:?}");
}

#[test]
fn go_to_view_offers_the_views_that_see_the_work_plane_flat() {
    let mut h = open();
    view(&mut h, Some(Which::Plan));
    editor_mut(&mut h).views.set_work_plane(PlaneRef::Plane(CENTER_FRONT_BACK));
    button(&mut h, "Extrusion");
    // The one Go To View, the Work Plane dialog's (T12): the views that see the plane flat, then {3D}.
    assert!(!editor(&h).sketching(), "asked first");
    let go = editor(&h).views.go_to.clone().expect("Go To View");
    assert_eq!(go.views, [Some(Which::Elevation(Side::Back)), Some(Which::Elevation(Side::Front)), None]);
    press(&mut h, "Elevation: Front");
    press(&mut h, "Open View");
    assert!(editor(&h).sketching());
    assert_eq!(editor(&h).views.shown, Some(Which::Elevation(Side::Front)));
    assert_eq!(editor(&h).sketch.as_ref().unwrap().host, PlaneRef::Plane(CENTER_FRONT_BACK));
}

#[test]
fn an_extrusions_end_drags_by_its_handle_unless_it_is_tied() {
    let mut h = open();
    view(&mut h, Some(Which::Elevation(Side::Front)));
    // A void box of numbers: its End drags.
    h.get_by_role_and_label(Role::Button, "Void Forms").click();
    h.run();
    press(&mut h, "Void Extrusion");
    // Drawn in Front on Center (Front/Back): a rectangle 200 to 800 across, 100 to 300 up.
    rectangle(&mut h, P2(200.0, 100.0), P2(800.0, 300.0));
    button(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching(), "{}", h.state().status.text);
    assert!(editor(&h).draft_family().unwrap().forms[1].void);
    // In Left, Center (Front/Back) is seen edge-on: its End's handle dragged 200 further along its normal (-y).
    view(&mut h, Some(Which::Elevation(Side::Left)));
    editor_mut(&mut h).select_form(1);
    h.run();
    let f = editor(&h).draft_family().unwrap();
    let to = match &f.forms[1].to {
        Expr::Number(x) => *x,
        e => panic!("{e:?}"),
    };
    let end = [500.0, -to, 200.0];
    let (a, b) = (screen(&h, end), screen(&h, [end[0], end[1] - 200.0, end[2]]));
    drag_screen(&mut h, a, b, PointerButton::Primary);
    let now = match &editor(&h).draft_family().unwrap().forms[1].to {
        Expr::Number(x) => *x,
        e => panic!("{e:?}"),
    };
    assert!((now - (to + 200.0)).abs() < 15.0, "{to} to {now}");
    // The box's End is `Height`: its drag changes Height for the type, the End still `Height`.
    view(&mut h, Some(Which::Elevation(Side::Front)));
    editor_mut(&mut h).select_form(0);
    h.run();
    let (a, b) = (screen(&h, [200.0, 0.0, 600.0]), screen(&h, [200.0, 0.0, 900.0]));
    drag_screen(&mut h, a, b, PointerButton::Primary);
    let height = editor(&h).draft_family().unwrap().types["T"].get("Height").and_then(|v| v.as_f64());
    assert!(height.is_some_and(|x| (x - 900.0).abs() < 15.0), "{height:?} {}", h.state().status.text);
    assert_eq!(editor(&h).draft_family().unwrap().forms[0].to, Expr::Formula("Height".into()));
}

/// Sketch mode with a rectangle drawn in plan, a revolve with its axis in an elevation, and the forms finished in {3D}, saved
/// where `BIMCRAFT_F5_DUMP` says (only then).
#[test]
fn family_sketch_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_F5_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let mut h = app(FAMILY);
    h.set_size(vec2(1600.0, 1000.0));
    h.state_mut().edit_family("Box");
    h.run();
    let save = |h: &mut Harness<BimApp>, name: &str| {
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("f5-{name}.png"))).unwrap();
    };
    view(&mut h, Some(Which::Plan));
    button(&mut h, "Extrusion");
    rectangle(&mut h, P2(-1000.0, -800.0), P2(-500.0, -400.0));
    save(&mut h, "sketch-rectangle-plan");
    // A line from the box's corner, its end about to snap onto Back's trace; then Chain turned off in the Options Bar.
    button(&mut h, "Line");
    click_plane(&mut h, P2(400.0, 300.0));
    let near = screen(&h, [-494.0, 120.0, 0.0]);
    h.hover_at(near);
    save(&mut h, "snapping");
    pick(&mut h, Role::CheckBox, "Chain");
    h.hover_at(near);
    save(&mut h, "options-chain");
    pick(&mut h, Role::CheckBox, "Chain");
    key(&mut h, Key::Escape);
    button(&mut h, "Finish Edit Mode");
    view(&mut h, Some(Which::Elevation(Side::Front)));
    editor_mut(&mut h).let_form_go();
    h.run();
    button(&mut h, "Revolve");
    rectangle(&mut h, P2(800.0, 0.0), P2(1000.0, 500.0));
    button(&mut h, "Axis Line");
    click_plane(&mut h, P2(700.0, 0.0));
    click_plane(&mut h, P2(700.0, 700.0));
    save(&mut h, "revolve-axis-elevation");
    button(&mut h, "Finish Edit Mode");
    view(&mut h, None);
    save(&mut h, "finished-3d");
}

/// Two clicks at `pos` in one frame: a double click.
pub(super) fn double_click_at(h: &mut Harness<BimApp>, pos: Pos2) {
    // Let the last clicks age first: a third click within 600 ms of two others is a triple.
    h.run_steps(15);
    h.hover_at(pos);
    h.run();
    for pressed in [true, false, true, false] {
        h.event(egui::Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run();
}

#[test]
fn a_line_drawn_near_a_reference_plane_snaps_onto_it_and_its_marker_shows() {
    let mut h = open();
    view(&mut h, Some(Which::Plan));
    button(&mut h, "Extrusion");
    button(&mut h, "Line");
    // Back stands at x -500: a click 6 mm off it lands on it.
    let at = screen(&h, [-506.0, -300.0, 0.0]);
    h.hover_at(at);
    h.run();
    assert!(editor(&h).sketch.as_ref().unwrap().snapped().is_some(), "a marker where it snaps");
    click_plane(&mut h, P2(-506.0, -300.0));
    click_plane(&mut h, P2(-1000.0, -300.0));
    let s = editor(&h).sketch.as_ref().unwrap();
    assert_eq!(s.sketch.lines.len(), 1);
    assert_eq!(s.sketch.lines[0].start().0, -500.0, "exactly on Back: {:?}", s.sketch.lines[0]);
    // The box's corner, an end of its edges on Ref. Level.
    click_plane(&mut h, P2(-1000.0, -300.0));
    let s = editor_mut(&mut h).sketch.as_mut().unwrap();
    s.points.clear();
    click_plane(&mut h, P2(404.0, 296.0));
    assert_eq!(editor(&h).sketch.as_ref().unwrap().points, [P2(400.0, 300.0)]);
}

#[test]
fn chain_off_starts_each_line_afresh_and_is_kept_for_the_session() {
    let mut h = open();
    view(&mut h, Some(Which::Plan));
    button(&mut h, "Extrusion");
    button(&mut h, "Line");
    pick(&mut h, Role::CheckBox, "Chain");
    for q in [P2(-1000.0, -800.0), P2(-600.0, -800.0), P2(-600.0, -500.0)] {
        click_plane(&mut h, q);
    }
    assert_eq!(editor(&h).sketch.as_ref().unwrap().sketch.lines.len(), 1, "the third click begins a new line");
    button(&mut h, "Cancel Edit Mode");
    button(&mut h, "Extrusion");
    button(&mut h, "Line");
    assert!(!editor(&h).sketch.as_ref().unwrap().chain, "off still, the next sketch");
    for q in [P2(-1000.0, -800.0), P2(-600.0, -800.0), P2(-600.0, -500.0), P2(-1000.0, -500.0)] {
        click_plane(&mut h, q);
    }
    assert_eq!(editor(&h).sketch.as_ref().unwrap().sketch.lines.len(), 2);
}

#[test]
fn a_double_click_on_a_form_sketches_it_again_and_a_mesh_says_it_has_no_sketch() {
    let mut h = open();
    view(&mut h, Some(Which::Elevation(Side::Front)));
    let at = screen(&h, [200.0, 0.0, 300.0]);
    double_click_at(&mut h, at);
    assert_eq!(editor(&h).sketch.as_ref().map(|s| s.index), Some(Some(0)), "{}", h.state().status.text);
    assert!(h.query_all_by_label("Modify | Edit Extrusion").count() > 0);
    button(&mut h, "Cancel Edit Mode");
    view(&mut h, None);
    let at = screen(&h, [200.0, 150.0, 600.0]);
    double_click_at(&mut h, at);
    assert_eq!(editor(&h).sketch.as_ref().map(|s| s.index), Some(Some(0)), "in {{3D}} too");
    button(&mut h, "Cancel Edit Mode");
    // A form brought as triangles: no sketch, said.
    let mut s = Session::new();
    s.script(r#"family {"name": "Mesh", "category": "generic", "types": {"T": {}}, "forms": [{"mesh": [[[0, 0, 0], [800, 0, 0], [0, 800, 0]], [[0, 0, 0], [0, 800, 0], [0, 0, 800]], [[0, 0, 0], [0, 0, 800], [800, 0, 0]], [[800, 0, 0], [0, 0, 800], [0, 800, 0]]]}]}"#).unwrap();
    let mut h = Harness::builder()
        .with_accessibility_check(false)
        .allow_missing_glyphs()
        .with_size([1600.0, 1200.0])
        .with_max_steps(32)
        .with_step_dt(0.05)
        .renderer(Pictures::default())
        .build_ui_state(|ui, app: &mut BimApp| app.show(ui), BimApp::new(s));
    h.run();
    h.state_mut().edit_family("Mesh");
    h.run();
    view(&mut h, Some(Which::Plan));
    let at = screen(&h, [200.0, 200.0, 0.0]);
    double_click_at(&mut h, at);
    assert!(!editor(&h).sketching());
    assert!(h.state().status.text.contains("mesh"), "{}", h.state().status.text);
}

#[test]
fn pick_lines_in_3d_picks_a_forms_edge_onto_the_work_plane_and_refuses_one_square_to_it() {
    let mut h = open();
    view(&mut h, None);
    button(&mut h, "Extrusion");
    button(&mut h, "Pick Lines");
    // The box's top front edge, 600 up: seen square on to Ref. Level, the line along its front.
    let at = screen(&h, [200.0, 0.0, 600.0]);
    click_at(&mut h, at);
    let lines = editor(&h).sketch.as_ref().unwrap().sketch.lines.clone();
    assert_eq!(lines.len(), 1, "{}", h.state().status.text);
    let ends = [lines[0].start(), lines[0].end()];
    assert!(ends.contains(&P2(0.0, 0.0)) && ends.contains(&P2(400.0, 0.0)), "{ends:?}");
    // An upright edge has no line on Ref. Level: said, nothing added.
    let at = screen(&h, [400.0, 0.0, 300.0]);
    click_at(&mut h, at);
    assert_eq!(editor(&h).sketch.as_ref().unwrap().sketch.lines.len(), 1);
    assert!(h.state().status.text.contains("square to the work plane"), "{}", h.state().status.text);
}

/// Sketch mode's Work Plane > Set (T12): the Work Plane dialog for the sketch; a plane the view sees edge-on asks Go To View,
/// and the sketch goes onto it in the view opened, its lines with it.
#[test]
fn set_in_sketch_mode_puts_the_sketch_on_another_plane_through_the_work_plane_dialog() {
    let mut h = open();
    view(&mut h, Some(Which::Elevation(Side::Front)));
    button(&mut h, "Extrusion");
    rectangle(&mut h, P2(100.0, 100.0), P2(300.0, 400.0));
    let lines = editor(&h).sketch.as_ref().unwrap().sketch.lines.clone();
    assert_eq!(editor(&h).sketch.as_ref().unwrap().host, PlaneRef::Plane(CENTER_FRONT_BACK));
    // Set's the topmost of the labels: the Work Plane panel's, on the contextual tab.
    let at = h.get_all_by_label("Set").map(|n| n.rect()).min_by(|a, b| a.top().total_cmp(&b.top())).expect("Set").center();
    click_at(&mut h, at);
    assert!(editor(&h).views.dialog.is_some(), "the Work Plane dialog");
    assert!(h.query_by_label("Reference Plane : Center (Front/Back)").is_some(), "Current: the sketch's plane");
    let back = editor(&h).planes.iter().find(|p| p.name == "Back").map(|p| p.guid).unwrap();
    if let Some(d) = editor_mut(&mut h).views.dialog.as_mut() {
        d.chosen = PlaneRef::Plane(back);
    }
    h.run();
    press(&mut h, "OK");
    // Back stands across Front: Go To View, Left.
    assert!(editor(&h).views.go_to.is_some());
    press(&mut h, "Elevation: Left");
    press(&mut h, "Open View");
    let s = editor(&h).sketch.as_ref().expect("still sketching");
    assert_eq!((s.host, editor(&h).views.shown), (PlaneRef::Plane(back), Some(Which::Elevation(Side::Left))));
    assert_eq!(s.sketch.lines, lines, "its lines, in the plane's own axes, go with it");
    assert_eq!(editor(&h).views.work_plane(), PlaneRef::Plane(back));
}

/// Annotate > Filled Region: sketch mode on Ref. Level in the plan; Finish makes a region symbol of the loops, selected, and
/// refuses lines that don't close, saying so.
#[test]
fn annotates_filled_region_sketches_a_region_symbol_of_closed_loops() {
    let mut h = open();
    view(&mut h, Some(Which::Ceiling));
    topmost(&mut h, "Annotate");
    topmost(&mut h, "Filled Region");
    assert!(editor(&h).sketching());
    assert_eq!(editor(&h).views.shown, Some(Which::Ceiling), "a plan already shown stays");
    assert!(h.query_all_by_label("Create Filled Region Boundary").count() > 0, "its contextual tab");
    assert!(h.query_by_label("Depth").is_none(), "no depth for a region");
    // An open line is refused, the draft as it was.
    click_plane(&mut h, P2(-900.0, -700.0));
    click_plane(&mut h, P2(-600.0, -700.0));
    button(&mut h, "Finish Edit Mode");
    assert!(editor(&h).sketching(), "still sketching");
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert!(editor(&h).draft_family().unwrap().symbols.is_empty());
    // A rectangle with a hole in it.
    editor_mut(&mut h).sketch.as_mut().unwrap().sketch.lines.clear();
    rectangle(&mut h, P2(-1000.0, -800.0), P2(-400.0, -200.0));
    rectangle(&mut h, P2(-800.0, -600.0), P2(-600.0, -400.0));
    button(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching(), "{}", h.state().status.text);
    let f = editor(&h).draft_family().unwrap();
    assert_eq!(f.symbols.len(), 1);
    let r = f.symbols[0].fill.as_ref().expect("a fill");
    assert_eq!(r.sketch.len(), 8, "the outline's lines and its hole's");
    assert_eq!(r.pattern, None, "solid");
    let shape = r.shape(&mut |e| if let Expr::Number(x) = e { Ok(*x) } else { Err(String::new()) }).unwrap();
    assert_eq!((shape.regions.len(), shape.regions[0].holes.len()), (1, 1), "the outline and its hole");
    let xs: Vec<f64> = shape.regions[0].outer.iter().map(|p| p.0).collect();
    assert!(xs.iter().all(|x| (x + 1000.0).abs() < 15.0 || (x + 400.0).abs() < 15.0), "{xs:?}");
    assert_eq!(editor(&h).selected_symbol(), Some(0), "made selected");
    assert!(h.query_all_by_label("Modify | Symbols").count() > 0);
    // Edit Boundary sketches its loops again; Cancel leaves it as it was, selected.
    button(&mut h, "Edit Boundary");
    assert!(editor(&h).sketching());
    assert_eq!(editor(&h).sketch.as_ref().unwrap().sketch.lines.len(), 8);
    button(&mut h, "Cancel Edit Mode");
    assert_eq!(editor(&h).draft_family().unwrap(), f);
    assert_eq!(editor(&h).selected_symbol(), Some(0));
}

/// A selected symbol's Properties: a region's type, and any symbol's colour.
#[test]
fn a_symbols_properties_pick_a_regions_type_and_set_a_colour() {
    let mut h = open();
    view(&mut h, Some(Which::Plan));
    topmost(&mut h, "Annotate");
    topmost(&mut h, "Filled Region");
    rectangle(&mut h, P2(-1000.0, -800.0), P2(-400.0, -200.0));
    button(&mut h, "Finish Edit Mode");
    assert_eq!(editor(&h).selected_symbol(), Some(0));
    // Pick a filled region type from the project's.
    topmost(&mut h, "Type Selector");
    topmost(&mut h, "Diagonal Up");
    let symbol = |h: &Harness<BimApp>| editor(h).draft_family().unwrap().symbols[0].clone();
    assert_eq!(symbol(&h).fill.unwrap().type_name.as_deref(), Some("Diagonal Up"));
    // Its colour: By Category, until unticked; then the picker's.
    assert_eq!(symbol(&h).color, None);
    h.get_by_label("By Category 1").click();
    h.run();
    assert_eq!(symbol(&h).color, Some([0, 0, 0]));
    h.get_by_label("By Category 1").click();
    h.run();
    assert_eq!(symbol(&h).color, None, "By Category again");
    // A line's too.
    topmost(&mut h, "Annotate");
    topmost(&mut h, "Symbolic Line");
    super::family_views::click_family(&mut h, [-900.0, 300.0, 0.0]);
    super::family_views::click_family(&mut h, [-500.0, 300.0, 0.0]);
    assert_eq!(editor(&h).selected_symbol(), Some(1));
    h.get_by_label("By Category 2").click();
    h.run();
    assert_eq!(editor(&h).draft_family().unwrap().symbols[1].color, Some([0, 0, 0]));
}

/// A drag from `a` to `b` on the plane (its own axes), the button let go there.
fn drag_plane(h: &mut Harness<BimApp>, a: P2, b: P2) {
    use egui::{Event, Modifiers, PointerButton};
    let (from, to) = (screen(h, frame(h).point(a, 0.0)), screen(h, frame(h).point(b, 0.0)));
    h.hover_at(from);
    h.run();
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run();
    for t in [0.25, 0.5, 0.75, 1.0] {
        h.hover_at(from + (to - from) * t);
        h.run();
    }
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run();
}

/// In sketch mode with Modify, a drag from nothing boxes the sketch's lines as the project's sketch does: from the left the
/// lines wholly inside, from the right those it touches too; a click picks one again.
#[test]
fn a_box_in_sketch_mode_picks_lines_as_the_projects_sketch_does() {
    let mut h = open();
    view(&mut h, Some(Which::Plan));
    button(&mut h, "Extrusion");
    rectangle(&mut h, P2(-1000.0, -800.0), P2(-600.0, -500.0));
    rectangle(&mut h, P2(-400.0, -800.0), P2(0.0, -500.0));
    editor_mut(&mut h).sketch.as_mut().unwrap().set_tool(None, false);
    h.run();
    let picked = |h: &Harness<BimApp>| editor(h).sketch.as_ref().unwrap().sketch.picked.iter().copied().collect::<Vec<_>>();
    // Left to right round the first rectangle: its four lines, none of the second's.
    drag_plane(&mut h, P2(-1100.0, -900.0), P2(-500.0, -400.0));
    assert_eq!(picked(&h), vec![0, 1, 2, 3]);
    assert!(editor(&h).sketching(), "still sketching");
    // Right to left over the first rectangle's right side and the second's left side: the lines it touches.
    drag_plane(&mut h, P2(-350.0, -700.0), P2(-650.0, -600.0));
    let touched = picked(&h);
    assert_eq!(touched.len(), 2, "{touched:?}");
    assert!(touched.iter().any(|i| *i < 4) && touched.iter().any(|i| *i >= 4), "{touched:?}");
    // A box round nothing lets the pick go.
    drag_plane(&mut h, P2(500.0, 500.0), P2(700.0, 700.0));
    assert!(picked(&h).is_empty());
}

/// The Draw panel of a family's sketch is two rows of shapes, as a project's sketch's is, not three stacked high.
#[test]
fn the_family_sketchs_draw_panel_is_two_rows_as_the_projects() {
    let mut h = open();
    view(&mut h, Some(Which::Plan));
    button(&mut h, "Extrusion");
    let tops: std::collections::BTreeSet<i32> =
        ["Line", "Rectangle", "Circle", "Fillet Arc", "Pick Lines"].iter().map(|l| h.get_by_label(l).rect().top().round() as i32).collect();
    assert_eq!(tops.len(), 2, "{tops:?}");
}

/// Filled regions of every kind of sketch, driven as a user does: an outline with a round hole and an island in it, a
/// polygon, a region edited (its circle still a circle), refused while a line is left open or two loops cross (its lines
/// marked, the draft as it was), and its type changed. With `BIMCRAFT_REGION_DUMP` set, each step's window is saved there.
#[test]
fn regions_of_every_kind_are_sketched_edited_refused_and_retyped() {
    use bimcraft_core::curves::Curve;
    let dump = std::env::var("BIMCRAFT_REGION_DUMP").ok();
    // Saved pictures need the card's renderer, which `app` builds; `open`'s keeps pictures of textures only.
    let mut h = match dump {
        Some(_) => {
            let mut h = app(FAMILY);
            h.set_size(vec2(1600.0, 1000.0));
            h.state_mut().edit_family("Box");
            h.run();
            h
        }
        None => open(),
    };
    let save = |h: &mut Harness<BimApp>, name: &str| {
        h.run();
        if let Some(folder) = &dump {
            std::fs::create_dir_all(folder).unwrap();
            h.render().unwrap().save(std::path::Path::new(folder).join(format!("region-{name}.png"))).unwrap();
        }
    };
    let mut n = |e: &Expr| if let Expr::Number(x) = e { Ok(*x) } else { Err(String::from("a number")) };
    let region = |h: &Harness<BimApp>, i: usize| editor(h).draft_family().unwrap().symbols[i].fill.clone().expect("a region");
    view(&mut h, Some(Which::Plan));
    topmost(&mut h, "Annotate");
    topmost(&mut h, "Filled Region");
    // An outline, a round hole in it, and a square island in the hole.
    rectangle(&mut h, P2(-2000.0, -1800.0), P2(-400.0, -200.0));
    button(&mut h, "Circle");
    click_plane(&mut h, P2(-1200.0, -1000.0));
    click_plane(&mut h, P2(-600.0, -1000.0));
    rectangle(&mut h, P2(-1450.0, -1250.0), P2(-950.0, -750.0));
    save(&mut h, "1-sketch-hole-island");
    button(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching(), "{}", h.state().status.text);
    let shape = region(&h, 0).shape(&mut n).unwrap();
    assert_eq!(shape.regions.len(), 2, "the outline less its hole, and the island");
    assert_eq!(shape.regions.iter().map(|r| r.holes.len()).sum::<usize>(), 1);
    save(&mut h, "2-finished-hole-island");
    // A second region, a hexagon.
    topmost(&mut h, "Annotate");
    topmost(&mut h, "Filled Region");
    button(&mut h, "Inscribed Polygon");
    click_plane(&mut h, P2(800.0, -1000.0));
    click_plane(&mut h, P2(1400.0, -1000.0));
    button(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching(), "{}", h.state().status.text);
    assert_eq!(region(&h, 1).sketch.len(), 6);
    save(&mut h, "3-hexagon");
    // The first edited again: its circle comes back a circle, every line with its GUID.
    editor_mut(&mut h).select_symbol(0);
    h.run();
    button(&mut h, "Edit Boundary");
    let lines = editor(&h).sketch.as_ref().unwrap().sketch.lines.clone();
    assert_eq!(lines.len(), 9);
    assert!(lines.iter().any(|l| matches!(l.curve, Curve::Circle { .. })), "the hole is a circle still");
    // A line left open: refused, marked, still sketching.
    button(&mut h, "Line");
    click_plane(&mut h, P2(-200.0, 300.0));
    click_plane(&mut h, P2(400.0, 900.0));
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    button(&mut h, "Finish Edit Mode");
    assert!(editor(&h).sketching(), "still sketching");
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert!(!editor(&h).sketch.as_ref().unwrap().sketch.wrong.is_empty(), "the open line marked");
    save(&mut h, "4-refused-open");
    // Boxed from the right and deleted, the region finishes again.
    drag_plane(&mut h, P2(200.0, 500.0), P2(0.0, 700.0));
    assert_eq!(editor(&h).sketch.as_ref().unwrap().sketch.picked.len(), 1);
    key(&mut h, Key::Delete);
    // Two loops crossing: refused too.
    rectangle(&mut h, P2(-700.0, -500.0), P2(100.0, 300.0));
    key(&mut h, Key::Escape);
    button(&mut h, "Finish Edit Mode");
    assert!(editor(&h).sketching());
    assert!(h.state().status.error, "{}", h.state().status.text);
    save(&mut h, "5-refused-crossing");
    let before = region(&h, 0);
    button(&mut h, "Cancel Edit Mode");
    assert_eq!(region(&h, 0), before, "Cancel leaves it as it was");
    // Its type changed in Properties: a hatch.
    topmost(&mut h, "Type Selector");
    topmost(&mut h, "Diagonal Up");
    assert_eq!(region(&h, 0).type_name.as_deref(), Some("Diagonal Up"));
    save(&mut h, "6-retyped-hatch");
}

/// The Family Editor's Finish Edit Mode is green and its Cancel Edit Mode red, as the project's are (`crate::finish_button`):
/// counted in the pixels each button's place shows, on a real adapter (none, nothing to look at).
#[test]
fn a_family_sketchs_finish_is_green_and_its_cancel_red_as_the_projects() {
    let mut h = app(FAMILY);
    h.set_size(vec2(1600.0, 1000.0));
    h.state_mut().edit_family("Box");
    h.run();
    view(&mut h, Some(Which::Plan));
    topmost(&mut h, "Annotate");
    topmost(&mut h, "Filled Region");
    h.hover_at(pos2(2.0, 2.0));
    h.run();
    let Ok(picture) = h.render() else { return };
    let ppp = h.ctx.pixels_per_point();
    let inked = |label: &str, ink: fn([u8; 4]) -> bool| {
        let r = h.get_by_label(label).rect();
        let mut n = 0;
        for y in r.top() as u32..r.bottom() as u32 {
            for x in r.left() as u32..r.right() as u32 {
                let (px, py) = ((x as f32 * ppp) as u32, (y as f32 * ppp) as u32);
                if px < picture.width() && py < picture.height() && ink(picture.get_pixel(px, py).0) {
                    n += 1;
                }
            }
        }
        n
    };
    let green = |c: [u8; 4]| c[1] > c[0].saturating_add(40) && c[1] > c[2].saturating_add(40);
    let red = |c: [u8; 4]| c[0] > c[1].saturating_add(60) && c[0] > c[2].saturating_add(60);
    assert!(inked("Finish Edit Mode", green) > 20, "Finish Edit Mode has no green");
    assert!(inked("Cancel Edit Mode", red) > 20, "Cancel Edit Mode has no red");
}
