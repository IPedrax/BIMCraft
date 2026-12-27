//! Keynotes of a linked project: used here, edited here, and written back to its file one by one.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::engine::Session;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

const NOTES: &str = "04\tMasonry\n04 20\tBrick, 100 mm\t04\n04 30\tBlock, 200 mm\t04\n08\tOpenings\n08 10\tTimber door\t08\n";

/// A folder with the office's project in it, `Office.bimc`, whose keynotes are `NOTES`.
fn office() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let text = dir.path().join("notes.txt");
    std::fs::write(&text, NOTES).unwrap();
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [3000, 0]]}));
    run(&mut s, "classification_table", json!({"path": text.to_string_lossy(), "system": "keynote"}));
    run(&mut s, "classification_parameters", json!({"system": "keynote"}));
    let path = dir.path().join("Office.bimc");
    run(&mut s, "save", json!({"path": path.to_string_lossy()}));
    (dir, path)
}

fn open(path: &Path) -> Session {
    let mut s = Session::new();
    run(&mut s, "open", json!({"path": path.to_string_lossy()}));
    s
}

const LINKED: &str = "Keynote (Office)";

/// A project of someone's with a wall, the office's linked and its keynotes in use.
fn host(office: &Path) -> (Session, u64) {
    let mut s = Session::new();
    let r = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]]}));
    let wall = r["id"].as_u64().or_else(|| r["ids"][0].as_u64()).unwrap();
    run(&mut s, "link", json!({"path": office.to_string_lossy()}));
    let r = run(&mut s, "keynote_source", json!({"link": "Office"}));
    assert_eq!(r["table"], LINKED, "{r}");
    (s, wall)
}

/// The keynotes of `table`, as `key text`, in order.
fn told(s: &Session, table: &str) -> Vec<String> {
    s.model.classification.tables[table].items.iter().map(|i| format!("{} {}", i.code, i.title)).collect()
}

fn id_of(s: &Session, table: &str, key: &str) -> String {
    s.model.classification.tables[table].items.iter().find(|i| i.code == key).unwrap().guid.to_string()
}

fn edit(s: &mut Session, key: &str, p: Value) -> Value {
    let mut p = p;
    p["id"] = json!(id_of(s, LINKED, key));
    run(s, "keynote_edit", json!({"set": [p]}))
}

fn sync(s: &mut Session) -> Value {
    run(s, "keynote_sync", json!({}))
}

fn shown(s: &Session, id: u64, field: &str) -> Option<String> {
    crate::schedule::field_text_with(&s.model, id, field, &crate::rooms::Rooms::new(&s.model))
}

#[test]
fn every_keynote_has_an_id_that_stays_its_own() {
    let (dir, path) = office();
    let mut s = open(&path);
    let ids = |s: &Session| s.model.classification.tables["Keynote"].items.iter().map(|i| i.guid).collect::<Vec<_>>();
    let was = ids(&s);
    assert!(was.iter().all(|g| !g.is_nil()));
    assert_eq!(was.iter().collect::<std::collections::BTreeSet<_>>().len(), 5);
    // Loaded again with one text changed and one key new, the others keep theirs.
    let text = dir.path().join("notes.txt");
    std::fs::write(&text, NOTES.replace("100 mm", "90 mm") + "09\tFinishes\n").unwrap();
    run(&mut s, "classification_table", json!({"path": text.to_string_lossy(), "system": "keynote"}));
    assert_eq!(ids(&s)[..5], was[..]);
    // A file from before they had any: the same ids each time it is read, or two readers would not mean the same entry.
    let mut old: Value = serde_json::from_str(&crate::bimc::read_to_string(&path).unwrap()).unwrap();
    for i in old["classification"]["tables"]["Keynote"]["items"].as_array_mut().unwrap() {
        i.as_object_mut().unwrap().remove("guid");
    }
    let read = || crate::model::Model::from_json(&old.to_string()).unwrap().classification.tables["Keynote"].items.clone();
    assert!(read().iter().all(|i| !i.guid.is_nil()));
    assert_eq!(read(), read());
}

