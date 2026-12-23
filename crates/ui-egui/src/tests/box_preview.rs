//! What a selection box would take, were it let go where the pointer is, is lit while it is dragged: in a plan, a section, the
//! 3D view, a sketch, a family's views and the adaptive modeller. Each test drags a box, reads what is lit before the button
//! comes up, and holds it to what letting it go selects.
use super::family_box_select::{plan, selected};
use super::family_views::editor;
use super::*;

/// A primary drag on screen from `a` to `b` with `mods` held: what `lit` reads with the button still down, then let go.
fn boxed<T>(h: &mut Harness<BimApp>, a: Pos2, b: Pos2, mods: Modifiers, lit: impl Fn(&BimApp) -> T) -> T {
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: mods };
    h.event(Event::ModifiersChanged(mods));
    h.hover_at(a);
    h.run();
    h.event(button(a, true));
    h.run();
    for t in [0.25, 0.5, 0.75, 1.0] {
        h.hover_at(a + (b - a) * t);
        h.run();
    }
    let seen = lit(h.state());
    h.event(button(b, false));
    h.run();
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run();
    seen
}

fn sorted(mut v: Vec<Id>) -> Vec<Id> {
    v.sort_unstable();
    v
}

fn selection(h: &Harness<BimApp>) -> Vec<Id> {
    sorted(h.state().selection.clone())
}

fn on_sheet(app: &BimApp) -> Vec<Id> {
    sorted(app.canvas.boxed.clone())
}

#[test]
fn in_a_plan_a_window_and_a_crossing_light_what_letting_them_go_selects() {
    let mut h = app(SAMPLE);
    let (a, b) = (h.state().screen(P2(9400.0, 4200.0)), h.state().screen(P2(11400.0, 6000.0)));
    let window = boxed(&mut h, a, b, Modifiers::NONE, on_sheet);
    assert!(!window.is_empty());
    assert_eq!(window, selection(&h), "a window");
    assert!(h.state().canvas.boxed.is_empty(), "let go, nothing is lit but the selection");
    key(&mut h, Key::Escape);
    let crossing = boxed(&mut h, b, a, Modifiers::NONE, on_sheet);
    assert_eq!(crossing, selection(&h), "a crossing");
    assert!(crossing.len() > window.len(), "it takes what it touches too");
}

#[test]
fn ctrl_lights_what_the_box_adds_and_shift_what_it_takes_away() {
    let mut h = app_at(&format!("{COLUMNS}\nwall {{\"points\": [[0,0],[8000,0]]}}\nwall {{\"points\": [[0,6000],[8000,6000]]}}"), 0.05);
    let cols = ids(&h, "column");
    click(&mut h, P2(2000.0, 3000.0));
    assert_eq!(h.state().selection, [cols[0]]);
    let (a, b) = (h.state().screen(P2(1000.0, 4500.0)), h.state().screen(P2(7000.0, 1500.0)));
    assert_eq!(boxed(&mut h, a, b, Modifiers::COMMAND, on_sheet), [cols[1]], "the first is selected already");
    assert_eq!(selection(&h), sorted(cols.clone()));
    // With Shift over both, both go; a box of what isn't selected would change nothing, and lights nothing.
    assert_eq!(boxed(&mut h, a, b, Modifiers::SHIFT, on_sheet), sorted(cols.clone()));
    assert!(h.state().selection.is_empty());
    assert!(boxed(&mut h, a, b, Modifiers::SHIFT, on_sheet).is_empty());
}

#[test]
fn a_group_in_the_box_lights_its_members() {
    let mut h = app_at(&format!("{COLUMNS}\nwall {{\"points\": [[0,0],[8000,0]]}}\nwall {{\"points\": [[0,6000],[8000,6000]]}}"), 0.05);
    let cols = ids(&h, "column");
    h.state_mut().run("create_group", json!({"ids": cols}));
    h.state_mut().selection.clear();
    h.run();
    let (a, b) = (h.state().screen(P2(1000.0, 4500.0)), h.state().screen(P2(7000.0, 1500.0)));
    let lit = boxed(&mut h, a, b, Modifiers::NONE, on_sheet);
    assert!(cols.iter().all(|c| lit.contains(c)), "{lit:?}");
    assert_eq!(h.state().selection.len(), 1, "the group is what is selected");
    assert!(!cols.contains(&h.state().selection[0]));
}

