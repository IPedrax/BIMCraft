//! Project cuts and joins through editing and sharing operations.

use serde_json::{Value, json};

use crate::central::{Batch, Central, Rejected};
use crate::cowork::{Delta, apply, delta, whole};
use crate::engine::Session;
use crate::face_void_tests::{id_of, plumb, run};
use crate::model::{Id, Model};

struct Slab {
    floor: Id,
    wall: Id,
    cutter: Id,
}

impl Slab {
    fn ids(&self) -> [Id; 3] {
        [self.floor, self.wall, self.cutter]
    }

    fn from_copies(s: &Session, result: &Value) -> Self {
        let ids = result["ids"].as_array().unwrap();
        assert_eq!(ids.len(), 3, "{result}");
        let of = |category| {
            ids.iter().map(|v| v.as_u64().unwrap()).find(|id| s.model.elements.get(*id).unwrap().category() == category).unwrap()
        };
        Self { floor: of("floor"), wall: of("wall"), cutter: of("component") }
    }

    fn cut_command(&self) -> Value {
        json!({"target": self.floor, "cutter": self.cutter})
    }

    fn join_command(&self) -> Value {
        json!({"first": self.wall, "second": self.floor})
    }

    fn check_relations(&self, m: &Model) {
        let floor = m.elements.get(self.floor).unwrap();
        assert_eq!(floor.void_cuts().unwrap(), &[m.guid(self.cutter)]);
        assert_eq!(floor.joined_by(), &[m.guid(self.wall)]);
    }
}

/// A wall through a raised slab and a void near it, each crossing the slab at a different point.
fn slab() -> (Session, Slab) {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Sleeve", "category": "generic", "types": {"A": {}},
            "options": {"cut_with_voids_when_loaded": true},
            "forms": [{"void": true, "profile": [[-250, -250], [250, -250], [250, 250], [-250, 250]], "from": -500, "to": 700}]}),
    );
    let floor = id_of(&run(&mut s, "floor", json!({"boundary": [[500, -2500], [5500, -2500], [5500, 2500], [500, 2500]], "offset": 300})));
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 3000}))["ids"][0].as_u64().unwrap();
    let cutter = id_of(&run(&mut s, "component", json!({"family": "Sleeve", "at": [2000, 1000]})));
    (s, Slab { floor, wall, cutter })
}

fn cut_and_join() -> (Session, Slab) {
    let (mut s, slab) = slab();
    run(&mut s, "cut_geometry", slab.cut_command());
    run(&mut s, "join_geometry", slab.join_command());
    (s, slab)
}

/// Cast rays through the slab at the wall, the cutter, and a point clear of either.
fn openings(s: &Session, floor: Id, x: f64, wall_y: f64) -> [bool; 3] {
    [wall_y, wall_y + 1000.0, wall_y - 1000.0].map(|y| plumb(s, floor, x, y).is_empty())
}

#[test]
fn cowork_whole_and_element_deltas_keep_the_slab_geometry_in_step() {
    let (mut host, slab) = cut_and_join();
    let mut guest = Session::new();
    let wire = |change: Delta| serde_json::from_slice::<Delta>(&serde_json::to_vec(&change).unwrap()).unwrap();
    guest.model = apply(&guest.model, &wire(whole(&host.model).unwrap())).unwrap().into();
    slab.check_relations(&guest.model);
    assert_eq!(openings(&guest, slab.floor, 2000.0, 0.0), [true, true, false]);

    for (cmd, params, expected) in [
        ("modify", json!({"id": slab.cutter, "offset": 2000}), [true, false, false]),
        ("undo", json!({}), [true, true, false]),
        ("delete", json!({"ids": [slab.cutter, slab.wall]}), [false, false, false]),
        ("undo", json!({}), [true, true, false]),
    ] {
        let before = host.model.clone();
        run(&mut host, cmd, params);
        let change = delta(&before, &host.model).unwrap();
        assert!(matches!(change, Delta::Elements { .. }), "{cmd}: {change:?}");
        guest.model = apply(&guest.model, &wire(change)).unwrap().into();
        assert_eq!(guest.model.to_json().unwrap(), host.model.to_json().unwrap(), "after {cmd}");
        assert_eq!(openings(&guest, slab.floor, 2000.0, 0.0), expected, "after {cmd}");
    }
    slab.check_relations(&guest.model);
}

