//! Keynotes: an office's file read, its keys on types, shown by tags, and listed by a legend.

use serde_json::{Value, json};

use crate::engine::Session;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn file(name: &str, text: &[u8]) -> String {
    let path = tempfile::tempdir().unwrap().keep().join(name);
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}

/// Notes of our own, as an office's file lays them out: a remark, groups, commas and semicolons in the texts.
const NOTES: &str = "# The office's keynotes\n\
    04\tMasonry\n\
    04 20\tUnit masonry\t04\n\
    04 20.A1\tBrick, 100 mm; running bond\t04 20\n\
    08\tOpenings\n\
    08 10.B2\tTimber door, painted\t08\n";

/// A project with two walls of a type and a door, the keynotes loaded from `text` and their parameters made.
fn noted(text: &[u8]) -> (Session, Vec<u64>, u64) {
    let mut s = Session::new();
    let ids = [0, 5000]
        .map(|y| {
            let r = run(&mut s, "wall", json!({"points": [[0, y], [4000, y]]}));
            r["id"].as_u64().or_else(|| r["ids"][0].as_u64()).unwrap()
        })
        .to_vec();
    let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
    run(&mut s, "classification_table", json!({"path": file("notes.txt", text), "system": "keynote"}));
    run(&mut s, "classification_parameters", json!({"system": "keynote"}));
    (s, ids, door)
}

fn give(s: &mut Session, id: u64, key: &str) {
    run(s, "classify", json!({"assign": [{"target": id.to_string(), "table": "Keynote", "code": key}]}));
}

#[test]
fn an_offices_keynote_file_is_read_with_its_groups_and_without_its_remarks() {
    let (s, ..) = noted(NOTES.as_bytes());
    let t = &s.model.classification.tables["Keynote"];
    let told: Vec<(&str, &str, Option<&str>)> = t.items.iter().map(|i| (&*i.code, &*i.title, i.parent.as_deref())).collect();
    assert_eq!(told[0], ("04", "Masonry", None));
    assert_eq!(told[2], ("04 20.A1", "Brick, 100 mm; running bond", Some("04 20")));
    assert_eq!(told.len(), 5);

    // As Revit's users save it: UTF-16 with its mark.
    let wide: Vec<u8> = [0xFF, 0xFE].into_iter().chain(NOTES.encode_utf16().flat_map(u16::to_le_bytes)).collect();
    let bare = |t: &crate::classification::Table| -> Vec<_> {
        t.items.iter().map(|i| (i.code.clone(), i.title.clone(), i.parent.clone())).collect()
    };
    assert_eq!(bare(&noted(&wide).0.model.classification.tables["Keynote"]), bare(t));
    // With headings, in any order.
    let headed = b"Title,Code,Parent\nMasonry,04,\nUnit masonry,04 20,04\n";
    let h = noted(headed).0;
    assert_eq!(h.model.classification.tables["Keynote"].items[1].parent.as_deref(), Some("04"));
}

#[test]
fn a_hostile_keynote_file_is_refused_or_cut_down_and_says_so() {
    let mut s = Session::new();
    let mut load = |text: &[u8]| s.execute("classification_table", &json!({"path": file("k.txt", text), "system": "keynote"}));
    assert!(load(b"").unwrap_err().contains("holds no keynotes"));
    assert!(load(b"# only a remark\n").is_err());
    let _ = load(&[0xFF, 0xFE, 0x00]);
    let r = load(format!("A\t{}\nB\tfine\tB\nC\talso\tnowhere\nB\tagain\n", "x".repeat(900)).as_bytes()).unwrap();
    assert_eq!(r["codes"], 3);
    let left = r["left_out"].to_string();
    assert!(left.contains("row 1: its text past 256 characters") && left.contains("row 4: `B` again"), "{left}");
    // Neither its own parent nor one that isn't there.
    assert!(s.model.classification.tables["Keynote"].items.iter().all(|i| i.parent.is_none()));
}