#[test]
fn a_linked_files_keynotes_are_used_in_the_project_as_its_own() {
    let (_dir, path) = office();
    let (mut s, wall) = host(&path);
    run(&mut s, "classify", json!({"assign": [{"target": wall.to_string(), "table": LINKED, "code": "04 20"}]}));
    assert_eq!(shown(&s, wall, "Keynote Title").as_deref(), Some("Brick, 100 mm"));
    run(&mut s, "schedule", json!({"name": "Notes", "category": "keynote"}));
    assert_eq!(run(&mut s, "schedule", json!({"name": "Notes"}))["rows"], json!([["04 20", "Brick, 100 mm"]]));
    let r = run(&mut s, "keynotes", json!({}));
    assert_eq!(r["using"], LINKED);
    let from: Vec<&Value> = r["sources"].as_array().unwrap().iter().filter(|x| !x["link"].is_null()).collect();
    assert_eq!(from.len(), 1, "the linked file is one source, before and after it is used: {r}");
    assert_eq!((&from[0]["pending"], &from[0]["status"]), (&json!(0), &json!("loaded")));
    // Kept with the project: it opens with them where the office's file isn't.
    let again = crate::model::Model::from_json(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(again.classification, s.model.classification);
    // Loading the system's parameters again leaves them reading the link's.
    run(&mut s, "classification_parameters", json!({"system": "keynote"}));
    assert_eq!(run(&mut s, "keynotes", json!({}))["using"], LINKED);
}

#[test]
fn a_project_with_its_own_keynotes_switches_to_a_links_and_back() {
    let (dir, path) = office();
    let mut s = Session::new();
    run(&mut s, "link", json!({"path": path.to_string_lossy()}));
    run(&mut s, "keynote_edit", json!({"set": [{"key": "A1", "text": "Ours"}]}));
    assert_eq!(run(&mut s, "keynotes", json!({}))["using"], Value::Null, "written, not yet in use");
    run(&mut s, "keynote_source", json!({"table": "Keynote"}));
    run(&mut s, "keynote_source", json!({"link": "Office"}));
    assert_eq!(run(&mut s, "keynotes", json!({}))["using"], LINKED);
    let r = run(&mut s, "keynote_source", json!({"table": "Keynote"}));
    assert_eq!(r["keynotes"], 1);
    // A link with none says so.
    let bare = dir.path().join("Bare.bimc");
    run(&mut Session::new(), "save", json!({"path": bare.to_string_lossy()}));
    run(&mut s, "link", json!({"path": bare.to_string_lossy()}));
    assert!(s.execute("keynote_source", &json!({"link": "Bare"})).unwrap_err().contains("holds no keynotes"));
}

#[test]
fn an_edit_an_addition_and_a_removal_are_written_back_and_what_holds_the_key_follows() {
    let (_dir, path) = office();
    // The office's own wall is keyed too.
    let mut o = open(&path);
    let theirs = *o.model.elements.iter().find(|(_, e)| e.category() == "wall").unwrap().0;
    run(&mut o, "classify", json!({"assign": [{"target": theirs.to_string(), "table": "Keynote", "code": "04 20"}]}));
    run(&mut o, "save", json!({}));
    let (mut s, wall) = host(&path);
    run(&mut s, "classify", json!({"assign": [{"target": wall.to_string(), "table": LINKED, "code": "04 20"}]}));

    edit(&mut s, "04 20", json!({"key": "04 25", "text": "Brick, 90 mm"}));
    let gone = id_of(&s, LINKED, "04 30");
    run(&mut s, "keynote_edit", json!({"set": [{"key": "08 20", "text": "Steel door", "under": "08"}], "remove": [gone]}));
    assert_eq!((shown(&s, wall, "Keynote Number"), shown(&s, wall, "Keynote Title")), (Some("04 25".into()), Some("Brick, 90 mm".into())));
    assert_eq!(told(&open(&path), "Keynote").len(), 5, "nothing is written until it is synced");

    let plan = run(&mut s, "keynote_sync", json!({"dry_run": true}));
    assert_eq!(plan["written"].as_array().unwrap().len(), 3, "{plan}");
    assert_eq!(told(&open(&path), "Keynote")[1], "04 20 Brick, 100 mm");

    let r = sync(&mut s);
    assert_eq!((r["written"].as_array().unwrap().len(), &r["conflicts"], &r["pending"]), (3, &json!([]), &json!(0)), "{r}");
    let o = open(&path);
    let want = ["04 Masonry", "04 25 Brick, 90 mm", "08 Openings", "08 10 Timber door", "08 20 Steel door"];
    assert_eq!(told(&o, "Keynote"), want);
    assert_eq!(told(&s, LINKED), want);
    assert_eq!(o.model.classification.tables["Keynote"].items[4].parent.as_deref(), Some("08"));
    assert_eq!(
        (shown(&o, theirs, "Keynote Number"), shown(&o, theirs, "Keynote Title")),
        (Some("04 25".into()), Some("Brick, 90 mm".into())),
        "the office's own wall follows its keynote"
    );
    // Again, there is nothing to write and the file isn't touched.
    let before = std::fs::metadata(&path).unwrap().modified().unwrap();
    assert_eq!(sync(&mut s)["written"], json!([]));
    assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), before);
}

