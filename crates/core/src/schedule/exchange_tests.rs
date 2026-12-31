//! Schedules to a spreadsheet and back: what the file holds, and what comes back of what was typed there.

use serde_json::{Value, json};

use super::{field_value_with, table};
use crate::engine::Session;
use crate::model::Id;
use crate::units::Units;
use crate::xlsx::book::{Read, Said, read};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

fn of(s: &Session, cat: &str) -> Vec<Id> {
    s.model.elements.iter().filter(|(_, e)| e.category() == cat).map(|(id, _)| *id).collect()
}

fn cell(s: &Session, id: Id, name: &str) -> Value {
    field_value_with(&s.model, id, name, &crate::rooms::Rooms::new(&s.model)).map_or(Value::Null, |(_, v)| v)
}

/// A file of its own for a test, gone with it.
struct File(std::path::PathBuf);

impl File {
    fn new(name: &str) -> File {
        File(std::env::temp_dir().join(format!("bimcraft-exchange-{}-{name}", std::process::id())))
    }
    fn path(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A box 8 m by 6 m with three doors of one type and a room.
fn house() -> Session {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "height": 3000}));
    for (i, x) in [1000, 3500, 6000].into_iter().enumerate() {
        run(&mut s, "door", json!({"at": [x, 0], "mark": format!("D-{}", i + 1)}));
    }
    run(&mut s, "room", json!({"point": [4000, 3000], "name": "Hall"}));
    let fields = json!(["Mark", "Type", "Width", "Level", {"name": "Count", "total": true}]);
    run(&mut s, "schedule", json!({"name": "Doors", "category": "door", "fields": fields, "sort": ["Mark"]}));
    s
}

/// The workbook at `f` with some of its cells typed over, as a spreadsheet saves it: `C5` of the sheet `sheet`.
fn typed_over(f: &File, sheet: &str, cells: &[(&str, Said)]) {
    let mut sheets = read(&std::fs::read(&f.0).unwrap()).unwrap();
    for (at, v) in cells {
        let (r, c) = spot(at);
        let s = sheets.iter_mut().find(|s| s.name == sheet).unwrap();
        if !s.rows.iter().any(|(n, _)| *n == r) {
            s.rows.push((r, Vec::new()));
        }
        let row = &mut s.rows.iter_mut().find(|(n, _)| *n == r).unwrap().1;
        row.resize(row.len().max(c + 1), Said::Empty);
        row[c] = v.clone();
    }
    save(f, &sheets);
}

fn spot(at: &str) -> (usize, usize) {
    (at[1..].parse::<usize>().unwrap() - 1, usize::from(at.as_bytes()[0] - b'A'))
}

fn save(f: &File, sheets: &[Read]) {
    use crate::xlsx::Cell;
    use crate::xlsx::book::{Book, Put, Sheet};
    let mut b = Book::default();
    b.style(crate::xlsx::book::Style::default());
    for s in sheets {
        let deep = s.rows.iter().map(|(r, _)| r + 1).max().unwrap_or(0);
        let mut rows = vec![Vec::new(); deep];
        for (r, cells) in &s.rows {
            let put = |c: &Said| Put {
                cell: match c {
                    Said::Empty => Cell::Empty,
                    Said::Number(x) => Cell::Number(*x),
                    c => Cell::Text(c.text()),
                },
                formula: None,
                style: 0,
            };
            rows[*r] = cells.iter().map(put).collect();
        }
        b.sheets.push(Sheet { name: s.name.clone(), hidden: s.hidden, rows, ..Sheet::default() });
    }
    std::fs::write(&f.0, b.write()).unwrap();
}

fn t(s: &str) -> Said {
    Said::Text(s.into())
}

