//! Central (`central.rs`): agents' batches against one authority, accepted when what they change is disjoint from what was
//! accepted since the version they saw, rejected whole otherwise.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::central::{Batch, Central, Limits, Rejected, Replica};
use crate::engine::Session;
use crate::ids::Guid;
use crate::model::{Element, Id, Model};

/// The sample house.
fn house() -> Session {
    let mut s = Session::new();
    s.script(crate::sample::SAMPLE).unwrap();
    s
}

/// A wall along y, well away from the house; its id.
fn wall(s: &mut Session, y: i64) -> Id {
    let id = s.model.next_id;
    s.execute("wall", &json!({"points": [[0, y], [6000, y]]})).unwrap();
    assert!(s.model.elements.contains_key(id), "the wall is {id}");
    id
}

/// The authority over the house with two walls of its own, and their ids.
fn central() -> (Central, Id, Id) {
    central_with(Limits::default())
}

fn central_with(limits: Limits) -> (Central, Id, Id) {
    let mut s = house();
    for name in ["Tag", "Note"] {
        s.execute("parameter", &json!({"name": name, "kind": "text", "categories": ["wall"]})).unwrap();
    }
    let w1 = wall(&mut s, 40000);
    let w2 = wall(&mut s, 46000);
    (Central::with_limits((*s.model).clone(), limits).unwrap(), w1, w2)
}

fn guid(c: &Central, id: Id) -> Guid {
    c.head().elements.guid(id).unwrap()
}

fn cmd(id: &str, params: Value) -> Batch {
    Batch::Commands(vec![(id.to_string(), params)])
}

/// A wall's first point's y on `m`.
fn start_y(m: &Model, id: Id) -> f64 {
    match m.elements.get(id) {
        Some(Element::Wall(w)) => w.start.1,
        other => panic!("{id} is no wall: {other:?}"),
    }
}

/// The walls of `m` that start at `y`.
fn walls_at(m: &Model, y: f64) -> Vec<Id> {
    m.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(w) if w.start.1 == y)).map(|(id, _)| *id).collect()
}

/// An element's instance parameter on `m`.
fn param(m: &Model, id: Id, name: &str) -> Option<Value> {
    m.elements.get(id).and_then(|e| e.params()).and_then(|p| p.get(name).cloned())
}

#[test]
fn disjoint_edits_both_accepted() {
    let (mut c, w1, w2) = central();
    let (y1, y2) = (start_y(&c.head(), w1), start_y(&c.head(), w2));
    let a = c.submit("Ana", 0, cmd("move", json!({"ids": [w1], "by": [0, 100]}))).unwrap();
    assert_eq!(a.version, 1);
    assert!(a.rebased_over.is_empty());
    let b = c.submit("Bo", 0, cmd("move", json!({"ids": [w2], "by": [0, 100]}))).unwrap();
    assert_eq!(b.version, 2);
    assert_eq!(b.rebased_over, vec![(1, "Ana".to_string())], "Bo's batch was replayed over Ana's");
    assert_eq!(c.version(), 2);
    assert_eq!(start_y(&c.head(), w1), y1 + 100.0);
    assert_eq!(start_y(&c.head(), w2), y2 + 100.0);
    let (g1, g2) = (guid(&c, w1), guid(&c, w2));
    assert!(a.touched.contains(&g1) && !a.touched.contains(&g2), "{:?}", a.touched);
    assert!(b.touched.contains(&g2) && !b.touched.contains(&g1), "{:?}", b.touched);
}

