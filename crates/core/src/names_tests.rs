//! What names a family, a type, a picture, a pattern or a style besides an element: sheet types, viewport types, image
//! parameters, Object Styles and families' symbols, all followed by the one list (`names.rs`). (Materials, and the elements of
//! each category of type, are `tests/library_names.rs`'s.)

use serde_json::{Value, json};

use crate::engine::Session;
use crate::library::Kind;
use crate::model::Model;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// How many times the list says `name` of `kind`.
fn uses(s: &Session, kind: &Kind, name: &str) -> usize {
    s.model.library_uses().get(&(kind.clone(), name.to_string())).copied().unwrap_or(0)
}

/// The project written and read again, which must be what it was.
fn round_trip(s: &Session) -> Model {
    let again = Model::from_json(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(again.families, s.model.families);
    assert_eq!(again.types, s.model.types);
    again
}

#[test]
fn a_sheet_type_follows_its_title_block_and_keeps_it_from_purge_unused() {
    let mut s = Session::new();
    crate::title_block_sheet_tests::load_title_block(&mut s);
    run(&mut s, "type", json!({"category": "sheet", "name": "Big", "title_block": "Test Title Block: A1"}));
    let block = |s: &Session| s.model.types.sheet["Big"].title_block.as_ref().map(ToString::to_string).unwrap_or_default();
    run(&mut s, "rename_type", json!({"family": "Test Title Block", "type": "A1", "name": "Large"}));
    run(&mut s, "rename", json!({"family": "Test Title Block", "rename": "Office"}));
    assert_eq!(block(&s), "Office: Large");
    assert!(s.execute("delete_type", &json!({"family": "Office"})).is_err(), "a sheet type is drawn with it");
    // A sheet of the type, so that the type stays: its title block stays with it.
    run(&mut s, "sheet", json!({"number": "A1", "name": "Plans", "type": "Big"}));
    run(&mut s, "purge", json!({}));
    assert!(s.model.families["Office"].types.contains_key("Large"));
    assert_eq!(round_trip(&s).types.sheet["Big"].title_block, s.model.types.sheet["Big"].title_block);
}

#[test]
fn a_viewport_type_and_a_level_type_follow_the_family_and_the_type_they_are_drawn_with() {
    let mut s = Session::new();
    let mark = json!({"line": [[0, 0], [10, 0]]});
    run(&mut s, "family", json!({"name": "Caption", "category": "annotation", "types": {"A": {}, "B": {}}, "symbols": [mark]}));
    let family = json!({"family": "Caption", "type": "B"});
    run(&mut s, "viewport_type", json!({"name": "Named", "title_source": "family", "title_family": family}));
    let title = |m: &Model| m.viewport_types["Named"].title_family.clone().map(|h| (h.family, h.type_name)).unwrap();
    assert_eq!((uses(&s, &Kind::Family, "Caption"), uses(&s, &Kind::FamilyType, "Caption: B")), (1, 1));
    run(&mut s, "purge", json!({}));
    assert!(s.model.families["Caption"].types.contains_key("B"), "the type its title is of");
    run(&mut s, "rename_type", json!({"family": "Caption", "type": "B", "name": "Wide"}));
    run(&mut s, "rename", json!({"family": "Caption", "rename": "Title"}));
    assert_eq!(title(&s.model), ("Title".into(), Some("Wide".into())));
    assert_eq!(title(&round_trip(&s)), title(&s.model));
}

#[test]
fn a_family_whose_name_holds_a_colon_is_renamed_and_its_types_keep_their_names() {
    let mut s = Session::new();
    let form = json!([{"profile": [[0, 0], [100, 0], [100, 100], [0, 100]], "to": 100}]);
    for name in ["Post", "Post: Wide"] {
        run(&mut s, "family", json!({"name": name, "types": {"A": {}}, "forms": form}));
    }
    let place =
        |s: &mut Session, family: &str, ty: &str| run(s, "component", json!({"family": family, "type": ty, "at": [0, 0]}))["id"].clone();
    let (one, other) = (place(&mut s, "Post: Wide", "A"), place(&mut s, "Post", "A"));
    let of = |s: &Session, id: &Value| {
        let (f, t) = s.model.elements.get(id.as_u64().unwrap()).unwrap().family().unwrap();
        (f.to_string(), t.to_string())
    };
    run(&mut s, "rename", json!({"family": "Post: Wide", "rename": "Pier: Round"}));
    assert_eq!(of(&s, &one), ("Pier: Round".into(), "A".into()));
    assert_eq!(of(&s, &other), ("Post".into(), "A".into()));
    run(&mut s, "rename", json!({"family": "Post", "rename": "Stud"}));
    assert_eq!(of(&s, &one), ("Pier: Round".into(), "A".into()));
    assert_eq!(of(&s, &other), ("Stud".into(), "A".into()));
}

#[test]
fn an_image_value_is_followed_in_a_family_a_component_and_a_groups_member() {
    let bytes = tiny_skia::Pixmap::new(2, 1).unwrap().encode_png().unwrap();
    let picture = crate::texture::Picture::import("label.png", &bytes).unwrap();
    let key = picture.id();
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Box", "types": {"A": {}}, "forms": [{"profile": [[0, 0], [100, 0], [100, 100], [0, 100]], "to": 100}],
               "images": {(key.clone()): picture},
               "parameters": [{"name": "Plate", "kind": "image", "value": key}, {"name": "Photo", "kind": "image", "instance": true}]}),
    );
    let id = run(&mut s, "component", json!({"family": "Box", "type": "A", "at": [0, 0]}))["id"].clone();
    run(&mut s, "modify", json!({"id": id, "params": {"Photo": key}}));
    assert_eq!(uses(&s, &Kind::Picture, &key), 2, "the family's and the component's, each once");
    run(&mut s, "create_group", json!({"ids": [id], "name": "Pair"}));
    assert!(uses(&s, &Kind::Picture, &key) >= 3, "and the group's own copy of it");
    let photos =
        |m: &Model| m.model_groups["Pair"].members.iter().filter_map(|x| x.element.params()?.get("Photo").cloned()).collect::<Vec<_>>();
    assert_eq!(photos(&s.model), [json!(key)]);
    // Nothing but the group's type holds it: still neither purged nor lost by a file.
    run(&mut s, "purge", json!({"kinds": ["picture"]}));
    assert!(s.model.images.contains_key(&key));
    assert_eq!(photos(&round_trip(&s)), [json!(key)]);
}

