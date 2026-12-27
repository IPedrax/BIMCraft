//! What the desktop draws with (WP15), driven through commands: the preview of a draw tool's next click, a fitting's grips,
//! the open ends Show Disconnects marks, connector snaps, and `connect`.

use std::sync::Arc;

use serde_json::{Value, json};

use super::Part;
use super::tools::{grips, open_ends, preview};
use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Component, Element, Id};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn ids(r: &Value) -> Vec<Id> {
    r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect()
}

fn fittings(s: &Session) -> Vec<(Id, Component)> {
    s.model
        .elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::Component(c) if c.fitting.is_some() => Some((*id, c.clone())),
            _ => None,
        })
        .collect()
}

fn part_of(s: &Session, c: &Component) -> Part {
    s.model.families.get(&c.family).and_then(|f| f.routing.as_ref()).map(|r| r.part).unwrap()
}

#[test]
fn preview_shows_the_elbow_a_second_pipe_would_make_and_changes_nothing() {
    let mut s = Session::new();
    run(&mut s, "pipe", json!({"points": [[0, 0], [3000, 0]], "type": "PVC Water", "size": 50}));
    let before = Arc::clone(&s.model);
    let next = json!({"points": [[3000, 0], [3000, 2000]], "type": "PVC Water", "size": 50});
    let shown = preview(&s.model, "pipe", &next).unwrap();
    assert_eq!(shown.runs.len(), 1, "the pipe the click makes");
    assert_eq!(shown.fittings.len(), 1, "and the elbow at the corner");
    let Element::Component(c) = &shown.fittings[0] else { panic!() };
    assert_eq!(part_of(&s, c), Part::Elbow);
    assert!(s.model == before, "the model is as it was");
    // The click makes what the preview showed.
    run(&mut s, "pipe", next.clone());
    let placed = fittings(&s);
    assert_eq!(placed.len(), 1);
    assert_eq!(placed[0].1.family, c.family);
    assert_eq!(placed[0].1.at, c.at);
    // A refused command shows nothing, and says why.
    assert!(preview(&s.model, "pipe", &json!({"points": [[0, 0]]})).is_err());
}

#[test]
fn a_selected_elbow_has_a_plus_grip_on_the_outside_of_its_bend_and_a_tee_a_minus_once_open() {
    let mut s = Session::new();
    run(&mut s, "pipe", json!({"points": [[0, 0], [3000, 0], [3000, 2000]], "type": "PVC Water", "size": 50}));
    let (elbow, _) = fittings(&s)[0].clone();
    let g = grips(&s.model, elbow);
    assert_eq!(g.len(), 1);
    assert!(g[0].upgrade);
    assert!(g[0].at.dist(P2(3000.0, 0.0)) < 1.0, "{:?}", g[0]);
    // The bend's outside, away from both its pipes: south-east.
    assert!(g[0].toward.0 > 0.5 && g[0].toward.1 < -0.5, "{:?}", g[0]);
    // Upgraded, a tee open on that side: its − takes it back.
    run(&mut s, "fitting", json!({"id": elbow, "upgrade": true}));
    let (tee, c) = fittings(&s)[0].clone();
    assert_eq!(part_of(&s, &c), Part::Tee);
    let g = grips(&s.model, tee);
    assert!(g.iter().any(|g| !g.upgrade), "an open connector: a − {g:?}");
    assert!(g.iter().any(|g| g.upgrade), "and a + to a cross {g:?}");
}

#[test]
fn open_ends_are_what_show_disconnects_marks() {
    let mut s = Session::new();
    let level = s.model.levels()[0].0;
    assert!(open_ends(&s.model, None, Some(level)).is_empty(), "no runs, no marks");
    run(&mut s, "pipe", json!({"points": [[0, 0], [3000, 0], [3000, 2000]], "type": "PVC Water", "size": 50}));
    let open = open_ends(&s.model, None, Some(level));
    let at: Vec<P2> = open.iter().map(|p| P2(p.at[0], p.at[1])).collect();
    assert_eq!(at.len(), 2, "the chain's two free ends, not its corner: {at:?}");
    assert!(at.iter().any(|q| q.dist(P2(0.0, 0.0)) < 1.0));
    assert!(at.iter().any(|q| q.dist(P2(3000.0, 2000.0)) < 1.0));
    // Capped, an end is no longer open.
    run(&mut s, "cap_open_ends", json!({}));
    let capped = open_ends(&s.model, None, Some(level));
    assert!(
        capped.len() < 2 || capped.iter().all(|p| s.model.elements.get(p.owner).is_some_and(|e| matches!(e, Element::Component(_)))),
        "{capped:?}"
    );
}

