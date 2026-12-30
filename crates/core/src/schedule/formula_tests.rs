//! A schedule's formulas, and its fields of what its elements belong to.

use serde_json::{Value, json};

use super::Kind;
use super::formula::{Val, With, check, eval, reads, renamed};
use super::reckon::FormulaUnits;
use crate::engine::Session;

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd}: {e}"))
}

fn kinds(name: &str) -> Kind {
    match name {
        "Mark" | "To Room: Name" | "Comments" => Kind::Text,
        "Width" => Kind::Length,
        "Area" => Kind::Area,
        "Fire Rated" => Kind::YesNo,
        _ => Kind::Number,
    }
}

fn worth(name: &str) -> Value {
    match name {
        "Mark" => json!("D-7"),
        "To Room: Name" => json!("Hall"),
        "Width" => json!(900.0),
        "Area" => json!(12.5),
        "Fire Rated" => json!(true),
        _ => Value::Null,
    }
}

/// What `formula` comes to in a field of `kind`, its bare numbers in millimetres, or without units as an older field's are.
fn comes(formula: &str, kind: Kind, measured: bool) -> Option<Val> {
    let units = measured.then(|| FormulaUnits::of(&Session::new().model));
    eval(formula, &With { units, kinds: &kinds, words: ["Yes", "No"] }, kind, &mut worth).ok()
}

fn text(formula: &str) -> Option<String> {
    match comes(formula, Kind::Text, true)? {
        Val::Text(s) => Some(s),
        Val::Number(_) => None,
    }
}

#[test]
fn numeric_formulas_come_to_what_a_familys_do() {
    let mut get = |n: &str| if n == "Width" { Ok(900.0) } else { Err(format!("no {n}")) };
    for f in [
        "Width / 2 + 3 * 4",
        "2 ^ 3 ^ 2",
        "-Width - -5",
        "if(Width > 800, Width - 100, 0)",
        "max(1, Width, 3) - min(4, 2)",
        "sqrt(16) + abs(-2) + round(2.5) + roundup(1.1) + rounddown(1.9)",
        "sin(30) + cos(60) + tan(45) + atan(1)",
        "1.5 m + 20 cm",
        "10 - 4 - 3",
        "Width >= 900",
        "and(Width > 1, Width < 2)",
        "not(1)",
    ] {
        let theirs = crate::family::eval(f, &mut get).unwrap();
        assert_eq!(comes(f, Kind::Number, false), Some(Val::Number(theirs)), "{f}");
    }
    assert_eq!(comes("1 / 0", Kind::Number, false), None);
    // A family's formulas read no text still.
    assert!(crate::family::eval("\"a\"", &mut get).is_err());
    assert!(crate::family::names("Width & Width").is_err());
}

