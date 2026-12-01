//! What stands where the next click would put it: a wall's outline by its type and location line, a door in the wall under the pointer,
//! a column of the type picked.

use bimcraft_core::model::Location;

use super::*;
use crate::app::App;
use crate::options::TypePick;

/// The corners of the outline of a wall from the origin to 1000 mm east.
fn ring(m: &Model, s: &Settings) -> Vec<P2> {
    match wall(m, s, P2(0.0, 0.0), P2(1000.0, 0.0)) {
        Some(Curve::Poly { points, closed: true, .. }) => points,
        other => panic!("not a closed outline: {other:?}"),
    }
}

#[test]
fn a_wall_is_outlined_by_the_thickness_of_its_type_on_the_side_the_location_line_puts_it() {
    let app = App::sample();
    let m = &*app.session.model;
    let name = m.default_type("wall").expect("a default wall type").to_string();
    let t = m.types.wall.get(&name).expect("the type").thickness;
    let mut s = Settings::default();
    let r = ring(m, &s);
    assert_eq!(r.len(), 4);
    assert!((r[0].1 - t / 2.0).abs() < 1e-6 && (r[2].1 + t / 2.0).abs() < 1e-6, "half the thickness each side of the line: {r:?}");
    assert!(r[0].0.abs() < 1e-6 && (r[1].0 - 1000.0).abs() < 1e-6, "from one end to the other: {r:?}");
    s.location = Location::ExteriorFinish;
    let r = ring(m, &s);
    assert!(r[0].1.abs() < 1e-6 && (r[2].1 + t).abs() < 1e-6, "the exterior face on the line, the wall to its right: {r:?}");
    s.location = Location::InteriorFinish;
    let r = ring(m, &s);
    assert!((r[0].1 - t).abs() < 1e-6 && r[2].1.abs() < 1e-6, "the interior face on the line: {r:?}");
    // Another type's thickness.
    let other = m
        .type_names("wall")
        .into_iter()
        .find(|n| m.types.wall.get(*n).is_some_and(|ty| (ty.thickness - t).abs() > 1.0))
        .expect("another type");
    let thick = m.types.wall.get(other).expect("the type").thickness;
    s.location = Location::Centre;
    s.picks.insert("wall", TypePick { name: other.to_string(), family: None });
    let r = ring(m, &s);
    assert!((r[0].1 - r[2].1 - thick).abs() < 1e-6, "the type picked sets the thickness: {r:?}");
    assert!(wall(m, &s, P2(0.0, 0.0), P2(0.0, 0.0)).is_none() && wall(m, &s, P2(f64::NAN, 0.0), P2(1.0, 0.0)).is_none());
}

#[test]
fn a_door_stands_in_the_wall_under_the_pointer_and_nowhere_else_and_a_column_takes_the_type_picked() {
    let app = App::sample();
    let (m, level) = (&*app.session.model, app.level.expect("a level"));
    let mut s = Settings::default();
    let near = 200.0;
    let door = element(m, &s, "door", level, P2(1000.0, 0.0), near);
    assert!(matches!(door, Some(Element::Door(_))), "the house's south wall: {door:?}");
    let window = element(m, &s, "window", level, P2(1000.0, 0.0), near);
    assert!(matches!(window, Some(Element::Window(_))), "{window:?}");
    let far = P2(-30000.0, -30000.0);
    assert!(element(m, &s, "door", level, far, near).is_none() && element(m, &s, "window", level, far, near).is_none(), "over no wall");
    let column = element(m, &s, "column", level, far, near);
    assert!(matches!(column, Some(Element::Column(_))), "a column stands anywhere: {column:?}");
    let other = m.type_names("column").into_iter().last().expect("a column type").to_string();
    s.picks.insert("column", TypePick { name: other.clone(), family: None });
    assert!(matches!(element(m, &s, "column", level, far, near), Some(Element::Column(c)) if c.type_name == other), "the type picked");
    assert!(element(m, &s, "beam", level, far, near).is_none(), "another tool stands as a line, not here");
    assert!(element(m, &s, "column", level, P2(f64::NAN, 0.0), near).is_none());
}