#[test]
fn a_legend_lists_each_keynote_in_use_once_with_its_text() {
    let (mut s, walls, door) = noted(NOTES.as_bytes());
    let empty = run(&mut s, "schedule", json!({"name": "Notes", "category": "keynotes"}));
    assert_eq!(empty["rows"], json!([]));
    give(&mut s, walls[0], "04 20.A1");
    give(&mut s, door, "08 10.B2");
    let r = run(&mut s, "schedule", json!({"name": "Notes"}));
    assert_eq!(r["rows"], json!([["04 20.A1", "Brick, 100 mm; running bond"], ["08 10.B2", "Timber door, painted"]]));
    // Both walls are of the type, and picking the row picks them.
    assert_eq!(r["elements"], json!([walls, [door]]));

    let fields = json!(["Key Value", "Keynote Group", "Category", "Count"]);
    let r = run(&mut s, "schedule", json!({"name": "Notes", "fields": fields}));
    assert_eq!(r["rows"][0], json!(["04 20.A1", "Unit masonry", "wall", 2.0]));
    let e = s.execute("schedule_edit", &json!({"schedule": "Notes", "set": [{"ids": [door], "field": "Key Value", "value": "04"}]}));
    assert!(e.map_or(true, |r| !r["refused"].as_array().unwrap().is_empty()), "a legend is worked out");
}

#[test]
fn a_tag_shows_a_keynote_and_a_legend_can_list_only_those_tagged() {
    let (mut s, walls, door) = noted(NOTES.as_bytes());
    give(&mut s, walls[0], "04 20.A1");
    give(&mut s, door, "08 10.B2");
    run(
        &mut s,
        "schedule",
        json!({"name": "Notes", "category": "keynote", "filters": [{"field": "Tagged", "op": "equals", "value": true}]}),
    );
    let rows = |s: &mut Session| run(s, "schedule", json!({"name": "Notes"}))["rows"].clone();
    assert_eq!(rows(&mut s), json!([]));
    // A tag of something else isn't a keynote's.
    run(&mut s, "tag", json!({"ids": [walls[0]], "label": "Type"}));
    assert_eq!(rows(&mut s), json!([]));
    // The table kept for the window follows the tags too.
    let kept = |s: &Session| {
        let id = crate::schedule::named(&s.model, "Notes").unwrap();
        let Some(crate::model::Element::Schedule(sc)) = s.model.elements.get(id) else { panic!("no schedule") };
        crate::schedule::table_kept(&s.model, Some(id), sc).unwrap().rows.len()
    };
    assert_eq!(kept(&s), 0);
    let tag = run(&mut s, "tag", json!({"ids": [door], "label": "Keynote Number"}))["ids"][0].as_u64().unwrap();
    assert_eq!((rows(&mut s), kept(&s)), (json!([["08 10.B2", "Timber door, painted"]]), 1));
    let Some(crate::model::Element::Tag(t)) = s.model.elements.get(tag) else { panic!("no tag") };
    assert_eq!(s.model.tag_text(t), "08 10.B2");
    run(&mut s, "tag", json!({"ids": [walls[1]], "label": "Keynote Title"}));
    assert_eq!(rows(&mut s).as_array().unwrap().len(), 2);
}

