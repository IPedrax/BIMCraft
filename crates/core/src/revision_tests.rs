//! The project's revisions, driven through commands: rows, numbers, clouds, sheets, issuing, files from before the list.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::ids::Guid;
use crate::lines::DetailLine;
use crate::model::{Element, Id, Model};
use crate::revisions::{CloudArc, Count, Numbering, RevisionRef};

mod project_clouds;

pub(crate) fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

pub(crate) fn refused(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(id);
    assert!(s.model.elements == before.elements && s.model.revisions == before.revisions, "{id} left the model changed");
    e
}

pub(crate) fn id_of(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_else(|| panic!("an id in {v}"))
}

/// A revision of `description`.
pub(crate) fn revision(s: &mut Session, description: &str) -> Id {
    id_of(&run(s, "revision", json!({"description": description})))
}

/// A square cloud at `(x, y)`, 1 m on a side, in `view`.
pub(crate) fn cloud(s: &mut Session, view: Value, x: f64, y: f64, more: Value) -> Id {
    let mut p = json!({"view": view, "points": [[x, y], [x + 1000.0, y], [x + 1000.0, y + 1000.0], [x, y + 1000.0]], "closed": true, "cloud": "paper"});
    for (k, v) in more.as_object().into_iter().flatten() {
        p[k] = v.clone();
    }
    id_of(&run(s, "detail_line", p))
}

fn line(s: &Session, id: Id) -> DetailLine {
    match s.model.elements.get(id) {
        Some(Element::DetailLine(l)) => l.clone(),
        e => panic!("a cloud, not {e:?}"),
    }
}

fn numbers(s: &Session) -> Vec<String> {
    s.model.revision_numbers()
}

/// The descriptions of `sheet`'s revisions.
fn on(s: &mut Session, sheet: &str) -> Vec<String> {
    let r = run(s, "revisions", json!({"sheet": sheet}));
    r["revisions"].as_array().into_iter().flatten().map(|r| r["description"].as_str().unwrap_or_default().to_string()).collect()
}

/// What `sheet`'s built-in parameter `name` says, as a title block's label letters it.
fn field(s: &Session, sheet: &str, name: &str) -> String {
    let id = s.model.sheet_numbered(sheet).expect("a sheet");
    crate::family::title_block::built_in_values(&s.model, s.model.guid(id))[name].clone()
}

pub(crate) fn read(m: &Model) -> Model {
    Model::read(&m.to_json().expect("written")).unwrap_or_else(|e| panic!("{e}")).0
}

fn session(m: Model) -> Session {
    let mut s = Session::new();
    s.model = std::sync::Arc::new(m);
    s
}

/// A project with the plan of its lowest level on sheet A1, and an empty sheet A2.
pub(crate) fn sheets() -> (Session, Id) {
    let mut s = Session::new();
    let level = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Level(_))).expect("a level").0;
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    for n in ["A1", "A2"] {
        run(&mut s, "sheet", json!({"number": n, "name": n}));
    }
    run(&mut s, "place", json!({"sheet": "A1", "view": level}));
    (s, level)
}

#[test]
fn a_numbering_counts_as_it_says() {
    let texts = |n: &Numbering, at: &[usize]| at.iter().map(|i| n.text(*i).unwrap_or_default()).collect::<Vec<_>>();
    let base = Numbering::default();
    assert_eq!(texts(&base, &[0, 1, 9]), ["1", "2", "10"]);
    let padded = Numbering { start: 0, digits: 2, prefix: "R".into(), suffix: ".".into(), ..base.clone() };
    assert_eq!(texts(&padded, &[0, 10]), ["R00.", "R10."]);
    let letters = Numbering { count: Count::Letters, ..base.clone() };
    assert_eq!(texts(&letters, &[0, 25, 26, 27, 701, 702]), ["A", "Z", "AA", "AB", "ZZ", "AAA"]);
    let skipping = Numbering { skip: "io".into(), ..letters };
    assert_eq!(texts(&skipping, &[7, 8, 13, 23, 24]), ["H", "J", "P", "Z", "AA"]);
    let list = Numbering { count: Count::List, values: vec!["Bid".into(), "Permit".into()], ..base };
    assert_eq!((list.text(1).as_deref(), list.text(2)), (Some("Permit"), None));
}

#[test]
fn rows_are_numbered_by_their_place_moved_and_typed_over() {
    let mut s = Session::new();
    let (a, b, c) = (revision(&mut s, "a"), revision(&mut s, "b"), revision(&mut s, "c"));
    assert_eq!(numbers(&s), ["1", "2", "3"]);
    assert!(s.model.library.part(a).is_some_and(|p| p.what == "revision"), "a part with an id of its own");
    // Letters count on their own, beside the numbers.
    run(&mut s, "revision", json!({"id": a, "numbering": "Letters"}));
    assert_eq!(numbers(&s), ["A", "1", "2"]);
    let row = run(&mut s, "revision_move", json!({"id": c, "to": 1}));
    assert_eq!((row["sequence"].as_u64(), id_of(&row)), (Some(1), c), "its id goes with it");
    assert_eq!(numbers(&s), ["1", "A", "2"]);
    // A number typed stands in its place, which still counts.
    run(&mut s, "revision", json!({"id": c, "number": "0"}));
    assert_eq!(numbers(&s), ["0", "A", "2"]);
    run(&mut s, "revision", json!({"id": c, "number": null}));
    run(&mut s, "revision", json!({"id": b, "numbering": null}));
    assert_eq!(numbers(&s), ["1", "A", ""]);
    let back = read(&s.model);
    assert!(back.revisions == s.model.revisions && back.revision_numberings == s.model.revision_numberings, "saved as they are");
    run(&mut s, "undo", json!({}));
    assert_eq!(numbers(&s), ["1", "A", "2"]);
    for (cmd, p) in [
        ("revision", json!({"id": 5, "date": "x"})),
        ("revision", json!({"numbering": "Roman"})),
        ("revision", json!({"show": "all"})),
        ("revision", json!({"description": "two\nlines"})),
        ("revision", json!({"add_to": ["Z9"]})),
        ("revision_move", json!({"id": a, "to": 4})),
        ("revision_move", json!({"id": a, "to": 0})),
        ("revision_merge", json!({"id": a, "into": a})),
    ] {
        refused(&mut s, cmd, p);
    }
}

#[test]
fn numberings_are_renamed_kept_while_used_and_a_list_must_reach() {
    let mut s = Session::new();
    run(&mut s, "revision_numbering", json!({"name": "Issues", "count": "list", "values": ["Bid", "Permit"]}));
    for _ in 0..2 {
        run(&mut s, "revision", json!({"numbering": "Issues"}));
    }
    assert_eq!(numbers(&s), ["Bid", "Permit"]);
    assert!(refused(&mut s, "revision", json!({})).contains("add to its `values`"), "a third has no value");
    run(&mut s, "revision_numbering", json!({"name": "Issues", "rename": "Sets", "suffix": " set"}));
    assert_eq!(numbers(&s), ["Bid set", "Permit set"]);
    refused(&mut s, "revision_numbering", json!({"name": "Sets", "delete": true}));
    run(&mut s, "revision_numbering", json!({"name": "Letters", "delete": true}));
    assert_eq!(numbers(&session(read(&s.model))), ["Bid set", "Permit set"], "named by GUID in the file, and back");
    for p in [
        json!({"name": "X", "count": "roman"}),
        json!({"name": "X", "digits": 0}),
        json!({"name": "X", "count": "letters", "skip": "ABCDEFGHIJKLMNOPQRSTUVWXY"}),
        json!({"name": "X", "count": "list"}),
        json!({"name": "X", "start": -1}),
        json!({"name": "Sets", "rename": "Numbers"}),
    ] {
        refused(&mut s, "revision_numbering", p);
    }
}

