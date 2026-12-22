//! The connectors of a component on screen: shown where it is selected alone or a pipe is drawn over it, and drawn from.

use super::*;
use bimcraft_core::irrigation::boxes;

const VALVE: &str = r#"valve {"at": [4000, 3000], "zone": "Lawn", "host": {"level": "Level 1"}}
irrigation_pipe {"points": [[0, 0], [8000, 0]], "offset": 0}"#;
const BOXED: &str = r#"valve {"at": [4000, 3000], "kind": "valve_box", "zones": ["Lawn", "Beds", "Trees"], "host": {"level": "Level 1"}}
irrigation_pipe {"points": [[0, 0], [8000, 0]], "offset": 0}"#;

/// The marks on screen, each what it is of and where it is.
fn marks(h: &Harness<BimApp>) -> Vec<(String, Option<usize>, Pos2)> {
    let laid = h.state().routing.laid.borrow();
    laid.iter().flat_map(|(_, l)| l.iter().map(|k| (k.of.name.clone(), k.of.slot.as_ref().map(|s| s.0), k.at))).collect()
}

fn mark(h: &Harness<BimApp>, name: &str, slot: Option<usize>) -> Pos2 {
    marks(h).into_iter().find(|(n, s, _)| n == name && *s == slot).map(|k| k.2).unwrap_or_else(|| panic!("{name}: {:?}", marks(h)))
}

fn of_kind(h: &Harness<BimApp>, kind: &str) -> Vec<Id> {
    let m = &h.state().session.model;
    m.elements.iter().map(|(id, _)| *id).filter(|id| bimcraft_core::irrigation::zones::valve_kind(m, *id) == Some(kind)).collect()
}

