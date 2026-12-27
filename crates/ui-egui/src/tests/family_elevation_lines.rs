//! Symbolic lines on an upright plane in the family editor: Symbolic Line in an elevation makes one on the view's work plane,
//! its Work Plane row moves it to another, and the elevations that look at it draw it, light it, box it and drag it.
use super::family_box_select::boxed;
use super::family_drag_move::{drag, family, plan_of, square, status};
use super::family_views::{click_family, editor, open, view};
use super::*;
use crate::editor::select_box::Picked;
use bimcraft_core::family::views::{Side, Which};
use bimcraft_core::family::{CENTER_FRONT_BACK, CENTER_LEFT_RIGHT, Expr, PlaneRef};

const FRONT: Which = Which::Elevation(Side::Front);

/// A leaf 900 wide and 2000 high round Center (Front/Back), with an opening line from its foot at the left up to its middle at
/// the right.
fn leaf() -> String {
    format!(
        r#"family {{"name": "Movers", "category": "generic", "types": {{"T": {{}}}}, "symbols": [{{"host": {{"plane": "{CENTER_FRONT_BACK}"}}, "line": [[-300, 100], [300, 1000]]}}], "forms": [{{"sketch": {}, "from": 0, "to": 2000}}]}}"#,
        square(-450, -20, 450, 20, None)
    )
}

fn front() -> Harness<'static, BimApp> {
    let (mut h, _) = open(&leaf(), "Movers");
    view(&mut h, Some(FRONT));
    h
}

/// The symbol's points as numbers.
fn line(h: &Harness<BimApp>) -> Vec<[f64; 2]> {
    let v = |e: &Expr| if let Expr::Number(x) = e { *x } else { f64::NAN };
    family(h).symbols[0].line.iter().map(|p| [v(&p[0]), v(&p[1])]).collect()
}

fn selected(h: &Harness<BimApp>) -> Vec<Picked> {
    editor(h).selection.items().to_vec()
}

#[test]
fn an_elevation_picks_boxes_and_drags_a_line_on_the_plane_it_looks_at() {
    let mut h = front();
    // Off the planes' traces: on nothing else of the family but the leaf's face, which selects nothing.
    let on_it = [200.0, 0.0, 850.0];
    click_family(&mut h, on_it);
    assert_eq!(selected(&h), [Picked::Symbol(0)], "{}", status(&h));
    // Dragged 100 up: its plane's y, not the family's.
    drag(&mut h, on_it, [0.0, 0.0, 100.0], Modifiers::NONE);
    let [a, b] = line(&h)[..] else { panic!("two points") };
    assert!((a[0] + 300.0).abs() < 0.01 && (b[0] - 300.0).abs() < 0.01, "{a:?} {b:?}");
    assert!((b[1] - a[1] - 900.0).abs() < 1e-6 && (a[1] - 200.0).abs() < 20.0, "{a:?} {b:?}");
    assert_eq!(editor(&h).steps(), 1);
    // A box round all of it, clear of the leaf's outline, takes it alone.
    click_family(&mut h, [-1000.0, 0.0, 1500.0]);
    boxed(&mut h, [-370.0, 0.0, 1300.0], [370.0, 0.0, 150.0], Modifiers::NONE);
    assert_eq!(selected(&h), [Picked::Symbol(0)], "{}", status(&h));
}

#[test]
fn a_line_on_an_upright_plane_is_picked_in_no_plan_and_no_elevation_that_sees_its_plane_edge_on() {
    let mut h = front();
    view(&mut h, Some(Which::Elevation(Side::Left)));
    click_family(&mut h, [0.0, 0.0, 550.0]);
    assert!(!selected(&h).contains(&Picked::Symbol(0)));
    let mut h = plan_of(&leaf());
    click_family(&mut h, [200.0, 0.0, 0.0]);
    assert!(!selected(&h).contains(&Picked::Symbol(0)));
}