#[test]
fn the_file_loaded_again_rewords_what_has_its_keys_and_the_legend_on_screen() {
    let (mut s, walls, door) = noted(NOTES.as_bytes());
    give(&mut s, walls[0], "04 20.A1");
    give(&mut s, door, "08 10.B2");
    run(&mut s, "schedule", json!({"name": "Notes", "category": "keynote"}));
    let kept = |s: &Session| {
        let id = crate::schedule::named(&s.model, "Notes").unwrap();
        let Some(crate::model::Element::Schedule(sc)) = s.model.elements.get(id) else { panic!("no schedule") };
        let t = crate::schedule::table_kept(&s.model, Some(id), sc).unwrap();
        t.rows.iter().map(|r| r[1].clone()).collect::<Vec<_>>()
    };
    assert_eq!(kept(&s), ["Brick, 100 mm; running bond", "Timber door, painted"]);
    // Reworded, and the door's taken out: its key and the text it had stay on its type, and the check names it.
    let newer = "04\tMasonry\n04 20.A1\tBrick, 90 mm\t04\n";
    run(&mut s, "classification_table", json!({"path": file("notes.txt", newer.as_bytes()), "system": "keynote"}));
    assert_eq!(kept(&s), [json!("Brick, 90 mm"), Value::Null]);
    let shown = |s: &Session, id: u64| crate::schedule::field_text_with(&s.model, id, "Keynote Title", &crate::rooms::Rooms::new(&s.model));
    assert_eq!(shown(&s, walls[1]).as_deref(), Some("Brick, 90 mm"));
    assert_eq!(shown(&s, door).as_deref(), Some("Timber door, painted"));
    // The project opens with it all.
    let again = crate::model::Model::from_json(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(again.classification, s.model.classification);
}

#[test]
fn a_legend_counts_the_tags_a_view_letters_and_finds_the_notes_once_for_every_sheet() {
    use crate::model::{Element, Id};
    use crate::{render, schedule};
    let (mut s, walls, door) = noted(NOTES.as_bytes());
    give(&mut s, walls[0], "04 20.A1");
    give(&mut s, door, "08 10.B2");
    let plan = s.model.levels()[0].0;
    let v = run(&mut s, "section", json!({"start": [-500, -2000], "end": [4500, -2000], "depth": 3000}));
    let section = v["id"].as_u64().or(v["ids"][0].as_u64()).unwrap();
    for (key, view) in [("level", plan), ("view", section)] {
        run(&mut s, "tag", json!({"ids": [walls[0], door], "label": "Keynote Number", key: view}));
    }
    // One the section's depth leaves out, and one outside the plan's crop.
    run(&mut s, "tag", json!({"ids": [walls[1]], "label": "Keynote Number", "level": plan}));
    run(&mut s, "crop", json!({"view": plan, "region": [[-1000, -1500], [6000, 1500]]}));
    // What says it is lettered is what the drawing letters.
    let tags: Vec<Id> = s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Tag(_))).map(|(id, _)| *id).collect();
    let drawn = |d: render::Drawing| tags.iter().copied().filter(|t| d.owners.contains(&Some(*t))).collect::<Vec<Id>>();
    let lettered = |view: Id| render::tags_lettered(&s.model, view, false, tags.iter().copied());
    let of_plan = drawn(render::draw(&s.model, plan, render::plan_fit(&s.model, plan, 900, 900, false)));
    let of_section = drawn(render::section(&s.model, section, render::section_fit(&s.model, section, 900, 900)));
    assert_eq!((lettered(plan), lettered(section)), (of_plan.clone(), of_section.clone()));
    assert_eq!((of_plan.len(), of_section.len()), (2, 2), "one of the plan's is cropped out");
    // Ten sheets with one legend.
    run(&mut s, "schedule", json!({"name": "Notes", "category": "keynote", "visible_in": "sheet"}));
    let sheets: Vec<Id> = (0..10)
        .map(|n| {
            let id = run(&mut s, "sheet", json!({"number": format!("K{n}")}))["id"].as_u64().unwrap();
            run(&mut s, "place", json!({"sheet": id, "view": "Notes", "at": [500, 200]}));
            id
        })
        .collect();
    run(&mut s, "place", json!({"sheet": sheets[0], "view": plan, "at": [200, 200]}));
    let id = schedule::named(&s.model, "Notes").unwrap();
    let Some(Element::Schedule(sc)) = s.model.elements.get(id) else { panic!("no schedule") };
    let before = crate::classification::keynotes::FOUND.get();
    let rows: Vec<usize> = sheets.iter().map(|on| schedule::table_kept_on(&s.model, Some(id), sc, Some(*on)).unwrap().rows.len()).collect();
    assert_eq!(rows, [2, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert!(crate::classification::keynotes::FOUND.get() - before <= 1, "found again for a sheet");
}