/// `drag` between places on screen.
fn pull(h: &mut Harness<BimApp>, a: Pos2, b: Pos2) {
    h.hover_at(a);
    h.run();
    h.event(Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(3);
    for t in [0.25, 0.5, 0.75, 1.0] {
        h.hover_at(a + (b - a) * t);
        h.run_steps(2);
    }
    h.event(Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run();
}

fn select(h: &mut Harness<BimApp>, id: Id) {
    h.state_mut().selection = vec![id];
    h.run();
}

/// How many irrigation pipes there are, and the zone of the last.
fn pipes(h: &Harness<BimApp>) -> (usize, Option<Id>) {
    let m = &h.state().session.model;
    let all: Vec<Id> = m.elements.iter().filter(|(_, e)| e.category() == "irrigationpipe").map(|(id, _)| *id).collect();
    let zone = m.irrigation().unwrap().lines.get(all.last().unwrap()).and_then(|l| l.zone);
    (all.len(), zone)
}

#[test]
fn a_selected_valve_shows_its_two_connectors_each_on_its_side_and_one_is_dragged_into_a_pipe() {
    let mut h = wide(VALVE);
    assert!(marks(&h).is_empty(), "nothing selected, none shown");
    let v = of_kind(&h, "zone_valve")[0];
    select(&mut h, v);
    let middle = h.state().screen(P2(4000.0, 3000.0));
    let (inlet, outlet) = (mark(&h, "Inlet", None), mark(&h, "Outlet", None));
    assert!(inlet.x < middle.x - 15.0 && outlet.x > middle.x + 15.0, "{inlet:?} {middle:?} {outlet:?}");
    let to = h.state().screen(P2(7000.0, 3000.0));
    pull(&mut h, outlet, to);
    assert_eq!(pipes(&h), (2, Some(v)), "{}", h.state().status.text);
    let m = &h.state().session.model;
    let g = m.run_geom(m.elements.values().rfind(|e| e.category() == "irrigationpipe").unwrap()).unwrap();
    assert!((g.a[2] + 300.0).abs() < 0.01 && (g.b[2] + 300.0).abs() < 0.01, "at the valve's own depth: {g:?}");
    assert!((g.b[0] - 7000.0).abs() < 60.0 && (g.b[1] - 3000.0).abs() < 60.0, "where it was let go: {g:?}");
    // It goes on from there, and Undo takes the pipe away at once.
    assert!(matches!(h.state().tool, Tool::Run("irrigationpipe", Some(_))));
    click(&mut h, P2(7000.0, 5000.0));
    assert_eq!(pipes(&h), (3, Some(v)), "{}", h.state().status.text);
}

#[test]
fn a_press_on_a_connector_let_go_there_leaves_the_pipe_begun_for_a_click_to_end() {
    let mut h = wide(VALVE);
    let v = of_kind(&h, "zone_valve")[0];
    select(&mut h, v);
    let at = mark(&h, "Outlet", None);
    click_at(&mut h, at);
    assert!(matches!(h.state().tool, Tool::Run("irrigationpipe", Some(_))), "{:?}", h.state().tool);
    assert_eq!(pipes(&h).0, 1, "nothing made yet");
    click(&mut h, P2(6500.0, 1500.0));
    assert_eq!(pipes(&h), (2, Some(v)), "{}", h.state().status.text);
    // Escape lets it go: nothing half made.
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
}

#[test]
fn escape_while_a_pipe_is_dragged_out_of_a_connector_gives_it_up() {
    for space in [false, true] {
        let mut h = wide(VALVE);
        let v = of_kind(&h, "zone_valve")[0];
        if space {
            shortcut(&mut h, "3D");
        }
        select(&mut h, v);
        let from = mark(&h, "Outlet", None);
        let to = from + vec2(120.0, 60.0);
        h.hover_at(from);
        h.run();
        h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        h.run_steps(2);
        h.hover_at(to);
        h.run_steps(2);
        key(&mut h, Key::Escape);
        h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        h.run();
        assert_eq!(pipes(&h).0, 1, "none made");
        assert!(!matches!(h.state().tool, Tool::Run(_, Some(_))), "and none begun where the button came up: {:?}", h.state().tool);
    }
}

#[test]
fn a_pipes_tool_shows_the_connectors_under_the_pointer_and_joins_the_side_clicked() {
    let mut h = wide(VALVE);
    let v = of_kind(&h, "zone_valve")[0];
    shortcut(&mut h, "IP");
    let at = h.state().screen(P2(4150.0, 3000.0));
    h.hover_at(at);
    h.run();
    assert_eq!(marks(&h).len(), 2, "shown on what it is over");
    // On the symbol, on its outlet's side, 100 mm off the connector itself.
    click(&mut h, P2(4150.0, 3040.0));
    click(&mut h, P2(6000.0, 3000.0));
    assert_eq!(pipes(&h), (2, Some(v)), "{}", h.state().status.text);
    key(&mut h, Key::Escape);
    // To its inlet: on its mark, whichever way it is come at.
    click(&mut h, P2(1000.0, 3000.0));
    let at = h.state().screen(P2(3850.0, 3000.0));
    h.hover_at(at);
    h.run();
    let at = mark(&h, "Inlet", None);
    click_at(&mut h, at);
    let m = &h.state().session.model;
    let o = bimcraft_core::routing::offered::offered(m, v);
    assert!(o.iter().all(|o| o.joined), "{o:?} {}", h.state().status.text);
}

#[test]
fn a_valve_boxs_outlets_are_numbered_apart_and_each_draws_its_own_zone() {
    let mut h = wide(BOXED);
    let b = of_kind(&h, "valve_box")[0];
    let valves = of_kind(&h, "zone_valve");
    select(&mut h, b);
    let shown = marks(&h);
    assert_eq!(shown.iter().map(|k| k.1).collect::<Vec<_>>(), [None, Some(1), Some(2), Some(3)]);
    for (i, a) in shown.iter().enumerate() {
        assert!(shown[..i].iter().all(|b| a.2.distance(b.2) >= 16.0), "none on another: {shown:?}");
    }
    for (k, v) in valves.iter().enumerate() {
        select(&mut h, b);
        let from = mark(&h, "Outlet", Some(k + 1));
        let to = h.state().screen(P2(2000.0 + 2000.0 * k as f64, 6000.0));
        pull(&mut h, from, to);
        assert_eq!(pipes(&h), (2 + k, Some(*v)), "{}", h.state().status.text);
        h.state_mut().set_tool(Tool::Modify);
    }
}

#[test]
fn a_connector_is_drawn_from_in_a_section_and_in_the_3d_view() {
    let script = format!("{VALVE}\nsection {{\"name\": \"S\", \"start\": [0, 1000], \"end\": [8000, 1000], \"depth\": 6000}}");
    for space in [false, true] {
        let mut h = wide(&script);
        let v = of_kind(&h, "zone_valve")[0];
        if space {
            shortcut(&mut h, "3D");
        } else {
            let s = ids(&h, "section")[0];
            h.state_mut().open_sheet(Sheet::Section(s));
            h.run();
        }
        select(&mut h, v);
        let from = mark(&h, "Outlet", None);
        let to = if space { h.state().screen3([6500.0, 3000.0, -300.0]) } else { h.state().screen(P2(6500.0, -300.0)) };
        pull(&mut h, from, to);
        assert_eq!(pipes(&h), (2, Some(v)), "3D {space}: {}", h.state().status.text);
    }
}

#[test]
fn a_pumps_connector_draws_an_irrigation_pipe_that_joins_it() {
    let mut h = wide(r#"component {"family": "Irrigation Pump", "type": "DN 50", "at": [2000, 3000]}"#);
    let id = ids(&h, "component")[0];
    select(&mut h, id);
    let from = mark(&h, "Outlet", None);
    let to = h.state().screen(P2(6000.0, 3000.0));
    pull(&mut h, from, to);
    assert!(h.state().session.model.elements.values().any(|e| e.category() == "irrigationpipe"), "{}", h.state().status.text);
    let pump = bimcraft_core::routing::offered::offered(&h.state().session.model, id);
    assert!(pump[0].joined, "joined to its pipe: {}", h.state().status.text);
}

#[test]
fn a_washbasins_connectors_each_draw_a_pipe_and_a_grilles_a_duct_of_its_size() {
    let mut h = wide(r#"component {"family": "Washbasin", "at": [3000, 3000]}"#);
    let id = ids(&h, "component")[0];
    select(&mut h, id);
    let shown = marks(&h);
    assert_eq!(shown.len(), 2, "its waste and its cold water: {shown:?}");
    for (k, (name, slot, _)) in shown.iter().enumerate() {
        select(&mut h, id);
        let from = mark(&h, name, *slot);
        let to = h.state().screen(P2(6000.0, 1000.0 + 4000.0 * k as f64));
        pull(&mut h, from, to);
        let m = &h.state().session.model;
        let joined = bimcraft_core::routing::offered::offered(m, id).iter().filter(|o| o.joined).count();
        assert_eq!(joined, k + 1, "{name}: {}", h.state().status.text);
        // Of the type for what it carries: drainage for the waste.
        let of = bimcraft_core::routing::offered::offered(m, id).into_iter().find(|o| o.name == *name).unwrap();
        let types: Vec<_> =
            m.elements.values().filter(|e| e.category() == "pipe").filter_map(|e| e.run()).map(|r| r.type_name.clone()).collect();
        assert!(types.contains(&of.type_name(m).unwrap()), "{name}: {types:?}");
        h.state_mut().set_tool(Tool::Modify);
    }
    // A grille, its duct from its side, of the grille's own size.
    let mut h = wide("");
    let m = &h.state().session.model;
    // Of a type that comes in sizes.
    let sized = |n: &String| {
        let all = bimcraft_core::routing::tools::sizes(m, "duct", n);
        all.into_iter().rev().find(|s| matches!(s, bimcraft_core::routing::Size::Rect { .. })).map(|s| (n.clone(), s))
    };
    let (ty, size) = m.types.runs["duct"].keys().find_map(sized).expect("a duct type with rectangular sizes");
    let bimcraft_core::routing::Size::Rect { width, depth } = size else { return };
    h.state_mut().types.insert("duct", ty);
    let side = json!({"kind": "duct", "domain": "supply_air", "shape": "rect", "flow": "in", "at": [150, 0, 0], "direction": [1, 0, 0], "width": width, "depth": depth});
    h.state_mut().run(
        "family",
        json!({"name": "Grille", "category": "generic", "types": {"A": {}}, "forms": [{"profile": [[-150, -75], [150, -75], [150, 75], [-150, 75]], "from": -75, "to": 75}], "connectors": [side]}),
    );
    h.state_mut().run("component", json!({"family": "Grille", "at": [3000, 3000]}));
    let id = *ids(&h, "component").last().unwrap_or_else(|| panic!("{}", h.state().status.text));
    select(&mut h, id);
    let (name, slot, from) = marks(&h).first().cloned().expect("the grille's connector");
    let to = h.state().screen(P2(6000.0, 3000.0));
    pull(&mut h, from, to);
    let m = &h.state().session.model;
    let duct = m
        .elements
        .values()
        .filter(|e| e.category() == "duct")
        .find_map(|e| e.run())
        .unwrap_or_else(|| panic!("{name} {slot:?}: {}", h.state().status.text));
    assert_eq!(duct.size, Some(size));
    assert!(bimcraft_core::routing::offered::offered(m, id)[0].joined);
}

#[test]
fn the_valve_tool_places_a_box_with_the_number_of_valves_asked_for() {
    let mut h = wide("");
    press(&mut h, "Irrigation");
    h.state_mut().start_valve();
    h.state_mut().component = Some(("Valve Box".into(), "250 x 250".into()));
    h.run();
    h.state_mut().site.irrigation.valves = 5;
    h.run();
    assert!(h.query_by_label("Valves:").is_some());
    click(&mut h, P2(4000.0, 3000.0));
    let b = of_kind(&h, "valve_box")[0];
    let m = &h.state().session.model;
    assert_eq!(boxes::valves_in(m, b).len(), 5, "{}", h.state().status.text);
    // The smallest box that holds them; and a zone valve clicked in it takes the slot left.
    h.state_mut().component = Some(("Zone Valve".into(), "DN 25".into()));
    h.run();
    click(&mut h, P2(4000.0, 3000.0));
    let m = &h.state().session.model;
    let seats: Vec<_> = boxes::valves_in(m, b).iter().filter_map(|v| boxes::seat(m, *v)).map(|s| s.number).collect();
    assert_eq!(seats.len(), 6, "{}", h.state().status.text);
}

/// A box selected, a valve with the pipe tool over it, and a box being drawn from, to look at: run with
/// `BIMCRAFT_CONNECTORS_DUMP` a folder.
#[test]
fn the_connectors_to_look_at() {
    let Ok(folder) = std::env::var("BIMCRAFT_CONNECTORS_DUMP") else { return };
    let shot = |h: &mut Harness<BimApp>, name: &str| {
        h.run();
        h.render().unwrap().save(format!("{folder}/{name}.png")).unwrap();
    };
    let script = format!(
        "{BOXED}\nvalve {{\"at\": [6500, 3000], \"host\": {{\"level\": \"Level 1\"}}}}\nsprinkler {{\"at\": [1500, 3000], \"radius\": 1500, \"host\": {{\"level\": \"Level 1\"}}}}"
    );
    let mut h = wide(&script);
    let b = of_kind(&h, "valve_box")[0];
    select(&mut h, b);
    shot(&mut h, "box-far");
    let level = h.state().session.model.levels()[0].0;
    h.state_mut().canvas.show(level, P2(3300.0, 2500.0), P2(4700.0, 3600.0));
    shot(&mut h, "box-near");
    let from = mark(&h, "Outlet", Some(2));
    h.hover_at(from);
    shot(&mut h, "box-hover");
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    let to = h.state().screen(P2(4300.0, 3700.0));
    h.hover_at(to);
    shot(&mut h, "box-drag");
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.state_mut().set_tool(Tool::Modify);
    let v = *of_kind(&h, "zone_valve").last().unwrap();
    h.state_mut().canvas.show(level, P2(0.0, 0.0), P2(8000.0, 4000.0));
    select(&mut h, v);
    shot(&mut h, "valve-far");
    h.state_mut().selection.clear();
    shortcut(&mut h, "IP");
    let at = h.state().screen(P2(6700.0, 3000.0));
    h.hover_at(at);
    shot(&mut h, "valve-pipe-tool");
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    shortcut(&mut h, "3D");
    h.state_mut().run("modify", json!({"id": b, "params": {"Lid": false}}));
    h.state_mut().go_to(vec![b]);
    shot(&mut h, "box-3d");
}