#[test]
fn pasting_between_projects_keeps_the_copied_relations() {
    let (mut from, slab) = cut_and_join();
    let clip = run(&mut from, "copy_to_clipboard", json!({"ids": slab.ids()}));
    let mut to = Session::new();
    let pasted = run(&mut to, "paste", json!({"clipboard": clip["clipboard"], "mode": "same_place"}));
    let copied = Slab::from_copies(&to, &pasted);
    copied.check_relations(&to.model);
    assert_eq!(openings(&to, copied.floor, 2000.0, 0.0), [true, true, false]);
}

#[test]
fn a_slab_pasted_alone_between_projects_has_neither_cut_nor_join() {
    let (mut from, slab) = cut_and_join();
    let clip = run(&mut from, "copy_to_clipboard", json!({"ids": [slab.floor]}));
    let mut to = Session::new();
    let pasted = run(&mut to, "paste", json!({"clipboard": clip["clipboard"], "mode": "same_place"}));
    let ids = pasted["ids"].as_array().unwrap();
    assert_eq!(ids.len(), 1, "{pasted}");
    let floor = ids[0].as_u64().unwrap();
    let e = to.model.elements.get(floor).unwrap();
    assert!(e.joined_by().is_empty() && e.void_cuts().unwrap().is_empty());
    assert_eq!(openings(&to, floor, 2000.0, 0.0), [false, false, false]);
}

#[test]
fn moving_and_mirroring_a_selection_preserves_both_relations() {
    let (mut s, slab) = cut_and_join();
    run(&mut s, "move", json!({"ids": slab.ids(), "by": [0, 6000]}));
    slab.check_relations(&s.model);
    assert_eq!(openings(&s, slab.floor, 2000.0, 6000.0), [true, true, false]);

    let mirrored = run(&mut s, "mirror", json!({"ids": slab.ids(), "axis": [[6000, 0], [6000, 1000]], "copy": true}));
    let copy = Slab::from_copies(&s, &mirrored);
    assert_ne!(copy.ids(), slab.ids());
    copy.check_relations(&s.model);
    slab.check_relations(&s.model);
    assert_eq!(openings(&s, copy.floor, 10000.0, 6000.0), [true, true, false]);
    assert_eq!(openings(&s, slab.floor, 2000.0, 6000.0), [true, true, false]);
}

#[test]
fn excluding_model_group_members_omits_their_relations_until_restored() {
    let (mut s, slab) = cut_and_join();
    let group = id_of(&run(&mut s, "create_group", json!({"ids": slab.ids(), "name": "Joined slab"})));
    slab.check_relations(&s.model);

    let excluded = run(&mut s, "exclude_member", json!({"id": slab.cutter}));
    assert_eq!(excluded["excluded"], json!([slab.cutter]));
    let floor = s.model.elements.get(slab.floor).unwrap();
    assert!(floor.void_cuts().unwrap().is_empty());
    assert_eq!(floor.joined_by(), &[s.model.guid(slab.wall)]);
    assert_eq!(openings(&s, slab.floor, 2000.0, 0.0), [true, false, false]);

    let excluded = run(&mut s, "exclude_member", json!({"id": slab.wall}));
    assert_eq!(excluded["excluded"], json!([slab.wall]));
    run(&mut s, "move", json!({"id": group, "by": [0, 6000]}));
    let floor = s.model.elements.get(slab.floor).unwrap();
    assert!(floor.void_cuts().unwrap().is_empty());
    assert!(floor.joined_by().is_empty());
    assert_eq!(openings(&s, slab.floor, 2000.0, 6000.0), [false, false, false]);

    let restored = run(&mut s, "restore_excluded", json!({"id": group}));
    assert_eq!(restored["restored"], 2);
    let floor = s.model.elements.get(slab.floor).unwrap();
    assert_eq!(floor.void_cuts().unwrap().len(), 1);
    assert_eq!(floor.joined_by().len(), 1);
    assert_eq!(openings(&s, slab.floor, 2000.0, 6000.0), [true, true, false]);
}

