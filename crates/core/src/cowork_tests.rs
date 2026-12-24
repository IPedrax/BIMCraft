//! Co-Work's engine side (`cowork.rs`): a guest's copy kept in step by deltas alone, what a guest's command may do on the host,
//! and each person undoing their own edits.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::cowork::{
    Delta, Look, On, Place, Presence, Put, apply, batch_for_guest, delta, guest_import, import_for_guest, place, run_for_guest,
    script_for_guest, whole,
};
use crate::engine::{MadeIn, Session};
use crate::model::{Id, Model};

/// The sample house, as a host opens it.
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

/// `cmd` run by `who`, as the host runs a session's commands.
fn by(s: &mut Session, who: &str, cmd: &str, params: Value) -> Result<Value, String> {
    s.author = Some(who.into());
    s.execute(cmd, &params)
}

fn json_of(m: &Model) -> String {
    m.to_json().unwrap()
}

#[test]
fn a_copy_fed_only_deltas_stays_the_hosts_model() {
    let mut host = house();
    let mut copy = (*host.model).clone();
    let w = host.model.next_id;
    let steps: Vec<(&str, Value, bool)> = vec![
        ("wall", json!({"points": [[0, 40000], [6000, 40000]]}), true),
        ("door", json!({"at": [3000, 40000]}), true),
        ("move", json!({"ids": [w], "by": [0, 500]}), true),
        ("type", json!({"category": "wall", "name": "Co-Work 150", "thickness": 150}), false),
        ("wall", json!({"points": [[0, 46000], [6000, 46000]], "type": "Co-Work 150"}), true),
        ("undo", json!({}), true),
        ("redo", json!({}), true),
        ("delete", json!({"ids": [w]}), true),
        ("undo", json!({"count": 2}), true),
        ("material", json!({"name": "Co-Work Brick", "color": "#aa3311"}), false),
        ("line_style", json!({"name": "Co-Work Line", "pen": 3, "color": "#118833"}), false),
        ("units", json!({"length": "m", "decimals": 2}), false),
        ("phase", json!({"name": "Co-Work Phase"}), false),
        ("undo", json!({}), false),
        ("redo", json!({}), false),
    ];
    for (cmd, params, only_elements) in steps {
        let before = Arc::clone(&host.model);
        host.execute(cmd, &params).unwrap_or_else(|e| panic!("{cmd} {params}: {e}"));
        let d = delta(&before, &host.model).unwrap();
        if only_elements {
            assert!(matches!(d, Delta::Elements { .. }), "{cmd} changed only elements, so only they travel");
        } else {
            // Only what changed of the settings travels with the elements, never the whole model.
            assert!(matches!(d, Delta::Settings { .. }), "{cmd} changed a setting: it travels as what changed, not {d:?}");
        }
        // Over the wire, as JSON.
        let d: Delta = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
        copy = apply(&copy, &d).unwrap_or_else(|e| panic!("{cmd}: {e}"));
        assert_eq!(json_of(&copy), json_of(&host.model), "after {cmd} {params}, the copy is the host's model");
    }
}

#[test]
fn a_settings_change_carries_only_what_changed_never_the_heavy_rest() {
    // A type's change sent the whole model again, a project's pictures, scans, PDFs and drawings with it, to every guest.
    let mut host = house();
    let mut copy = (*host.model).clone();
    let before = Arc::clone(&host.model);
    host.execute("type", &json!({"category": "wall", "name": "Co-Work 150", "thickness": 150})).unwrap();
    let d = delta(&before, &host.model).unwrap();
    let Delta::Settings { settings, links, .. } = &d else { panic!("a settings delta, not {d:?}") };
    let mut sent: Vec<&str> = settings.keys().map(String::as_str).collect();
    sent.sort_unstable();
    assert_eq!(sent, ["library", "types"], "the types changed, and the library that names them: nothing else travels");
    assert!(links.is_empty());
    let wire = serde_json::to_string(&d).unwrap();
    let all = serde_json::to_string(&whole(&host.model).unwrap()).unwrap();
    assert!(wire.len() * 3 < all.len(), "{} bytes for a type, of {} for the whole model", wire.len(), all.len());
    copy = apply(&copy, &serde_json::from_str(&wire).unwrap()).unwrap();
    assert_eq!(json_of(&copy), json_of(&host.model));
}

#[test]
fn a_group_edited_reaches_the_copy_as_its_settings_with_its_members_parts() {
    // A group's members are parts of the library, which a settings delta's library didn't index: the copy refused it.
    let mut host = house();
    let mut copy = (*host.model).clone();
    let w = host.model.next_id;
    step(&mut host, &mut copy, "wall", json!({"points": [[0, 40000], [6000, 40000]]}));
    let g = step(&mut host, &mut copy, "create_group", json!({"ids": [w]}))["id"].clone();
    step(&mut host, &mut copy, "edit_group", json!({"id": g}));
    step(&mut host, &mut copy, "move", json!({"ids": [w], "by": [0, 500]}));
    step(&mut host, &mut copy, "finish_group", json!({}));
    step(&mut host, &mut copy, "undo", json!({}));
}

/// `cmd` run on the host, and the copy fed its delta through JSON: the host's model after.
fn step(host: &mut Session, copy: &mut Model, cmd: &str, params: Value) -> Value {
    let before = Arc::clone(&host.model);
    let got = host.execute(cmd, &params).unwrap_or_else(|e| panic!("{cmd}: {e}"));
    let d = delta(&before, &host.model).unwrap();
    let d: Delta = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
    *copy = apply(copy, &d).unwrap_or_else(|e| panic!("{cmd}: {e}"));
    assert_eq!(json_of(copy), json_of(&host.model), "after {cmd}, the copy is the host's model");
    got
}