#[test]
fn overlapping_edit_rejected_then_replay_accepted() {
    let (mut c, w1, _) = central();
    let y1 = start_y(&c.head(), w1);
    let mut bo = Replica::join(&c, "Bo");
    c.submit("Ana", 0, cmd("move", json!({"ids": [w1], "by": [0, 100]}))).unwrap();
    let before = c.head();
    match c.submit("Bo", 0, cmd("move", json!({"ids": [w1], "by": [0, 300]}))) {
        Err(Rejected::Conflict { with, guids, settings }) => {
            assert_eq!(with, vec![(1, "Ana".to_string())]);
            assert!(guids.contains(&guid(&c, w1)));
            assert!(settings.is_empty());
        }
        other => panic!("{other:?}"),
    }
    assert!(Arc::ptr_eq(&before, &c.head()));
    assert_eq!((c.version(), c.history().len()), (1, 1));

    // Bo's own copy: the push is refused, nothing is resubmitted behind Bo's back, and the work stays pending.
    bo.run("move", &json!({"ids": [w1], "by": [0, 300]})).unwrap();
    assert!(matches!(bo.push(&mut c), Err(Rejected::Conflict { .. })));
    assert_eq!(c.version(), 1);
    assert!(!bo.pending().is_empty());
    // Bo looks at what came in, decides the move still holds, pulls (its work replayed on the head) and pushes again.
    let came = bo.pull(&c).unwrap();
    assert_eq!(came.iter().map(|ch| (ch.version, ch.author.as_str())).collect::<Vec<_>>(), [(1, "Ana")]);
    assert_eq!(start_y(bo.model(), w1), y1 + 400.0, "Bo's copy is the head with Bo's move on it");
    let a = bo.push(&mut c).unwrap();
    assert_eq!(a.version, 2);
    assert_eq!(start_y(&c.head(), w1), y1 + 400.0);
    assert_eq!(bo.version(), 2);
    assert!(bo.pending().is_empty());
}

#[test]
fn an_absolute_edit_is_never_silently_overwritten() {
    let (mut c, w1, _) = central();
    let mut ana = Replica::join(&c, "Ana");
    let mut bo = Replica::join(&c, "Bo");
    ana.run("modify", &json!({"id": w1, "params": {"Tag": "A"}})).unwrap();
    bo.run("modify", &json!({"id": w1, "params": {"Tag": "B"}})).unwrap();
    assert_eq!(ana.push(&mut c).unwrap().version, 1);
    match bo.push(&mut c) {
        Err(Rejected::Conflict { with, .. }) => assert_eq!(with, vec![(1, "Ana".to_string())]),
        other => panic!("{other:?}"),
    }
    assert_eq!(param(&c.head(), w1, "Tag"), Some(json!("A")), "Ana's mark stands");
    assert_eq!(c.version(), 1);
    assert_eq!(param(bo.model(), w1, "Tag"), Some(json!("B")), "Bo's copy keeps its speculative state until it pulls");
}

#[test]
fn batch_failing_check_rejected_model_unchanged() {
    fn picky(m: &Model) -> Result<(), String> {
        if m.elements.iter().any(|(_, e)| matches!(e, Element::Wall(w) if w.start.1 == 99999.0)) {
            return Err("no wall may start at y 99999".into());
        }
        m.check()
    }
    let (mut c, _, _) = central();
    c.check = picky;
    let before = c.head();
    let next = before.next_id;
    match c.submit("Ana", 0, cmd("wall", json!({"points": [[0, 99999], [6000, 99999]]}))) {
        Err(Rejected::Invalid { error, since }) => {
            assert!(error.contains("99999"), "{error}");
            assert!(since.is_empty());
        }
        other => panic!("{other:?}"),
    }
    assert!(Arc::ptr_eq(&before, &c.head()));
    assert_eq!((c.version(), c.history().len(), c.head().next_id), (0, 0, next));
}

#[test]
fn failing_middle_command_takes_back_the_batch() {
    let (mut c, _, _) = central();
    let before = c.head();
    let batch = Batch::Commands(vec![
        ("wall".into(), json!({"points": [[0, 50000], [6000, 50000]]})),
        ("move".into(), json!({"ids": [99_999_999], "by": [0, 1]})),
        ("wall".into(), json!({"points": [[0, 52000], [6000, 52000]]})),
    ]);
    match c.submit("Ana", 0, batch) {
        Err(Rejected::Invalid { error, .. }) => assert!(error.contains("move") || error.contains("99999999"), "{error}"),
        other => panic!("{other:?}"),
    }
    assert!(Arc::ptr_eq(&before, &c.head()));
    assert!(walls_at(&c.head(), 50000.0).is_empty());
    assert_eq!(c.version(), 0);
    let script = "wall {\"points\": [[0, 50000], [6000, 50000]]}\nmove {\"ids\": [99999999], \"by\": [0, 1]}\n\
                  wall {\"points\": [[0, 52000], [6000, 52000]]}";
    match c.submit("Ana", 0, Batch::Script(script.into())) {
        Err(Rejected::Invalid { error, .. }) => assert!(error.contains("line 2"), "{error}"),
        other => panic!("{other:?}"),
    }
    assert!(Arc::ptr_eq(&before, &c.head()));
    assert_eq!(c.version(), 0);
}