#[test]
fn picking_a_railings_host_lights_the_one_the_box_would_take() {
    use crate::canvas::{BoxTakes, box_lights};
    let h = app(&format!("{BOX}\nfloor {{}}\nfloor {{\"offset\": 500}}"));
    let m = &h.state().session.model;
    let (walls, floors) = (ids(&h, "wall"), ids(&h, "floor"));
    let found = [walls.clone(), floors.clone()].concat();
    assert_eq!(box_lights(m, &[], &found, BoxTakes::Host, Modifiers::NONE), [floors[0]], "the first that can be one");
    assert_eq!(box_lights(m, &walls, &found, BoxTakes::Selects, Modifiers::NONE), floors, "a selection box adds the rest");
    assert_eq!(box_lights(m, &walls, &found, BoxTakes::Joins, Modifiers::NONE), found, "Edit Group's takes all of it");
}

#[test]
fn a_box_left_by_a_change_of_view_lights_nothing_once_the_button_is_up() {
    let mut h = app(SAMPLE);
    let (a, b) = (h.state().screen(P2(11400.0, 6000.0)), h.state().screen(P2(9400.0, 4200.0)));
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.hover_at(a);
    h.run();
    h.event(button(a, true));
    h.run();
    h.hover_at(b);
    h.run();
    assert!(!h.state().canvas.boxed.is_empty(), "dragged");
    // The view is left with the box in hand, the button comes up over another, and the first comes back.
    let plan = h.state().sheet;
    h.state_mut().open_3d(None);
    h.run();
    h.event(button(b, false));
    h.run();
    h.state_mut().open_sheet(plan);
    h.run();
    h.hover_at(b + vec2(10.0, 10.0));
    h.run();
    assert!(h.state().canvas.boxed.is_empty() && h.state().orbit.boxed.is_empty());
}

#[test]
fn a_box_left_by_a_change_of_view_is_gone_when_the_view_comes_back() {
    let mut h = app(SAMPLE);
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let lit = |h: &Harness<BimApp>| h.state().canvas.boxed.len() + h.state().orbit.boxed.len();
    let plan = h.state().sheet;
    let show = |app: &mut BimApp, solid: bool| if solid { app.open_3d(None) } else { app.open_sheet(plan) };
    let mut left = Vec::new();
    for solid in [false, true] {
        show(h.state_mut(), solid);
        h.run_steps(4);
        // From the right, a crossing: what it touches is lit.
        let at = |p: [f64; 2]| if solid { h.state().screen3([p[0], p[1], 1500.0]) } else { h.state().screen(P2(p[0], p[1])) };
        let (p, q) = (at([11400.0, 6000.0]), at([9400.0, 4200.0]));
        let (from, to) = if p.x > q.x { (p, q) } else { (q, p) };
        h.hover_at(from);
        h.run();
        h.event(button(from, true));
        h.run();
        h.hover_at(to);
        h.run_steps(3);
        assert!(lit(&h) > 0, "dragged, solid {solid}");
        // The button comes up over the other view; back in the first, it goes down again and hasn't moved yet.
        show(h.state_mut(), !solid);
        h.run_steps(2);
        h.event(button(to, false));
        h.run_steps(2);
        show(h.state_mut(), solid);
        h.run_steps(2);
        h.event(button(to, true));
        h.run_steps(2);
        left.push(lit(&h));
        h.event(button(to, false));
        h.run_steps(2);
        h.state_mut().selection.clear();
    }
    assert_eq!(left, [0, 0], "in the plan, in 3D");
}

#[test]
fn a_zoom_under_a_resting_pointer_lights_what_the_box_takes_now() {
    let mut h = app(SAMPLE);
    let (a, b) = (h.state().screen(P2(9400.0, 4200.0)), h.state().screen(P2(11400.0, 6000.0)));
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.hover_at(a);
    h.run();
    h.event(button(a, true));
    h.run();
    h.hover_at(b);
    h.run();
    let before = on_sheet(h.state());
    // The view zoomed far out: the same pixels hold more of the plan.
    let level = h.state().session.model.levels()[0].0;
    h.state_mut().canvas.zoom(level, 0.3);
    h.run_steps(4);
    let zoomed = on_sheet(h.state());
    assert_ne!(zoomed, before);
    h.event(button(b, false));
    h.run();
    assert_eq!(zoomed, selection(&h), "and what is lit is what letting it go takes");
}