#[test]
fn a_settings_delta_that_does_not_fit_never_changes_the_copy() {
    let host = house();
    let copy = (*host.model).clone();
    let bad = |settings: Value| -> Delta {
        let settings = settings.as_object().unwrap().clone();
        Delta::Settings {
            next_id: copy.next_id,
            put: vec![],
            gone: vec![],
            settings,
            links: Default::default(),
            entries: Default::default(),
            dropped: Default::default(),
        }
    };
    for (d, why) in [
        (bad(json!({"nonsense": 1})), "nonsense"),
        (bad(json!({"units": "furlongs"})), "units"),
        (bad(json!({"elements": {}})), "elements"),
        (bad(json!({"uid": 7})), "uid"),
    ] {
        let e = apply(&copy, &d).err().unwrap_or_else(|| panic!("{why} must be refused"));
        assert!(!e.is_empty(), "{why}");
    }
}

#[test]
fn nothing_changed_is_an_empty_delta() {
    let host = house();
    let d = delta(&host.model, &host.model).unwrap();
    assert_eq!(d, Delta::Elements { next_id: host.model.next_id, put: vec![], gone: vec![] });
    assert_eq!(json_of(&apply(&host.model, &d).unwrap()), json_of(&host.model));
}

#[test]
fn a_delta_that_does_not_fit_never_changes_the_copy_and_says_why() {
    let mut host = house();
    let copy = (*host.model).clone();
    let wall_id = wall(&mut host, 40000);
    let door_id = host.model.next_id;
    host.execute("door", &json!({"at": [3000, 40000]})).unwrap();
    let with_door = (*host.model).clone();
    let guid = |m: &Model, id: Id| m.elements.guid(id).unwrap();
    let put = |m: &Model, id: Id| Put { id, guid: guid(m, id), element: m.elements.get(id).unwrap().clone() };
    let any = with_door.elements.iter().map(|(id, _)| *id).find(|id| *id != wall_id && *id != door_id).unwrap();
    let next = with_door.next_id;
    let bad = [
        // Gone, but the copy never had it.
        Delta::Elements { next_id: copy.next_id, put: vec![], gone: vec![wall_id] },
        // Another element's GUID.
        Delta::Elements { next_id: next, put: vec![Put { guid: guid(&copy, any), ..put(&with_door, wall_id) }], gone: vec![] },
        // A door with no wall to stand in.
        Delta::Elements { next_id: next, put: vec![put(&with_door, door_id)], gone: vec![] },
        // The next id behind one the copy has, or past where a project's ids end.
        Delta::Elements { next_id: 1, put: vec![], gone: vec![] },
        Delta::Elements { next_id: Id::MAX, put: vec![], gone: vec![] },
        Delta::Elements { next_id: next, put: vec![Put { id: crate::ids::LINKED + 5, ..put(&with_door, wall_id) }], gone: vec![] },
        // Not a model at all.
        Delta::Whole { model: "{not json".into(), links: Default::default() },
        Delta::Whole { model: "[]".into(), links: Default::default() },
    ];
    for d in bad {
        let kept = json_of(&copy);
        let e = apply(&copy, &d).expect_err(&format!("{d:?}"));
        assert!(!e.is_empty());
        assert_eq!(json_of(&copy), kept, "the copy is as it was");
    }
    // What isn't a delta is refused before it's one.
    for text in [
        r#"{"kind": "elements", "next_id": 5, "put": [], "gone": [], "extra": 1}"#,
        r#"{"kind": "everything"}"#,
        r#"{"kind": "whole"}"#,
        r#"{"kind": "elements", "next_id": -1, "put": [], "gone": []}"#,
    ] {
        assert!(serde_json::from_str::<Delta>(text).is_err(), "{text}");
    }
}