/// Ana moves w1 (v1), Bo moves w2 (v2), Ana makes a wall and moves it in one script (v3); the new wall's id.
fn three_versions(c: &mut Central, w1: Id, w2: Id) -> Id {
    c.submit("Ana", 0, cmd("move", json!({"ids": [w1], "by": [0, 100]}))).unwrap();
    c.submit("Bo", 1, cmd("move", json!({"ids": [w2], "by": [0, 100]}))).unwrap();
    let script = "@a = wall {\"points\": [[0, 70000], [6000, 70000]]}\nmove {\"ids\": [\"@a.ids.0\"], \"by\": [0, 50]}";
    let a = c.submit("Ana", 2, Batch::Script(script.into())).unwrap();
    assert_eq!(a.version, 3);
    a.results[0]["ids"][0].as_u64().unwrap()
}

#[test]
fn changes_since_and_history() {
    let (mut c, w1, w2) = central();
    let next = c.head().next_id;
    let made = three_versions(&mut c, w1, w2);
    assert_eq!(made, next, "the reply holds the id the head gave");
    assert_eq!(start_y(&c.head(), made), 70050.0);
    let since = c.changes_since(1).unwrap();
    assert_eq!(since.iter().map(|ch| ch.version).collect::<Vec<_>>(), [2, 3]);
    assert_eq!(since.iter().map(|ch| ch.author.as_str()).collect::<Vec<_>>(), ["Bo", "Ana"]);
    assert_eq!(since.iter().map(|ch| ch.base).collect::<Vec<_>>(), [1, 2]);
    assert!(c.changes_since(3).unwrap().is_empty());
    assert!(c.changes_since(4).is_none());
    let history = c.history();
    assert_eq!(history.iter().map(|ch| ch.version).collect::<Vec<_>>(), [1, 2, 3]);
    assert!(history[2].touched.contains(&guid(&c, made)));
    assert_eq!(history[2].results[0]["ids"][0], json!(made));
    assert!(history[2].batch.is_some());
}

#[test]
fn stale_base_without_overlap_accepted() {
    let (mut c, w1, _) = central();
    let v0_next = c.head().next_id;
    c.submit("Ana", 0, cmd("wall", json!({"points": [[0, 58000], [6000, 58000]]}))).unwrap();
    c.submit("Ana", 1, cmd("move", json!({"ids": [w1], "by": [0, 100]}))).unwrap();
    let next = c.head().next_id;
    assert_ne!(next, v0_next);
    let a = c.submit("Bo", 0, cmd("wall", json!({"points": [[0, 60000], [6000, 60000]]}))).unwrap();
    assert_eq!(a.version, 3);
    assert_eq!(a.results[0]["ids"][0], json!(next), "the id the head gave, not version 0's");
    assert_eq!(a.rebased_over, vec![(1, "Ana".to_string()), (2, "Ana".to_string())]);
}

#[test]
fn diff_by_guid() {
    let (mut c, w1, w2) = central();
    let made = three_versions(&mut c, w1, w2);
    let d = c.diff(0, 3).unwrap();
    assert!(d.made.contains(&guid(&c, made)));
    assert!(d.changed.contains(&guid(&c, w1)) && d.changed.contains(&guid(&c, w2)), "{d:?}");
    assert!(d.removed.is_empty());
    assert!(!d.changed.contains(&guid(&c, made)), "made, not changed");
    let none = c.diff(1, 1).unwrap();
    assert!(none.made.is_empty() && none.changed.is_empty() && none.removed.is_empty() && none.settings.is_empty());
    assert!(c.diff(3, 1).is_none());
    assert!(c.diff(0, 4).is_none());
    // Made and taken away inside the range: nothing to tell.
    let gone = c.submit("Ana", 3, cmd("delete", json!({"ids": [made]}))).unwrap();
    assert_eq!(gone.version, 4);
    let d = c.diff(2, 4).unwrap();
    assert!(d.made.is_empty() && d.removed.is_empty(), "{d:?}");
    let d = c.diff(3, 4).unwrap();
    assert_eq!(d.removed.len(), 1);
}