#[test]
fn text_is_joined_compared_and_chosen() {
    let is = |f: &str, s: &str| assert_eq!(text(f).as_deref(), Some(s), "{f}");
    is(r#"Mark & " / " & [To Room: Name]"#, "D-7 / Hall");
    is(r#""say ""hi""" & 2.50"#, "say \"hi\"2.5");
    is(r#"if(Mark = "d-7", "yes", "no")"#, "yes");
    is(r#"if(Width > 800, "wide", "narrow") & upper("x")"#, "wideX");
    is(r#""10" > "9""#, "Yes");
    is(r#"left(Mark, 1) & mid(Mark, 3, 1) & right(Mark, 2)"#, "D7-7");
    is("hasvalue(Comments)", "No");
    is("Mark & Comments & (Comments = \"\")", "D-7Yes");
    is("Mark & Fire Rated", "D-7Yes");
    assert_eq!(comes(r#"number(right(Mark, 1)) + len(Mark)"#, Kind::Number, true), Some(Val::Number(10.0)));
    assert_eq!(comes(r#"contains([To Room: Name], "HAL")"#, Kind::YesNo, true), Some(Val::Number(1.0)));
}

#[test]
fn a_number_in_text_and_one_from_text_keep_the_formulas_units() {
    // Halves of a length and of an area, as many of the formula's units as they are.
    assert_eq!(text(r#"Width / 2 & " x " & Area / 2"#).as_deref(), Some("450 x 6.25"));
    // A number read from text is in the formula's unit.
    assert_eq!(comes(r#"Width + number("100")"#, Kind::Length, true), Some(Val::Number(1000.0)));
    assert_eq!(comes(r#"if(Mark = "D-7", Width, 2 * Width)"#, Kind::Length, true), Some(Val::Number(900.0)));
    assert_eq!(comes(r#"if(Mark = "x", Comments, "none")"#, Kind::Text, true), Some(Val::Text("none".into())));
}

#[test]
fn a_formula_that_mixes_what_doesnt_go_together_says_so() {
    let units = Some(FormulaUnits::of(&Session::new().model));
    let ok = |f: &str, kind: Kind| check(f, units, kind, &kinds).unwrap_or_else(|e| panic!("{f}: {e}"));
    ok("Width + 1", Kind::Length);
    ok("Width > 1", Kind::YesNo);
    ok("Mark & Width", Kind::Text);
    ok("Width", Kind::Text);
    ok("100 * Width / total(Width)", Kind::Number);
    for bad in [
        "Mark + 1",
        "Mark > 1",
        "if(Mark, 1, 2)",
        "if(1, Mark, 2)",
        "left(Mark)",
        "nosuch(1)",
        "\"open",
        "[open",
        "Mark &",
        "len(Width + Area)",
        "Mark & (Width + Area)",
        "total(Mark)",
        "total(Width + 1)",
    ] {
        assert!(check(bad, units, Kind::Text, &kinds).is_err(), "{bad}");
    }
    assert!(check("Mark & 1", units, Kind::Number, &kinds).unwrap_err().contains("comes to text"));
    assert!(check("Area", units, Kind::Length, &kinds).is_err());
}

#[test]
fn a_field_renamed_in_a_formula_leaves_its_text_and_knows_an_inch_mark() {
    assert_eq!(renamed(r#""Width " & Width"#, "Width", "Breadth"), r#""Width " & Breadth"#);
    assert_eq!(renamed(r#"Width + 5" + Width"#, "Width", "Breadth"), r#"Breadth + 5" + Breadth"#);
    assert_eq!(renamed("[Host: Rating] & Rating", "Rating", "Fire"), "[Host: Rating] & Fire");
    assert!(!reads(r#""Width""#, "Width") && reads("2 * Width", "Width"));
}

/// Two rooms, Hall on the left and Bath on the right of a wall with a door in it.
fn flat() -> Session {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 4000], [0, 4000], [0, 0]]}));
    run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 4000]]}));
    run(&mut s, "room", json!({"point": [2000, 2000], "name": "Hall", "number": "1"}));
    run(&mut s, "room", json!({"point": [6000, 2000], "name": "Bath", "number": "2"}));
    run(&mut s, "door", json!({"at": [4000, 2000], "mark": "D-1"}));
    s
}

fn row(s: &mut Session, fields: Value) -> Value {
    run(s, "schedule", json!({"name": "D", "category": "door", "fields": fields}))["rows"][0].clone()
}

#[test]
fn a_door_says_the_rooms_it_goes_between_and_follows_them() {
    let mut s = flat();
    let fields =
        json!(["Mark", "From Room: Name", "To Room: Name", "To Room: Area", "Host: Type", "Level: Elevation", "Project: Client Name"]);
    let r = row(&mut s, fields.clone());
    // The wall runs up, so its left is the Hall.
    assert_eq!((&r[1], &r[2]), (&json!("Bath"), &json!("Hall")), "{r}");
    assert!(r[3].as_f64().unwrap() > 10.0, "{r}");
    assert!(r[4].is_string() && r[5] == json!(0.0) && r[6].is_null(), "{r}");
    let door = s.model.elements.iter().find(|(_, e)| e.category() == "door").map(|(id, _)| *id).unwrap();
    run(&mut s, "modify", json!({"id": door, "swap_rooms": true}));
    let r = row(&mut s, fields.clone());
    assert_eq!((&r[1], &r[2]), (&json!("Hall"), &json!("Bath")));
    run(&mut s, "modify", json!({"id": door, "swap_rooms": false, "flip_facing": true}));
    run(&mut s, "project_info", json!({"client": "Anna"}));
    let r = row(&mut s, fields);
    assert_eq!((&r[1], &r[2], &r[6]), (&json!("Hall"), &json!("Bath"), &json!("Anna")));
}

#[test]
fn kept_rows_follow_the_rooms_and_the_project_as_a_full_table_does() {
    let mut s = flat();
    row(&mut s, json!(["Mark", "From Room: Name", "To Room: Number", "Host: Type", "Project: Client Name", "Level: Name"]));
    let sc =
        s.model.elements.values().find_map(|e| if let crate::model::Element::Schedule(sc) = e { Some(sc.clone()) } else { None }).unwrap();
    let of = |s: &Session, cat: &str| s.model.elements.iter().find(|(_, e)| e.category() == cat).map(|(id, _)| *id).unwrap();
    let (room, door, level) = (of(&s, "room"), of(&s, "door"), of(&s, "level"));
    for (cmd, p) in [
        ("modify", json!({"id": room, "name": "Salon", "number": "9"})),
        ("modify", json!({"id": door, "flip_facing": true})),
        ("project_info", json!({"client": "Bea"})),
        ("rename", json!({"id": level, "rename": "Ground"})),
        ("delete", json!({"ids": [room]})),
    ] {
        super::table_kept(&s.model, None, &sc).unwrap();
        run(&mut s, cmd, p.clone());
        let (kept, full) = (super::table_kept(&s.model, None, &sc).unwrap(), super::table(&s.model, &sc).unwrap());
        assert_eq!(kept.rows, full.rows, "after {cmd} {p}");
    }
}

#[test]
fn fields_are_combined_sorted_and_filtered_by() {
    let mut s = flat();
    run(&mut s, "door", json!({"at": [2000, 0], "mark": "D-2"}));
    let r = run(
        &mut s,
        "schedule",
        json!({"name": "D", "category": "door",
               "fields": [{"name": "Tag", "formula": "Mark & \" (\" & [To Room: Name] & \")\"", "kind": "text"}, "Mark"],
               "sort": [{"field": "Tag", "descending": true}],
               "filters": [{"field": "Tag", "op": "contains", "value": "hall"}]}),
    );
    let tags: Vec<&str> = r["rows"].as_array().unwrap().iter().filter_map(|r| r[0].as_str()).collect();
    assert!(tags.contains(&"D-1 (Hall)"), "{r}");
    let e = s.execute("schedule", &json!({"name": "D", "fields": [{"name": "Tag", "formula": "Mark & 1"}]})).unwrap_err().to_string();
    assert!(e.contains("comes to text"), "{e}");
}

#[test]
fn a_parameter_renamed_is_renamed_in_what_it_is_read_from_and_not_in_quotes() {
    let mut s = flat();
    run(&mut s, "parameter", json!({"name": "Rating", "kind": "text", "categories": ["wall"]}));
    row(&mut s, json!(["Mark", "Host: Rating", {"name": "Says", "formula": "\"Rating \" & [Host: Rating]", "kind": "text"}]));
    run(&mut s, "parameter", json!({"name": "Rating", "rename": "Fire Rating"}));
    let sc =
        s.model.elements.values().find_map(|e| if let crate::model::Element::Schedule(sc) = e { Some(sc.clone()) } else { None }).unwrap();
    assert_eq!(sc.fields[1].name, "Host: Fire Rating");
    assert_eq!(sc.fields[2].formula.as_deref(), Some("\"Rating \" & [Host: Fire Rating]"));
    // One deleted takes the columns that read it along; a formula of it is named in the refusal.
    assert!(s.execute("parameter", &json!({"name": "Fire Rating", "delete": true})).unwrap_err().to_string().contains("Fire Rating"));
    row(&mut s, json!(["Mark", "Host: Fire Rating"]));
    run(&mut s, "parameter", json!({"name": "Fire Rating", "delete": true}));
    let r = run(&mut s, "schedule", json!({"name": "D"}));
    assert_eq!(r["columns"].as_array().unwrap().len(), 1, "{r}");
}

#[test]
fn comments_called_something_else_are_still_what_several_categories_read() {
    let mut s = flat();
    let wall = s.model.elements.iter().find(|(_, e)| matches!(e, crate::model::Element::Wall(_))).map(|(id, _)| *id).unwrap();
    run(&mut s, "modify", json!({"id": wall, "params": {"Comments": "Check"}}));
    run(&mut s, "schedule", json!({"name": "All", "category": "multicategory", "fields": ["Category", "Comments"]}));
    run(&mut s, "schedule", json!({"name": "Things", "category": "component", "fields": ["Family", "Host: Comments"]}));
    row(&mut s, json!(["Mark", "Host: Comments"]));
    run(&mut s, "parameter", json!({"name": "Comments", "rename": "Notes"}));
    let mut second = |name: &str| run(&mut s, "schedule", json!({"name": name}))["columns"][1].clone();
    assert_eq!([second("All"), second("Things"), second("D")], [json!("Comments"), json!("Host: Comments"), json!("Host: Notes")]);
}

#[test]
fn a_formula_of_a_picture_says_that_it_is_one() {
    let kinds = |_: &str| Kind::Image;
    for f in ["Photo * 2", "2 + Photo", "-Photo", "Photo ^ 2", "Photo & \"x\""] {
        let e = check(f, None, Kind::Number, &kinds).unwrap_err();
        assert!(e.contains("is a picture"), "{f}: {e}");
    }
}

/// Four walls of two types, 1 to 4 m long, grouped by type.
fn walls(fields: Value, more: Value) -> Value {
    let mut s = Session::new();
    for (i, ty) in ["Exterior - 300mm", "Interior - 100mm", "Interior - 100mm", "Interior - 100mm"].iter().enumerate() {
        run(&mut s, "wall", json!({"points": [[0, i * 5000], [(i + 1) * 1000, i * 5000]], "type": ty}));
    }
    let mut q = json!({"name": "W", "category": "wall", "fields": fields, "sort": ["Type"], "grouped": true});
    for (k, v) in more.as_object().unwrap() {
        q[k] = v.clone();
    }
    run(&mut s, "schedule", q)
}

#[test]
fn a_formula_of_the_row_reads_a_groups_sums_and_the_columns_totals() {
    let r = walls(
        json!(["Type", "Count", {"name": "Length", "total": true},
               {"name": "Each", "formula": "Length / Count", "kind": "length", "of_row": true},
               {"name": "Share", "formula": "100 * Length / total(Length)", "of_row": true, "total": true}]),
        json!({}),
    );
    assert_eq!(r["rows"][0], json!(["Exterior - 300mm", 1.0, 1000.0, 1000.0, 10.0]), "{r}");
    assert_eq!(r["rows"][1], json!(["Interior - 100mm", 3.0, 9000.0, 3000.0, 90.0]), "{r}");
    assert_eq!(r["totals"][4], json!(100.0), "{r}");
    // One row for each wall, and its part of its type.
    let r = walls(
        json!(["Type", "Length", {"name": "Of type", "formula": "round(100 * Length / subtotal(Length))", "of_row": true}]),
        json!({"grouped": false, "sort": ["Type", "Length"]}),
    );
    let part: Vec<f64> = r["rows"].as_array().unwrap().iter().map(|r| r[2].as_f64().unwrap()).collect();
    assert_eq!(part, [100.0, 22.0, 33.0, 44.0], "{r}");
}

#[test]
fn the_least_and_the_greatest_are_said_over_each_group_and_under_the_rows() {
    let r = walls(json!(["Type", {"name": "Length", "least": true, "greatest": true}]), json!({}));
    assert_eq!((&r["rows"][0][1], &r["rows"][1][1]), (&json!(1000.0), &json!("2000 – 4000")), "{r}");
    assert_eq!(r["totals"][1], json!("1000 – 4000"), "{r}");
    let r = walls(json!(["Type", {"name": "Length", "greatest": true}]), json!({}));
    assert_eq!((&r["rows"][1][1], &r["totals"][1]), (&json!(4000.0), &json!(4000.0)), "{r}");
}

#[test]
fn what_is_worked_out_of_the_row_is_not_sorted_filtered_or_read_before() {
    let mut s = flat();
    let mut refused = |p: Value| {
        let mut q = json!({"name": "D", "category": "door"});
        for (k, v) in p.as_object().unwrap() {
            q[k] = v.clone();
        }
        s.execute("schedule", &q).unwrap_err().to_string()
    };
    let late = json!({"name": "Twice", "formula": "Width * 2", "of_row": true});
    assert!(refused(json!({"fields": ["Width", late], "sort": ["Twice"]})).contains("once the rows stand"));
    assert!(refused(json!({"fields": ["Width", late, {"name": "More", "formula": "Twice + 1"}]})).contains("once the rows stand"));
    assert!(refused(json!({"fields": ["Mark", late]})).contains("add `Width`"));
    assert!(refused(json!({"fields": ["Width", {"name": "Part", "formula": "Width / total(Width)"}]})).contains("of_row"));
    assert!(refused(json!({"fields": [{"name": "Width", "of_row": true}]})).contains("only a calculated field"));
    assert!(refused(json!({"fields": [{"name": "Width", "total": true, "least": true}]})).contains("either total or middle"));
}

#[test]
fn a_column_in_a_unit_of_its_own_is_shown_typed_and_totalled_in_it() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [2500, 0]]}));
    run(&mut s, "wall", json!({"points": [[0, 5000], [1500, 5000]]}));
    let fields = json!([{"name": "Length", "total": true, "format": {"unit": "m", "show_units": false}},
                        {"name": "Comments", "empty": "–"}, {"name": "Zero", "formula": "0", "zero": "-"}]);
    run(&mut s, "schedule", json!({"name": "W", "category": "wall", "fields": fields, "sort": [{"field": "Length"}]}));
    let id = s.model.elements.iter().find(|(_, e)| e.category() == "schedule").map(|(id, _)| *id).unwrap();
    let Some(crate::model::Element::Schedule(sc)) = s.model.elements.get(id) else { panic!() };
    let t = super::table(&s.model, sc).unwrap();
    let show =
        super::Show { units: s.model.units, display: &s.model.display, decimals: None, show_units: false, signs: None, rounding: None };
    let c = &t.columns[0];
    let said = |v: &Value| super::shown_formatted(show.clone(), c.kind, c.format.as_ref(), v);
    assert_eq!(
        (said(&t.rows[0][0]), said(&t.rows[1][0]), said(&t.totals.as_ref().unwrap()[0])),
        ("1.50".into(), "2.50".into(), "4.00".into())
    );
    assert_eq!(super::heading_shown(s.model.units, &s.model.display, super::UnitShow::Heading, Default::default(), c), "Length (m)");
    assert_eq!((super::stand_in(&t.columns[1], &t.rows[0][1]), super::stand_in(&t.columns[2], &t.rows[0][2])), (Some("–"), Some("-")));
    let bad = json!([{"name": "Length", "format": {"unit": "m2"}}]);
    assert!(s.execute("schedule", &json!({"name": "W", "fields": bad})).is_err(), "a length in square metres");
}
