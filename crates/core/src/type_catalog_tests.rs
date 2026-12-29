//! `type_catalog`: types from a manufacturer's `.txt`, with made-up products; and a family's words going out to IFC.

use std::path::Path;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::Kind;

const PLATES: &str = ";Gangs##OTHER##;Colour##OTHER##;Horizontal##OTHER##;Finish material##OTHER##;Width##LENGTH##MILLIMETERS;\
Depth##LENGTH##CENTIMETERS;Voltage##ELECTRICAL_POTENTIAL##VOLTS;Article##OTHER##\r\n\
single - white;1;White;0;Acme rgb 250 249 248 White;80;1,15;230;900-10000\r\n\
double - white;2;White;1;Acme rgb 250 249 248 White;150,5;1.15;230;900-20000\r\n\
double - steel;2;Steel \u{a9};1;Brushed steel;150,5;1.15;230;-\r\n";

/// `text` in a file `name` of `dir`, as Windows writes it: Windows-1252.
fn file(dir: &Path, name: &str, text: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, encoding_rs::WINDOWS_1252.encode(text).0).unwrap();
    path.to_string_lossy().into_owned()
}

#[test]
fn a_catalog_makes_a_family_with_its_columns_as_parameters_and_its_rows_as_types() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "Acme Plate.txt", PLATES);
    let mut s = Session::new();
    let dry = s.execute("type_catalog", &json!({"path": path, "dry_run": true})).unwrap();
    assert_eq!(dry["types_added"], 3);
    assert!(!s.model.families.contains_key("Acme Plate"), "a dry run loads nothing");

    let r = s.execute("type_catalog", &json!({"path": path, "category": "outlet"})).unwrap();
    assert_eq!((&r["family"], &r["created"], &r["types_added"]), (&json!("Acme Plate"), &json!(true), &json!(3)));
    assert_eq!(r["left_out"], json!([]));
    assert_eq!(
        r["guessed_kinds"],
        json!({"Gangs": "integer", "Colour": "text", "Horizontal": "yesno", "Finish material": "material", "Article": "text"})
    );
    let f = &s.model.families["Acme Plate"];
    assert_eq!(f.category, crate::family::Category::Outlet);
    let double = &f.types["double - steel"];
    assert_eq!((&double["Width"], &double["Depth"], &double["Voltage"]), (&json!(150.5), &json!(11.5), &json!(230.0)));
    assert_eq!((&double["Horizontal"], &double["Colour"]), (&json!(true), &json!("Steel \u{a9}")), "Windows-1252 is read");
    assert_eq!(r["materials_added"], json!(["Acme rgb 250 249 248 White"]));
    assert_eq!(s.model.materials["Acme rgb 250 249 248 White"].color, [250, 249, 248]);
    assert_eq!(r["materials_plain"], json!(["Brushed steel"]), "made too, for the user to colour");
    assert!(s.model.materials.contains_key("Brushed steel"));

    // Its shape is code that reads the catalog's columns, whatever they're named.
    let r = s.execute("model_by_code", &json!({"family": "Acme Plate", "code": "box(p.Width, p.Depth, 80)"})).unwrap();
    assert_eq!(r["types"].as_array().unwrap().len(), 3);
    s.execute("undo", &json!({})).unwrap();
    s.execute("undo", &json!({})).unwrap();
    assert!(!s.model.families.contains_key("Acme Plate"), "one undo step");
}

#[test]
fn a_family_the_project_has_keeps_its_kinds_and_takes_the_rows_values() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "plates.txt", PLATES);
    let mut s = Session::new();
    let own = json!({"name": "Plate", "parameters": [{"name": "Gangs", "kind": "text", "value": ""}, {"name": "Width", "value": 1},
        {"name": "Depth", "formula": "Width / 2"}, {"name": "Colour", "kind": "text", "instance": true, "value": ""},
        {"name": "Note", "kind": "text", "value": ""}], "types": {"single - white": {"Note": "kept", "Width": 10}}});
    s.execute("family", &own).unwrap();
    let r = s.execute("type_catalog", &json!({"path": path, "family": "Plate", "types": ["single - white", "double - white"]})).unwrap();
    assert_eq!((&r["types_added"], &r["types_changed"], &r["created"]), (&json!(1), &json!(1), &json!(false)));
    let f = &s.model.families["Plate"];
    assert_eq!(f.types.len(), 2, "only the types asked for");
    let single = &f.types["single - white"];
    assert_eq!((&single["Gangs"], &single["Width"], &single["Note"]), (&json!("1"), &json!(80.0), &json!("kept")));
    let left = r["left_out"].to_string();
    assert!(left.contains("`Depth`: the family works") && left.contains("`Colour`: it's an instance"), "{left}");
    // `kinds` settles what the values would have been taken for.
    let r = s.execute("type_catalog", &json!({"path": path, "family": "New", "kinds": {"Gangs": "text"}})).unwrap();
    assert!(r["guessed_kinds"].get("Gangs").is_none());
    assert_eq!(s.model.families["New"].parameters[0].kind, Kind::Text);
    assert_eq!(s.model.families["New"].category, crate::family::Category::Generic, "as its doc says");
    for (p, says) in [
        (json!({"path": path, "family": "Plate", "category": "outlet"}), "`category`"),
        (json!({"path": path, "types": ["triple"]}), "triple"),
        (json!({"path": path, "kinds": {"Girth": "length"}}), "Girth"),
        (json!({"path": path, "kinds": {"Gangs": "familytype"}}), "family type"),
        (json!({"path": path, "famly": "Plate"}), "famly"),
    ] {
        let e = s.execute("type_catalog", &p).unwrap_err();
        assert!(e.contains(says), "{e}");
    }
}