#[test]
fn a_file_brought_back_as_it_went_changes_nothing() {
    let mut s = house();
    let f = File::new("same.xlsx");
    run(&mut s, "schedule_export", json!({"path": f.path(), "schedules": ["Doors", "room", "wall"]}));
    let before = s.model.clone();
    let out = run(&mut s, "schedule_import", json!({"path": f.path()}));
    assert_eq!((&out["changed"], &out["conflicts"], &out["refused"], &out["left_out"]), (&json!([]), &json!([]), &json!([]), &json!([])));
    assert_eq!(out["sheets"].as_array().unwrap().len(), 3);
    assert_eq!((&out["gone"], &out["new_rows"], &out["absent_rows"]), (&json!([]), &json!([]), &json!(0)));
    assert!(*s.model == *before);
}

#[test]
fn the_sheet_has_headings_units_locked_cells_and_drop_downs() {
    let mut s = house();
    let f = File::new("look.xlsx");
    run(&mut s, "schedule_export", json!({"path": f.path(), "schedules": "Doors"}));
    let bytes = std::fs::read(&f.0).unwrap();
    let sheets = read(&bytes).unwrap();
    assert_eq!(
        sheets.iter().map(|s| (s.name.as_str(), s.hidden)).collect::<Vec<_>>(),
        [("Doors", false), ("_Lists", true), ("_BIMCraft", true)]
    );
    let rows = &sheets[0].rows;
    assert_eq!(rows[0].1[1..], [t("Mark"), t("Type"), t("Width (mm)"), t("Level"), t("Count")]);
    assert_eq!((&rows[1].1[1], &rows[1].1[3], &rows[1].1[5]), (&t("D-1"), &Said::Number(900.0), &Said::Number(1.0)));
    assert_eq!((&rows[4].1[0], &rows[4].1[1], &rows[4].1[5]), (&t("total"), &t("Total"), &Said::Number(3.0)));
    let parts = crate::xlsx::unzip(&bytes);
    let sheet = &parts["xl/worksheets/sheet1.xml"];
    assert!(sheet.contains("<f>SUBTOTAL(109,F2:F4)</f><v>3</v>") && sheet.contains("<sheetProtection"), "{sheet}");
    assert!(
        sheet.contains(r#"showErrorMessage="1" sqref="C2:C4"><formula1>&apos;_Lists&apos;!$A$1"#),
        "a type is one of the door types: {sheet}"
    );
    // A mark is typed in, and a door's level; a count isn't.
    let look = |at: &str| {
        let head = sheet.split(&format!(r#"<c r="{at}" s=""#)).nth(1).unwrap();
        let n: usize = head.split('"').next().unwrap().parse().unwrap();
        parts["xl/styles.xml"].split("<cellXfs").nth(1).unwrap().split("<xf ").nth(n + 1).unwrap().to_string()
    };
    let locked = ["B2", "E2", "F2"].map(|at| look(at).contains(r#"locked="1""#));
    assert_eq!(locked, [false, false, true]);
}

#[test]
fn what_was_typed_comes_back_by_element_in_one_undo_step_whatever_the_order() {
    let mut s = house();
    let doors = of(&s, "door");
    let f = File::new("typed.xlsx");
    run(&mut s, "schedule_export", json!({"path": f.path(), "schedules": "Doors"}));
    typed_over(&f, "Doors", &[("B2", t("A-1")), ("D3", Said::Number(1000.0)), ("F2", Said::Number(7.0))]);
    // Sorted backwards, a row taken out, the sheet renamed and a column of the user's own put in.
    let mut sheets = read(&std::fs::read(&f.0).unwrap()).unwrap();
    let rows: Vec<Vec<Said>> = sheets[0].rows.iter().map(|r| r.1.clone()).collect();
    let line = |i: usize, note: &str| {
        let mut r = rows[i].clone();
        r.insert(1, t(note));
        r
    };
    sheets[0].rows = vec![(0, line(0, "Note")), (1, line(2, "wider")), (2, line(1, ""))];
    sheets[0].name = "Mine".into();
    save(&f, &sheets);
    let try_out = run(&mut s, "schedule_import", json!({"path": f.path(), "dry_run": true}));
    assert_eq!(cell(&s, doors[0], "Mark"), json!("D-1"), "tried only");
    let out = run(&mut s, "schedule_import", json!({"path": f.path()}));
    assert_eq!((&try_out["changed"], &try_out["refused"]), (&out["changed"], &out["refused"]));
    let changed = out["changed"].as_array().unwrap();
    assert_eq!(changed.len(), 2, "{out}");
    assert_eq!((&changed[0]["at"], &changed[0]["was"], &changed[0]["file"]), (&json!("Mine!E2"), &json!(900.0), &json!(1000.0)));
    assert_eq!((&changed[1]["row"], &changed[1]["file"]), (&json!("D-1"), &json!("A-1")), "a row is called what it was");
    assert_eq!(out["types"][0]["elements"], json!(3));
    assert_eq!((&out["refused"][0]["field"], &out["absent_rows"]), (&json!("Count"), &json!(1)), "{out}");
    assert_eq!(out["left_out"], json!(["sheet `Mine`: column `Note` isn't the schedule's"]));
    assert_eq!((cell(&s, doors[0], "Mark"), cell(&s, doors[2], "Width")), (json!("A-1"), json!(1000.0)));
    run(&mut s, "undo", json!({}));
    assert_eq!((cell(&s, doors[0], "Mark"), cell(&s, doors[2], "Width")), (json!("D-1"), json!(900.0)));
}

#[test]
fn what_the_project_changed_too_is_a_conflict_until_one_is_chosen() {
    let mut s = house();
    let doors = of(&s, "door");
    let f = File::new("conflict.xlsx");
    run(&mut s, "schedule_export", json!({"path": f.path(), "schedules": "Doors"}));
    typed_over(&f, "Doors", &[("B2", t("A-1")), ("B3", t("A-2")), ("B4", t("A-3"))]);
    run(&mut s, "modify", json!({"id": doors[0], "mark": "P-1"}));
    run(&mut s, "modify", json!({"id": doors[1], "mark": "A-2"}));
    let out = run(&mut s, "schedule_import", json!({"path": f.path(), "dry_run": true}));
    assert_eq!(out["changed"].as_array().unwrap().len(), 1, "the second says so already: {out}");
    let conflict = &out["conflicts"][0];
    assert_eq!((&conflict["was"], &conflict["file"], &conflict["now"]), (&json!("D-1"), &json!("A-1"), &json!("P-1")));
    // One cell chosen by its place, another left.
    run(&mut s, "schedule_import", json!({"path": f.path(), "take": ["Doors!B2"], "leave": ["Doors!B4"]}));
    assert_eq!((cell(&s, doors[0], "Mark"), cell(&s, doors[2], "Mark")), (json!("A-1"), json!("D-3")));
    run(&mut s, "undo", json!({}));
    run(&mut s, "schedule_import", json!({"path": f.path(), "resolve": "file"}));
    assert_eq!((cell(&s, doors[0], "Mark"), cell(&s, doors[2], "Mark")), (json!("A-1"), json!("A-3")));
    let e = s.execute("schedule_import", &json!({"path": f.path(), "take": ["Doors!Z9"]})).unwrap_err();
    assert!(e.contains("Doors!Z9"), "{e}");
}

#[test]
fn rows_gone_new_and_copied_are_said_and_make_nothing() {
    let mut s = house();
    let doors = of(&s, "door");
    let f = File::new("rows.xlsx");
    run(&mut s, "schedule_export", json!({"path": f.path(), "schedules": "Doors"}));
    let mut sheets = read(&std::fs::read(&f.0).unwrap()).unwrap();
    let mut copy = sheets[0].rows[2].1.clone();
    copy[1] = t("B-9");
    sheets[0].rows.push((5, copy));
    sheets[0].rows.push((6, vec![Said::Empty, t("D-4")]));
    save(&f, &sheets);
    run(&mut s, "delete", json!({"ids": [doors[0]]}));
    let out = run(&mut s, "schedule_import", json!({"path": f.path()}));
    assert_eq!((&out["gone"][0]["row"], &out["new_rows"][0]), (&json!("D-1"), &json!({"at": "Doors!A7", "row": "D-4"})), "{out}");
    assert!(out["refused"][0]["reason"].as_str().unwrap().contains("row 3"), "{out}");
    assert_eq!((of(&s, "door").len(), cell(&s, doors[1], "Mark")), (2, json!("D-2")));
}

#[test]
fn numbers_are_in_the_projects_units_and_read_in_those_the_file_was_written_in() {
    let mut s = house();
    let doors = of(&s, "door");
    s.model_mut().units = Units::FeetInches;
    let f = File::new("feet.xlsx");
    run(&mut s, "schedule_export", json!({"path": f.path(), "schedules": "Doors"}));
    let sheets = read(&std::fs::read(&f.0).unwrap()).unwrap();
    assert_eq!(sheets[0].rows[0].1[3], t("Width (ft)"));
    let Said::Number(w) = sheets[0].rows[1].1[3] else { panic!() };
    assert!((w - 900.0 / 304.8).abs() < 1e-8);
    typed_over(&f, "Doors", &[("D2", Said::Number(3.0))]);
    s.model_mut().units = Units::Metres;
    run(&mut s, "schedule_import", json!({"path": f.path()}));
    assert_eq!(cell(&s, doors[0], "Width"), json!(914.4));
    // Typed with a unit of its own, it is that.
    typed_over(&f, "Doors", &[("D2", t("85 cm"))]);
    run(&mut s, "schedule_import", json!({"path": f.path(), "resolve": "file"}));
    assert_eq!(cell(&s, doors[0], "Width"), json!(850.0));
}

#[test]
fn a_row_of_several_elements_writes_them_all() {
    let mut s = house();
    let doors = of(&s, "door");
    run(&mut s, "parameter", json!({"name": "Maker", "kind": "text", "categories": ["door"]}));
    run(
        &mut s,
        "schedule",
        json!({"name": "By Type", "category": "door", "fields": ["Type", "Maker", "Count"], "sort": ["Type"], "grouped": true}),
    );
    let f = File::new("grouped.xlsx");
    run(&mut s, "schedule_export", json!({"path": f.path(), "schedules": "By Type"}));
    typed_over(&f, "By Type", &[("C2", t("Acme"))]);
    let out = run(&mut s, "schedule_import", json!({"path": f.path()}));
    assert_eq!(out["changed"][0]["elements"].as_array().unwrap().len(), 3, "{out}");
    assert!(doors.iter().all(|d| cell(&s, *d, "Maker") == json!("Acme")));
}

#[test]
fn a_text_file_is_written_as_asked_and_comes_back_by_its_guids() {
    let mut s = house();
    let doors = of(&s, "door");
    let f = File::new("text.csv");
    let export = |s: &mut Session, more: Value| {
        let mut p = json!({"path": f.path(), "schedules": "Doors"});
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        run(s, "schedule_export", p);
        std::fs::read_to_string(&f.0).unwrap()
    };
    let text = export(&mut s, json!({"guids": false, "separator": "semicolon", "quotes": "all", "totals": false, "title": true}));
    assert!(text.starts_with("\u{feff}\"Doors\"\r\n\"Mark\";\"Type\";\"Width (mm)\""), "{text}");
    assert!(s.execute("schedule_import", &json!({"path": f.path(), "schedule": "Doors"})).unwrap_err().contains("GUID"));
    let text = export(&mut s, json!({"separator": "tab"}));
    std::fs::write(&f.0, text.replace("D-2", "A, 2").replace("\t900\t", "\t950\t")).unwrap();
    assert!(s.execute("schedule_import", &json!({"path": f.path()})).unwrap_err().contains("`schedule`"));
    let out = run(&mut s, "schedule_import", json!({"path": f.path(), "schedule": "Doors"}));
    assert_eq!((&out["conflicts"], &out["refused"]), (&json!([]), &json!([])), "{out}");
    assert!(out["changed"][0]["at"].as_str().unwrap().starts_with("Doors!"), "{out}");
    assert_eq!((cell(&s, doors[1], "Mark"), cell(&s, doors[0], "Width")), (json!("A, 2"), json!(950.0)));
    for (key, v) in [("separator", "x"), ("quotes", "x"), ("values", "x"), ("title", "x")] {
        assert!(s.execute("schedule_export", &json!({"path": f.path(), "schedules": "Doors", key: v})).is_err(), "{key}");
    }
}

#[test]
fn a_file_of_every_category_comes_back_as_it_went() {
    let mut s = Session::new();
    s.script(crate::sample::SAMPLE).unwrap();
    let f = File::new("every.xlsx");
    for cat in super::categories() {
        run(&mut s, "schedule_export", json!({"path": f.path(), "schedules": cat}));
        let out = run(&mut s, "schedule_import", json!({"path": f.path()}));
        assert_eq!((&out["changed"], &out["refused"], &out["conflicts"]), (&json!([]), &json!([]), &json!([])), "{cat}");
        let sc = super::cells::find_schedule(&s.model, &json!(cat)).unwrap().1;
        let cells = table(&s.model, &sc).unwrap();
        assert_eq!(out["unchanged"], json!(cells.rows.len() * cells.columns.len()), "{cat}");
    }
}

#[test]
fn a_hostile_file_is_an_error_or_changes_nothing() {
    let mut s = house();
    let before = s.model.clone();
    let f = File::new("hostile.xlsx");
    let said = |rows: Vec<Vec<Said>>| rows.into_iter().enumerate().collect::<Vec<_>>();
    let memory = |rows: Vec<Vec<Said>>| Read { name: "_BIMCraft".into(), hidden: true, rows: said(rows) };
    let doors = |rows: Vec<Vec<Said>>| Read { name: "Doors".into(), hidden: false, rows: said(rows) };
    let mark = vec![t("BIMCraft schedules"), Said::Number(1.0)];
    let files = [
        vec![doors(vec![])],
        vec![doors(vec![vec![t("GUID 1")]]), memory(vec![])],
        vec![doors(vec![vec![t("GUID 1")]]), memory(vec![vec![t("BIMCraft schedules"), Said::Number(9.0)]])],
        vec![doors(vec![vec![t("GUID 7"), t("Mark")]]), memory(vec![mark.clone()])],
        vec![
            doors(vec![vec![t("GUID 1"), t("Mark"), t("Mark")], vec![t("x/y/z"), t("Q")], vec![t("100000"), Said::Error("#REF!".into())]]),
            memory(vec![
                mark,
                vec![t("schedule"), Said::Number(1.0), t("nonsense"), t("Doors"), t("door")],
                vec![t("column"), t("Mark"), t("Mark"), t("nonsense"), Said::Number(-1.0)],
                vec![t("elements"), t("x/y/z"), t("junk")],
                vec![t("row")],
            ]),
        ],
    ];
    for sheets in files {
        save(&f, &sheets);
        let _ = s.execute("schedule_import", &json!({"path": f.path()}));
        assert!(*s.model == *before);
    }
    std::fs::write(&f.0, b"PK nonsense").unwrap();
    assert!(s.execute("schedule_import", &json!({"path": f.path()})).is_err());
}

#[test]
fn a_pick_comes_back_from_a_spreadsheet_and_what_its_row_says_does_not() {
    let mut s = house();
    let rows = json!([{"key": "HW1", "values": {"Lock": "Mortise"}}, {"key": "HW2", "values": {"Lock": "Latch"}}]);
    run(&mut s, "key_table", json!({"name": "Hardware", "columns": [{"name": "Lock"}], "rows": rows}));
    run(&mut s, "parameter", json!({"name": "Hardware", "kind": "key", "table": "Hardware", "categories": ["door"]}));
    let door = of(&s, "door")[0];
    run(&mut s, "modify", json!({"id": door, "params": {"Hardware": "HW1"}}));
    run(&mut s, "schedule", json!({"name": "Doors", "fields": ["Mark", "Hardware", "Lock"]}));
    let f = File::new("picks.xlsx");
    run(&mut s, "schedule_export", json!({"path": f.path(), "schedules": "Doors"}));
    // A is the GUIDs' column; the heading is row 1.
    typed_over(&f, "Doors", &[("C2", Said::Text("HW2".into())), ("D3", Said::Text("Bolt".into())), ("C4", Said::Text("HW9".into()))]);
    let out = run(&mut s, "schedule_import", json!({"path": f.path()}));
    assert_eq!(cell(&s, door, "Lock"), json!("Latch"), "{out}");
    let why = |at: &str| {
        let r = out["refused"].as_array().unwrap().iter().find(|r| r["at"] == json!(format!("Doors!{at}")));
        r.unwrap_or_else(|| panic!("{at}: {out}"))["reason"].as_str().unwrap().to_string()
    };
    assert!(why("D3").contains("key table"), "{out}");
    assert!(why("C4").contains("HW1"), "it says the rows there are: {out}");
}

#[test]
fn a_photo_is_over_its_cell_and_comes_back_by_its_name() {
    let mut s = house();
    let photo = |n: &str| format!("{}/testdata/{n}", env!("CARGO_MANIFEST_DIR"));
    run(&mut s, "parameter", json!({"name": "Photo", "kind": "image", "categories": ["door"]}));
    run(&mut s, "picture", json!({"path": photo("corner.webp"), "name": "Oak"}));
    run(&mut s, "schedule", json!({"name": "Doors", "category": "door", "fields": ["Mark", "Photo"], "sort": ["Mark"]}));
    let doors: Vec<u64> = s
        .model
        .elements
        .iter()
        .filter(|(_, e)| e.category() == "door")
        .map(|(id, _)| serde_json::to_value(id).unwrap().as_u64().unwrap())
        .collect();
    for id in &doors[..2] {
        run(&mut s, "modify", json!({"id": id, "params": {"Photo": "Oak"}}));
    }
    let f = File::new("photos.xlsx");
    run(&mut s, "schedule_export", json!({"path": f.path(), "schedules": "Doors"}));
    let bytes = std::fs::read(&f.0).unwrap();
    let parts = crate::xlsx::unzip(&bytes);
    let sheet = &parts["xl/worksheets/sheet1.xml"];
    assert!(
        sheet.contains(r#"<row r="2" ht="96" customHeight="1">"#) && sheet.contains(r#"<drawing r:id="rId1"/></worksheet>"#),
        "{sheet}"
    );
    assert!(!sheet.contains(r#"<row r="4" ht="#), "a row with no photo is as high as its text");
    let drawing = &parts["xl/drawings/drawing1.xml"];
    assert_eq!(drawing.matches("<xdr:oneCellAnchor>").count(), 2, "{drawing}");
    assert!(drawing.contains(r#"name="Oak""#) && drawing.contains("<xdr:col>2</xdr:col>"));
    assert!(parts["xl/drawings/_rels/drawing1.xml.rels"].contains("../media/image1.jpg"), "one file for both");
    // Left as it is, nothing changes; another picture's name is another photo; one the project hasn't got is refused.
    let out = run(&mut s, "schedule_import", json!({"path": f.path(), "dry_run": true}));
    assert_eq!((&out["changed"], &out["refused"]), (&json!([]), &json!([])));
    run(&mut s, "picture", json!({"path": photo("corner-turned.jpg"), "name": "Teak"}));
    typed_over(&f, "Doors", &[("C2", t("Teak")), ("C3", t("Elm")), ("C4", t("Oak"))]);
    let out = run(&mut s, "schedule_import", json!({"path": f.path()}));
    assert_eq!(out["changed"].as_array().unwrap().len(), 2, "{out}");
    assert!(out["refused"][0]["reason"].as_str().unwrap().contains("no picture `Elm`"), "{out}");
    // The plain export has them too.
    run(&mut s, "schedule", json!({"name": "Doors", "path": f.path()}));
    let parts = crate::xlsx::unzip(&std::fs::read(&f.0).unwrap());
    assert_eq!(parts["xl/drawings/drawing1.xml"].matches("<xdr:oneCellAnchor>").count(), 3);
}