#[test]
fn several_people_sync_their_own_keynotes_into_one_file_and_lose_none() {
    let (_dir, path) = office();
    let (mut a, _) = host(&path);
    let (mut b, wall) = host(&path);
    run(&mut b, "classify", json!({"assign": [{"target": wall.to_string(), "table": LINKED, "code": "04 20"}]}));
    edit(&mut a, "04 20", json!({"key": "04 21", "text": "Brick, by A"}));
    edit(&mut b, "08 10", json!({"text": "Door, by B"}));
    run(&mut b, "keynote_edit", json!({"set": [{"key": "09", "text": "Finishes, by B"}]}));
    sync(&mut a);
    let r = sync(&mut b);
    assert_eq!((r["written"].as_array().unwrap().len(), &r["conflicts"]), (2, &json!([])), "{r}");
    let want = ["04 Masonry", "04 21 Brick, by A", "04 30 Block, 200 mm", "08 Openings", "08 10 Door, by B", "09 Finishes, by B"];
    assert_eq!(told(&open(&path), "Keynote"), want);
    // B has A's, on the wall that held it by its old key too; A has B's at the next Reload.
    assert_eq!(told(&b, LINKED), want);
    assert_eq!(shown(&b, wall, "Keynote Number").as_deref(), Some("04 21"));
    run(&mut a, "reload", json!({}));
    assert_eq!(told(&a, LINKED), want);
}

#[test]
fn many_people_syncing_at_the_same_moment_lose_none() {
    let (_dir, path) = office();
    let all: Vec<_> = (0..6)
        .map(|n| {
            let path = path.clone();
            std::thread::spawn(move || {
                let (mut s, _) = host(&path);
                run(&mut s, "keynote_edit", json!({"set": [{"key": format!("10 {n}"), "text": format!("by {n}")}]}));
                sync(&mut s);
            })
        })
        .collect();
    all.into_iter().for_each(|t| t.join().unwrap());
    let o = told(&open(&path), "Keynote");
    assert_eq!(o.len(), 11, "{o:?}");
    let left: Vec<_> = std::fs::read_dir(path.parent().unwrap()).unwrap().map(|f| f.unwrap().file_name()).collect();
    assert_eq!(left.len(), 2, "no lock is left behind: {left:?}");
}