#[test]
fn object_styles_and_a_familys_symbols_follow_what_they_are_drawn_in() {
    let mut s = Session::new();
    run(&mut s, "line_pattern", json!({"name": "Fence", "segments": [{"dash": 4}, {"space": 1}]}));
    run(&mut s, "line_style", json!({"name": "Boundary", "pen": 2, "pattern": "Fence"}));
    run(&mut s, "object_styles", json!({"categories": {"wall": {"pattern": "Fence"}}}));
    let line = json!({"line": [[0, 0], [500, 0]], "style": "Boundary"});
    let form = json!({"profile": [[0, 0], [100, 0], [100, 100], [0, 100]], "to": 100});
    run(&mut s, "family", json!({"name": "Box", "types": {"A": {}}, "forms": [form], "symbols": [line]}));
    let users = |s: &mut Session, kind: &str, name: &str| {
        let v = run(s, "assets", json!({"kind": kind}));
        v[kind].as_array().unwrap().iter().find(|r| r["name"] == name).unwrap()["used_by"].as_array().unwrap().clone()
    };
    assert!(users(&mut s, "line_patterns", "Fence").contains(&json!({"kind": "object_style", "category": "wall"})));
    assert_eq!(users(&mut s, "line_styles", "Boundary"), [json!({"kind": "family", "name": "Box"})]);
    run(&mut s, "line_pattern", json!({"name": "Fence", "rename": "Rail"}));
    run(&mut s, "line_style", json!({"name": "Boundary", "rename": "Edge"}));
    assert_eq!(s.model.object_styles["wall"].pattern.as_deref(), Some("Rail"));
    assert_eq!(s.model.line_styles["Edge"].pattern.as_deref(), Some("Rail"));
    assert_eq!(s.model.families["Box"].symbols[0].style.as_deref(), Some("Edge"));
    // A file holds the symbol's style by its name, as every version has.
    assert!(s.model.to_json().unwrap().contains(r#""style":"Edge""#));
    assert_eq!(round_trip(&s).object_styles, s.model.object_styles);
}

/// A file of each number from 22 up opens at this version's, whatever of 23 to 26 it was written without.
#[test]
fn a_file_of_every_format_since_22_opens_with_its_column_families_and_flip_arrows() {
    let mut s = Session::new();
    let square = json!([[-100, -100], [100, -100], [100, 100], [-100, 100]]);
    let height = json!({"name": "Height", "kind": "length", "value": 2400, "instance": true});
    run(
        &mut s,
        "family",
        json!({"name": "Post", "category": "column", "types": {"A": {}}, "parameters": [height],
               "forms": [{"profile": square, "from": 0, "to": "Height"}],
               "symbols": [{"flip": {"way": "hand", "at": [0, 300]}}]}),
    );
    run(&mut s, "column", json!({"family": "Post", "at": [0, 0]}));
    let text = s.model.to_json().unwrap();
    for format in (22..=crate::model::FORMAT).filter(|f| *f != 76) {
        let mut file: Value = serde_json::from_str(&text).unwrap();
        file["format"] = json!(format);
        let m = Model::from_json(&file.to_string()).unwrap_or_else(|e| panic!("{format}: {e}"));
        assert_eq!(m.format, crate::model::FORMAT);
        assert_eq!(m.families["Post"], s.model.families["Post"], "{format}");
        assert_eq!(m.elements, s.model.elements, "{format}");
    }
}

/// A pipe type's fitting rules name families: a renamed one is followed, and one a rule names isn't deleted under it.
#[test]
fn a_routing_preference_follows_its_fittings() {
    let mut s = Session::new();
    let ruled = |s: &Session, name: &str| {
        s.model.types.runs["pipe"].values().filter_map(|t| t.routing.as_ref()).any(|r| r.elbow.iter().any(|rule| rule.family == name))
    };
    assert!(ruled(&s, "Pipe Elbow"));
    run(&mut s, "rename", json!({"family": "Pipe Elbow", "rename": "Our Elbow"}));
    assert!(ruled(&s, "Our Elbow") && !ruled(&s, "Pipe Elbow"));
    round_trip(&s);
    assert!(s.execute("delete_type", &json!({"family": "Our Elbow"})).is_err(), "pipe types place it");
}