#[test]
fn a_fixtures_connector_is_snapped_to() {
    use crate::snap::{Kind, Reach, Snaps, snap};
    let mut s = Session::new();
    let level = s.model.levels()[0].0;
    let wc = run(&mut s, "component", json!({"family": "WC", "at": [2000, 1000], "angle": 180}))["id"].as_u64().unwrap();
    let Some(Element::Component(c)) = s.model.elements.get(wc) else { panic!() };
    let waste = s.model.component_connectors(c).into_iter().find_map(|(v, at, _)| at.filter(|_| v.kind.carrier().is_some())).unwrap();
    let near = P2(waste[0] + 4.0, waste[1] - 3.0);
    let f = snap(&s.model, level, near, Reach { point: 100.0, line: 50.0 }, &[], false, &Snaps::default());
    assert_eq!(f.kind, Kind::Connector, "{f:?}");
    assert!(f.at.dist(P2(waste[0], waste[1])) < 1e-6, "{f:?}");
}

#[test]
fn connect_joins_a_washbasins_waste_to_the_drain() {
    let mut s = Session::new();
    let basin = run(&mut s, "component", json!({"family": "Washbasin", "at": [2000, 1500]}))["id"].as_u64().unwrap();
    // A drain under the floor, along the wall a metre south.
    let drain = ids(&run(&mut s, "pipe", json!({"points": [[0, 500], [5000, 500]], "type": "PVC Sewer", "size": 100, "offset": -400})))[0];
    let r = run(&mut s, "connect", json!({"from": {"id": basin}, "to": {"id": drain}}));
    let made = ids(&r);
    assert!(!made.is_empty());
    // The washbasin's waste starts the branch.
    let Some(Element::Component(c)) = s.model.elements.get(basin) else { panic!() };
    let k = r["connector"].as_u64().unwrap() as usize;
    let (v, at, _) = s.model.component_connectors(c).into_iter().nth(k).unwrap();
    assert_eq!(v.domain.map(|d| d.word()), Some("waste"));
    let at = at.unwrap();
    let first = s.model.elements.get(made[0]).and_then(|e| s.model.run_geom(e)).unwrap();
    assert!(super::fitting::dist(first.a, at) < 1.0, "the branch starts at the waste: {:?} {at:?}", first.a);
    // The solver joined it: a tee on the drain (which it split) and an elbow at the bend, where there is one.
    let parts: Vec<Part> = fittings(&s).iter().map(|(_, c)| part_of(&s, c)).collect();
    assert!(parts.iter().any(|p| matches!(p, Part::Tee | Part::Wye)), "{parts:?}");
    if made.len() > 1 {
        assert!(parts.contains(&Part::Elbow), "{parts:?}");
    }
    let pipes = s.model.elements.iter().filter(|(_, e)| e.category() == "pipe").count();
    assert_eq!(pipes, made.len() + 2, "the drain split in two at the tee");
}

#[test]
fn connect_refuses_what_it_cannot_join_saying_why() {
    let mut s = Session::new();
    let basin = run(&mut s, "component", json!({"family": "Washbasin", "at": [2000, 1500]}))["id"].as_u64().unwrap();
    let wall = ids(&run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]]})))[0];
    let e = s.execute("connect", &json!({"from": {"id": basin}, "to": {"id": wall}})).unwrap_err();
    assert!(e.contains("no pipe"), "{e}");
    let drain = ids(&run(&mut s, "pipe", json!({"points": [[0, 500], [5000, 500]], "type": "PVC Sewer", "size": 100})))[0];
    let e = s.execute("connect", &json!({"from": {"id": basin, "connector": 9}, "to": {"id": drain}})).unwrap_err();
    assert!(e.contains("connector 9"), "{e}");
    let e = s.execute("connect", &json!({"from": {"id": drain}, "to": {"id": drain}})).unwrap_err();
    assert!(e.contains("no component"), "{e}");
}