#[test]
fn a_new_cloud_is_on_the_open_revision_or_one_made_for_it() {
    let (mut s, level) = sheets();
    let first = cloud(&mut s, json!(level), 0.0, 0.0, json!({}));
    assert_eq!(numbers(&s), ["1"], "the first cloud needs no list first");
    let b = revision(&mut s, "b");
    let second = cloud(&mut s, json!(level), 2000.0, 0.0, json!({}));
    let of = |s: &Session, id| line(s, id).revision;
    assert_ne!(of(&s, first), of(&s, second));
    assert_eq!(of(&s, second), s.model.revisions.iter().find(|r| r.id == b).map(|r| RevisionRef::Of(r.guid)));
    // Named by number or by id; a number the list hasn't is a new revision; null is none.
    let third = cloud(&mut s, json!(level), 4000.0, 0.0, json!({"revision": "1"}));
    assert_eq!(of(&s, third), of(&s, first));
    run(&mut s, "modify", json!({"id": third, "revision": b}));
    assert_eq!(of(&s, third), of(&s, second));
    run(&mut s, "modify", json!({"id": third, "revision": "Bulletin 7"}));
    assert_eq!(numbers(&s), ["1", "2", "Bulletin 7"]);
    let none = cloud(&mut s, json!(level), 6000.0, 0.0, json!({"revision": null}));
    assert_eq!(of(&s, none), None);
    // Listed as a category of its own, with its number.
    let list = run(&mut s, "elements", json!({"category": "revisioncloud"}));
    let list = list.as_array().or_else(|| list["elements"].as_array()).cloned().unwrap_or_default();
    assert_eq!(list.len(), 4, "{list:?}");
    assert!(list.iter().any(|e| id_of(e) == third && e["revision_number"] == "Bulletin 7"));
    // One with clouds isn't deleted; merged, its clouds and what the other leaves blank go over.
    let bulletin = s.model.revisions[2].id;
    refused(&mut s, "revision_delete", json!({"id": bulletin}));
    run(&mut s, "revision", json!({"id": bulletin, "date": "1/2/26", "description": "Stair"}));
    let row = run(&mut s, "revision_merge", json!({"id": bulletin, "into": b}));
    assert_eq!((row["clouds"].as_u64(), &row["date"], &row["description"]), (Some(2), &json!("1/2/26"), &json!("b")));
    assert_eq!(of(&s, third), of(&s, second));
    // A cloud made a plain line again leaves its revision.
    run(&mut s, "modify", json!({"id": third, "cloud": null}));
    assert_eq!((of(&s, third), s.model.elements.get(third).map(Element::category)), (None, Some("line")));
    refused(&mut s, "detail_line", json!({"start": [0, 0], "end": [1000, 0], "cloud": "wide"}));
}

#[test]
fn paper_arcs_follow_the_views_scale_and_the_projects_length() {
    let (mut s, level) = sheets();
    let id = cloud(&mut s, json!(level), 0.0, 0.0, json!({}));
    let on_sheet = cloud(&mut s, json!("A1"), 0.0, 0.0, json!({}));
    let own = cloud(&mut s, json!(level), 0.0, 0.0, json!({"cloud": 250}));
    let arc = |s: &Session, id| s.model.cloud_arc_of(&line(s, id)).unwrap_or_default();
    run(&mut s, "scale", json!({"view": level, "scale": 50}));
    assert_eq!((arc(&s, id), arc(&s, on_sheet), arc(&s, own)), (952.5, 19.05, 250.0));
    let coarse = line(&s, id).drawn(&s.model).len();
    run(&mut s, "revision_settings", json!({"cloud_arc": 2.5}));
    assert_eq!(arc(&s, id), 125.0);
    assert!(line(&s, id).drawn(&s.model).len() > coarse, "more, shorter arcs");
    assert!(refused(&mut s, "revision_settings", json!({"cloud_arc": 0})).contains("1 to 200"));
    assert_eq!(line(&session(read(&s.model)), id).cloud, Some(CloudArc::Paper));
}

#[test]
fn a_sheet_has_the_revisions_of_the_clouds_it_shows_and_those_ticked_for_it() {
    let (mut s, level) = sheets();
    let (a, b, c) = (revision(&mut s, "a"), revision(&mut s, "b"), revision(&mut s, "c"));
    cloud(&mut s, json!(level), 0.0, 0.0, json!({"revision": b}));
    cloud(&mut s, json!("A2"), 50.0, 50.0, json!({"revision": a}));
    run(&mut s, "revision", json!({"id": c, "add_to": ["A2"], "date": "3/4/26", "issued_by": "RT"}));
    assert_eq!((on(&mut s, "A1"), on(&mut s, "A2")), (vec!["b".to_string()], vec!["a".to_string(), "c".to_string()]));
    assert_eq!((field(&s, "A1", "Current Revision"), field(&s, "A2", "Current Revision")), ("2".to_string(), "3".to_string()));
    assert_eq!((field(&s, "A2", "Current Revision Date"), field(&s, "A2", "Current Revision Issued By")), ("3/4/26".into(), "RT".into()));
    assert_eq!(field(&s, "A1", "Current Revision Description"), "b");
    // Cropped away it isn't on the sheet; hidden by its revision it still is.
    let far = cloud(&mut s, json!(level), 50_000.0, 0.0, json!({"revision": a}));
    assert_eq!(on(&mut s, "A1"), ["a", "b"]);
    run(&mut s, "crop", json!({"view": level, "region": [[-2000, -2000], [10000, 10000]]}));
    assert_eq!(on(&mut s, "A1"), ["b"]);
    run(&mut s, "delete", json!({"id": far}));
    run(&mut s, "revision", json!({"id": b, "show": "none"}));
    assert_eq!(on(&mut s, "A1"), ["b"]);
    run(&mut s, "revision", json!({"id": c, "remove_from": ["A2"]}));
    assert_eq!(on(&mut s, "A2"), ["a"]);
    // One ticked and with no cloud is deleted, and its tick goes with it.
    run(&mut s, "revision", json!({"id": c, "add_to": ["A2"]}));
    run(&mut s, "revision_delete", json!({"id": c}));
    assert_eq!(on(&mut s, "A2"), ["a"]);
}

#[test]
fn a_hidden_revisions_clouds_are_not_drawn() {
    let (mut s, level) = sheets();
    let r = revision(&mut s, "a");
    let id = cloud(&mut s, json!(level), 0.0, 0.0, json!({}));
    let drawn = |s: &Session| crate::render::plan(&s.model, level, 800, 600).owners.contains(&Some(id));
    assert!(drawn(&s));
    run(&mut s, "revision", json!({"id": r, "show": "tag"}));
    assert!(!drawn(&s));
}