#[test]
fn one_keynote_two_people_changed_is_asked_about_and_the_rest_goes() {
    let (_dir, path) = office();
    let (mut a, _) = host(&path);
    let (mut b, _) = host(&path);
    let (mut c, _) = host(&path);
    edit(&mut a, "04 20", json!({"text": "By A"}));
    sync(&mut a);
    for s in [&mut b, &mut c] {
        edit(s, "04 20", json!({"text": "By B"}));
        edit(s, "08", json!({"text": "Doors"}));
        let r = sync(s);
        let x = &r["conflicts"][0];
        assert_eq!(r["conflicts"].as_array().unwrap().len(), 1, "{r}");
        assert_eq!(
            (&x["mine"]["text"], &x["theirs"]["text"], &x["was"]["text"]),
            (&json!("By B"), &json!("By A"), &json!("Brick, 100 mm"))
        );
        assert_eq!(r["pending"], 1);
        assert_eq!(told(s, LINKED)[1], "04 20 By B", "it stays as it was written here until it is decided");
    }
    assert_eq!(told(&open(&path), "Keynote")[1..4], ["04 20 By A", "04 30 Block, 200 mm", "08 Doors"]);
    let id = id_of(&b, LINKED, "04 20");
    // A reload doesn't settle it by itself.
    run(&mut b, "reload", json!({}));
    assert_eq!(sync(&mut b)["conflicts"].as_array().unwrap().len(), 1);
    run(&mut b, "keynote_sync", json!({"take": {id.as_str(): "theirs"}}));
    assert_eq!((told(&b, LINKED)[1].as_str(), sync(&mut b)["pending"].clone()), ("04 20 By A", json!(0)));
    run(&mut c, "keynote_sync", json!({"take": {id.as_str(): "mine"}}));
    assert_eq!(told(&open(&path), "Keynote")[1], "04 20 By B");
}

#[test]
fn removals_and_same_keys_that_meet_are_asked_about_too() {
    let (_dir, path) = office();
    let (mut a, _) = host(&path);
    let (mut b, _) = host(&path);
    let (gone, other) = (id_of(&a, LINKED, "04 20"), id_of(&a, LINKED, "04 30"));
    run(&mut a, "keynote_edit", json!({"remove": [gone], "set": [{"id": other, "text": "Block, by A"}, {"key": "09", "text": "By A"}]}));
    sync(&mut a);
    // B edits the one A removed, removes the one A edited, and adds the same key.
    run(&mut b, "keynote_edit", json!({"set": [{"id": gone, "text": "By B"}, {"key": "09", "text": "By B"}], "remove": [other]}));
    let r = sync(&mut b);
    assert_eq!((r["conflicts"].as_array().unwrap().len(), &r["written"]), (3, &json!([])), "{r}");
    let id = id_of(&b, LINKED, "09");
    let r = run(&mut b, "keynote_sync", json!({"take": {gone.as_str(): "mine", other.as_str(): "theirs", id.as_str(): "mine"}}));
    assert_eq!((&r["conflicts"], &r["pending"]), (&json!([]), &json!(0)), "{r}");
    let want = ["04 Masonry", "04 20 By B", "04 30 Block, by A", "08 Openings", "08 10 Timber door", "09 By B"];
    assert_eq!(told(&open(&path), "Keynote"), want);
    assert_eq!(told(&b, LINKED), want);

    // A key given here to one keynote and there to another can't be both: the key is changed, not the choice.
    let (mut c, _) = host(&path);
    edit(&mut c, "08 10", json!({"key": "10"}));
    run(&mut a, "reload", json!({}));
    run(&mut a, "keynote_edit", json!({"set": [{"key": "10", "text": "Taken"}]}));
    sync(&mut a);
    let r = sync(&mut c);
    assert!(r["conflicts"][0]["why"].as_str().unwrap().contains("`10`"), "{r}");
    edit(&mut c, "10", json!({"key": "11"}));
    assert_eq!(sync(&mut c)["conflicts"], json!([]));
    assert_eq!(told(&open(&path), "Keynote")[4..], ["11 Timber door", "09 By B", "10 Taken"]);
}

