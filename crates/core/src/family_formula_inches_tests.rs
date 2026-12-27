//! Feet and inches in a family's formulas: read as drawings write them, and a bare length given the unit it was typed in.

use serde_json::json;

use crate::engine::Session;
use crate::family::{Kind, eval, names, renamed_in_formula, say_lengths};

fn worth(f: &str) -> f64 {
    eval(f, &mut |n| match n {
        "Width" => Ok(914.4),
        "Count" => Ok(4.0),
        _ => Err(format!("no {n}")),
    })
    .unwrap_or_else(|e| panic!("{f}: {e}"))
}

#[test]
fn a_formula_reads_feet_and_inches() {
    let inch = 25.4;
    for (f, inches) in [
        ("3\"", 3.0),
        ("3 1/2\"", 3.5),
        ("3-1/2\"", 3.5),
        ("1/2\"", 0.5),
        ("3.5\"", 3.5),
        ("3 in", 3.0),
        ("3 1/2 in", 3.5),
        ("2'", 24.0),
        ("2.5'", 30.0),
        ("2 ft", 24.0),
        ("2'6\"", 30.0),
        ("2' 6\"", 30.0),
        ("2'-6\"", 30.0),
        ("2'-6 1/2\"", 30.5),
        ("2' 6-1/2\"", 30.5),
        ("2'-0 1/2\"", 24.5),
        ("2'-1/2\"", 24.5),
        ("2 ft 6 in", 30.0),
        ("1/2'", 6.0),
        ("1 1/2'", 18.0),
        // After feet, inches may leave their mark out.
        ("2'-6", 30.0),
        ("2'6 1/2 + 1\"", 31.5),
        ("3'-2 ft", 12.0),
        ("3'-25.4 mm", 35.0),
        ("3'-1\"*2", 74.0),
        ("Count * 1 1/2 * 1\"", 6.0),
        // As a word processor or a phone types the marks.
        ("2′-6″", 30.0),
        ("2’-6 1/2”", 30.5),
        // Two foot marks are an inch's.
        ("6''", 6.0),
        ("1e1\"", 10.0),
        ("Width - 3 1/2\"", 32.5),
        ("Width - 2'-6\"", 6.0),
        ("(Width - 2 * 3/4\") / 2", 17.25),
        ("Width/2\"*1\"", 18.0),
        // A dash with a space before it takes away; one against what it follows joins.
        ("3' - 6\"", 30.0),
        ("3' -6\"", 30.0),
        ("-2'-6\"", -30.0),
        ("-(2'-6\")", -30.0),
        ("Count * 1 1/2\"", 6.0),
        ("if(Width > 2'-6\", 1 1/2\", 3/4\")", 1.5),
        ("max(1\", 2 in, 1/2\")", 2.0),
        ("round(Width / 1\") * 1\"", 36.0),
    ] {
        assert!((worth(f) - inches * inch).abs() < 1e-9, "{f}: {} in", worth(f) / inch);
    }
    assert_eq!(worth("if(Width = 3', 1, 0)"), 1.0);
    assert!((worth("2 ft²") - 2.0 * 304.8 * 304.8).abs() < 1e-6 && (worth("2 in³") - 2.0 * 25.4f64.powi(3)).abs() < 1e-6);
}

#[test]
fn what_is_no_length_is_refused_where_it_goes_wrong() {
    for f in ["3\" 6'", "3 1/2 3", "3 1/0\"", "1/2/\"", "\"", "'", "3'''", "1 2 3\"", "3 1/2 Width", "2 inches", "1.2.3\""] {
        let e = eval(f, &mut |_| Ok(1.0)).expect_err(f);
        assert!(e.contains("character"), "{f}: {e}");
    }
    let e = names("2 inches").expect_err("no such unit");
    assert!(e.contains("in, ft"), "{e}");
    // `2-1/2"` after a sign that works on the 2 could be meant either way.
    for f in ["Width/2-1/2\"", "Width * 2-1/2\"", "Width^2-1/2'"] {
        let e = eval(f, &mut |_| Ok(1.0)).expect_err(f);
        assert!(e.contains("2 1/2\"") && e.contains("2 - 1/2\""), "{f}: {e}");
    }
    // A hostile one ends, soon.
    let long = "1 ".repeat(20_000) + "\"";
    assert!(names(&long).is_err());
    assert!(eval(&("9".repeat(100_000) + "'"), &mut |_| Ok(1.0)).is_err(), "past any number");
}