#[test]
fn a_column_whose_name_a_formula_cant_say_is_renamed_and_the_reply_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let text = ";Two-way switch##OTHER##;Max. depth##OTHER##;2nd##OTHER##;Two way switch##OTHER##\nA;1;5;1;0\n";
    let path = file(dir.path(), "switch.txt", text);
    let mut s = Session::new();
    let r = s.execute("type_catalog", &json!({"path": path, "kinds": {"Max. depth": "length"}})).unwrap();
    assert_eq!(r["renamed"], json!({"Two-way switch": "Two way switch", "Max. depth": "Max depth"}));
    let ty = &s.model.families["switch"].types["A"];
    assert_eq!((ty.len(), &ty["Two way switch"], &ty["Max depth"]), (2, &json!(true), &json!(5.0)));
    let left = r["left_out"].to_string();
    assert!(left.contains("column 4") && left.contains("`Two way switch`: there is one of that name"), "{left}");
    // Loaded again, the columns find the parameters they made.
    let r = s.execute("type_catalog", &json!({"path": path})).unwrap();
    assert_eq!((&r["parameters_added"], &r["types_changed"]), (&json!([]), &json!(0)));
}

#[test]
fn what_a_catalog_holds_that_cant_be_read_is_left_out_and_said() {
    let dir = tempfile::tempdir().unwrap();
    let text = ",Width##LENGTH##MILLIMETERS,Run##LENGTH##CUBITS,Width##OTHER##,Code##OTHER##\n\
        A,\"1,5\",3,x,10001\nA,\"1,5\",3,x,10001\nA,2,3,x,10001\nB,wide,3,x,007\nC,\"1.234,5\",3,x,\n,4,3,x,1\n";
    let path = file(dir.path(), "odd.txt", text);
    let mut s = Session::new();
    let r = s.execute("type_catalog", &json!({"path": path})).unwrap();
    let left = r["left_out"].to_string();
    for says in ["CUBITS", "one of that name", "the same values", "other values", "`wide` is not a number", "1.234,5", "row 7"] {
        assert!(left.contains(says), "{says}: {left}");
    }
    let f = &s.model.families["odd"];
    assert_eq!((f.types.len(), &f.types["A"]["Width"]), (3, &json!(1.5)));
    assert_eq!(f.types["B"]["Code"], "007", "a code stays as written");
    let not = file(dir.path(), "readme.txt", "Thank you for choosing Acme.\nEnjoy.\n");
    assert!(s.execute("type_catalog", &json!({"path": not})).unwrap_err().contains("not a type catalog"));
    let many: String = (0..1001).map(|k| format!("T{k};1\n")).collect();
    let many = file(dir.path(), "many.txt", &format!(";N##OTHER##\n{many}"));
    assert!(s.execute("type_catalog", &json!({"path": many})).unwrap_err().contains("1000 types"));
}

#[test]
fn a_placed_familys_words_go_out_to_ifc_on_its_type_and_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "Acme Plate.txt", PLATES);
    for category in ["generic", "outlet"] {
        let mut s = Session::new();
        s.execute("type_catalog", &json!({"path": path, "category": category})).unwrap();
        s.execute("model_by_code", &json!({"family": "Acme Plate", "code": "box(p.Width, p.Depth, 80)"})).unwrap();
        for x in [0, 500] {
            s.execute("component", &json!({"family": "Acme Plate", "type": "double - white", "at": [x, 0]})).unwrap();
        }
        let out = dir.path().join("out.ifc");
        s.execute("save", &json!({"path": out})).unwrap();
        let ifc = std::fs::read_to_string(&out).unwrap();
        let article: Vec<&str> = ifc.lines().filter(|l| l.contains("'Article',$,IFCTEXT('900-20000')")).collect();
        assert_eq!(article.len(), 1, "once, on the type both share: {category}");
        let property = article[0].split('=').next().unwrap();
        let set = ifc.lines().find(|l| l.contains("IFCPROPERTYSET(") && l.contains(property)).expect("a set holds it");
        assert!(set.contains("BIMCraft_FamilyParameters"), "{set}");
        let holder = set.split('=').next().unwrap();
        let ty = ifc.lines().find(|l| l.contains("TYPE(") && l.contains(&format!("({holder})"))).expect("the type holds the set");
        assert!(ty.contains("double - white"), "{ty}");
        assert!(ifc.lines().any(|l| l.contains("IFCRELDEFINESBYTYPE") && l.contains(ty.split('=').next().unwrap())));
        let mut back = Session::new();
        back.execute("open", &json!({"path": out})).unwrap();
        let held = back.model.elements.values().filter_map(|e| e.params()?.get("Article")).filter(|v| *v == "900-20000").count();
        assert_eq!(held, 2, "each component reads its type's: {category}");
    }
}