#[test]
fn a_structural_column_and_a_footing_stand_where_their_commands_can_make_them() {
    let mut app = App::sample();
    let level = app.level.expect("a level");
    let s = Settings::default();
    let at = P2(20000.0, 20000.0);
    for (tool, command) in [("structural_column", "structural_column"), ("footing", "footing")] {
        let made = app.session.execute(command, &json!({"at": [at.0, at.1], "level": level}));
        let shown = element(&app.session.model, &s, tool, level, at, 100.0);
        assert_eq!(shown.is_some(), made.is_ok(), "{tool}: the ghost is there when a click would make one: {made:?}");
        if let Some(e) = shown {
            assert!(matches!(e, Element::StructuralColumn(_) | Element::Footing(_)), "{tool}: {e:?}");
        }
        assert!(element(&app.session.model, &s, tool, level, P2(f64::NAN, 0.0), 100.0).is_none(), "{tool}: a point that is no number");
    }
}

#[test]
fn a_run_stands_from_its_start_to_the_pointer_where_its_command_can_lay_it() {
    let mut app = App::sample();
    let level = app.level.expect("a level");
    let s = Settings::default();
    let (a, b) = (P2(20000.0, 30000.0), P2(24000.0, 30000.0));
    let tools = ["beam", "pipe", "conduit", "cable_tray", "wire", "cabling", "down_conductor", "ground_conductor", "strip_footing"];
    for tool in tools {
        let command = crate::tooling::spec_of(tool).map(|s| s.command).expect("a spec");
        let made = app.session.execute(command, &json!({"points": [[a.0, a.1], [b.0, b.1]], "level": level}));
        let shown = run(&app.session.model, &s, tool, level, a, b, 100.0);
        assert_eq!(shown.is_some(), made.is_ok(), "{tool}: the ghost is there when a click would lay one: {made:?}");
        assert!(run(&app.session.model, &s, tool, level, a, a, 100.0).is_none(), "{tool}: no length");
        assert!(run(&app.session.model, &s, tool, level, a, P2(f64::NAN, 0.0), 100.0).is_none(), "{tool}: a point that is no number");
    }
    assert!(run(&app.session.model, &s, "wall", level, a, b, 100.0).is_none(), "a wall has its outline, not a run");
    assert!(run(&app.session.model, &s, "move", level, a, b, 100.0).is_none());
}

#[test]
fn a_family_tool_stands_the_first_family_of_its_kind_at_the_point_and_none_where_there_is_none() {
    let mut app = App::sample();
    let level = app.level.expect("a level");
    let s = Settings::default();
    let at = P2(21000.0, 31000.0);
    for tool in ["component", "plumbing_fixture", "outlet", "lighting", "rack"] {
        let kinds = match crate::tooling::spec_of(tool).map(|s| s.kind) {
            Some(crate::tooling::Kind::Family { kinds }) => kinds,
            other => panic!("{tool}: {other:?}"),
        };
        let shown = element(&app.session.model, &s, tool, level, at, 100.0);
        assert_eq!(shown.is_some(), crate::tooling::family_of(&app.session.model, kinds).is_some(), "{tool}");
        if let Some(Element::Component(c)) = shown {
            assert_eq!(c.at, at, "{tool}");
            assert!(
                app.session.model.families.get(&c.family).is_some_and(|f| f.types.contains_key(&c.type_name)),
                "{tool}: a family and type the project has"
            );
        }
    }
    let mut none: Model = (*app.session.model).clone();
    none.families = std::collections::BTreeMap::<String, bimcraft_core::family::Family>::new().into();
    for tool in ["component", "plumbing_fixture", "outlet"] {
        assert!(element(&none, &s, tool, level, at, 100.0).is_none(), "{tool}: no family, no ghost");
    }
}