#[test]
fn renaming_a_parameter_leaves_the_marks_alone() {
    assert_eq!(renamed_in_formula("Width - 3'-6 1/2\" + in", "in", "Inset"), "Width - 3'-6 1/2\" + Inset");
    assert_eq!(renamed_in_formula("2 ft 6 in - ft", "ft", "Foot"), "2 ft 6 in - Foot");
}

#[test]
fn a_bare_length_is_given_its_unit() {
    let dim = |n: &str| match n {
        "Width" | "Height" => Some(Kind::Length),
        "Count" | "Ratio" => Some(Kind::Number),
        "Turn" => Some(Kind::Angle),
        "Face" => Some(Kind::Area),
        "Show" => Some(Kind::YesNo),
        _ => None,
    };
    let say = |f: &str, want: Kind| say_lengths(f, want, &dim, "'");
    for (typed, said) in [
        ("Width - 3", "Width - 3'"),
        ("3 + Width", "3' + Width"),
        ("Width / 2", "Width / 2"),
        ("Width / 2 - 1.5", "Width / 2 - 1.5'"),
        ("(Width - 3) / 2", "(Width - 3') / 2"),
        ("2 * (Width - 1)", "2 * (Width - 1')"),
        ("4", "4'"),
        ("-4", "-4'"),
        ("0", "0"),
        ("if(Show, 3, 4)", "if(Show, 3', 4')"),
        ("if(Width > 3, 1\", Height)", "if(Width > 3', 1\", Height)"),
        ("if(Count > 3, Width, 2)", "if(Count > 3, Width, 2')"),
        ("max(Width, 3)", "max(Width, 3')"),
        ("Width * if(Count = 2, 1, 3)", "Width * if(Count = 2, 1, 3)"),
        ("Count * 3", "Count * 3'"),
        ("Width - 3 mm", "Width - 3 mm"),
        ("Width - 3 1/2\"", "Width - 3 1/2\""),
        ("Width * sin(30)", "Width * sin(30)"),
        ("if(Turn = 90, 1, 2)", "if(Turn = 90, 1', 2')"),
        ("sqrt(Width ^ 2 + 9)", "sqrt(Width ^ 2 + 9)"),
        ("Face / Width - 1", "Face / Width - 1'"),
        ("round(Width) + 1", "round(Width) + 1'"),
        ("Width - 3/4", "Width - 3/4'"),
        ("Width - 3 1/2", "Width - 3 1/2'"),
        ("6-1/2", "6'-1/2'"),
        ("6-2*Count", "6'-2'*Count"),
        ("Count * 3 + 4", "Count * 3' + 4'"),
        ("3 / 4 / Count", "3' / 4 / Count"),
        ("-3/4", "-3/4'"),
        ("2 * 3/4", "2 * 3/4'"),
        ("(Width * 2 - 1) * 3", "(Width * 2 - 1') * 3"),
        ("round(Width / 16) * 16", "round(Width / 16') * 16'"),
        ("round(Width / 2)", "round(Width / 2)"),
        ("Face / 600", "Face / 600'"),
        ("sqrt(Width ^ 2 + 3 ^ 2)", "sqrt(Width ^ 2 + 3' ^ 2)"),
        // A mark that would join what it stands against is held off it.
        ("Width/2-1/2", "Width/2 - 1/2'"),
        ("Width*2-1/2", "Width*2 - 1/2'"),
        ("(Width-1)/2-1/4", "(Width-1')/2 - 1/4'"),
        ("Height-Width/4-1/8", "Height-Width/4 - 1/8'"),
        ("Width/4*3-1/2", "Width/4*3 - 1/2'"),
        // What doesn't read, or names what isn't there, is left for the refusal to say.
        ("Width - ", "Width - "),
        ("Nothing - 3", "Nothing - 3'"),
    ] {
        assert_eq!(say(typed, Kind::Length), said, "{typed}");
        // Said in mm it is worth what it was, since a bare length is in mm.
        let mut get = |_: &str| Ok(7.0);
        let mm = say_lengths(typed, Kind::Length, &dim, " mm");
        assert_eq!(eval(&mm, &mut get).ok(), eval(typed, &mut get).ok(), "{mm}");
        // Typed tight or with spaces round every sign, it is worth the same in any unit.
        let spaced = ["-", "/", "*", "+"].iter().fold(typed.to_string(), |f, op| f.replace(op, &format!(" {op} ")));
        for unit in ["'", "\"", " mm"] {
            let [tight, spaced] = [typed, &spaced].map(|f| eval(&say_lengths(f, Kind::Length, &dim, unit), &mut get).ok());
            if !typed.contains('"') && !typed.contains(" 1/2") {
                let near = matches!((tight, spaced), (Some(a), Some(b)) if (a - b).abs() < 1e-9 * a.abs().max(1.0)) || tight == spaced;
                assert!(near, "{typed} in {unit}: {tight:?}, {spaced:?}");
            }
        }
    }
    assert_eq!(say("Width * 3 + 100", Kind::Area), "Width * 3' + 100");
    for (typed, said) in [
        // Wanted a number, a length divided by a bare one is divided by a length: how many go in.
        ("Width / 16", "Width / 16'"),
        ("rounddown(Width / 16) + 1", "rounddown(Width / 16') + 1"),
        ("rounddown((Width - 3)/16) + 1", "rounddown((Width - 3')/16') + 1"),
        ("Width / 3 + 1", "Width / 3' + 1"),
        ("Width/3/4", "Width/3 / 4'"),
        ("Count + Width / 3", "Count + Width / 3'"),
        ("if(Width / 2 > 3, 1, 2)", "if(Width / 2 > 3', 1, 2)"),
        ("Count + 1", "Count + 1"),
        ("Count * 3 > 12", "Count * 3 > 12"),
        ("if(Width < 3, 1, 2)", "if(Width < 3', 1, 2)"),
        ("3", "3"),
    ] {
        assert_eq!(say(typed, Kind::Number), said, "{typed}");
    }
    // Said, it reads as it is said and is said once.
    assert_eq!(say_lengths("Width - 50", Kind::Length, &dim, " mm"), "Width - 50 mm");
    assert_eq!(say_lengths("Width - 50 mm", Kind::Length, &dim, "'"), "Width - 50 mm");
    // One that would grow past what a formula may be stays as typed.
    let long = format!("Width{}", " + 1".repeat(250));
    assert_eq!(say_lengths(&long, Kind::Length, &dim, " mm"), long);
}