#[test]
fn a_guests_command_never_touches_the_hosts_disk_nor_replaces_the_project() {
    let mut s = house();
    s.author = Some("Ana".into());
    let w = wall(&mut s, 40000);
    let dir = std::env::temp_dir().join(format!("bimcraft-cowork-{}", std::process::id()));
    let file = dir.join("taken.bimcraft");
    let kept = Arc::clone(&s.model);
    let none = MadeIn::default();
    for (cmd, params, says) in [
        ("save", json!({"path": file.to_string_lossy()}), "file"),
        ("import_cad", json!({"path": file.to_string_lossy()}), "file"),
        ("modify", json!({"id": w, "path": "/etc/passwd"}), "file"),
        ("new", json!({}), "replace"),
        ("OPEN", json!({"path": file.to_string_lossy()}), "replace"),
    ] {
        let e = run_for_guest(&mut s, "Bo", cmd, &params, none.clone(), true).expect_err(cmd);
        assert!(e.contains(says), "{cmd}: {e}");
    }
    assert!(!file.exists(), "nothing was written");
    assert!(Arc::ptr_eq(&kept, &s.model), "nothing changed");
    // An edit goes through, as Bo's step; the session is the host's again after it.
    run_for_guest(
        &mut s,
        "Bo",
        "wall",
        &json!({"points": [[0, 46000], [6000, 46000]]}),
        MadeIn { phase: Some("Nowhere".into()), ..MadeIn::default() },
        true,
    )
    .unwrap();
    assert_eq!(s.steps(false)[0].by.as_deref(), Some("Bo"));
    assert_eq!((s.author.as_deref(), s.phase.as_deref(), s.option.as_deref()), (Some("Ana"), None, None));
    // When the host lets guests only look, what reads answers and what edits is refused, saying so.
    let kept = Arc::clone(&s.model);
    let e = run_for_guest(&mut s, "Bo", "wall", &json!({"points": [[0, 52000], [6000, 52000]]}), none.clone(), false).unwrap_err();
    assert!(e.contains("only look"), "{e}");
    assert!(run_for_guest(&mut s, "Bo", "inspect", &json!({}), none, false).is_ok());
    assert!(Arc::ptr_eq(&kept, &s.model));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn undo_takes_back_only_your_own_edits() {
    let mut s = house();
    s.author = Some("Ana".into());
    let a = wall(&mut s, 40000);
    let c = wall(&mut s, 43000);
    s.author = Some("Bo".into());
    let b = wall(&mut s, 46000);
    // Ana's last edit, under Bo's.
    by(&mut s, "Ana", "undo", json!({})).unwrap();
    assert!(s.model.elements.contains_key(a) && !s.model.elements.contains_key(c) && s.model.elements.contains_key(b));
    let top = s.steps(false)[0];
    assert!(top.label.starts_with("Undo") && top.by.as_deref() == Some("Ana"), "{top:?}");
    // Again: the one before it, past her own undo.
    by(&mut s, "Ana", "undo", json!({})).unwrap();
    assert!(!s.model.elements.contains_key(a) && s.model.elements.contains_key(b));
    let e = by(&mut s, "Ana", "undo", json!({})).unwrap_err();
    assert!(e.contains("nothing of yours"), "{e}");
    // Bo's is his.
    by(&mut s, "Bo", "undo", json!({})).unwrap();
    assert!(!s.model.elements.contains_key(b));
}

#[test]
fn each_persons_undo_list_is_what_their_undo_and_redo_take_back() {
    let mut s = house();
    s.author = Some("Ana".into());
    let w = wall(&mut s, 40000);
    by(&mut s, "Ana", "move", json!({"ids": [w], "by": [0, 100]})).unwrap();
    s.author = Some("Bo".into());
    wall(&mut s, 46000);
    let labels = |s: &Session, who: &str, redo: bool| s.own_steps(who, redo).iter().map(|st| st.label.clone()).collect::<Vec<_>>();
    assert_eq!(labels(&s, "Ana", false), ["Move", "Wall"], "hers, the next first, past Bo's");
    assert_eq!(labels(&s, "Bo", false), ["Wall"]);
    assert!(labels(&s, "Ana", true).is_empty());
    by(&mut s, "Ana", "undo", json!({})).unwrap();
    assert_eq!(labels(&s, "Ana", false), ["Wall"], "what she undid is no longer there to undo");
    assert_eq!(labels(&s, "Ana", true), ["Move"], "but to redo, named as it was");
    by(&mut s, "Ana", "redo", json!({})).unwrap();
    assert_eq!((labels(&s, "Ana", false), labels(&s, "Ana", true)), (vec!["Move".to_string(), "Wall".to_string()], vec![]));
    // The list's count is what `undo` takes: two of hers.
    let n = s.own_steps("Ana", false).len();
    by(&mut s, "Ana", "undo", json!({"count": n})).unwrap();
    assert!(s.own_steps("Ana", false).is_empty());
}

#[test]
fn undo_takes_back_several_of_your_edits_at_once_or_none() {
    let mut s = house();
    s.author = Some("Ana".into());
    let (a, c) = (wall(&mut s, 40000), wall(&mut s, 43000));
    s.author = Some("Bo".into());
    let b = wall(&mut s, 46000);
    by(&mut s, "Ana", "undo", json!({"count": 2})).unwrap();
    assert!(!s.model.elements.contains_key(a) && !s.model.elements.contains_key(c) && s.model.elements.contains_key(b));
    // Bo has one: two is refused whole.
    let kept = Arc::clone(&s.model);
    assert!(by(&mut s, "Bo", "undo", json!({"count": 2})).is_err());
    assert!(Arc::ptr_eq(&kept, &s.model) && s.model.elements.contains_key(b));
}

#[test]
fn an_undo_fails_and_names_who_changed_the_same_element_after_it() {
    let mut s = house();
    s.author = Some("Ana".into());
    let a = wall(&mut s, 40000);
    by(&mut s, "Bo", "move", json!({"ids": [a], "by": [0, 500]})).unwrap();
    let (kept, steps) = (Arc::clone(&s.model), s.history().len());
    let e = by(&mut s, "Ana", "undo", json!({})).unwrap_err();
    assert!(e.contains("Bo") && e.contains(&a.to_string()), "{e}");
    assert!(Arc::ptr_eq(&kept, &s.model) && s.history().len() == steps, "nothing changed");
    // Bo takes his back, and Ana's goes through.
    by(&mut s, "Bo", "undo", json!({})).unwrap();
    by(&mut s, "Ana", "undo", json!({})).unwrap();
    assert!(!s.model.elements.contains_key(a));
}

#[test]
fn an_undo_that_would_break_what_came_after_names_who_made_it() {
    let mut s = house();
    s.author = Some("Ana".into());
    let a = wall(&mut s, 40000);
    by(&mut s, "Bo", "door", json!({"at": [3000, 40000]})).unwrap();
    let kept = Arc::clone(&s.model);
    let e = by(&mut s, "Ana", "undo", json!({})).unwrap_err();
    assert!(e.contains("Bo"), "{e}");
    assert!(Arc::ptr_eq(&kept, &s.model) && s.model.elements.contains_key(a));
}

#[test]
fn redo_brings_back_what_your_undo_took_and_a_new_edit_of_yours_ends_it() {
    let mut s = house();
    s.author = Some("Ana".into());
    let a = wall(&mut s, 40000);
    let guid = s.model.elements.guid(a);
    by(&mut s, "Bo", "wall", json!({"points": [[0, 46000], [6000, 46000]]})).unwrap();
    by(&mut s, "Ana", "undo", json!({})).unwrap();
    assert!(!s.model.elements.contains_key(a));
    assert!(by(&mut s, "Bo", "redo", json!({})).unwrap_err().contains("nothing of yours"), "Bo undid nothing");
    by(&mut s, "Ana", "redo", json!({})).unwrap();
    assert_eq!(s.model.elements.guid(a), guid, "the same wall, by id and GUID");
    assert!(s.steps(false)[0].label.starts_with("Redo"));
    by(&mut s, "Ana", "undo", json!({})).unwrap();
    assert!(!s.model.elements.contains_key(a));
    wall(&mut s, 52000);
    let e = by(&mut s, "Ana", "redo", json!({})).unwrap_err();
    assert!(e.contains("nothing of yours"), "{e}");
}

#[test]
fn a_settings_change_is_undone_unless_someone_changed_settings_after_it() {
    let mut s = house();
    let types = |s: &Session| s.model.types.wall.len();
    let n = types(&s);
    by(&mut s, "Ana", "type", json!({"category": "wall", "name": "Ana 150", "thickness": 150})).unwrap();
    let b = {
        s.author = Some("Bo".into());
        wall(&mut s, 46000)
    };
    by(&mut s, "Ana", "undo", json!({})).unwrap();
    assert_eq!(types(&s), n, "her type is gone");
    assert!(s.model.elements.contains_key(b), "Bo's wall stays");
    by(&mut s, "Ana", "type", json!({"category": "wall", "name": "Ana 150", "thickness": 150})).unwrap();
    by(&mut s, "Bo", "type", json!({"category": "wall", "name": "Bo 250", "thickness": 250})).unwrap();
    let e = by(&mut s, "Ana", "undo", json!({})).unwrap_err();
    assert!(e.contains("Bo"), "{e}");
}

#[test]
fn a_guests_undo_on_the_host_is_the_guests_own() {
    let mut s = house();
    s.author = Some("Ana".into());
    let a = wall(&mut s, 40000);
    let b = s.model.next_id;
    let none = MadeIn::default();
    run_for_guest(&mut s, "Bo", "wall", &json!({"points": [[0, 46000], [6000, 46000]]}), none.clone(), true).unwrap();
    wall(&mut s, 52000);
    run_for_guest(&mut s, "Bo", "undo", &json!({}), none, true).unwrap();
    assert!(s.model.elements.contains_key(a) && !s.model.elements.contains_key(b));
    assert_eq!(s.author.as_deref(), Some("Ana"));
}

#[test]
fn a_guests_group_edit_and_conflict_fix_land_on_the_hosts_session() {
    let mut s = house();
    s.author = Some("Ana".into());
    let w = wall(&mut s, 40000);
    let g = s.execute("create_group", &json!({"ids": [w]})).unwrap()["id"].as_u64().unwrap();
    let none = MadeIn::default();
    // Edit Group's commands make no undo step, but the edit is the host session's, as `resolve_group`'s step is: a guest's go
    // there, and while the host lets guests only look they are refused.
    for c in ["edit_group", "add_to_group", "remove_from_group", "finish_group", "cancel_group", "resolve_group"] {
        assert_eq!(place(c, &json!({})), Place::Host, "{c}");
    }
    let e = run_for_guest(&mut s, "Bo", "edit_group", &json!({"id": g}), none.clone(), false).unwrap_err();
    assert!(e.contains("only look"), "{e}");
    assert_eq!(s.editing_group(), None);
    // Bo edits the group on the host: its wall moves freely there, and Finish finds the edit he began.
    run_for_guest(&mut s, "Bo", "edit_group", &json!({"id": g}), none.clone(), true).unwrap();
    assert_eq!(s.editing_group(), Some(s.model.guid(g)));
    run_for_guest(&mut s, "Bo", "move", &json!({"ids": [w], "by": [0, 500]}), none.clone(), true).unwrap();
    run_for_guest(&mut s, "Bo", "finish_group", &json!({}), none.clone(), true).unwrap();
    assert_eq!(s.editing_group(), None);
    // Moved outside Edit Group, the wall is a conflict; his Ungroup of it is done on the host, as his step.
    let moved = json!({"ids": [w], "by": [0, 500]});
    let e = run_for_guest(&mut s, "Bo", "move", &moved, none.clone(), true).unwrap_err();
    assert!(crate::groups::is_conflict(&e), "{e}");
    run_for_guest(&mut s, "Bo", "resolve_group", &json!({"fix": "ungroup", "command": "move", "params": moved}), none.clone(), true)
        .unwrap();
    assert!(!s.model.elements.contains_key(g), "ungrouped");
    assert_eq!(s.steps(false)[0].by.as_deref(), Some("Bo"));
    // What would replace the host's project isn't run through it.
    let e = run_for_guest(&mut s, "Bo", "resolve_group", &json!({"fix": "ungroup", "command": "NEW"}), none, true).unwrap_err();
    assert!(e.contains("isn't run through it"), "{e}");
    assert!(s.model.elements.contains_key(w));
    assert_eq!(s.author.as_deref(), Some("Ana"));
}

#[test]
fn outside_a_session_undo_and_redo_are_as_they_always_were() {
    let mut s = house();
    let a = wall(&mut s, 40000);
    s.execute("undo", &json!({})).unwrap();
    assert!(!s.model.elements.contains_key(a));
    assert_eq!(s.steps(true).len(), 1, "on the redo stack, as before");
    s.execute("redo", &json!({})).unwrap();
    assert!(s.model.elements.contains_key(a));
    assert!(s.steps(false).iter().all(|st| st.by.is_none()));
}

#[test]
fn a_whole_model_carries_the_linked_models_a_guest_cant_read_from_its_own_disk() {
    let dir = std::env::temp_dir().join(format!("bimcraft-cowork-links-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("neighbour.bimc");
    let mut neighbour = house();
    neighbour.execute("save", &json!({"path": file.to_string_lossy()})).unwrap();
    let mut host = house();
    let copy = (*host.model).clone();
    let before = Arc::clone(&host.model);
    host.execute("link", &json!({"path": file.to_string_lossy()})).unwrap();
    // The guest's disk hasn't the file: only what the delta brings.
    std::fs::remove_dir_all(&dir).unwrap();
    let d = delta(&before, &host.model).unwrap();
    let d: Delta = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
    let copy = apply(&copy, &d).unwrap();
    assert_eq!(copy.loaded.keys().collect::<Vec<_>>(), host.model.loaded.keys().collect::<Vec<_>>());
    let (path, theirs) = host.model.loaded.iter().next().unwrap();
    assert_eq!(json_of(&copy.loaded[path]), json_of(theirs), "the linked model as the host read it");
    // A welcome is the whole model, links and all.
    let w = apply(&Model::new("Project"), &whole(&host.model).unwrap()).unwrap();
    assert_eq!((json_of(&w), w.loaded.len()), (json_of(&host.model), 1));
    // A link that doesn't read is refused with the rest.
    let Delta::Whole { model, .. } = whole(&host.model).unwrap() else { panic!() };
    let bad = Delta::Whole { model, links: [(path.clone(), "{not json".to_string())].into() };
    assert!(apply(&copy, &bad).is_err());
}

#[test]
fn a_guests_batch_is_one_step_of_theirs_or_nothing() {
    let mut s = house();
    s.author = Some("Ana".into());
    let none = MadeIn::default();
    let walls = |y: i64| ("wall".to_string(), json!({"points": [[0, y], [6000, y]]}));
    let made = batch_for_guest(&mut s, "Bo", "Draw", &[walls(40000), walls(43000)], none.clone(), true).unwrap();
    assert_eq!(made.len(), 2);
    let top = s.steps(false)[0];
    assert_eq!((top.label.as_str(), top.by.as_deref()), ("Draw", Some("Bo")));
    assert_eq!(s.author.as_deref(), Some("Ana"), "the host's again");
    let kept = Arc::clone(&s.model);
    for bad in [
        vec![walls(46000), ("save".to_string(), json!({"path": "/tmp/x.bimc"}))],
        vec![walls(46000), ("new".to_string(), json!({}))],
        vec![walls(46000), ("door".to_string(), json!({"at": [99000, 99000]}))],
    ] {
        assert!(batch_for_guest(&mut s, "Bo", "Draw", &bad, none.clone(), true).is_err(), "{bad:?}");
        assert!(Arc::ptr_eq(&kept, &s.model), "none of it stays");
    }
    let e = batch_for_guest(&mut s, "Bo", "Draw", &[walls(46000)], none, false).unwrap_err();
    assert!(e.contains("only look"), "{e}");
}

#[test]
fn a_guests_script_is_one_step_of_theirs_once_its_dry_run_passes() {
    let mut s = house();
    s.author = Some("Ana".into());
    let none = MadeIn::default();
    let script = "@a = wall {\"points\": [[0, 40000], [6000, 40000]]}\nwall {\"points\": [[6000, 40000], [6000, 46000]]}";
    let done = script_for_guest(&mut s, "Bo", script, none.clone(), true).unwrap();
    assert_eq!(done.len(), 2);
    let top = s.steps(false)[0];
    assert_eq!((top.label.as_str(), top.by.as_deref()), ("Script", Some("Bo")));
    assert_eq!(s.author.as_deref(), Some("Ana"));
    let kept = Arc::clone(&s.model);
    // What a dry run refuses, a guest's script never does: a file, another project, an undo.
    for bad in ["wall {\"points\": [[0, 50000], [6000, 50000]]}\nsave {\"path\": \"/tmp/x.bimc\"}", "new {}", "undo {}"] {
        assert!(script_for_guest(&mut s, "Bo", bad, none.clone(), true).is_err(), "{bad}");
        assert!(Arc::ptr_eq(&kept, &s.model), "none of it stays");
    }
    let e = script_for_guest(&mut s, "Bo", script, none, false).unwrap_err();
    assert!(e.contains("only look"), "{e}");
}

#[test]
fn a_guest_imports_a_file_of_its_own_through_the_host_which_keeps_nothing_of_it() {
    let mut s = house();
    s.author = Some("Ana".into());
    let none = MadeIn::default();
    let pat = crate::commands::base64(b"*Guest Diagonal, a guest's\n45, 0,0, 0,3.175\n");
    let params = json!({"path": "/home/bo/patterns.pat"});
    assert_eq!(guest_import("import_fill_patterns", &params).as_deref(), Some("/home/bo/patterns.pat"));
    import_for_guest(&mut s, "Bo", "import_fill_patterns", &params, "../../patterns.pat", &pat, none.clone(), true).unwrap();
    assert!(s.model.fill_patterns.contains_key("Guest Diagonal"));
    let top = s.steps(false)[0];
    assert_eq!(top.by.as_deref(), Some("Bo"));
    assert!(!s.no_files && s.author.as_deref() == Some("Ana"), "the session as it was");
    let second = crate::commands::base64(b"*Extensionless, another pattern\n45, 0,0, 0,3.175\n");
    import_for_guest(&mut s, "Bo", "import_fill_patterns", &params, "patterns", &second, none.clone(), true).unwrap();
    assert!(s.model.fill_patterns.contains_key("Extensionless"));
    // A link would point at the host's temporary folder; a save, a file of the host's; neither is a guest's import.
    for (command, params) in [("import_cad", json!({"path": "/home/bo/a.dxf", "link": true})), ("save", json!({"path": "/tmp/x.bimc"}))] {
        assert!(guest_import(command, &params).is_none(), "{command}");
        assert!(import_for_guest(&mut s, "Bo", command, &params, "a.dxf", &pat, none.clone(), true).is_err(), "{command}");
    }
    let big = crate::commands::base64(&vec![b' '; crate::cowork::MAX_IMPORT + 1]);
    assert!(import_for_guest(&mut s, "Bo", "import_fill_patterns", &params, "p.pat", &big, none.clone(), true).is_err(), "too big");
    assert!(import_for_guest(&mut s, "Bo", "import_fill_patterns", &params, "p.pat", "not base64!", none.clone(), true).is_err());
    let e = import_for_guest(&mut s, "Bo", "import_fill_patterns", &params, "p.pat", &pat, none, false).unwrap_err();
    assert!(e.contains("only look"), "{e}");
}

#[test]
fn a_guests_import_takes_only_its_own_keys_and_writes_no_index() {
    let mut s = house();
    let dir = tempfile::tempdir().unwrap();
    let kept = dir.path().join("indexes");
    let scan = crate::commands::base64(b"0 0 0\n1 0 0\n0 1 0.1\n");
    let params = json!({"path": "/home/bo/scan.xyz", "name": "Bo's", "index": true, "index_dir": kept});
    let r = import_for_guest(&mut s, "Bo", "point_cloud", &params, "scan.xyz", &scan, MadeIn::default(), true).unwrap();
    assert_eq!((r["cloud"].as_str(), &r["index"]), (Some("Bo's"), &Value::Null), "{r}");
    assert!(!kept.exists(), "nothing is written for a guest");
}

/// Files named below the top of a command's parameters, in the shapes commands take them and in shapes none does yet.
fn nested_files(path: &std::path::Path) -> [Value; 7] {
    let path = path.to_string_lossy();
    [
        json!({"name": "Guest's", "texture": {"kind": "image", "path": path}}),
        json!({"name": "Guest's", "cut_image": {"path": path}}),
        json!({"name": "Guest's", "surface_image": {"path": path}}),
        json!({"name": "Guest's", "category": "generic", "nest": {"name": "Inner", "path": path}}),
        json!({"items": [{"of": {"save": path}}]}),
        json!({"items": [[{"file": path}]]}),
        json!({"of": {"path": [path]}}),
    ]
}

#[test]
fn a_file_named_at_any_depth_is_behind_the_fence_for_every_command() {
    // Every command, and one added later is in it too.
    let mut s = house();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("never");
    let kept = Arc::clone(&s.model);
    for command in crate::engine::commands() {
        for params in nested_files(&file) {
            let e = run_for_guest(&mut s, "Bo", command.id, &params, MadeIn::default(), true).expect_err(command.id);
            assert!(e.contains("host's machine") || e.contains("replace the project"), "{} {params}: {e}", command.id);
            // A plugin's permission is asked by the same rule.
            if command.files == crate::engine::Files::Conditional {
                assert!(crate::engine::touches_files(command, &params).is_some(), "{} {params}", command.id);
            }
        }
    }
    assert!(!file.exists() && Arc::ptr_eq(&kept, &s.model));
}

/// A picture and a family's file in `dir`, and the calls that read them from below the top of their parameters.
fn nested_reads(dir: &std::path::Path) -> [(&'static str, Value); 3] {
    let (png, family) = (dir.join("own.png"), dir.join("inner.json"));
    noise_png(&png, 4);
    std::fs::write(&family, r#"{"category": "generic", "types": {"One": {}}}"#).unwrap();
    [
        ("material", json!({"name": "Cut", "cut_image": {"path": png}})),
        ("material", json!({"name": "Surface", "surface_image": {"path": png}})),
        ("family", json!({"name": "Outer", "category": "generic", "types": {"One": {}}, "nest": {"name": "Inner", "path": family}})),
    ]
}

#[test]
fn a_guest_reads_no_file_named_below_the_top_of_the_parameters() {
    let mut s = house();
    let dir = tempfile::tempdir().unwrap();
    let kept = Arc::clone(&s.model);
    for (command, params) in nested_reads(dir.path()) {
        let e = run_for_guest(&mut s, "Bo", command, &params, MadeIn::default(), true).expect_err(command);
        assert!(e.contains("file"), "{command}: {e}");
        let script = format!("{command} {params}");
        assert!(script_for_guest(&mut s, "Bo", &script, MadeIn::default(), true).is_err(), "{script}");
        assert!(matches!(place(command, &params), Place::Refused(_)), "{command}");
    }
    assert!(Arc::ptr_eq(&kept, &s.model), "nothing changed");
}

#[test]
fn a_guest_edits_a_family_that_records_where_it_was_imported_from() {
    let mut s = house();
    let source = json!({"path": "/home/ana/chair.obj", "object": "chair", "origin": [0, 0, 0]});
    let inner = json!({"category": "generic", "types": {"One": {}}, "source": source});
    let params = json!({"name": "Outer", "category": "generic", "types": {"One": {}}, "nest": {"name": "Inner", "definition": inner}});
    run_for_guest(&mut s, "Bo", "family", &params, MadeIn::default(), true).unwrap();
    assert!(s.model.families.contains_key("Outer"));
}

#[test]
fn the_hosts_own_session_reads_and_writes_what_it_names_at_any_depth() {
    let _serial = crate::cloud::lod::SERIAL.lock();
    let mut s = house();
    let dir = tempfile::tempdir().unwrap();
    for (command, params) in nested_reads(dir.path()) {
        s.execute(command, &params).unwrap();
    }
    assert!(s.model.materials["Cut"].cut_image.is_some() && s.model.materials["Surface"].surface_image.is_some());
    let scan = dir.path().join("own.xyz");
    std::fs::write(&scan, "0 0 0\n1 0 0\n0 1 0.1\n").unwrap();
    let kept = dir.path().join("indexes");
    let r = s.execute("point_cloud", &json!({"path": scan, "index": true, "index_dir": kept})).unwrap();
    assert!(r["index"].is_object() && kept.is_dir(), "{r}");
}

#[test]
fn a_guests_window_runs_what_reads_itself_and_sends_what_edits() {
    let none = json!({});
    for (command, params, want) in [
        ("wall", json!({"points": [[0, 0], [1000, 0]]}), Place::Host),
        ("WA", none.clone(), Place::Host),
        ("undo", none.clone(), Place::Host),
        ("redo", json!({"count": 2}), Place::Host),
        ("my_plugin_command", none.clone(), Place::Host),
        ("inspect", none.clone(), Place::Here),
        ("save", json!({"path": "/tmp/copy.bimc"}), Place::Here),
        ("render", none.clone(), Place::Here),
    ] {
        assert_eq!(place(command, &params), want, "{command} {params}");
    }
    for (command, params, says) in [
        ("open", json!({"path": "/tmp/x.bimc"}), "leave"),
        ("New", none.clone(), "leave"),
        ("import_cad", json!({"path": "/tmp/plan.dxf"}), "host"),
        ("point_cloud", json!({"path": "/tmp/scan.pts"}), "host"),
    ] {
        match place(command, &params) {
            Place::Refused(why) => assert!(why.contains(says), "{command}: {why}"),
            other => panic!("{command}: {other:?}"),
        }
    }
}

#[test]
fn a_presence_goes_as_json_and_one_that_cant_be_drawn_is_refused() {
    let s = house();
    let wall = s.model.elements.iter().find(|(_, e)| e.category() == "wall").map(|(id, _)| *id).unwrap();
    let camera = crate::view3d::Camera {
        azimuth: 225.0,
        elevation: 30.0,
        scale: 0.05,
        target: [4000.0, 3000.0, 1500.0],
        width: 800,
        height: 600,
        lens: Some(35.0),
        oblique: None,
    };
    let p = Presence {
        view: Some(On { kind: "plan".into(), of: s.model.elements.guid(wall) }),
        cursor: Some(crate::geom::P2(1000.0, 2000.0)),
        zoom: Some((4000.0, 3000.0, 0.1)),
        camera: Some(Look::of(&camera)),
        selection: vec![s.model.elements.guid(wall).unwrap()],
    };
    let back: Presence = serde_json::from_value(serde_json::to_value(&p).unwrap()).unwrap();
    assert_eq!(back, p);
    assert_eq!(back.check(), Ok(()));
    assert_eq!(back.camera.unwrap().camera(), camera, "the camera, whole");
    // Where it looks from: the eye in perspective, and in a parallel view somewhere back along its line, never the target.
    assert_eq!(Look::of(&camera).eye(), camera.eye().unwrap());
    let parallel = Look::of(&crate::view3d::Camera { lens: None, ..camera });
    let eye = parallel.eye();
    assert!(eye.iter().all(|c| c.is_finite()) && eye != camera.target);
    assert_eq!(Presence::default().check(), Ok(()), "nothing to show is a presence too");
    let mut bad = Vec::new();
    for change in [
        |p: &mut Presence| p.cursor = Some(crate::geom::P2(f64::NAN, 0.0)),
        |p: &mut Presence| p.cursor = Some(crate::geom::P2(1e12, 0.0)),
        |p: &mut Presence| p.zoom = Some((0.0, 0.0, 0.0)),
        |p: &mut Presence| p.zoom = Some((0.0, 0.0, f64::INFINITY)),
        |p: &mut Presence| p.camera.as_mut().unwrap().scale = -1.0,
        |p: &mut Presence| p.camera.as_mut().unwrap().target[2] = f64::NAN,
        |p: &mut Presence| p.camera.as_mut().unwrap().lens = Some(1e9),
        |p: &mut Presence| p.camera.as_mut().unwrap().width = 0,
        |p: &mut Presence| p.camera.as_mut().unwrap().elevation = 500.0,
        |p: &mut Presence| p.view.as_mut().unwrap().kind = "a very long kind of view".into(),
        |p: &mut Presence| p.selection = vec![crate::ids::Guid::default()],
        |p: &mut Presence| p.selection = vec![crate::ids::Guid::new(); crate::cowork::MAX_SELECTION + 1],
    ] {
        let mut q = p.clone();
        change(&mut q);
        bad.push(q.check().err());
    }
    assert!(bad.iter().all(Option::is_some), "{bad:?}");
    for text in [r#"{"cursor": [0, 0], "extra": 1}"#, r#"{"camera": {"azimuth": 0}}"#, r#"{"selection": "all"}"#] {
        assert!(serde_json::from_str::<Presence>(text).is_err(), "{text}");
    }
}

#[test]
fn a_scene_boxes_the_elements_asked_for_by_their_triangles() {
    let mut s = Session::new();
    let w = wall(&mut s, 0);
    let scene = crate::view3d::Scene::new(&s.model);
    let boxes = scene.boxes(&[w, 999_999].into_iter().collect());
    assert_eq!(boxes.keys().copied().collect::<Vec<_>>(), [w], "an element the scene doesn't draw has no box");
    let (lo, hi) = boxes[&w];
    assert!(lo[0] <= 0.0 && hi[0] >= 6000.0 && lo[2] <= 0.0 && hi[2] > 2000.0, "the wall, end to end and floor to top: {lo:?} {hi:?}");
    assert!(scene.boxes(&Default::default()).is_empty());
}

#[test]
fn an_element_someone_is_editing_is_theirs_and_anothers_edit_of_it_is_refused() {
    let mut s = house();
    s.author = Some("Ana".into());
    let (a, b) = (wall(&mut s, 40000), wall(&mut s, 50000));
    let guid = s.model.elements.guid(a).unwrap();
    s.held.insert(guid, "Ana".into());
    let kept = Arc::clone(&s.model);
    let e = by(&mut s, "Bo", "move", json!({"ids": [a, b], "by": [0, 500]})).unwrap_err();
    assert!(e.contains("Ana") && e.contains(&a.to_string()), "{e}");
    assert!(Arc::ptr_eq(&kept, &s.model), "nothing of it moved");
    assert!(by(&mut s, "Bo", "delete", json!({"ids": [a]})).unwrap_err().contains("Ana"));
    // What nobody holds is anyone's, and what Ana holds is hers to change.
    by(&mut s, "Bo", "move", json!({"ids": [b], "by": [0, 500]})).unwrap();
    by(&mut s, "Ana", "move", json!({"ids": [a], "by": [0, 500]})).unwrap();
    // Bo's undo of his move is his, since nobody holds b; Ana's undo can't take her wall from under Bo once he holds it.
    s.held.insert(s.model.elements.guid(b).unwrap(), "Bo".into());
    assert!(by(&mut s, "Ana", "move", json!({"ids": [b], "by": [0, 500]})).unwrap_err().contains("Bo"));
    by(&mut s, "Bo", "undo", json!({})).unwrap();
    // A batch is all or nothing.
    let kept = Arc::clone(&s.model);
    let r = batch_for_guest(&mut s, "Cy", "Two", &[("move".into(), json!({"ids": [b], "by": [0, 1]}))], MadeIn::default(), true);
    assert!(r.unwrap_err().contains("Bo") && Arc::ptr_eq(&kept, &s.model));
    // Outside a session nobody holds anything.
    s.author = None;
    s.held.clear();
    s.execute("move", &json!({"ids": [a, b], "by": [0, 1]})).unwrap();
}

/// A PNG of `w` px square at `path`, of noise, which no packing makes small.
fn noise_png(path: &std::path::Path, w: u32) {
    let mut x: u32 = 2_463_534_242;
    let rgba: Vec<u8> = (0..w * w * 4)
        .map(|i| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            if i % 4 == 3 { 255 } else { x as u8 }
        })
        .collect();
    let png = tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(w, w).unwrap()).unwrap().encode_png().unwrap();
    std::fs::write(path, png).unwrap();
}

#[test]
fn a_heavy_setting_travels_by_entry_only_the_ones_that_changed() {
    // A project's pictures, PDFs, scans, drawings and families went whole when one of them changed: a small picture placed sent
    // every big one again.
    let dir = tempfile::tempdir().unwrap();
    let (big, small) = (dir.path().join("big.png"), dir.path().join("small.png"));
    noise_png(&big, 300);
    noise_png(&small, 4);
    let mut host = house();
    host.execute("image", &json!({"path": big.to_string_lossy(), "at": [40000, 0], "width": 4000})).unwrap();
    let mut copy = (*host.model).clone();
    let before = Arc::clone(&host.model);
    let placed = host.execute("image", &json!({"path": small.to_string_lossy(), "at": [50000, 0], "width": 400})).unwrap();
    let d = delta(&before, &host.model).unwrap();
    let Delta::Settings { settings, entries, .. } = &d else { panic!("a settings delta, not {d:?}") };
    assert!(!settings.contains_key("images"), "the pictures don't go whole");
    assert_eq!(entries["images"].as_object().map(|o| o.len()), Some(1), "only the new picture goes");
    let wire = serde_json::to_string(&d).unwrap();
    assert!((wire.len() as u64) < std::fs::metadata(&big).unwrap().len(), "{} bytes", wire.len());
    copy = apply(&copy, &serde_json::from_str(&wire).unwrap()).unwrap();
    assert_eq!(json_of(&copy), json_of(&host.model));
    // One gone goes by its name.
    let before = Arc::clone(&host.model);
    host.execute("delete", &json!({"ids": [placed["id"]]})).unwrap();
    let pictures = |m: &Model| m.images.len();
    if pictures(&host.model) < pictures(&before) {
        let d = delta(&before, &host.model).unwrap();
        let Delta::Settings { dropped, .. } = &d else { panic!("a settings delta, not {d:?}") };
        assert_eq!(dropped["images"].len(), 1);
    }
    copy = apply(&copy, &delta(&before, &host.model).unwrap()).unwrap();
    assert_eq!(json_of(&copy), json_of(&host.model));
}

/// A guest joins a project with shared nested instances (T6b): its copy takes the host's elements of them, by the host's ids,
/// and keeps in step through a move of their host, a family edit, a tag on one and its host deleted, with their plan marks.
#[test]
fn shared_nested_elements_reach_a_guest_by_the_hosts_ids() {
    let mut host = Session::new();
    host.script(
        r#"family {"name": "Cabinet", "category": "furniture", "parameters": [{"name": "Width", "value": 600}], "types": {"Small": {"Width": 600}}, "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", 400], [0, 400]], "to": 800}]}
family {"name": "Cabinet", "nest": {"name": "Handle", "definition": {"category": "generic", "shared": true, "types": {"Lever": {}}, "symbols": [{"line": [[0, 0], [40, 0]]}]}}}
family {"name": "Cabinet", "nested_instance": {"family": "Handle", "type": "Lever", "at": [100, 50]}}
component {"family": "Cabinet", "type": "Small", "at": [5000, 0]}
component {"family": "Cabinet", "type": "Small", "at": [8000, 0]}"#,
    )
    .unwrap();
    let same = |copy: &Model, host: &Model| {
        assert_eq!(copy.next_id, host.next_id);
        for (id, e) in &host.elements {
            assert_eq!(copy.elements.get(*id), Some(e), "element {id}");
            assert_eq!(copy.elements.guid(*id), host.elements.guid(*id), "element {id}'s GUID");
        }
        assert_eq!(copy.elements.len(), host.elements.len());
    };
    let nested = |m: &Model| -> Vec<Id> {
        m.elements.iter().filter(|(_, e)| matches!(e, crate::model::Element::Nested(_))).map(|(id, _)| *id).collect()
    };
    assert_eq!(nested(&host.model).len(), 2);
    let marked = |m: &Model| m.elements.values().all(|e| !matches!(e, crate::model::Element::Nested(n) if n.marks.is_empty()));
    assert!(marked(&host.model), "the handles' plan marks");
    let d: Delta = serde_json::from_str(&serde_json::to_string(&whole(&host.model).unwrap()).unwrap()).unwrap();
    let mut copy = apply(&Model::new("Guest"), &d).unwrap();
    same(&copy, &host.model);
    let first = host.model.elements.iter().find(|(_, e)| matches!(e, crate::model::Element::Component(_))).map(|(id, _)| *id).unwrap();
    step(&mut host, &mut copy, "move", json!({"ids": [first], "by": [0, 500]}));
    same(&copy, &host.model);
    let guid = host.model.families["Cabinet"].nested_instances[0].guid;
    step(&mut host, &mut copy, "family", json!({"name": "Cabinet", "nested_instance": {"guid": guid, "at": [200, 50]}}));
    same(&copy, &host.model);
    let handle = nested(&host.model)[0];
    step(&mut host, &mut copy, "tag", json!({"ids": [handle]}));
    step(&mut host, &mut copy, "wall", json!({"points": [[0, 40000], [6000, 40000]]}));
    step(&mut host, &mut copy, "delete", json!({"ids": [first]}));
    same(&copy, &host.model);
    assert_eq!(nested(&copy).len(), 1);
    assert!(marked(&copy), "the guest's copy has their plan marks too");
}

/// A guest's lease on a shared nested instance's element doesn't hold up its host: the element follows from it.
#[test]
fn a_lease_on_a_shared_nested_element_doesnt_hold_its_host() {
    let mut host = Session::new();
    host.script(
        r#"family {"name": "Cabinet", "category": "furniture", "parameters": [{"name": "Width", "value": 600}], "types": {"Small": {"Width": 600}}, "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", 400], [0, 400]], "to": 800}]}
family {"name": "Cabinet", "nest": {"name": "Handle", "definition": {"category": "generic", "shared": true, "types": {"Lever": {}}, "forms": [{"profile": [[0, 0], [40, 0], [40, 20], [0, 20]], "to": 30}]}}}
family {"name": "Cabinet", "nested_instance": {"family": "Handle", "type": "Lever", "at": [100, 50]}}
component {"family": "Cabinet", "type": "Small", "at": [5000, 0]}"#,
    )
    .unwrap();
    let cabinet = host.model.elements.iter().find(|(_, e)| matches!(e, crate::model::Element::Component(_))).map(|(id, _)| *id).unwrap();
    let handle = host.model.elements.iter().find(|(_, e)| matches!(e, crate::model::Element::Nested(_))).map(|(id, _)| *id).unwrap();
    host.held.insert(host.model.guid(handle), "Ana".into());
    by(&mut host, "Bo", "move", json!({"ids": [cabinet], "by": [1000, 0]})).unwrap();
}