#[test]
fn what_is_issued_stays_as_it_was_until_issued_is_cleared() {
    let (mut s, level) = sheets();
    let (a, b) = (revision(&mut s, "a"), revision(&mut s, "b"));
    let id = cloud(&mut s, json!(level), 0.0, 0.0, json!({"revision": a}));
    let row = run(&mut s, "revision", json!({"id": a, "issued": true, "date": "1/2/26"}));
    assert_eq!(row["sheets"].as_array().map(Vec::len), Some(1));
    for (cmd, p) in [
        ("revision", json!({"id": a, "date": "1/3/26"})),
        ("revision", json!({"id": a, "add_to": ["A2"]})),
        ("revision_move", json!({"id": b, "to": 1})),
        ("revision_delete", json!({"id": a})),
        ("revision_merge", json!({"id": a, "into": b})),
        ("revision_merge", json!({"id": b, "into": a})),
        ("revision_numbering", json!({"name": "Numbers", "start": 5})),
        ("move", json!({"ids": [id], "by": [100, 0]})),
        ("modify", json!({"id": id, "revision": b})),
        ("detail_line", json!({"start": [0, 0], "end": [1000, 0], "cloud": "paper", "revision": a})),
    ] {
        let e = refused(&mut s, cmd, p.clone());
        assert!(e.contains("issued"), "{cmd} {p}: {e}");
    }
    // Others go on: a row after it, a wall, a cloud of the next one; a copy of its cloud is on the open revision.
    run(&mut s, "revision", json!({"id": b, "date": "2/2/26"}));
    revision(&mut s, "c");
    let copies = run(&mut s, "copy", json!({"ids": [id], "by": [3000, 0]}));
    let copy = *s.model.elements.iter().rfind(|(_, e)| e.category() == "revisioncloud").expect("a copy").0;
    assert_ne!(copy, id, "{copies}");
    assert_eq!(line(&s, copy).revision, s.model.open_revision().map(RevisionRef::Of));
    run(&mut s, "delete", json!({"id": copy}));
    // Its cloud taken off for the next issue, the sheet keeps its row, in a file too.
    run(&mut s, "delete", json!({"id": id}));
    assert_eq!(on(&mut s, "A1"), ["a"]);
    assert_eq!(on(&mut session(read(&s.model)), "A1"), ["a"]);
    // Let go of, it changes again.
    run(&mut s, "revision", json!({"id": a, "issued": false, "date": "1/3/26"}));
    run(&mut s, "revision_move", json!({"id": b, "to": 1}));
    // A sheet deleted leaves the record.
    run(&mut s, "revision", json!({"id": a, "issued": true}));
    let sheet = s.model.sheet_numbered("A1").expect("A1");
    run(&mut s, "delete", json!({"id": sheet}));
    assert!(s.model.revisions.iter().all(|r| r.issued_sheets.is_empty()));
}

/// A file of each format from before the list, whatever other changes gave them their numbers: 30 to 37 were those of routing's
/// own builds.
#[test]
fn a_file_from_before_the_list_gets_a_revision_for_each_text() {
    for format in (22..=28).chain(30..=37) {
        from_before_the_list(format);
    }
}

fn from_before_the_list(format: u32) {
    let (mut s, level) = sheets();
    // A Revision typed for each sheet: A1 has clouds, A2 none.
    for n in ["A1", "A2"] {
        let id = s.model.sheet_numbered(n).expect("a sheet");
        run(&mut s, "modify", json!({"id": id, "revision": "P2"}));
    }
    let ids: Vec<Id> = (0..4).map(|i| cloud(&mut s, json!(level), f64::from(i) * 2000.0, 0.0, json!({"cloud": 500}))).collect();
    let member = cloud(&mut s, json!(level), 0.0, 5000.0, json!({"cloud": 500}));
    run(&mut s, "create_group", json!({"ids": [member], "name": "Grp"}));
    run(&mut s, "graphics", json!({"view": level, "hide": ["line"]}));
    let mut file: Value = serde_json::from_str(&s.model.to_json().expect("written")).expect("JSON");
    file["format"] = json!(format);
    for key in ["revisions", "revision_numberings", "cloud_arc"] {
        file.as_object_mut().expect("an object").remove(key);
    }
    // Texts as 22 held them, in the order they weren't issued; one cloud has none.
    fn old(v: &mut Value, texts: &mut Vec<Option<&str>>) {
        match v {
            Value::Object(o) => {
                if o.contains_key("cloud") {
                    match texts.pop().unwrap_or(Some("Rev 2")) {
                        Some(t) => o.insert("revision".into(), json!(t)),
                        None => o.remove("revision"),
                    };
                }
                o.values_mut().for_each(|x| old(x, texts));
            }
            Value::Array(a) => a.iter_mut().for_each(|x| old(x, texts)),
            _ => {}
        }
    }
    old(&mut file["elements"], &mut vec![None, Some("Rev 2"), Some("Rev 9"), Some("Rev 10")]);
    old(&mut file["detail_groups"], &mut vec![]);
    let (m, left_out) = Model::read(&file.to_string()).unwrap_or_else(|e| panic!("{e}"));
    assert!(left_out.is_empty(), "{left_out:?}");
    m.check().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(m.revision_numbers(), ["Rev 2", "Rev 9", "Rev 10"]);
    let mut s = session(m);
    assert_eq!(field(&s, "A1", "Current Revision"), "Rev 10", "as its title block lettered it: a file of {format}");
    // The text typed is kept: said by the sheet that has no revision of the list, and in the file for the other.
    assert_eq!((field(&s, "A1", "Revision"), field(&s, "A2", "Revision")), ("Rev 10".to_string(), "P2".to_string()));
    let typed = |n: &str| s.model.sheet_numbered(n).and_then(|id| s.model.sheet(id)).expect("a sheet").revision.clone();
    assert_eq!((typed("A1"), typed("A2")), ("P2".to_string(), "P2".to_string()));
    assert_eq!(ids.iter().filter(|id| line(&s, **id).revision.is_none()).count(), 1);
    assert!(s.model.detail_groups["Grp"].members.iter().all(|m| match &m.element {
        Element::DetailLine(l) => l.revision == Some(RevisionRef::Of(s.model.revisions[0].guid)),
        _ => false,
    }));
    let view = s.model.elements.get(level).and_then(|e| if let Element::Level(l) = e { Some(l.graphics.clone()) } else { None });
    assert!(view.is_some_and(|g| g.categories["revisioncloud"].hidden), "hidden with lines, as they were");
    // The next one counts on from them.
    run(&mut s, "revision", json!({}));
    assert_eq!(numbers(&s)[3], "4");
}

/// A sheet's Revision is the last of its revisions; a text typed for it shows while it has none and is never lost.
#[test]
fn a_revision_typed_for_a_sheet_shows_until_the_sheet_has_one_of_the_list() {
    let (mut s, _) = sheets();
    let sheet = s.model.sheet_numbered("A1").expect("A1");
    run(&mut s, "modify", json!({"id": sheet, "revision": "P2"}));
    let said = |s: &mut Session| {
        let id = s.model.sheet_numbered("A1").expect("A1");
        let listed =
            run(s, "schedule", json!({"category": "sheet", "fields": ["Number", "Revision", "Current Revision"]}))["rows"][0].clone();
        (field(s, "A1", "Revision"), crate::commands::element_json(&s.model, id)["revision"].clone(), listed)
    };
    assert_eq!(said(&mut s), ("P2".into(), json!("P2"), json!(["A1", "P2", null])));
    let a = revision(&mut s, "a");
    run(&mut s, "revision", json!({"id": a, "add_to": ["A1"]}));
    assert_eq!(said(&mut s), ("1".into(), json!("1"), json!(["A1", "1", "1"])));
    // Another text is refused, saying where to change it; what it says already, and none, are not.
    let e = refused(&mut s, "modify", json!({"id": sheet, "revision": "P3"}));
    assert!(e.contains("sheet_revisions") && e.contains("`1`"), "{e}");
    run(&mut s, "modify", json!({"id": sheet, "revision": "1", "name": "Plans"}));
    // The text is still there, in the file too, for when the sheet has no revision again.
    let mut s = session(read(&s.model));
    assert_eq!(s.model.sheet(sheet).expect("A1").revision, "P2");
    run(&mut s, "revision", json!({"id": a, "remove_from": ["A1"]}));
    assert_eq!(said(&mut s), ("P2".into(), json!("P2"), json!(["A1", "P2", null])));
    run(&mut s, "modify", json!({"id": sheet, "revision": "P3"}));
    assert_eq!(field(&s, "A1", "Revision"), "P3");
    run(&mut s, "revision", json!({"id": a, "add_to": ["A1"]}));
    run(&mut s, "modify", json!({"id": sheet, "revision": ""}));
    assert_eq!(s.model.sheet(sheet).expect("A1").revision, "", "cleared while the list says it");
}