#[test]
fn a_section_and_the_3d_view_light_what_the_box_takes() {
    let mut h = app(&format!("{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}"));
    browse(&mut h, "Section 1");
    let (a, b) = (h.state().screen(P2(1400.0, 1400.0)), h.state().screen(P2(600.0, 1600.0)));
    let lit = boxed(&mut h, a, b, Modifiers::NONE, on_sheet);
    assert_eq!((lit.len(), &lit), (2, &selection(&h)), "in a section");
    key(&mut h, Key::Escape);
    press(&mut h, "Default 3D View");
    let (a, b) = (h.state().screen3([4500.0, 0.0, 1500.0]), h.state().screen3([3500.0, 0.0, 1500.0]));
    let lit = boxed(&mut h, a + vec2(0.0, -10.0), b + vec2(0.0, 10.0), Modifiers::NONE, |app| sorted(app.orbit.boxed.clone()));
    assert_eq!((lit.len(), &lit), (1, &selection(&h)), "in 3D");
    assert!(h.state().orbit.boxed.is_empty());
}

#[test]
fn a_familys_plan_lights_what_the_box_takes() {
    let mut h = plan();
    let at = |h: &Harness<BimApp>, p| editor(h).views.screen_of(p).expect("a view shown");
    let (a, b) = (at(&h, [-400.0, 500.0, 0.0]), at(&h, [-1400.0, 300.0, 0.0]));
    let lit = |app: &BimApp| {
        let mut v = app.active_family().expect("a family").views.boxed.clone();
        v.sort();
        v
    };
    let taken = boxed(&mut h, a, b, Modifiers::NONE, lit);
    assert_eq!((taken.len(), &taken), (2, &selected(&h)));
    assert!(boxed(&mut h, a, b, Modifiers::COMMAND, lit).is_empty(), "both are selected already");
    assert_eq!(boxed(&mut h, a, b, Modifiers::SHIFT, lit), taken, "what Shift takes away");
    assert!(selected(&h).is_empty());
}

#[test]
fn a_sketchs_lines_are_lit_in_a_plan_and_in_3d() {
    let lines = |app: &BimApp| app.canvas.boxed_lines.borrow().clone();
    let picked = |h: &Harness<BimApp>| h.state().sketch.as_ref().map(|s| s.picked.iter().copied().collect::<Vec<_>>()).unwrap_or_default();
    for in_3d in [false, true] {
        let mut h = app(&format!("{BOX}\nfloor {{\"offset\": 200}}"));
        let floor = ids(&h, "floor")[0];
        if in_3d {
            press(&mut h, "Default 3D View");
        }
        h.state_mut().selection = vec![floor];
        h.run();
        press(&mut h, "Modify | Floors");
        press(&mut h, "Edit Boundary");
        h.run_steps(4);
        key(&mut h, Key::Escape);
        let at = |h: &Harness<BimApp>, p: P2| if in_3d { h.state().screen3([p.0, p.1, 200.0]) } else { h.state().screen(p) };
        let south =
            h.state().sketch.as_ref().expect("a sketch").lines.iter().map(|l| l.middle()).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        // From the right over the middle of the south line: that one.
        let mid = at(&h, south);
        let lit = boxed(&mut h, mid + vec2(12.0, -12.0), mid + vec2(-12.0, 12.0), Modifiers::NONE, lines);
        assert_eq!((lit.len(), &lit), (1, &picked(&h)), "in 3D: {in_3d}");
        assert!(h.state().canvas.boxed_lines.borrow().is_empty());
        // Picked already: a box over it would change nothing.
        assert!(boxed(&mut h, mid + vec2(12.0, -12.0), mid + vec2(-12.0, 12.0), Modifiers::COMMAND, lines).is_empty());
    }
}