#[test]
fn symbolic_line_in_an_elevation_makes_one_on_its_work_plane_and_its_row_puts_it_on_another() {
    let mut h = app("");
    h.set_size(vec2(1600., 1000.));
    h.state_mut().new_family(bimcraft_core::family::Category::Generic);
    h.run();
    let host = |h: &Harness<BimApp>, i: usize| family(h).symbols[i].host;
    let add = |h: &mut Harness<BimApp>, a: [f64; 3], b: [f64; 3]| {
        press(h, "Annotate");
        press(h, "Symbolic Line");
        click_family(h, a);
        click_family(h, b);
        for _ in 0..2 {
            h.key_press(egui::Key::Escape);
            h.run();
        }
    };
    view(&mut h, Some(FRONT));
    add(&mut h, [-300.0, 0.0, 200.0], [300.0, 0.0, 900.0]);
    assert_eq!(host(&h, 0), PlaneRef::Plane(CENTER_FRONT_BACK));
    // In the plan, Ref. Level, as ever.
    view(&mut h, Some(Which::Plan));
    add(&mut h, [-300.0, 200.0, 0.0], [300.0, 400.0, 0.0]);
    assert_eq!(host(&h, 1), PlaneRef::default());
    // Its Work Plane row.
    h.state_mut().active_family_mut().unwrap().select_only(Picked::Symbol(1));
    h.run();
    h.get_by_role_and_label(Role::ComboBox, "Work Plane").click();
    h.run();
    press(&mut h, "Reference Plane : Center (Left/Right)");
    assert_eq!(host(&h, 1), PlaneRef::Plane(CENTER_LEFT_RIGHT));
    // Kept by the project it is loaded into.
    press(&mut h, "Load into Project");
    let loaded = &h.state().session.model.families["Family1"];
    assert_eq!(loaded.symbols[0].host, PlaneRef::Plane(CENTER_FRONT_BACK));
    assert_eq!(loaded.symbols[1].host, PlaneRef::Plane(CENTER_LEFT_RIGHT));
}

/// Looking at the result: with `BIMCRAFT_ELEVATION_LINES_DUMP` naming a folder, the family's Front elevation with its opening
/// line selected, light and dark.
#[test]
fn elevation_line_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_ELEVATION_LINES_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, dark) in [("light", false), ("dark", true)] {
        let mut h = app(&leaf());
        h.set_size(vec2(1600.0, 1000.0));
        h.state_mut().edit_family("Movers");
        h.run();
        view(&mut h, Some(FRONT));
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.run();
        click_family(&mut h, [200.0, 0.0, 850.0]);
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("elevation-line-{name}.png"))).unwrap();
    }
}

/// Seen From names a plane's two sides by the views that show them, and a level plane has none.
#[test]
fn seen_from_names_the_views_that_draw_the_line() {
    use bimcraft_core::family::elevation::SeenFrom;
    let mut h = front();
    let on_it = [200.0, 0.0, 850.0];
    click_family(&mut h, on_it);
    let seen_from = |h: &mut Harness<BimApp>, side: &str| {
        h.get_by_role_and_label(Role::ComboBox, "Seen From").click();
        h.run();
        press(h, side);
        h.run();
    };
    seen_from(&mut h, "Back view");
    assert_eq!(family(&h).symbols[0].seen_from, SeenFrom::Back);
    click_family(&mut h, [-1000.0, 0.0, 1500.0]);
    click_family(&mut h, on_it);
    assert!(!selected(&h).contains(&Picked::Symbol(0)), "the front no longer draws it");
    view(&mut h, Some(Which::Elevation(Side::Back)));
    click_family(&mut h, on_it);
    assert_eq!(selected(&h), [Picked::Symbol(0)], "the back does: {}", status(&h));
    // Put back on Ref. Level, the plan's, it has no sides.
    h.get_by_role_and_label(Role::ComboBox, "Work Plane").click();
    h.run();
    press(&mut h, "Level : Ref. Level");
    h.run();
    assert!(h.query_by_role_and_label(Role::ComboBox, "Seen From").is_none());
    assert_eq!(family(&h).symbols[0].seen_from, SeenFrom::Both);
}

/// A plane's name longer than its Work Plane row reads whole in the row's tip.
#[test]
fn a_work_plane_cut_short_reads_whole_in_its_tip() {
    let mut h = front();
    click_family(&mut h, [200.0, 0.0, 850.0]);
    let whole = "Reference Plane : Center (Front/Back)";
    assert_eq!(h.query_all_by_label(whole).count(), 0);
    h.get_by_role_and_label(Role::ComboBox, "Work Plane").hover();
    for _ in 0..40 {
        h.step();
    }
    assert!(h.query_all_by_label(whole).count() > 0, "its tip");
}