#[test]
fn dates_are_written_as_the_project_writes_them() {
    use crate::language::Language;
    use crate::revisions::{civil, date};
    assert_eq!([0, 20_399, 11_016].map(civil), [(1970, 1, 1), (2025, 11, 7), (2000, 2, 29)]);
    let mut m = Model::new("Dates");
    for (language, said) in [
        (Language::Portuguese, "07/11/2026"),
        (Language::English, "2026-11-07"),
        (Language::German, "07.11.2026"),
        (Language::Ukrainian, "07.11.2026"),
        (Language::Dutch, "07-11-2026"),
    ] {
        m.language = language;
        assert_eq!(date(&m, (2026, 11, 7)), said);
    }
    m.units = crate::units::Units::FeetInches;
    assert_eq!(date(&m, (2026, 11, 7)), "11/7/2026");
}

#[test]
fn a_cloud_brought_from_another_project_brings_its_revision() {
    let (mut from, level) = sheets();
    revision(&mut from, "a");
    let r = revision(&mut from, "b");
    let id = cloud(&mut from, json!(level), 0.0, 0.0, json!({}));
    run(&mut from, "revision", json!({"id": r, "issued": true}));
    // The other project's own 1 and 2 are other revisions, whatever their numbers.
    let mut other = Session::new();
    revision(&mut other, "theirs");
    let issued = revision(&mut other, "theirs, issued");
    run(&mut other, "revision", json!({"id": issued, "issued": true}));
    let mut to = other.model.as_ref().clone();
    let made = crate::insert::insert(&mut to, &from.model, &[id]).unwrap_or_else(|e| panic!("{e}"));
    to.sync_library();
    to.check().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(to.revision_numbers(), ["1", "2", "3"], "counted on from what is there");
    assert_eq!((to.revisions[2].description.as_str(), to.revisions[2].issued), ("b", false));
    assert!(to.revisions[2].guid != Guid::default() && to.revisions[2].id != 0);
    assert!(made.library.contains(&"revision: 3 - b".to_string()), "{:?}", made.library);
    let of = to.clouds_drawn().next().and_then(|(_, l)| l.revision.clone());
    assert_eq!(of, Some(RevisionRef::Of(to.revisions[2].guid)));
}

/// `from`'s elements `ids` (all, where none) inserted by command into a project with a wall drawn, which must open again as it
/// was saved.
fn inserted(from: &mut Session, ids: Value, file: &str) -> Session {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let path = |n: &str| dir.path().join(format!("{file}-{n}.bimc")).to_string_lossy().into_owned();
    run(from, "save", json!({"path": path("from")}));
    let mut to = Session::new();
    run(&mut to, "wall", json!({"points": [[0, 0], [5000, 0]]}));
    run(&mut to, "insert", json!({"path": path("from"), "ids": ids}));
    assert_eq!(to.model.check(), Ok(()));
    run(&mut to, "save", json!({"path": path("to")}));
    let mut again = Session::new();
    run(&mut again, "open", json!({"path": path("to")}));
    again
}

#[test]
fn a_sheet_brought_from_another_project_brings_the_revisions_ticked_for_it() {
    let mut from = Session::new();
    let sheet = id_of(&run(&mut from, "sheet", json!({"name": "Plans"})));
    let (a, _, c) = (revision(&mut from, "a"), revision(&mut from, "b"), revision(&mut from, "c"));
    run(&mut from, "revision", json!({"id": c, "add_to": [sheet]}));
    run(&mut from, "revision", json!({"id": a, "add_to": [sheet], "issued": true}));
    let to = inserted(&mut from, Value::Null, "sheet");
    // The two ticked, in the order they were listed, and the one that isn't stays behind.
    assert_eq!(to.model.revisions.iter().map(|r| (r.description.as_str(), r.issued)).collect::<Vec<_>>(), [("a", false), ("c", false)]);
    let ticked = to.model.sheets().into_iter().filter_map(|id| to.model.sheet(id)).flat_map(|s| s.revisions.clone());
    assert_eq!(ticked.collect::<std::collections::BTreeSet<_>>(), to.model.revisions.iter().map(|r| r.guid).collect());
}

#[test]
fn a_detail_group_brought_from_another_project_brings_its_clouds_revisions() {
    let (mut from, level) = sheets();
    revision(&mut from, "a");
    let c = cloud(&mut from, json!(level), 0.0, 0.0, json!({}));
    let l = id_of(&run(&mut from, "detail_line", json!({"view": level, "start": [0, 0], "end": [1000, 0]})));
    let g = id_of(&run(&mut from, "create_group", json!({"ids": [c, l]})));
    let to = inserted(&mut from, json!([g]), "group");
    assert_eq!(to.model.revisions.iter().map(|r| r.description.as_str()).collect::<Vec<_>>(), ["a"]);
    assert_eq!(to.model.clouds_of(to.model.revisions[0].guid, None).len(), 1);
}

#[test]
fn a_command_that_leaves_a_sheet_a_revision_the_project_hasnt_is_refused() {
    let (s, _) = sheets();
    let before = s.model.as_ref().clone();
    let mut after = before.clone();
    let id = after.sheets()[0];
    let Some(Element::Sheet(mut sh)) = after.elements.get(id).cloned() else { panic!("a sheet") };
    sh.revisions.insert(Guid::new());
    after.elements.insert(id, Element::Sheet(sh));
    let e = after.check_changed(&before).expect_err("refused, as opening it would be");
    assert!(e.contains("isn't in the project's list"), "{e}");
}

#[test]
fn a_copied_group_adds_no_cloud_to_an_issued_revision() {
    let (mut s, level) = sheets();
    let a = revision(&mut s, "a");
    let c = cloud(&mut s, json!(level), 0.0, 0.0, json!({}));
    let l = id_of(&run(&mut s, "detail_line", json!({"view": level, "start": [0, 0], "end": [1000, 0]})));
    let g = id_of(&run(&mut s, "create_group", json!({"ids": [c, l]})));
    run(&mut s, "copy", json!({"ids": [g], "by": [2000, 0]}));
    run(&mut s, "revision", json!({"id": a, "issued": true}));
    let e = refused(&mut s, "copy", json!({"ids": [g], "by": [4000, 0]}));
    assert!(e.contains("issued") && e.contains("ungroup"), "{e}");
    // A line of the group's alone, and a wall, go on as before.
    run(&mut s, "copy", json!({"ids": [l], "by": [0, 9000]}));
    run(&mut s, "revision", json!({"id": a, "issued": false}));
    run(&mut s, "copy", json!({"ids": [g], "by": [4000, 0]}));
    assert_eq!(s.model.clouds_drawn().count(), 3);
}

#[test]
fn a_copy_of_an_issued_cloud_starts_a_revision_where_none_is_open() {
    let (mut s, level) = sheets();
    let a = revision(&mut s, "a");
    let c = cloud(&mut s, json!(level), 0.0, 0.0, json!({}));
    run(&mut s, "revision", json!({"id": a, "issued": true}));
    run(&mut s, "copy", json!({"ids": [c], "by": [3000, 0]}));
    assert_eq!(numbers(&s), ["1", "2"]);
    let next = s.model.revisions[1].clone();
    assert!(next.id != 0 && !next.issued);
    assert_eq!(s.model.clouds_of(next.guid, None).len(), 1);
}

#[test]
fn a_row_says_why_it_is_on_each_sheet_and_comes_off_what_it_was_issued_with() {
    let (mut s, level) = sheets();
    let a = revision(&mut s, "a");
    let c = cloud(&mut s, json!(level), 0.0, 0.0, json!({}));
    let by = |r: &Value| -> Vec<(String, Value)> {
        r["sheets"].as_array().into_iter().flatten().map(|s| (s["number"].as_str().unwrap_or_default().into(), s["by"].clone())).collect()
    };
    let r = run(&mut s, "revision", json!({"id": a, "add_to": ["A2"]}));
    assert_eq!(by(&r), [("A1".into(), json!(["cloud"])), ("A2".into(), json!(["added"]))]);
    let r = run(&mut s, "revision", json!({"id": a, "issued": true}));
    assert_eq!(by(&r), [("A1".into(), json!(["cloud", "issued"])), ("A2".into(), json!(["added", "issued"]))]);
    run(&mut s, "delete", json!({"id": c}));
    let r = run(&mut s, "revision", json!({"id": a, "issued": false}));
    assert_eq!(by(&r)[0], ("A1".into(), json!(["issued"])), "kept after Issued is cleared");
    let r = run(&mut s, "revision", json!({"id": a, "remove_from": ["A1", "A2"]}));
    assert_eq!(by(&r), []);
}