#[test]
fn a_device_picks_its_parts_from_catalogs_and_each_keeps_its_article_number() {
    let dir = tempfile::tempdir().unwrap();
    let plates = file(dir.path(), "Plates.txt", PLATES);
    let keys = file(dir.path(), "Keys.txt", ";Article##OTHER##\nrocker;700-1\nknob;700-2\n");
    let mut s = Session::new();
    let mut device = json!({"name": "Device", "category": "switch", "types": {"A": {}}});
    s.execute("family", &device).unwrap();
    for (name, path, code) in [("Plates", &plates, "box(p.Width, 10, 80)"), ("Keys", &keys, "box(50, 12, 50)")] {
        s.execute("type_catalog", &json!({"path": path, "family": name})).unwrap();
        s.execute("model_by_code", &json!({"family": name, "code": code})).unwrap();
        s.execute("family", &json!({"name": name, "options": {"shared": true}})).unwrap();
        let part = dir.path().join(format!("{name}.bimf"));
        s.execute("family", &json!({"name": name, "save": part})).unwrap();
        s.execute("family", &json!({"name": "Device", "nest": {"path": part, "name": name}})).unwrap();
    }
    let pick = |family: &str, ty: &str| json!({"family": family, "type": ty});
    device["parameters"] = json!([
        {"name": "Plate", "kind": "familytype", "of": "generic", "instance": true, "value": pick("Plates", "single - white")},
        {"name": "Key", "kind": "familytype", "of": "generic", "value": pick("Keys", "rocker")}]);
    device["types"] = json!({"A": {"Key": pick("Keys", "rocker")}, "B": {"Key": pick("Keys", "knob")}});
    device["nested_instances"] = json!([{"family": "Plates", "type": "single - white", "label": "Plate"},
        {"family": "Keys", "type": "rocker", "label": "Key"}]);
    s.execute("family", &device).unwrap();
    s.execute("component", &json!({"family": "Device", "type": "A", "at": [0, 0]})).unwrap();
    let other = json!({"Plate": pick("Plates", "double - white")});
    s.execute("component", &json!({"family": "Device", "type": "B", "at": [500, 0], "params": other})).unwrap();
    let list = s.execute("schedule", &json!({"name": "Order", "category": "components", "fields": ["Family", "Article"]})).unwrap();
    let out = dir.path().join("out.ifc");
    s.execute("save", &json!({"path": out})).unwrap();
    let ifc = std::fs::read_to_string(&out).unwrap();
    for article in ["700-1", "700-2", "900-10000", "900-20000"] {
        assert!(list["rows"].to_string().contains(article), "{article}: {}", list["rows"]);
        assert!(ifc.contains(&format!("IFCTEXT('{article}')")), "{article}");
    }
}

/// Catalogs for the hostile sweep: a sound one, junk, and one wide, long and full of odd cells.
pub(crate) fn sweep_payloads() -> Vec<(&'static str, Value)> {
    let d = std::env::temp_dir().join(format!("bimcraft-type-catalog-sweep-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    let write = |name: &str, bytes: &[u8]| {
        let path = d.join(name);
        let _ = std::fs::write(&path, bytes);
        path
    };
    let good = write("good.txt", PLATES.as_bytes());
    let junk = write("junk.txt", b"\xff\xfe\x00\xd8;##\x00##;\x00");
    let odd = write(
        "odd.txt",
        format!(";##LENGTH##FEET;A##LENGTH##FEET;p##OTHER##\n{}\nB;1e999;NaN\nC;-1e300;\u{7}\nD\n", "x".repeat(10_000)).as_bytes(),
    );
    let wide = write("wide.txt", format!(";{}\nT;1\n", (0..300).map(|k| format!("P{k}##OTHER##;")).collect::<String>()).as_bytes());
    vec![
        ("type_catalog", json!({"path": good, "category": "outlet"})),
        ("type_catalog", json!({"path": good, "family": "Chair"})),
        ("type_catalog", json!({"path": good, "family": "", "kinds": {"Gangs": 5}})),
        ("type_catalog", json!({"path": good, "category": "door", "types": [1, null]})),
        ("type_catalog", json!({"path": good, "family": "\u{0}", "dry_run": "yes"})),
        ("type_catalog", json!({"path": junk})),
        ("type_catalog", json!({"path": odd})),
        ("type_catalog", json!({"path": wide})),
        ("type_catalog", json!({"path": d})),
    ]
}