#[test]
fn a_family_worked_out_in_inches_is_saved_and_opened() {
    let mut s = Session::default();
    s.execute(
        "family",
        &json!({"name": "Shelf", "category": "generic",
                "parameters": [{"name": "Width", "value": 914.4}, {"name": "Inside", "formula": "Width - 2 * 3/4\""}],
                "types": {"36": {}},
                "forms": [{"profile": [["-Inside / 2", 0], ["Inside / 2", 0], ["Inside / 2", "11 1/4\""], ["-Inside / 2", "11 1/4\""]], "from": 0, "to": "3/4\""}]}),
    )
    .expect("the family");
    let read = |m: &crate::model::Model| {
        let f = &m.families["Shelf"];
        let v = f.values("36", &Default::default()).expect("its values");
        let p = f.pieces(&v).expect("its pieces");
        let xs: Vec<f64> = p[0].outline.iter().map(|q| q.0).collect();
        (xs.iter().copied().fold(f64::MIN, f64::max) - xs.iter().copied().fold(f64::MAX, f64::min), p[0].top)
    };
    let (w, t) = read(&s.model);
    assert!((w - 34.5 * 25.4).abs() < 1e-6 && (t - 0.75 * 25.4).abs() < 1e-6, "{w} {t}");
    let text = serde_json::to_string(&s.model).expect("saved");
    let (again, _) = crate::model::Model::read(&text).expect("opened");
    assert_eq!(read(&again), (w, t));
}