#[test]
fn two_revisions_cannot_be_typed_one_number() {
    let mut s = Session::new();
    let [a, b] = ["a", "b"].map(|d| revision(&mut s, d));
    let e = refused(&mut s, "revision", json!({"id": b, "number": "1"}));
    assert!(e.contains("already"), "{e}");
    run(&mut s, "revision", json!({"id": b, "number": "3"}));
    // One counted into it is kept, and says so.
    let c = run(&mut s, "revision", json!({"description": "c"}));
    assert_eq!(c["number"], "3");
    assert!(c["note"].as_str().is_some_and(|n| n.contains(&b.to_string())), "{c}");
    assert!(run(&mut s, "revision", json!({"id": a, "description": "A"}))["note"].is_null());
}

#[test]
fn an_edit_is_no_dearer_for_the_revisions_issued_by_sheet() {
    let (mut s, level) = sheets();
    let a = revision(&mut s, "a");
    cloud(&mut s, json!(level), 0.0, 0.0, json!({}));
    run(&mut s, "revision_settings", json!({"by_sheet": true}));
    run(&mut s, "revision", json!({"id": a, "issued": true}));
    let differ = |s: &mut Session, id: &str, p: Value| {
        let before = s.model.clone();
        run(s, id, p);
        crate::revisions::sheet_numbers_may_differ(&before, &s.model)
    };
    assert!(!differ(&mut s, "wall", json!({"points": [[0, 9000], [3000, 9000]]})), "a wall moves no revision");
    assert!(!differ(&mut s, "detail_line", json!({"view": level, "start": [0, 0], "end": [1000, 0]})), "nor does a line");
    assert!(differ(&mut s, "crop", json!({"view": level, "region": [[-2000, -2000], [10000, 10000]]})));
    assert!(differ(&mut s, "revision", json!({"description": "b"})));
    let b = s.model.revisions[1].id;
    assert!(differ(&mut s, "revision", json!({"id": b, "add_to": ["A1"]})));
    // And one that would shift the issued number is still caught.
    run(&mut s, "revision", json!({"id": b, "remove_from": ["A1"]}));
    run(&mut s, "revision_move", json!({"id": b, "to": 1}));
    assert!(refused(&mut s, "revision", json!({"id": b, "add_to": ["A1"]})).contains("on sheet A1"));
}

#[test]
fn a_numbering_is_duplicated_and_keeps_the_way_it_counts() {
    let mut s = Session::new();
    run(&mut s, "revision_numbering", json!({"name": "Bulletins", "prefix": "B-", "digits": 2}));
    let copy = run(&mut s, "revision_numbering", json!({"name": "Bulletins", "duplicate": "Addenda", "prefix": "AD-"}));
    assert_eq!((&copy["name"], &copy["first"]), (&json!("Addenda"), &json!("AD-01")));
    let of = |s: &Session, n: &str| s.model.revision_numberings[n].clone();
    assert_eq!((of(&s, "Bulletins").prefix, of(&s, "Addenda").digits), ("B-".to_string(), 2), "the one it is made of stays");
    // A sequence's kind is given when it is made; saying the one it has is no change.
    run(&mut s, "revision_numbering", json!({"name": "Addenda", "count": "numbers", "suffix": "."}));
    let e = refused(&mut s, "revision_numbering", json!({"name": "Addenda", "count": "letters"}));
    assert!(e.contains("numbers") && e.contains("a new one"), "{e}");
    for p in [
        json!({"name": "Addenda", "duplicate": "Bulletins"}),
        json!({"name": "Nothing", "duplicate": "X"}),
        json!({"name": "Addenda", "duplicate": "X", "rename": "Y"}),
        json!({"name": "Addenda", "duplicate": "X", "count": "letters"}),
    ] {
        refused(&mut s, "revision_numbering", p);
    }
}

#[test]
fn revisions_are_deleted_together_with_their_clouds_and_tags_when_told_to() {
    let (mut s, level) = sheets();
    let [a, b, c] = ["a", "b", "c"].map(|d| revision(&mut s, d));
    let made = [a, a, b, c].map(|r| cloud(&mut s, json!(level), 0.0, 0.0, json!({"revision": r})));
    let tags = |s: &Session| s.model.elements.values().filter(|e| matches!(e, Element::Tag(_))).count();
    assert_eq!(tags(&s), 4, "each cloud has its tag");
    let e = refused(&mut s, "revision_delete", json!({"ids": [a, b]}));
    assert!(e.contains("`clouds: true`"), "{e}");
    let before = s.history().len();
    let out = run(&mut s, "revision_delete", json!({"ids": [a, b, a], "clouds": true}));
    assert_eq!(out, json!({"deleted": [a, b], "clouds": 3}));
    assert_eq!(s.history().len(), before + 1, "one step of Undo");
    assert_eq!((s.model.revisions.len(), tags(&s)), (1, 1));
    assert!(made[..3].iter().all(|id| !s.model.elements.contains_key(*id)) && s.model.elements.contains_key(made[3]));
    run(&mut s, "undo", json!({}));
    assert_eq!((s.model.revisions.len(), tags(&s)), (3, 4));
    // One issued among them keeps them all.
    run(&mut s, "revision", json!({"id": b, "issued": true}));
    assert!(refused(&mut s, "revision_delete", json!({"ids": [a, b], "clouds": true})).contains("issued"));
    for p in [json!({}), json!({"ids": []}), json!({"id": a, "ids": [a]}), json!({"ids": [5]})] {
        refused(&mut s, "revision_delete", p);
    }
}

#[test]
fn a_revision_with_a_cloud_in_a_group_type_isnt_deleted_with_its_clouds() {
    let (mut s, level) = sheets();
    let a = revision(&mut s, "a");
    let at = cloud(&mut s, json!(level), 0.0, 0.0, json!({"revision": a, "tag": false}));
    run(&mut s, "create_group", json!({"ids": [at], "name": "Bay"}));
    let e = refused(&mut s, "revision_delete", json!({"id": a, "clouds": true}));
    assert!(e.contains("`Bay`"), "{e}");
}

#[test]
fn revisions_are_put_on_several_sheets_at_once_and_taken_off() {
    let (mut s, level) = sheets();
    let [a, b, c] = ["a", "b", "c"].map(|d| revision(&mut s, d));
    cloud(&mut s, json!(level), 0.0, 0.0, json!({"revision": a}));
    let steps = s.history().len();
    run(&mut s, "sheet_revisions", json!({"sheets": ["A1", "A2"], "add": [b, "3"]}));
    assert_eq!(s.history().len(), steps + 1, "one step of Undo");
    assert_eq!((on(&mut s, "A1"), on(&mut s, "A2")), (vec!["a".into(), "b".into(), "c".into()], vec!["b".into(), "c".into()]));
    // The one a cloud puts there stays, and the answer says why.
    let out = run(&mut s, "sheet_revisions", json!({"sheets": ["A1", "A2"], "remove": [a, b]}));
    assert_eq!(out["sheets"][0]["number"], "A1");
    assert_eq!(out["sheets"][0]["revisions"][0], json!({"id": a, "number": "1", "by": ["cloud"]}));
    assert_eq!((on(&mut s, "A1"), on(&mut s, "A2")), (vec!["a".into(), "c".into()], vec!["c".to_string()]));
    run(&mut s, "revision", json!({"id": c, "issued": true}));
    assert!(refused(&mut s, "sheet_revisions", json!({"sheets": ["A2"], "remove": [c]})).contains("issued"));
    run(&mut s, "revision", json!({"id": c, "issued": false}));
    run(&mut s, "sheet_revisions", json!({"sheets": ["A2"], "remove": [c]}));
    assert!(on(&mut s, "A2").is_empty(), "off the sheets it was issued with too, once Issued is cleared");
    for p in [
        json!({}),
        json!({"sheets": []}),
        json!({"sheets": ["A1"], "add": [b], "remove": [b]}),
        json!({"sheets": ["Z9"], "add": [b]}),
        json!({"sheets": ["A1"], "add": ["nine"]}),
        json!({"sheets": ["A1"], "add": b}),
    ] {
        refused(&mut s, "sheet_revisions", p);
    }
}