#[test]
fn only_the_keynotes_named_are_synced_and_a_new_one_waits_for_its_group() {
    let (_dir, path) = office();
    let (mut s, _) = host(&path);
    let r =
        run(&mut s, "keynote_edit", json!({"set": [{"key": "09", "text": "Finishes"}, {"key": "09 10", "text": "Paint", "under": "09"}]}));
    assert_eq!(r["pending"], 2);
    let id = id_of(&s, LINKED, "09 10");
    let r = run(&mut s, "keynote_sync", json!({"ids": [id]}));
    assert!(r["conflicts"][0]["why"].as_str().unwrap().contains("`09`"), "{r}");
    assert_eq!(sync(&mut s)["written"].as_array().unwrap().len(), 2);
    // Taken back before it is synced, an edit leaves nothing to sync.
    edit(&mut s, "04 20", json!({"text": "No"}));
    let (one, two) = (id_of(&s, LINKED, "04 20"), id_of(&s, LINKED, "04 30"));
    run(&mut s, "keynote_edit", json!({"remove": [two]}));
    assert_eq!(run(&mut s, "keynote_edit", json!({"revert": [one, two]}))["pending"], 0);
    assert_eq!(told(&s, LINKED)[1..3], ["04 20 Brick, 100 mm", "04 30 Block, 200 mm"]);
}

#[test]
fn someone_with_the_source_open_saves_it_and_keeps_what_was_synced_meanwhile() {
    let (_dir, path) = office();
    let mut o = open(&path);
    let own = |s: &Session, key: &str| id_of(s, "Keynote", key);
    let set = json!({"table": "Keynote", "set": [{"id": own(&o, "08 10"), "text": "Door, by the office"}, {"id": own(&o, "04 30"), "text": "By the office"}]});
    run(&mut o, "keynote_edit", set);
    let (mut s, _) = host(&path);
    edit(&mut s, "04 20", json!({"text": "Synced"}));
    edit(&mut s, "04 30", json!({"text": "Synced too"}));
    run(&mut s, "keynote_edit", json!({"set": [{"key": "09", "text": "New"}]}));
    sync(&mut s);

    let r = run(&mut o, "save", json!({}));
    assert_eq!(r["keynotes_taken_in"], 2, "{r}");
    assert_eq!(r["keynotes_kept"][0]["key"], "04 30", "changed in both: the one saving keeps theirs, and is told");
    let want = ["04 Masonry", "04 20 Synced", "04 30 By the office", "08 Openings", "08 10 Door, by the office", "09 New"];
    assert_eq!(told(&open(&path), "Keynote"), want);
    assert_eq!(told(&o, "Keynote"), want);
    assert!(!o.dirty());
    assert!(run(&mut o, "save", json!({}))["keynotes_taken_in"].is_null());
}

#[test]
fn what_cannot_be_synced_says_why_and_writes_nothing() {
    let (dir, path) = office();
    let (mut s, _) = host(&path);
    let refused = |s: &mut Session, p: Value| s.execute("keynote_sync", &p).unwrap_err();
    let mut own = Session::new();
    assert!(refused(&mut own, json!({})).contains("no keynotes of a link"));
    edit(&mut s, "04 20", json!({"text": "Mine"}));
    let bytes = std::fs::read(&path).unwrap();

    s.read_only = Some("allow it");
    assert!(refused(&mut s, json!({})).contains("read-only"));
    s.read_only = None;
    // Another's lock, just taken.
    let lock = dir.path().join(".Office.bimc.keynotes-lock");
    std::fs::write(&lock, "").unwrap();
    assert!(refused(&mut s, json!({})).contains("being synced"));
    std::fs::remove_file(&lock).unwrap();
    // A file holding what this version doesn't know would lose it.
    let mut newer: Value = serde_json::from_str(&crate::bimc::read_to_string(&path).unwrap()).unwrap();
    newer["from_the_future"] = json!(1);
    std::fs::write(&path, newer.to_string()).unwrap();
    assert!(refused(&mut s, json!({})).contains("doesn't know"));
    std::fs::write(&path, bytes).unwrap();
    std::fs::rename(&path, dir.path().join("Moved.bimc")).unwrap();
    assert!(refused(&mut s, json!({})).contains("Office.bimc"));
    assert_eq!(run(&mut s, "keynotes", json!({"table": LINKED}))["pending"], 1, "the edit waits");
}