#[test]
fn refused_commands() {
    let (mut c, w1, _) = central();
    let before = c.head();
    let refused = [
        cmd("undo", json!({})),
        cmd("redo", json!({})),
        cmd("open", json!({"path": "/tmp/x.bimcraft"})),
        cmd("new", json!({})),
        cmd("save", json!({})),
        cmd("edit_group", json!({})),
        cmd("no_such_command", json!({})),
        cmd("export", json!({"path": "/tmp/central.ifc"})),
        cmd("move", json!({"ids": [w1], "by": [0, 1], "save": "/tmp/x.bimcraft"})),
        cmd("move", json!([w1])),
        Batch::Script("move {\"ids\": [1], \"by\": [0, 1]}\nundo".into()),
        Batch::Script("export \"@a\"".into()),
        // A reference among a file-capable command's top-level params could carry a path in.
        Batch::Script("@a = elements {}\nquantities {\"path\": \"@a.ids.0\"}".into()),
    ];
    for batch in refused {
        match c.submit("Ana", 0, batch.clone()) {
            Err(Rejected::Refused { command, why }) => assert!(!command.is_empty() && !why.is_empty()),
            other => panic!("{batch:?}: {other:?}"),
        }
        assert!(Arc::ptr_eq(&before, &c.head()));
    }
    assert_eq!(c.version(), 0);
}