#[test]
fn a_sheet_says_its_current_revision_in_its_properties_and_in_a_sheet_list() {
    let (mut s, _) = sheets();
    let a = revision(&mut s, "a");
    run(&mut s, "revision", json!({"id": a, "date": "1/2/26", "issued_to": "City", "issued_by": "Us", "add_to": ["A2"]}));
    let sheet = s.model.sheet_numbered("A2").expect("a sheet");
    let said = crate::commands::element_json(&s.model, sheet);
    let keys = ["", "_date", "_description", "_issued_to", "_issued_by"].map(|k| said[format!("current_revision{k}")].clone());
    assert_eq!(json!(keys), json!(["1", "1/2/26", "a", "City", "Us"]));
    let fields = [
        "Number",
        "Current Revision",
        "Current Revision Date",
        "Current Revision Description",
        "Current Revision Issued To",
        "Current Revision Issued By",
    ];
    run(&mut s, "schedule", json!({"category": "sheets", "name": "Issues", "fields": fields}));
    let rows = |s: &Session| {
        let of = |e: &Element| match e {
            Element::Schedule(sc) if sc.name == "Issues" => Some(sc.clone()),
            _ => None,
        };
        let (id, sc) = s.model.elements.iter().find_map(|(id, e)| Some((*id, of(e)?))).expect("the schedule");
        json!(crate::schedule::table_kept(&s.model, Some(id), &sc).expect("a table").rows)
    };
    assert_eq!(rows(&s), json!([["A1", null, null, null, null, null], ["A2", "1", "1/2/26", "a", "City", "Us"]]));
    // The list of revisions isn't an element's: a table kept for the elements as they are would miss this.
    run(&mut s, "revision", json!({"id": a, "date": "3/4/26"}));
    assert_eq!(rows(&s)[1][2], "3/4/26");
}

#[test]
fn a_cloud_has_a_mark_and_comments_and_a_schedule() {
    let (mut s, level) = sheets();
    let [a, b] = ["a", "b"].map(|d| revision(&mut s, d));
    let one = cloud(&mut s, json!(level), 0.0, 0.0, json!({"revision": a, "mark": "C1", "comments": "Moved the door"}));
    let two = cloud(&mut s, json!("A2"), 50.0, 50.0, json!({"revision": b}));
    run(&mut s, "modify", json!({"id": two, "comments": "New detail"}));
    let l = line(&s, one);
    assert_eq!((l.mark.as_str(), l.comments.as_str()), ("C1", "Moved the door"));
    assert_eq!(line(&session(read(&s.model)), two).comments, "New detail", "saved and read");
    let fields = ["Revision", "Revision Description", "Mark", "Comments", "Sheet Number", "Sheet Name", "View Name"];
    let plan = s.model.view_name(s.model.guid(level)).expect("a name").to_string();
    let p = json!({"category": "revisioncloud", "fields": fields});
    let rows = |s: &mut Session| run(s, "schedule", p.clone())["rows"].clone();
    assert_eq!(
        rows(&mut s),
        json!([["1", "a", "C1", "Moved the door", "A1", "A1", plan], ["2", "b", null, "New detail", "A2", "A2", null]])
    );
    let counted = run(
        &mut s,
        "schedule",
        json!({"category": "revisioncloud", "fields": ["Revision", "Count"], "sort": [{"field": "Revision"}], "grouped": true}),
    )["rows"]
        .clone();
    assert_eq!(counted, json!([["1", 1.0], ["2", 1.0]]));
    // A line that is no cloud has neither.
    refused(&mut s, "detail_line", json!({"view": level, "start": [0, 0], "end": [1000, 0], "mark": "x"}));
    refused(&mut s, "modify", json!({"id": one, "comments": "two\nlines"}));
}

#[test]
fn a_cloud_hidden_by_itself_leaves_the_sheet_and_one_hidden_with_its_category_stays() {
    let (mut s, level) = sheets();
    let [a, b] = ["a", "b"].map(|d| revision(&mut s, d));
    let one = cloud(&mut s, json!(level), 0.0, 0.0, json!({"revision": a}));
    let two = cloud(&mut s, json!(level), 3000.0, 0.0, json!({"revision": b}));
    run(&mut s, "graphics", json!({"view": level, "hide_elements": [one]}));
    assert_eq!(on(&mut s, "A1"), ["b"], "Hide in View > Elements");
    assert_eq!(field(&s, "A1", "Current Revision"), "2");
    run(&mut s, "graphics", json!({"view": level, "show_elements": [one], "hide": ["revisioncloud"]}));
    assert_eq!(on(&mut s, "A1"), ["a", "b"], "Hide in View > Category keeps the record");
    // Issued with a sheet, a revision stays on it whatever is done to its clouds.
    run(&mut s, "revision", json!({"id": b, "issued": true}));
    run(&mut s, "graphics", json!({"view": level, "hide_elements": [two]}));
    assert_eq!(on(&mut s, "A1"), ["a", "b"]);
    assert!(refused(&mut s, "modify", json!({"id": one, "revision": b})).contains("issued"), "it takes no more clouds");
}

#[test]
fn a_revision_moved_to_a_system_with_an_issued_one_goes_after_it() {
    let (mut s, _) = sheets();
    let [first, second] = ["D1", "D2"].map(|d| revision(&mut s, d));
    run(&mut s, "revision_system", json!({"name": "Tender", "current": true}));
    let issued = run(&mut s, "revision", json!({"description": "T1", "issued": true, "add_to": ["A1"]}))["id"].clone();
    let order = |s: &Session, of: &str| -> Vec<String> { s.model.revisions_of(of).map(|(_, r)| r.description.clone()).collect() };
    let moved = run(&mut s, "revision", json!({"id": first, "system": "Tender"}));
    assert_eq!((moved["number"].as_str(), moved["system"].as_str()), (Some("2"), Some("Tender")), "after the one issued");
    assert_eq!((order(&s, "Tender"), order(&s, "Main")), (vec!["T1".into(), "D1".into()], vec!["D2".to_string()]));
    // Changed within its system, one keeps its place; one issued keeps its system.
    run(&mut s, "revision", json!({"id": first, "description": "D1b", "system": "Tender"}));
    run(&mut s, "revision", json!({"id": second, "system": "Tender"}));
    assert_eq!(order(&s, "Tender"), ["T1", "D1b", "D2"]);
    assert!(refused(&mut s, "revision", json!({"id": issued, "system": "Main"})).contains("issued"));
    assert_eq!(s.model.check(), Ok(()));
}