#[test]
fn a_hostile_edit_is_refused_whole() {
    let (_dir, path) = office();
    let (mut s, _) = host(&path);
    let was = s.model.classification.clone();
    let (group, one) = (id_of(&s, LINKED, "04"), id_of(&s, LINKED, "04 20"));
    for (p, says) in [
        (json!({"set": [{"key": "09", "text": "a"}, {"key": "09", "text": "b"}]}), "`09`"),
        (json!({"set": [{"id": one, "key": "04 30"}]}), "`04 30`"),
        (json!({"set": [{"id": one, "key": " "}]}), "key"),
        (json!({"set": [{"id": one, "key": "x".repeat(65)}]}), "64"),
        (json!({"set": [{"id": one, "text": "a\tb"}]}), "one line"),
        (json!({"set": [{"id": one, "text": "x".repeat(300)}]}), "256"),
        (json!({"set": [{"id": one, "under": "nowhere"}]}), "nowhere"),
        (json!({"set": [{"id": group, "under": "04 20"}]}), "under itself"),
        (json!({"set": [{"text": "no key"}]}), "key"),
        (json!({"set": [{"id": one, "colour": "red"}]}), "colour"),
        (json!({"remove": [group]}), "under it"),
        (json!({"remove": ["nowhere"]}), "nowhere"),
        (json!({"set": 5}), "list"),
        (json!({}), "set"),
    ] {
        let e = s.execute("keynote_edit", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
        assert_eq!(s.model.classification, was);
    }
}

/// The sweep's base project with the office's keynotes linked, in use, one of them changed, and what is hostile of them.
pub(crate) fn sweep_payloads(base: &mut Session) -> Vec<(&'static str, Value)> {
    let (dir, path) = office();
    // The payloads run after this returns: the system's temporary folder has it.
    let _ = dir.keep();
    for (c, p) in [
        ("link", json!({"path": path.to_string_lossy()})),
        ("keynote_source", json!({"link": "Office"})),
        ("keynote_edit", json!({"table": LINKED, "set": [{"id": "04 20", "text": "Changed"}, {"key": "99", "text": "New"}]})),
    ] {
        run(base, c, p);
    }
    let (one, group, new) = (id_of(base, LINKED, "04 20"), id_of(base, LINKED, "04"), id_of(base, LINKED, "99"));
    let long = "x".repeat(100_000);
    let nil = "00000000-0000-0000-0000-000000000000";
    let mut out = Vec::new();
    for p in [
        json!({"set": [{"id": one, "key": long, "text": long, "under": long}]}),
        json!({"set": [{"id": one, "under": one}]}),
        json!({"set": [{"id": group, "under": one}]}),
        json!({"set": [{"id": one, "key": "04"}, {"id": group, "key": "04 20"}]}),
        json!({"set": [{"id": nil, "text": "x"}, {"key": "\u{0}"}]}),
        json!({"set": [{"key": "8", "under": "8"}]}),
        json!({"set": [null, 1, "x", []]}),
        json!({"set": {"key": 5}, "remove": "all", "revert": -1}),
        json!({"remove": [one, one, new], "revert": [one, new, one]}),
        json!({"remove": [group]}),
        json!({"revert": [nil, one]}),
    ] {
        out.push(("keynote_edit", p));
    }
    for p in [
        json!({"dry_run": true, "take": {one.as_str(): "mine", nil: "theirs"}}),
        json!({"take": {one.as_str(): "both"}}),
        json!({"take": [one], "ids": {}}),
        json!({"ids": [], "take": {}}),
        json!({"ids": [new, one, new, group]}),
        json!({"table": "Keynote (Nowhere)"}),
    ] {
        out.push(("keynote_sync", p));
    }
    for p in [
        json!({"link": -1}),
        json!({"link": [1]}),
        json!({"link": "Office", "table": long}),
        json!({"table": LINKED}),
        json!({"link": 1e300}),
    ] {
        out.push(("keynote_source", p));
    }
    out.push(("keynotes", json!({"table": 7})));
    out
}

#[test]
fn rows_written_in_the_grid_are_synced_back_too() {
    let (_dir, path) = office();
    let (mut s, _) = host(&path);
    let rows = json!([{"code": "04 25", "was": "04 20", "title": "Brick, 90 mm"}, {"code": "09", "title": "Finishes"}]);
    let r = run(&mut s, "classification_table", json!({"system": "keynote", "rows": rows, "remove_rows": ["04 30"]}));
    assert_eq!(r["table"], LINKED, "the grid writes in the list in use");
    assert_eq!(run(&mut s, "keynotes", json!({}))["pending"], 3);
    assert_eq!(told(&open(&path), "Keynote").len(), 5, "not before it is synced");
    let r = sync(&mut s);
    let written: Vec<&Value> = r["written"].as_array().unwrap().iter().map(|w| &w["change"]).collect();
    assert_eq!((written.len(), &r["conflicts"], &r["pending"]), (3, &json!([]), &json!(0)), "{r}");
    assert!(["edited", "added", "removed"].iter().all(|c| written.contains(&&json!(c))), "{r}");
    let want = ["04 Masonry", "04 25 Brick, 90 mm", "08 Openings", "08 10 Timber door", "09 Finishes"];
    assert_eq!((told(&open(&path), "Keynote"), told(&s, LINKED)), (want.map(String::from).to_vec(), want.map(String::from).to_vec()));
    // The project's own list, written so, has GUIDs and nothing that waits.
    let mut own = Session::new();
    run(&mut own, "classification_table", json!({"system": "keynote", "rows": [{"code": "A1", "title": "Ours"}]}));
    let t = &own.model.classification.tables["Keynote"];
    assert!(t.items.iter().all(|i| !i.guid.is_nil() && i.guid.pending().is_none() && i.change.is_none()));
}

/// The number and the words of material `name`, and of the note on a place `id`.
fn held(s: &Session, name: &str, id: u64) -> [Option<String>; 4] {
    let material = |p: &str| s.model.material_field(name, p);
    let Some(crate::model::Element::Tag(t)) = s.model.elements.get(id) else { panic!("no tag {id}") };
    let note = t.note.clone().unwrap();
    [material("Keynote Number"), material("Keynote Title"), Some(note.key), Some(note.title)]
}

/// Brick, and a note on a place, both given `04 20`: the note's id.
fn noted(s: &mut Session) -> u64 {
    run(s, "material", json!({"name": "Brick", "parameters": {"Keynote Number": "04 20"}}));
    run(s, "tag", json!({"note": "04 20", "at": [2000, 1500]}))["ids"][0].as_u64().unwrap()
}

#[test]
fn materials_and_notes_on_places_follow_a_links_keynote_here_there_and_elsewhere() {
    let (_dir, path) = office();
    let mut o = open(&path);
    let theirs = noted(&mut o);
    run(&mut o, "save", json!({}));
    let ((mut a, _), (mut b, _)) = (host(&path), host(&path));
    let (one, two) = (noted(&mut a), noted(&mut b));
    let says = |key: &str, text: &str| [key, text, key, text].map(|t| Some(t.to_string()));
    assert_eq!(held(&a, "Brick", one), says("04 20", "Brick, 100 mm"));
    edit(&mut a, "04 20", json!({"key": "04 25", "text": "Brick, 90 mm"}));
    assert_eq!(held(&a, "Brick", one), says("04 25", "Brick, 90 mm"));
    sync(&mut a);
    assert_eq!(held(&open(&path), "Brick", theirs), says("04 25", "Brick, 90 mm"), "in the office's own file");
    run(&mut b, "reload", json!({}));
    assert_eq!(held(&b, "Brick", two), says("04 25", "Brick, 90 mm"), "in another project that links it");
    // A list that hasn't the number says so of a material and a place too, and leaves them as they are.
    run(&mut a, "keynote_edit", json!({"table": LINKED, "set": [{"key": "10", "text": "Own"}]}));
    run(&mut a, "classification_table", json!({"system": "keynote", "name": "Ours", "rows": [{"code": "A1", "title": "Ours"}]}));
    let r = run(&mut a, "keynote_source", json!({"table": "Ours"}));
    assert_eq!((&r["not_in_it"], &r["not_in_it_count"]), (&json!(["04 25"]), &json!(1)), "{r}");
    assert_eq!(held(&a, "Brick", one), says("04 25", "Brick, 90 mm"));
}

#[test]
fn what_is_inserted_brings_a_links_keynotes_as_the_projects_own_or_as_changes_of_its_copy() {
    let (_dir, path) = office();
    let (mut s, _) = host(&path);
    let id = noted(&mut s);
    edit(&mut s, "04 20", json!({"text": "Changed here"}));
    let insert = |to: &mut Session| {
        crate::insert::insert(std::sync::Arc::make_mut(&mut to.model), &s.model, &[id]).unwrap();
        to.model.check().unwrap();
    };
    // Into a project with none: its own from now on, waiting for nothing.
    let mut to = Session::new();
    insert(&mut to);
    let t = to.model.classification.tables.values().find(|t| t.system == "keynote").unwrap();
    assert!(t.link.is_none() && t.items.iter().all(|i| i.change.is_none()), "{t:?}");
    assert!(t.items.iter().any(|i| i.code == "04 20" && i.title == "Changed here"));
    // Into one that has the keynote under another key, from the same file: a new one of its copy, for its next sync.
    let (mut to, _) = host(&path);
    edit(&mut to, "04 20", json!({"key": "04 21"}));
    insert(&mut to);
    let t = &to.model.classification.tables[LINKED];
    let new = t.items.iter().find(|i| i.code == "04 20").unwrap();
    assert_eq!(new.change, Some(crate::classification::keynote_links::Change::Added));
    assert_ne!(new.guid, t.items.iter().find(|i| i.code == "04 21").unwrap().guid);
}

/// An editor that knows nothing of links changes rows in place, as a grid does: each is marked by its GUID all the same.
#[test]
fn rows_changed_by_any_editor_are_marked_for_the_sync() {
    use crate::classification::keynote_links::{Change, track};
    use crate::classification::{Item, Table};
    let (_dir, path) = office();
    let (s, _) = host(&path);
    let was = s.model.classification.tables[LINKED].clone();
    let row = |t: &Table, k: &str| t.items.iter().position(|i| i.code == k).unwrap();
    let mut now = was.clone();
    // A group given another key, with what stands under it following, as a grid writes it.
    let group = row(&now, "04");
    now.items[group].code = "05".into();
    now.items.iter_mut().filter(|i| i.parent.as_deref() == Some("04")).for_each(|i| i.parent = Some("05".into()));
    now.items.push(Item { code: "09".into(), title: "Finishes".into(), ..Item::default() });
    let out = now.items.remove(row(&now, "08"));
    now.items.iter_mut().filter(|i| i.parent.as_deref() == Some("08")).for_each(|i| i.parent = None);
    track(&was, &mut now);
    let marked = |t: &Table, k: &str| t.items[row(t, k)].change.clone();
    assert!(matches!(marked(&now, "05"), Some(Change::Edited(s)) if s.key == "04"));
    assert_eq!(marked(&now, "04 20"), None, "its group is the same keynote");
    assert_eq!(marked(&now, "09"), Some(Change::Added));
    assert!(now.items.iter().all(|i| i.guid.pending().is_none()));
    assert_eq!(now.link.as_ref().unwrap().removed.iter().map(|r| r.guid).collect::<Vec<_>>(), [out.guid]);
    // Put back by hand, with no GUID, it is the keynote it was; and one changed back waits for nothing.
    let mut back = now.clone();
    back.items.push(Item { guid: Default::default(), ..out.clone() });
    let group = row(&back, "05");
    back.items[group].code = "04".into();
    back.items.iter_mut().filter(|i| i.parent.as_deref() == Some("05")).for_each(|i| i.parent = Some("04".into()));
    track(&now, &mut back);
    assert_eq!((back.items[row(&back, "08")].guid, marked(&back, "08"), marked(&back, "04")), (out.guid, None, None));
    assert!(back.link.unwrap().removed.is_empty());
}