#[test]
fn a_sketchs_box_is_lit_and_picks_with_another_plan_beside_it() {
    let mut h = app(&format!("{BOX}\nfloor {{\"offset\": 200}}"));
    let floor = ids(&h, "floor")[0];
    let levels: Vec<Id> = h.state().session.model.levels().iter().map(|(id, _)| *id).collect();
    h.state_mut().open_sheet(Sheet::Plan(levels[1]));
    h.state_mut().open_sheet(Sheet::Plan(levels[0]));
    h.run();
    press(&mut h, "View");
    from_list(&mut h, "Windows", "Tile Views");
    assert_eq!(h.state().arrange, crate::dock::Arrange::Tile);
    h.state_mut().selection = vec![floor];
    h.run();
    press(&mut h, "Modify | Floors");
    press(&mut h, "Edit Boundary");
    h.run_steps(4);
    key(&mut h, Key::Escape);
    let south = h.state().sketch.as_ref().expect("a sketch").lines.iter().map(|l| l.middle()).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    let mid = h.state().screen(south);
    // The plan beside it is drawn each frame too, and no drag is its own: the box stays the active plan's.
    let lit =
        boxed(&mut h, mid + vec2(12.0, -12.0), mid + vec2(-12.0, 12.0), Modifiers::NONE, |app| app.canvas.boxed_lines.borrow().clone());
    let picked: Vec<usize> = h.state().sketch.as_ref().map(|s| s.picked.iter().copied().collect()).unwrap_or_default();
    assert_eq!((lit.len(), &lit), (1, &picked));
}

#[test]
fn the_adaptive_modeller_lights_what_the_box_takes() {
    let mut h = super::adaptive_modelling::two_points();
    let modeller = |app: &BimApp| app.active_family().expect("a family").modeller.boxed.clone();
    let taken = |h: &Harness<BimApp>| h.state().active_family().expect("a family").modeller.selection.clone();
    let on = |h: &Harness<BimApp>, p| h.state().active_family().expect("a family").modeller.screen(p);
    let (a, b) = (on(&h, [0., 0., 0.]), on(&h, [2000., 0., 0.]));
    let (lo, hi) = (a.min(b) - vec2(30., 30.), a.max(b) + vec2(30., 30.));
    let lit = boxed(&mut h, lo, hi, Modifiers::NONE, modeller);
    assert_eq!((lit.len(), &lit), (2, &taken(&h)));
    // Both are selected: with Ctrl the box would add nothing. (With Shift a drag turns the view here.)
    assert!(boxed(&mut h, lo, hi, Modifiers::COMMAND, modeller).is_empty());
    assert_eq!(taken(&h).len(), 2);
}

/// Looking at the result: with `BIMCRAFT_BOX_PREVIEW_DUMP` naming a folder, a plan, a section and the 3D view while a crossing is
/// dragged, light and dark.
#[test]
fn box_preview_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_BOX_PREVIEW_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, theme) in [("light", egui::ThemePreference::Light), ("dark", egui::ThemePreference::Dark)] {
        let mut h = app(&format!("{SAMPLE}\nsection {{\"start\": [-1000, 3000], \"end\": [11000, 3000]}}"));
        h.ctx.set_theme(theme);
        h.run();
        let shoot = |h: &mut Harness<BimApp>, a: Pos2, b: Pos2, what: &str| {
            h.hover_at(a);
            h.run();
            h.event(Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
            h.run();
            for t in [0.5, 1.0] {
                h.hover_at(a + (b - a) * t);
                h.run();
            }
            h.run_steps(4);
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{what}-{name}.png"))).unwrap();
            h.event(Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
            h.run();
            key(h, Key::Escape);
        };
        let (a, b) = (h.state().screen(P2(11400.0, 6000.0)), h.state().screen(P2(6400.0, 2200.0)));
        shoot(&mut h, a, b, "plan");
        browse(&mut h, "Section 1");
        let (a, b) = (h.state().screen(P2(5000.0, 3600.0)), h.state().screen(P2(-600.0, 200.0)));
        shoot(&mut h, a, b, "section");
        press(&mut h, "Default 3D View");
        let mid = h.state().screen3([5000.0, 3500.0, 1500.0]);
        shoot(&mut h, mid + vec2(180.0, 120.0), mid - vec2(40.0, 60.0), "3d");
    }
}