#[test]
fn editing_a_group_with_an_excluded_cutter_keeps_the_cut_and_saves_an_unjoin() {
    let (mut s, slab) = cut_and_join();
    let group = id_of(&run(&mut s, "create_group", json!({"ids": slab.ids(), "name": "Joined slab", "origin": [0, 0]})));
    let other = run(&mut s, "model_group", json!({"type": "Joined slab", "at": [0, 6000]}));
    let other_floor = other["members"][0].as_u64().unwrap();
    assert_eq!(openings(&s, other_floor, 2000.0, 6000.0), [true, true, false]);

    run(&mut s, "exclude_member", json!({"id": slab.cutter}));
    run(&mut s, "edit_group", json!({"id": group}));
    run(&mut s, "unjoin_geometry", slab.join_command());
    run(&mut s, "finish_group", json!({}));
    assert_eq!(openings(&s, slab.floor, 2000.0, 0.0), [false, false, false]);
    assert_eq!(openings(&s, other_floor, 2000.0, 6000.0), [false, true, false]);

    run(&mut s, "restore_excluded", json!({"id": group}));
    let floor = s.model.elements.get(slab.floor).unwrap();
    assert_eq!(floor.void_cuts().unwrap().len(), 1);
    assert!(floor.joined_by().is_empty());
    assert_eq!(openings(&s, slab.floor, 2000.0, 0.0), [false, true, false]);
}

#[test]
fn central_refuses_a_stale_cut_on_the_slab_another_author_joined() {
    let (s, slab) = slab();
    let mut central = Central::new((*s.model).clone()).unwrap();
    let cut = || Batch::Commands(vec![("cut_geometry".into(), slab.cut_command())]);
    central.submit("Ana", 0, Batch::Commands(vec![("join_geometry".into(), slab.join_command())])).unwrap();
    let head = central.head();
    match central.submit("Bo", 0, cut()) {
        Err(Rejected::Conflict { with, guids, settings }) => {
            assert_eq!(with, [(1, "Ana".to_string())]);
            assert_eq!(guids.into_iter().collect::<Vec<_>>(), [head.guid(slab.floor)]);
            assert!(settings.is_empty());
        }
        other => panic!("expected a conflict on the slab: {other:?}"),
    }
    assert_eq!(central.version(), 1);
    assert!(std::sync::Arc::ptr_eq(&central.head(), &head));
    central.submit("Bo", 1, cut()).unwrap();
    slab.check_relations(&central.head());
}

#[test]
fn reloading_a_pinned_cutter_preserves_the_cut_and_blocks_a_mixed_delete() {
    let (mut s, slab) = cut_and_join();
    run(&mut s, "pin", json!({"ids": [slab.cutter]}));
    let (loaded, left_out) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    let mut reopened = Session::new();
    reopened.model = loaded.into();
    slab.check_relations(&reopened.model);
    assert!(reopened.model.is_pinned(slab.cutter));
    let delete = json!({"ids": [slab.wall, slab.cutter]});
    let error = reopened.execute("delete", &delete).unwrap_err();
    assert!(error.contains("pinned"), "{error}");
    slab.check_relations(&reopened.model);
    assert_eq!(openings(&reopened, slab.floor, 2000.0, 0.0), [true, true, false]);

    run(&mut reopened, "unpin", json!({"ids": [slab.cutter]}));
    run(&mut reopened, "delete", delete);
    assert_eq!(openings(&reopened, slab.floor, 2000.0, 0.0), [false, false, false]);
}