#[test]
fn element_revision_follows_only_the_views_that_show_the_host() {
    let (mut s, level) = sheets();
    let wall = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).unwrap().0;
    let r = revision(&mut s, "Owner changes");
    run(&mut s, "element_revision", json!({"revision":r, "id":wall}));
    assert_eq!(on(&mut s, "A1"), ["Owner changes"]);
    assert!(on(&mut s, "A2").is_empty());
    assert_eq!(read(&s.model).revisions, s.model.revisions);
    run(&mut s, "element_revision", json!({"revision":r, "id":wall, "views":[]}));
    assert!(on(&mut s, "A1").is_empty());
    run(&mut s, "element_revision", json!({"revision":r, "id":wall, "views":[level], "show":"tag"}));
    assert_eq!(on(&mut s, "A1"), ["Owner changes"]);
    run(&mut s, "graphics", json!({"view":level, "hide_elements":[wall]}));
    assert!(on(&mut s, "A1").is_empty());
    run(&mut s, "undo", json!({}));
    assert_eq!(on(&mut s, "A1"), ["Owner changes"]);
    run(&mut s, "crop", json!({"view":level, "region":[[20000,20000],[25000,25000]]}));
    assert!(on(&mut s, "A1").is_empty());
}

fn revised_wall() -> (Session, Id, Id, Id) {
    let (mut s, level) = sheets();
    let wall = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).unwrap().0;
    let r = revision(&mut s, "Owner changes");
    run(&mut s, "element_revision", json!({"revision":r, "id":wall}));
    (s, level, wall, r)
}

#[test]
fn element_revision_has_one_row_on_each_included_sheet_and_shares_numbering_with_drawn_clouds() {
    let (mut s, level, wall, r) = revised_wall();
    run(&mut s, "duplicate_view", json!({"view":level, "mode":"detailing", "name":"Window details"}));
    let detail = s.model.view_named("Window details").unwrap();
    run(&mut s, "place", json!({"sheet":"A2", "view":detail}));
    assert_eq!(on(&mut s, "A2"), ["Owner changes"], "the all-views scope includes later views");
    let other = revision(&mut s, "Note");
    let manual = cloud(&mut s, json!(level), 2000.0, 1000.0, json!({"revision":other}));
    run(&mut s, "revision_settings", json!({"by_sheet":true}));
    let sheet = |s: &mut Session, n: &str| run(s, "schedule", json!({"category":"revision", "sheet":n}));
    let a1 = sheet(&mut s, "A1");
    assert_eq!(a1["rows"], json!([["1", null, "Owner changes"], ["2", null, "Note"]]));
    let cloud = s.model.project_clouds().next().unwrap().0;
    assert_ne!(cloud, wall);
    assert_eq!(a1["elements"], json!([[cloud], [manual]]));
    assert_eq!(field(&s, "A1", "Current Revision"), "2");
    run(&mut s, "element_revision", json!({"revision":r, "id":wall, "views":[detail]}));
    assert_eq!(field(&s, "A1", "Current Revision"), "1");
    assert_eq!(on(&mut s, "A1"), ["Note"]);
    assert_eq!(on(&mut s, "A2"), ["Owner changes"]);
    run(&mut s, "element_revision", json!({"revision":r, "id":wall, "views":null}));
    run(&mut s, "element_revision", json!({"revision":r, "id":wall, "show":"none"}));
    assert_eq!(on(&mut s, "A1"), ["Note"]);
    assert!(on(&mut s, "A2").is_empty());
    assert!(s.model.cloud(manual).is_some());
}

#[test]
fn element_revision_issued_rows_survive_deletion_and_undo_and_refuse_edits() {
    let (mut s, level, wall, r) = revised_wall();
    let row = run(&mut s, "revision", json!({"id":r, "issued":true}));
    assert_eq!(row["sheets"][0]["by"], json!(["cloud", "issued"]));
    for edit in [json!({"id":wall, "revision":r, "remove":true}), json!({"id":wall, "revision":r, "views":[level]})] {
        assert!(refused(&mut s, "element_revision", edit).contains("issued"));
    }
    let id = s.model.project_clouds().next().unwrap().0;
    let bounds = s.model.project_cloud_region(id).unwrap();
    assert!(refused(&mut s, "delete", json!({"id":id})).contains("issued"));
    run(&mut s, "delete", json!({"id":wall}));
    assert_eq!(s.model.project_cloud(id).unwrap().region, Some(bounds));
    assert_eq!(on(&mut session(read(&s.model)), "A1"), ["Owner changes"]);
    run(&mut s, "undo", json!({}));
    assert!(s.model.has_element_clouds());
    assert_eq!(s.model.element_clouds_in(s.model.guid(level)).next().unwrap().0, wall);
}

#[test]
fn element_revision_merge_and_deletion_leave_the_model_element_intact() {
    let (mut s, level, wall, a) = revised_wall();
    let b = revision(&mut s, "Bid");
    run(&mut s, "element_revision", json!({"id":wall, "revision":a, "views":[]}));
    run(&mut s, "element_revision", json!({"id":wall, "revision":b, "views":[level]}));
    let row = run(&mut s, "revision_merge", json!({"id":b, "into":a}));
    assert_eq!(row["clouds"], 2, "merging rows keeps both cloud identities");
    assert_eq!(on(&mut s, "A1"), ["Owner changes"]);
    refused(&mut s, "revision_delete", json!({"id":a}));
    let deleted = run(&mut s, "revision_delete", json!({"id":a, "clouds":true}));
    assert_eq!(deleted["clouds"], 2);
    assert!(s.model.elements.contains_key(wall));
    assert!(on(&mut s, "A1").is_empty());
}

#[test]
fn element_revision_scope_survives_rename_and_never_expands_when_a_view_is_deleted() {
    let (mut s, level, wall, r) = revised_wall();
    run(&mut s, "element_revision", json!({"id":wall, "revision":r, "views":[level]}));
    run(&mut s, "rename", json!({"level":level, "plan":"floor", "rename":"Ground"}));
    let plan = s.model.view_named("Ground").unwrap();
    assert_eq!(s.model.element_clouds_in(s.model.guid(plan)).count(), 1);
    run(&mut s, "section", json!({"name":"S", "start":[0,0], "end":[5000,0]}));
    let section = s.model.view_named("S").unwrap();
    run(&mut s, "element_revision", json!({"id":wall, "revision":r, "views":["S"]}));
    run(&mut s, "delete", json!({"id":section}));
    let m = read(&s.model);
    assert!(m.cloud_for_host(m.guid(wall), m.revisions[0].guid).unwrap().1.views.as_ref().unwrap().is_empty());
    assert!(on(&mut s, "A1").is_empty());
}

#[test]
fn element_revision_is_scoped_to_its_system_and_rejects_bad_hosts_and_views() {
    let (mut s, level, wall, r) = revised_wall();
    let sheet = s.model.sheet_numbered("A1").unwrap();
    for edit in [
        json!({"id":level,"revision":r}),
        json!({"id":wall,"revision":r, "views":[sheet]}),
        json!({"id":wall,"revision":r, "views":[wall]}),
        json!({"id":wall,"revision":r, "views":"all"}),
        json!({"id":wall,"revision":r, "show":"invalid"}),
        json!({"id":wall,"revision":r, "remove":true, "views":null}),
    ] {
        refused(&mut s, "element_revision", edit);
    }
    run(&mut s, "revision_system", json!({"name":"Main","duplicate":"Tender","current":true}));
    assert_eq!(s.model.element_clouds_in(s.model.guid(level)).count(), 0);
    assert!(on(&mut s, "A1").is_empty());
    run(&mut s, "revision_system", json!({"name":"Main","current":true}));
    assert_eq!(on(&mut s, "A1"), ["Owner changes"]);
    run(&mut s, "graphics", json!({"view":level,"hide":["revisioncloud"]}));
    assert!(on(&mut s, "A1").is_empty());
}