#[test]
fn two_new_types_do_not_conflict_but_one_name_does() {
    let (mut c, _, _) = central();
    let a = c.submit("Ana", 0, cmd("type", json!({"category": "wall", "name": "Ana 150", "thickness": 150}))).unwrap();
    assert!(a.settings.contains("types/wall/Ana 150"), "{:?}", a.settings);
    let b = c.submit("Bo", 0, cmd("type", json!({"category": "wall", "name": "Bo 250", "thickness": 250}))).unwrap();
    assert!(b.settings.contains("types/wall/Bo 250"), "{:?}", b.settings);
    assert_eq!(b.rebased_over, vec![(1, "Ana".to_string())]);
    match c.submit("Cy", 0, cmd("type", json!({"category": "wall", "name": "Ana 150", "thickness": 175}))) {
        Err(Rejected::Conflict { with, settings, .. }) => {
            assert_eq!(with, vec![(1, "Ana".to_string())]);
            assert!(settings.contains("types/wall/Ana 150"), "{settings:?}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn two_new_materials_do_not_conflict() {
    let (mut c, _, _) = central();
    let a = c.submit("Ana", 0, cmd("material", json!({"name": "Ana stone", "color": "#c8beaa"}))).unwrap();
    assert!(a.settings.contains("materials/Ana stone"), "{:?}", a.settings);
    c.submit("Bo", 0, cmd("material", json!({"name": "Bo brick", "color": "#a03c28"}))).unwrap();
    assert!(matches!(c.submit("Cy", 0, cmd("material", json!({"name": "Ana stone", "color": "#0a0a0a"}))), Err(Rejected::Conflict { .. })));
}

#[test]
fn pins_go_by_element() {
    let (mut c, w1, w2) = central();
    let a = c.submit("Ana", 0, cmd("pin", json!({"ids": [w1]}))).unwrap();
    assert_eq!(a.settings, [format!("pinned/{}", c.head().guid(w1))].into_iter().collect(), "pins are held outside the elements");
    c.submit("Bo", 0, cmd("pin", json!({"ids": [w2]}))).unwrap();
    assert!(matches!(c.submit("Cy", 0, cmd("unpin", json!({"ids": [w1]}))), Err(Rejected::Conflict { .. })));
}

#[test]
fn a_borrowed_element_is_refused_to_others_by_co_works_rule() {
    let (mut c, w1, w2) = central();
    let g1 = c.head().guid(w1);
    c.borrow("Ana", [g1]).unwrap();
    assert!(c.borrow("Bo", [c.head().guid(w2), g1]).is_err(), "all or none");
    assert!(!c.held().contains_key(&c.head().guid(w2)));
    match c.submit("Bo", 0, cmd("move", json!({"ids": [w1], "by": [0, 10]}))) {
        Err(Rejected::Held { error }) => assert!(error.contains("Ana"), "{error}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(c.version(), 0);
    c.submit("Bo", 0, cmd("move", json!({"ids": [w2], "by": [0, 10]}))).unwrap();
    c.submit("Ana", 1, cmd("move", json!({"ids": [w1], "by": [0, 10]}))).unwrap();
    c.release("Ana");
    assert!(c.held().is_empty());
    c.submit("Bo", 2, cmd("move", json!({"ids": [w1], "by": [0, 10]}))).unwrap();
}

#[test]
fn a_cascade_into_a_borrowed_element_is_refused() {
    // The door hosted by the wall is borrowed; deleting the wall deletes the door, so the delete is refused.
    let mut s = house();
    let w = wall(&mut s, 40000);
    let door = s.model.next_id;
    s.execute("door", &json!({"wall": w, "offset": 2000})).unwrap();
    assert!(s.model.elements.contains_key(door));
    let mut c = Central::new((*s.model).clone()).unwrap();
    c.borrow("Ana", [c.head().guid(door)]).unwrap();
    let r = c.submit("Bo", 0, cmd("delete", json!({"ids": [w]})));
    assert!(matches!(r, Err(Rejected::Held { .. })), "{r:?}");
}

#[test]
fn copies_catch_up_by_the_logged_deltas() {
    let (mut c, w1, w2) = central();
    let mut r = Replica::join(&c, "Dee");
    c.submit("Ana", 0, cmd("move", json!({"ids": [w1], "by": [0, 10]}))).unwrap();
    c.submit("Bo", 1, cmd("type", json!({"category": "wall", "name": "Bo 250", "thickness": 250}))).unwrap();
    c.submit("Cy", 2, cmd("material", json!({"name": "Cy stone", "color": "#c8beaa"}))).unwrap();
    c.submit(
        "Ana",
        3,
        Batch::Script("@w = wall {\"points\": [[0, 52000], [6000, 52000]]}\ndelete {\"ids\": [".to_string() + &*w2.to_string() + "]}"),
    )
    .unwrap();
    let start = c.model_at(0).unwrap();
    let caught = Central::catch_up(&start, c.history()).unwrap();
    let (ids, settings) = caught.diff(&c.head());
    assert!(ids.is_empty() && !settings, "{ids:?} {settings}");
    // A copy at version 0 catches up the same way.
    r.pull(&c).unwrap();
    let (ids, settings) = r.model().diff(&c.head());
    assert!(ids.is_empty() && !settings && r.version() == c.version());
}

#[test]
fn compacted_entries_keep_no_delta() {
    let (mut c, w1, _) = central_with(Limits { retain: 8, full: 1, log: 64 });
    for i in 0..3u64 {
        c.submit("Ana", i, cmd("move", json!({"ids": [w1], "by": [0, 1]}))).unwrap();
    }
    assert!(c.history()[..2].iter().all(|e| e.delta.is_none() && e.batch.is_none()));
    assert!(c.history()[2].delta.is_some());
    assert!(Central::catch_up(&c.model_at(0).unwrap(), c.history()).is_err());
    let caught = Central::catch_up(&c.model_at(2).unwrap(), &c.history()[2..]).unwrap();
    assert!(caught.diff(&c.head()).0.is_empty());
}

#[test]
fn settings_only_change_does_not_stop_an_element_edit() {
    // The documented gap: no read-set. A type change and a wall edit never conflict, and the rebase is reported.
    let (mut c, w1, _) = central();
    c.submit("Ana", 0, cmd("type", json!({"category": "wall", "name": "Ana 150", "thickness": 150}))).unwrap();
    let b = c.submit("Bo", 0, cmd("move", json!({"ids": [w1], "by": [0, 10]}))).unwrap();
    assert_eq!(b.rebased_over, vec![(1, "Ana".to_string())]);
}

#[test]
fn no_op_batch_does_not_bump() {
    let (mut c, _, _) = central();
    let before = c.head();
    for batch in [Batch::Commands(vec![]), cmd("elements", json!({"limit": 1})), Batch::Script("# nothing\n".into())] {
        let a = c.submit("Ana", 0, batch).unwrap();
        assert_eq!(a.version, 0);
        assert!(a.touched.is_empty() && a.settings.is_empty());
    }
    assert!(Arc::ptr_eq(&before, &c.head()));
    assert!(c.history().is_empty());
}

#[test]
fn touched_is_exact() {
    let (mut c, w1, w2) = central();
    let g2 = guid(&c, w2);
    let a = c.submit("Ana", 0, cmd("move", json!({"ids": [w1], "by": [0, 100]}))).unwrap();
    assert!(a.touched.contains(&guid(&c, w1)));
    assert!(!a.touched.contains(&g2));
    let (m0, m1) = (c.model_at(0).unwrap(), c.model_at(1).unwrap());
    for g in &a.touched {
        assert_ne!(m0.elements.get(*g), m1.elements.get(*g), "{g} is touched but the same");
    }
}

#[test]
fn base_from_the_future_and_stale_failures() {
    let (mut c, w1, _) = central();
    assert!(matches!(c.submit("Ana", 5, Batch::Commands(vec![])), Err(Rejected::Base { base: 5, head: 0 })));
    c.submit("Ana", 0, cmd("delete", json!({"ids": [w1]}))).unwrap();
    match c.submit("Bo", 0, cmd("move", json!({"ids": [w1], "by": [0, 100]}))) {
        Err(Rejected::Invalid { since, .. }) => assert_eq!(since, vec![(1, "Ana".to_string())], "Bo is told to pull"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn made_in_travels_with_the_batch() {
    let s = house();
    let phases = s.model.phases.clone();
    assert!(phases.len() >= 2, "{phases:?}");
    let mut c = Central::new((*s.model).clone()).unwrap();
    let mut bo = Replica::join(&c, "Bo");
    bo.run("phase", &json!({"now": phases[1]})).unwrap();
    assert_eq!(bo.made_in().phase.as_deref(), Some(phases[1].as_str()));
    bo.run("wall", &json!({"points": [[0, 80000], [6000, 80000]]})).unwrap();
    bo.push(&mut c).unwrap();
    let made = walls_at(&c.head(), 80000.0);
    assert_eq!(made.len(), 1);
    let created = |m: &Model| param(m, made[0], crate::phasing::CREATED);
    assert_eq!(created(&c.head()), Some(json!(phases[1])), "made in Bo's phase on the head");
    // The next push holds no `phase` line, but Bo still makes things in that phase, and so does the authority.
    bo.run("wall", &json!({"points": [[0, 82000], [6000, 82000]]})).unwrap();
    bo.push(&mut c).unwrap();
    let second = walls_at(&c.head(), 82000.0);
    assert_eq!(param(&c.head(), second[0], crate::phasing::CREATED), param(bo.model(), second[0], crate::phasing::CREATED));
    assert_eq!(param(&c.head(), second[0], crate::phasing::CREATED), Some(json!(phases[1])));
    assert_eq!(c.history().last().unwrap().made_in.phase.as_deref(), Some(phases[1].as_str()));
}

#[test]
fn each_replica_moves_its_own_new_wall() {
    let (mut c, _, _) = central();
    let mut ana = Replica::join(&c, "Ana");
    let mut bo = Replica::join(&c, "Bo");
    let mine = |r: &mut Replica, y: i64| -> Id {
        let reply = r.run("wall", &json!({"points": [[0, y], [6000, y]]})).unwrap();
        let id = reply["ids"][0].as_u64().unwrap();
        r.run("move", &json!({"ids": [id], "by": [0, 7]})).unwrap();
        id
    };
    let a = mine(&mut ana, 90000);
    let b = mine(&mut bo, 92000);
    assert_eq!(a, b, "both copies gave the same id");
    ana.push(&mut c).unwrap();
    let pushed = bo.push(&mut c).unwrap();
    assert_eq!(pushed.version, 2);
    let head = c.head();
    assert_eq!(walls_at(&head, 90007.0).len(), 1, "Ana's wall moved once, by Ana");
    assert_eq!(walls_at(&head, 92007.0).len(), 1, "Bo's wall moved, by Bo");
    assert!(walls_at(&head, 90014.0).is_empty() && walls_at(&head, 92000.0).is_empty());
}

#[test]
fn a_later_command_names_a_script_made_wall_by_reference() {
    let (c, _, _) = central();
    let mut bo = Replica::join(&c, "Bo");
    let next = bo.model().next_id;
    // Made by a script and moved through the script's own reference.
    bo.script("@w = wall {\"points\": [[0, 94000], [6000, 94000]]}\nmove {\"ids\": [\"@w.ids.0\"], \"by\": [0, 1]}").unwrap();
    assert!(bo.model().elements.contains_key(next));
    // It is in the reply, so a later command naming it is rewritten, not refused.
    bo.run("move", &json!({"ids": [next], "by": [0, 1]})).unwrap();
    // The script's own second line names `@s0_w.ids.0` too, so look only at the later command's line.
    let pending = bo.pending();
    let last = pending.lines().last().unwrap();
    assert!(last.starts_with("@r2 = move ") && last.contains("[\"@s0_w.ids.0\"]"), "{pending}");
}

#[test]
fn scripts_reusing_names_and_strings_that_look_like_references_replay() {
    let (mut c, w1, _) = central();
    let mut bo = Replica::join(&c, "Bo");
    let script = |y: i64| format!("@a = wall {{\"points\": [[0, {y}], [6000, {y}]]}}\nmove {{\"ids\": [\"@a.ids.0\"], \"by\": [0, 3]}}");
    bo.script(&script(96000)).unwrap();
    bo.script(&script(98000)).unwrap();
    bo.run("modify", &json!({"id": w1, "params": {"Tag": "$last"}})).unwrap();
    bo.run("modify", &json!({"id": w1, "params": {"Note": "@home"}})).unwrap();
    let a = bo.push(&mut c).unwrap();
    assert_eq!(a.version, 1);
    let head = c.head();
    assert_eq!(walls_at(&head, 96003.0).len(), 1);
    assert_eq!(walls_at(&head, 98003.0).len(), 1);
    assert_eq!(param(&head, w1, "Tag"), Some(json!("$last")));
    assert_eq!(param(&head, w1, "Note"), Some(json!("@home")));
}

#[test]
fn replica_refuses_at_once_and_records_only_changes() {
    let (c, _, _) = central();
    let mut bo = Replica::join(&c, "Bo");
    for (id, p) in [("undo", json!({})), ("edit_group", json!({})), ("export", json!({"path": "/tmp/r.ifc"})), ("new", json!({}))] {
        assert!(bo.run(id, &p).is_err(), "{id}");
    }
    assert!(bo.script("undo").is_err());
    bo.run("elements", &json!({"limit": 1})).unwrap();
    bo.script("elements {}").unwrap();
    assert!(bo.pending().is_empty(), "{}", bo.pending());
}

#[test]
fn keeping_every_entry_in_full_does_not_overflow() {
    let (mut c, w1, _) = central_with(Limits { retain: 8, full: usize::MAX, log: 1024 });
    for v in 0..3 {
        c.submit("Ana", v, cmd("move", json!({"ids": [w1], "by": [0, 1]}))).unwrap();
    }
    assert_eq!(c.version(), 3);
    assert!(c.history().iter().all(|e| e.batch.is_some()), "nothing is compacted");
}

#[test]
fn the_log_is_compacted_and_bounded() {
    let (mut c, w1, _) = central_with(Limits { retain: 2, full: 2, log: 4 });
    for v in 0..6 {
        c.submit("Ana", v, cmd("move", json!({"ids": [w1], "by": [0, 1]}))).unwrap();
    }
    assert_eq!(c.version(), 6);
    assert!(c.history().len() <= 4);
    assert!(c.model_at(0).is_none() && c.model_at(6).is_some());
    let h = c.history();
    assert!(h[h.len() - 1].batch.is_some() && h[h.len() - 2].batch.is_some());
    assert!(h[0].batch.is_none() && h[0].results.is_empty(), "older entries keep only what conflicts need");
    let floor = c.floor();
    assert!(floor > 0);
    assert!(c.changes_since(floor - 1).is_none());
    assert!(matches!(c.submit("Bo", 0, Batch::Commands(vec![])), Err(Rejected::Stale { floor: f, .. }) if f == floor));
    // Conflict detection still works from the floor on.
    assert!(matches!(c.submit("Bo", floor, cmd("move", json!({"ids": [w1], "by": [0, 1]}))), Err(Rejected::Conflict { .. })));
}

#[test]
fn a_pull_past_the_floor_with_pending_work_is_refused() {
    let (mut c, w1, _) = central_with(Limits { retain: 2, full: 2, log: 4 });
    let mut bo = Replica::join(&c, "Bo");
    bo.run("move", &json!({"ids": [w1], "by": [1, 0]})).unwrap();
    for v in 0..6 {
        c.submit("Ana", v, cmd("move", json!({"ids": [w1], "by": [0, 1]}))).unwrap();
    }
    assert!(c.floor() > 0);
    assert!(matches!(bo.push(&mut c), Err(Rejected::Stale { .. })));
    let err = bo.pull(&c).unwrap_err();
    assert!(err.contains("no longer keeps"), "{err}");
    assert_eq!(bo.version(), 0, "the copy stays where it was");
    assert!(!bo.pending().is_empty());
}

/// A family edited and a component of it moved, each on the version before: no conflict, though both change the element of
/// the component's shared nested instance, which is worked out from them (T6b).
#[test]
fn a_family_edit_and_a_host_move_dont_conflict_through_a_shared_nested_element() {
    let mut s = Session::new();
    s.script(
        r#"family {"name": "Cabinet", "category": "furniture", "parameters": [{"name": "Width", "value": 600}], "types": {"Small": {"Width": 600}}, "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", 400], [0, 400]], "to": 800}]}
family {"name": "Cabinet", "nest": {"name": "Handle", "definition": {"category": "generic", "shared": true, "types": {"Lever": {}}, "forms": [{"profile": [[0, 0], [40, 0], [40, 20], [0, 20]], "to": 30}]}}}
family {"name": "Cabinet", "nested_instance": {"family": "Handle", "type": "Lever", "at": [100, 50]}}
component {"family": "Cabinet", "type": "Small", "at": [5000, 0]}"#,
    )
    .unwrap();
    let host = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Component(_))).map(|(id, _)| *id).unwrap();
    assert!(s.model.elements.values().any(|e| matches!(e, Element::Nested(_))));
    let guid = s.model.families["Cabinet"].nested_instances[0].guid;
    let mut c = Central::new((*s.model).clone()).unwrap();
    let edit = json!({"name": "Cabinet", "nested_instance": {"guid": guid, "at": [200, 50]}});
    c.submit("Ana", 0, cmd("family", edit)).unwrap();
    c.submit("Bo", 0, cmd("move", json!({"ids": [host], "by": [1000, 0]}))).unwrap();
    let n = c.head().elements.values().find_map(|e| match e {
        Element::Nested(n) => Some(n.clone()),
        _ => None,
    });
    let n = n.expect("the handle's element");
    assert!((n.origin[0] - 6200.0).abs() < 1e-6, "both: moved with its host, and by its family: {:?}", n.origin);
}

/// A view moved along its sheet for its drawing to stay still is nobody's edit; one moved by hand conflicts, whatever came with it.
#[test]
fn a_viewport_conflicts_only_when_it_is_moved_by_hand() {
    let (mut c, _, _) = central();
    let head = c.head();
    c.submit("Ana", 0, cmd("wall", json!({"points": [[0, 60000], [6000, 60000]]}))).unwrap();
    let moved = c.head().diff(&head).0.into_iter().find(|id| matches!(head.elements.get(*id), Some(Element::Viewport(_)))).unwrap();
    let batch = |by: i64, y: i64| {
        Batch::Commands(vec![
            ("wall".into(), json!({"points": [[0, y], [6000, y]]})),
            ("move".into(), json!({"ids": [moved], "by": [by, 0]})),
            ("wall".into(), json!({"points": [[0, y + 1000], [6000, y + 1000]]})),
        ])
    };
    let a = c.submit("Bo", 0, batch(5, 70000)).unwrap();
    assert!(a.touched.contains(&guid(&c, moved)), "moved by hand between two walls");
    match c.submit("Cy", 1, batch(7, 80000)) {
        Err(Rejected::Conflict { guids, .. }) => assert_eq!(guids.into_iter().collect::<Vec<_>>(), [guid(&c, moved)]),
        other => panic!("{other:?}"),
    }
}