#[test]
fn revision_cloud_is_a_project_object_even_without_any_host() {
    let (mut s, level) = sheets();
    let region = [[900., 1200., 500.], [1900., 2500., 2300.]];
    let created = run(&mut s, "revision_cloud", json!({"region":region,"mark":"RC7","comments":"Check the new soffit"}));
    let cloud = id_of(&created);
    let guid = s.model.guid(cloud);
    let revision = s.model.revisions[0].id;
    assert_eq!(created["revision"], revision);
    assert_eq!(s.model.elements.get(cloud).unwrap().category(), "revisioncloud");
    let stored = read(&s.model);
    assert_eq!(stored.project_cloud(guid), s.model.project_cloud(cloud));
    let data = stored.project_cloud(guid).unwrap();
    assert!(data.hosts.is_empty());
    assert_eq!(data.region, Some(region));
    assert_eq!(data.mark, "RC7");
    assert_eq!(data.comments, "Check the new soffit");
    assert_eq!(s.model.revision_targets(data.revision, Some(s.model.guid(s.model.sheet_numbered("A1").unwrap()))), [cloud]);
    run(&mut s, "graphics", json!({"view":level,"hide_elements":[cloud]}));
    assert!(on(&mut s, "A1").is_empty());
    run(&mut s, "undo", json!({}));
    run(&mut s, "move", json!({"ids":[cloud],"by":[500,-300,100]}));
    assert_eq!(s.model.project_cloud(guid).unwrap().region, Some([[1400., 900., 600.], [2400., 2200., 2400.]]));
    run(&mut s, "revision_cloud", json!({"id":cloud,"region":region,"views":[]}));
    assert!(on(&mut s, "A1").is_empty());
    run(&mut s, "revision_cloud", json!({"id":cloud,"views":null}));
    assert_eq!(on(&mut s, "A1").len(), 1);
    run(&mut s, "delete", json!({"id":cloud}));
    assert!(s.model.project_cloud(guid).is_none());
    assert!(on(&mut s, "A1").is_empty());
    assert_eq!(s.model.revisions[0].id, revision);
    run(&mut s, "undo", json!({}));
    assert_eq!(s.model.project_cloud(guid).unwrap().region, Some(region));
}

#[test]
fn revision_cloud_links_a_selection_then_detaches_at_its_current_bounds() {
    let mut s = Session::new();
    s.script(
        r#"wall {"points":[[0,0],[8000,0]]}
        window {"at":[2000,0]}
        window {"at":[5600,0]}"#,
    )
    .unwrap();
    let windows: Vec<_> = s.model.elements.iter().filter_map(|(id, e)| matches!(e, Element::Window(_)).then_some(*id)).collect();
    let id = id_of(&run(&mut s, "revision_cloud", json!({"hosts":windows})));
    let guid = s.model.guid(id);
    let start = s.model.project_cloud_region(id).unwrap();
    run(&mut s, "pin", json!({"ids":[id]}));
    refused(&mut s, "revision_cloud", json!({"id":id,"detach":true}));
    refused(&mut s, "revision_cloud", json!({"id":id,"hosts":[windows[0]]}));
    refused(&mut s, "revision_cloud", json!({"id":id,"region":start}));
    run(&mut s, "unpin", json!({"ids":[id]}));
    let first = windows[0];
    run(&mut s, "move", json!({"ids":[first], "by":[-500,0]}));
    let moved = s.model.project_cloud_region(id).unwrap();
    assert!((moved[0][0] - start[0][0] + 500.).abs() < 0.01);
    assert_eq!(moved[1], start[1]);
    run(&mut s, "revision_cloud", json!({"id":id,"detach":true}));
    assert_eq!(s.model.project_cloud(guid).unwrap().region, Some(moved));
    run(&mut s, "move", json!({"ids":[first],"by":[500,0]}));
    assert_eq!(s.model.project_cloud_region(id), Some(moved));
    run(&mut s, "revision_cloud", json!({"id":id,"hosts":windows}));
    assert_eq!(s.model.project_cloud_region(id), Some(start));
    run(&mut s, "delete", json!({"id":first}));
    assert_eq!(s.model.project_cloud(guid).unwrap().hosts, [s.model.guid(windows[1])]);
    let remaining = s.model.project_cloud_region(id).unwrap();
    run(&mut s, "delete", json!({"id":windows[1]}));
    assert_eq!(s.model.project_cloud(guid).unwrap().region, Some(remaining));
    assert_eq!(s.model.project_clouds().count(), 1);
    assert_eq!(read(&s.model).project_cloud(guid).unwrap().region, Some(remaining));
}

#[test]
fn revision_cloud_refuses_invalid_or_ambiguous_definitions_without_creating_a_revision() {
    let (mut s, level) = sheets();
    let wall = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).unwrap().0;
    for params in [
        json!({}),
        json!({"region":[[0,1,2],[5,4,2]]}),
        json!({"region":[[5,3,2],[0,2,1]]}),
        json!({"region":[[0,0,0],[5,6,7]],"hosts":[wall]}),
        json!({"hosts":[]}),
        json!({"hosts":[wall,wall]}),
        json!({"hosts":[level]}),
        json!({"detach":true}),
    ] {
        refused(&mut s, "revision_cloud", params);
    }
    assert!(s.model.revisions.is_empty());
}

#[test]
fn a_copy_of_an_issued_project_cloud_starts_a_revision_where_none_is_open() {
    let mut s = Session::new();
    let region = [[900., 1200., 500.], [1900., 2500., 2300.]];
    let created = run(&mut s, "revision_cloud", json!({"region":region,"mark":"RC7","comments":"New soffit"}));
    let cloud = id_of(&created);
    let original = s.model.project_cloud(cloud).unwrap().clone();
    run(&mut s, "revision", json!({"id":created["revision"], "issued":true}));
    assert!(s.model.open_revision().is_none());

    let copies = run(&mut s, "copy", json!({"ids":[cloud], "by":[3000,-500,200]}));
    let copy = copies["ids"][0].as_u64().unwrap();
    assert_ne!(copy, cloud);
    assert_eq!(numbers(&s), ["1", "2"]);
    let next = &s.model.revisions[1];
    assert!(next.id != 0 && !next.issued);
    assert_eq!(s.model.project_cloud(cloud), Some(&original));
    let expected =
        crate::revisions::ElementCloud { revision: next.guid, region: Some([[3900., 700., 700.], [4900., 2000., 2500.]]), ..original };
    assert_eq!(s.model.project_cloud(copy), Some(&expected));
}

#[test]
fn a_copy_of_an_issued_linked_cloud_follows_the_copied_host_on_the_open_revision() {
    let mut s = Session::new();
    s.script(
        r#"wall {"points":[[0,0],[8000,0]]}
        window {"at":[2000,0]}"#,
    )
    .unwrap();
    let window = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Window(_))).unwrap().0;
    let created = run(&mut s, "revision_cloud", json!({"hosts":[window],"mark":"W1","comments":"Revised glazing"}));
    let cloud = id_of(&created);
    let original = s.model.project_cloud(cloud).unwrap().clone();
    let original_window = s.model.elements.get(window).unwrap().clone();
    run(&mut s, "revision", json!({"id":created["revision"], "issued":true}));
    revision(&mut s, "Next issue");
    let open = s.model.open_revision().unwrap();

    let copies = run(&mut s, "copy", json!({"ids":[cloud, window], "by":[3000,0]}));
    let copies = copies["ids"].as_array().unwrap();
    assert_eq!(copies.len(), 2);
    let cloud_copy = copies[0].as_u64().unwrap();
    let window_copy = copies[1].as_u64().unwrap();
    assert_ne!(cloud_copy, cloud);
    assert_ne!(window_copy, window);
    assert!(matches!(s.model.elements.get(window_copy), Some(Element::Window(_))));
    assert_eq!(s.model.revisions.len(), 2);
    assert_eq!(s.model.project_cloud(cloud), Some(&original));
    assert_eq!(s.model.elements.get(window), Some(&original_window));
    let expected = crate::revisions::ElementCloud { revision: open, hosts: vec![s.model.guid(window_copy)], ..original };
    assert_eq!(s.model.project_cloud(cloud_copy), Some(&expected));
}
