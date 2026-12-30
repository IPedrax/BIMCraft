//! Parts of building elements (`parts.rs`): what the model asks of one, what goes with what, how a file holds them, and
//! their values by name. What they measure and the commands that make and change them are in `parts_quantity_tests.rs`.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, FORMAT, Guid, Id, Model};
use crate::parts::{BuildingPart, Source};
use crate::schedule::{self, Filter, Kind, Op};

pub(crate) fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

pub(crate) fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should fail"));
    assert_eq!(*s.model, *before, "a refused {id} changes nothing");
    e
}

/// A project with a historic wall, 4 m long and 3 m tall on Level 1: lime plaster, rubble masonry and lime plaster again
/// (20 + 460 + 20 mm). The session, and the wall's id.
pub(crate) fn historic() -> (Session, Id) {
    let mut s = Session::new();
    for (name, color) in [("Lime Plaster", "#e8e0d0"), ("Rubble Masonry", "#9a8f80")] {
        run(&mut s, "material", json!({"name": name, "color": color}));
    }
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Historic - 500mm", "layers": [
            {"function": "finish", "material": "Lime Plaster", "thickness": 20},
            {"function": "structure", "material": "Rubble Masonry", "thickness": 460},
            {"function": "finish", "material": "Lime Plaster", "thickness": 20},
        ]}),
    );
    let wall =
        run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "type": "Historic - 500mm", "height": 3000}))["ids"][0].as_u64().unwrap();
    (s, wall)
}

/// The GUIDs of the layers of wall type `name`, from its exterior in.
pub(crate) fn layers(m: &Model, name: &str) -> Vec<Guid> {
    m.types.wall[name].layers.iter().map(|l| l.guid).collect()
}

/// A part of layer `k` of wall `wall`'s type.
pub(crate) fn layer_part(m: &Model, wall: Id, k: usize) -> BuildingPart {
    let type_name = m.wall(wall).unwrap().type_name.clone();
    BuildingPart::new(m.guid(wall), Source::Layer(layers(m, &type_name)[k]))
}

/// What the model says of itself with part `p` put in it.
fn checked(s: &Session, p: BuildingPart) -> Result<(), String> {
    let mut m = (*s.model).clone();
    m.insert(Element::Part(p));
    m.check()
}

/// The part `make` makes of the project put in it, which must take it: its id.
pub(crate) fn put(s: &mut Session, make: impl FnOnce(&Model) -> BuildingPart) -> Id {
    let p = make(&s.model);
    let id = s.model_mut().insert(Element::Part(p));
    assert_eq!(s.model.check(), Ok(()));
    id
}

pub(crate) fn part(m: &Model, id: Id) -> &BuildingPart {
    let Some(Element::Part(p)) = m.elements.get(id) else { panic!("no part {id}") };
    p
}

/// The three parts of the historic wall, exterior plaster first, put in the project.
pub(crate) fn three(s: &mut Session, wall: Id) -> [Id; 3] {
    [0, 1, 2].map(|k| put(s, |m| layer_part(m, wall, k)))
}

/// Part `id` as `elements` lists it.
pub(crate) fn shown(s: &mut Session, id: Id) -> Value {
    let listed = run(s, "elements", json!({"category": "part"}));
    listed["elements"].as_array().unwrap().iter().find(|e| e["id"] == id).unwrap_or_else(|| panic!("no part {id} listed")).clone()
}

/// The ids a command made (`ids`).
pub(crate) fn made(v: &Value) -> Vec<Id> {
    v["ids"].as_array().unwrap().iter().map(|id| id.as_u64().unwrap()).collect()
}

/// The one id a command made (`id`).
pub(crate) fn id_of(v: &Value) -> Id {
    v["id"].as_u64().unwrap()
}

/// Part `id` left out of the count, as `part` says of it.
fn leave_out(s: &mut Session, id: Id) {
    run(s, "part", json!({"id": id, "excluded": true}));
}

// ---------- the element ----------

#[test]
fn a_part_is_an_element_with_an_id_and_a_guid_that_stands_on_its_hosts_level() {
    let (mut s, wall) = historic();
    let p = layer_part(&s.model, wall, 0);
    let id = put(&mut s, |_| p);
    let m = &s.model;
    assert!(id > wall && m.elements.guid(id).is_some_and(|g| g.pending().is_none()));
    let e = m.elements.get(id).unwrap();
    assert_eq!(e.category(), "part");
    assert_eq!(e.refs(), [m.guid(wall)], "it points at its host; its layer is a part of a type, no element");
    assert_eq!(m.level_of(e), Some(m.wall(wall).unwrap().level));
    // It is listed and read as any element: its own fields, its id, its GUID and its level.
    let listed = run(&mut s, "elements", json!({"category": "part"}));
    assert_eq!(listed["count"], 1);
    let one = &listed["elements"][0];
    assert_eq!((one["id"].as_u64(), one["category"].as_str()), (Some(id), Some("part")));
    assert_eq!(one["host"], json!(s.model.guid(wall)));
    assert_eq!(one["level"], json!(s.model.wall(wall).unwrap().level));
    // As high over it as its host, as a gutter is as its roof.
    run(&mut s, "modify", json!({"id": wall, "base_offset": -200}));
    assert_eq!(schedule::field_text(&s.model, id, "Elevation from Level").as_deref(), Some("-200"));
}

#[test]
fn only_a_wall_a_floor_a_roof_a_ceiling_or_a_component_has_parts() {
    let (mut s, wall) = historic();
    let floor = run(&mut s, "floor", json!({"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]]}))["id"].as_u64().unwrap();
    let grid = run(&mut s, "grid", json!({"start": [0, -1000], "end": [4000, -1000]}))["id"].as_u64().unwrap();
    let level = s.model.levels()[0].0;
    for host in [wall, floor] {
        assert_eq!(checked(&s, BuildingPart::new(s.model.guid(host), Source::Whole)), Ok(()));
    }
    for (host, cat) in [(grid, "grid"), (level, "level")] {
        let e = checked(&s, BuildingPart::new(s.model.guid(host), Source::Whole)).unwrap_err();
        assert!(e.contains(&format!("{cat} {host} has no parts; a wall, a floor, a roof, a ceiling or a component has")), "{e}");
    }
    // A part is no host.
    let whole = put(&mut s, |m| BuildingPart::new(m.guid(wall), Source::Whole));
    let e = checked(&s, BuildingPart::new(s.model.guid(whole), Source::Whole)).unwrap_err();
    assert!(e.contains(&format!("part {whole} has no parts")), "{e}");
    let e = checked(&s, BuildingPart::new(Guid::new(), Source::Whole)).unwrap_err();
    assert!(e.contains("its host") && e.contains("doesn't exist"), "{e}");
}

#[test]
fn what_is_made_again_from_something_else_has_no_parts() {
    // A hardscape is a floor of a category of its own.
    let mut s = Session::new();
    let ground = run(
        &mut s,
        "toposolid",
        json!({"boundary": [[0, 0], [20000, 0], [20000, 20000], [0, 20000]], "points": [[0, 0, 0], [20000, 20000, 0]]}),
    );
    let paving =
        run(&mut s, "hardscape", json!({"host": ground["id"], "boundary": [[4000, 4000], [8000, 4000], [8000, 8000], [4000, 8000]]}));
    let refused = |s: &Session, host: Id| checked(s, BuildingPart::new(s.model.guid(host), Source::Whole)).unwrap_err();
    let paving = id_of(&paving);
    let e = refused(&s, paving);
    assert!(e.contains(&format!("hardscape {paving} has no parts")), "{e}");
    // A wall in a curtain wall's panel is worked out from that curtain wall.
    let mut s = Session::new();
    let curtain = made(&run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "type": "Curtain Wall", "height": 3000})))[0];
    let cell = id_of(&run(&mut s, "curtain_panel_wall", json!({"wall": curtain, "column": 0, "row": 0})));
    let e = refused(&s, cell);
    assert!(e.contains(&format!("wall {cell} stands in a curtain wall's panel")), "{e}");
}

#[test]
fn a_shared_nested_instance_is_no_host() {
    let mut s = Session::new();
    let handle = json!({"category": "furniture", "shared": true, "types": {"Lever": {}},
        "forms": [{"profile": [[0, 0], [100, 0], [100, 20], [0, 20]], "to": 30}]});
    run(
        &mut s,
        "family",
        json!({"name": "Cabinet", "category": "furniture", "types": {"Small": {}},
            "forms": [{"profile": [[0, 0], [600, 0], [600, 400], [0, 400]], "to": 800}]}),
    );
    run(&mut s, "family", json!({"name": "Cabinet", "nest": {"definition": handle, "name": "Handle"}}));
    run(&mut s, "family", json!({"name": "Cabinet", "nested_instance": {"family": "Handle", "type": "Lever", "at": [100, 50]}}));
    let cabinet = id_of(&run(&mut s, "component", json!({"family": "Cabinet", "type": "Small", "at": [5000, 0]})));
    let nested = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Nested(_))).unwrap().0;
    // Both are components by category; a file holds only the one.
    assert_eq!(checked(&s, BuildingPart::new(s.model.guid(cabinet), Source::Whole)), Ok(()));
    let e = checked(&s, BuildingPart::new(s.model.guid(nested), Source::Whole)).unwrap_err();
    assert!(e.contains(&format!("element {nested} is part of component {cabinet}, so it has no parts of its own")), "{e}");
}

#[test]
fn an_element_with_parts_goes_in_no_group_which_would_lose_them() {
    let (mut s, wall) = historic();
    let [outer, ..] = three(&mut s, wall);
    let e = fails(&mut s, "create_group", json!({"ids": [wall]}));
    assert!(e.contains(&format!("wall {wall} can't have parts in group")), "{e}");
    let e = fails(&mut s, "create_group", json!({"ids": [outer]}));
    assert!(e.contains("a part goes with the element it is a part of, and neither goes in a group"), "{e}");
    // Nor is a member taken apart.
    let ids = s.model.parts_of(wall);
    run(&mut s, "delete", json!({"ids": ids}));
    run(&mut s, "create_group", json!({"ids": [wall]}));
    assert!(checked(&s, layer_part(&s.model, wall, 0)).unwrap_err().contains("can't have parts in group"));
}

#[test]
fn a_group_that_cant_be_finished_for_its_parts_stays_in_edit_group() {
    let (mut s, wall) = historic();
    let group = id_of(&run(&mut s, "create_group", json!({"ids": [wall]})));
    run(&mut s, "edit_group", json!({"id": group}));
    let new = made(&run(&mut s, "wall", json!({"points": [[0, 3000], [3000, 3000]], "type": "Historic - 500mm"})))[0];
    let ids = three(&mut s, new);
    let e = fails(&mut s, "finish_group", json!({}));
    assert!(e.contains(&format!("wall {new} can't have parts in group {group}")) && e.contains("delete its parts"), "{e}");
    // The edit goes on: the parts deleted, it finishes with the wall drawn in it.
    assert_eq!(s.editing_group(), Some(s.model.guid(group)));
    run(&mut s, "delete", json!({"ids": ids}));
    let done = run(&mut s, "finish_group", json!({}));
    assert!(done["members"].as_array().unwrap().contains(&json!(new)), "{done}");
}

#[test]
fn a_layer_is_named_by_its_guid() {
    let (s, wall) = historic();
    let host = s.model.guid(wall);
    assert_eq!(checked(&s, layer_part(&s.model, wall, 1)), Ok(()));
    for not_one in [Guid::default(), Guid::of_id(wall)] {
        let e = checked(&s, BuildingPart::new(host, Source::Layer(not_one))).unwrap_err();
        assert!(e.contains("`source` names a layer by its GUID"), "{e}");
    }
    // A GUID no layer of the host's type has is no error: the part is in conflict, and the model lives with it.
    assert_eq!(checked(&s, BuildingPart::new(host, Source::Layer(Guid::new()))), Ok(()));
}

#[test]
fn a_parts_own_material_is_the_librarys_follows_its_rename_and_keeps_it_in_the_library() {
    let (mut s, wall) = historic();
    let base = layer_part(&s.model, wall, 0);
    let e = checked(&s, BuildingPart { material: Some("Cocciopesto".into()), ..base.clone() }).unwrap_err();
    assert!(e.contains("material `Cocciopesto` isn't in the library; add it with `material`"), "{e}");
    let e = checked(&s, BuildingPart { material: Some("  ".into()), ..base.clone() }).unwrap_err();
    assert!(e.contains("leave `material` out to take its layer's"), "{e}");
    run(&mut s, "material", json!({"name": "Cocciopesto", "color": "#b5651d"}));
    let id = put(&mut s, |_| BuildingPart { material: Some("Cocciopesto".into()), ..base });
    // In use, it stays; renamed, the part names it as it is now.
    let e = fails(&mut s, "material", json!({"name": "Cocciopesto", "delete": true}));
    assert!(e.contains(&format!("`Cocciopesto` is used by part {id}: take it off them first")), "{e}");
    let unused = run(&mut s, "purge", json!({"kinds": ["material"], "dry_run": true}));
    assert!(unused["removed"].as_array().unwrap().iter().all(|x| x["name"] != "Cocciopesto"), "{unused}");
    run(&mut s, "material", json!({"name": "Cocciopesto", "rename": "Opus Signinum"}));
    assert_eq!(part(&s.model, id).material.as_deref(), Some("Opus Signinum"));
    // A file holds it by its GUID, as a layer's material.
    let file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    let held = file["elements"][id.to_string()]["material"].as_str().unwrap();
    assert!(Guid::parse(held).is_some_and(|g| g.pending().is_none()), "{held}");
    let back = Model::from_json(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(part(&back, id).material.as_deref(), Some("Opus Signinum"));
}

#[test]
fn two_parts_of_one_layer_of_a_host_are_refused() {
    let (mut s, wall) = historic();
    let plaster = layer_part(&s.model, wall, 0);
    let first = put(&mut s, |_| plaster.clone());
    let e = checked(&s, plaster.clone()).unwrap_err();
    assert!(e.ends_with(&format!("part {first}: part {} is that of wall {wall} too; delete one of them", first + 1)), "{e}");
    // The other layers are other things.
    assert_eq!(checked(&s, layer_part(&s.model, wall, 1)), Ok(()));
    assert_eq!(checked(&s, layer_part(&s.model, wall, 2)), Ok(()));
    // Said the same whichever of the two a command changed, and by the check of what changed as by the whole one.
    let masonry = put(&mut s, |m| layer_part(m, wall, 1));
    for (changed, source) in [(first, layer_part(&s.model, wall, 1).source), (masonry, plaster.source)] {
        let mut m = (*s.model).clone();
        let Some(Element::Part(p)) = m.elements.get_mut(changed) else { panic!("no part {changed}") };
        p.source = source;
        let e = m.check().unwrap_err();
        assert!(e.ends_with(&format!("part {first}: part {masonry} is that of wall {wall} too; delete one of them")), "{e}");
        assert_eq!(m.check_changed(&s.model), Err(e));
    }
}

#[test]
fn an_element_has_so_many_parts_at_most() {
    let (s, wall) = historic();
    let with = |n: usize| {
        let mut m = (*s.model).clone();
        let host = m.guid(wall);
        for _ in 0..n {
            m.insert(Element::Part(BuildingPart::new(host, Source::Layer(Guid::new()))));
        }
        m.check()
    };
    assert_eq!(with(1024), Ok(()));
    let e = with(1025).unwrap_err();
    assert!(e.contains(&format!("wall {wall} has more than 1024 parts; delete those in conflict")), "{e}");
}

// ---------- what goes with what ----------

#[test]
fn a_part_goes_with_its_host() {
    let (mut s, wall) = historic();
    let other = made(&run(&mut s, "wall", json!({"points": [[0, 5000], [4000, 5000]]})))[0];
    let [outer, core, inner] = three(&mut s, wall);
    let stays = put(&mut s, |m| BuildingPart::new(m.guid(other), Source::Whole));
    assert_eq!((s.model.parts_of(wall), s.model.parts_of(other)), (vec![outer, core, inner], vec![stays]));
    // A part alone goes alone.
    assert_eq!(run(&mut s, "delete", json!({"ids": [outer]}))["deleted"], json!([outer]));
    run(&mut s, "undo", json!({}));
    // Its host takes its own parts, and no other's.
    assert_eq!(run(&mut s, "delete", json!({"ids": [wall]}))["deleted"], json!([wall, outer, core, inner]));
    assert!(s.model.elements.contains_key(stays));
    run(&mut s, "undo", json!({}));
    assert_eq!(s.model.parts_of(wall), [outer, core, inner]);
    run(&mut s, "redo", json!({}));
    assert!(!s.model.elements.contains_key(core));
}

#[test]
fn a_part_has_no_place_of_its_own_to_move_copy_turn_or_mirror() {
    let (mut s, wall) = historic();
    let id = put(&mut s, |m| layer_part(m, wall, 0));
    for (cmd, p) in [
        ("move", json!({"ids": [id], "by": [0, 0, 500]})),
        ("move", json!({"ids": [id], "by": [1000, 0]})),
        ("copy", json!({"ids": [id], "by": [1000, 0]})),
        ("rotate", json!({"ids": [id], "about": [0, 0], "angle": 90})),
        ("mirror", json!({"ids": [id], "axis": [[0, 0], [0, 1000]]})),
    ] {
        let e = fails(&mut s, cmd, p);
        assert!(e.contains(&format!("part {id} is where element {wall} is, which it is a part of")), "{cmd}: {e}");
    }
    // With its host it goes, changed in nothing: it is of the wall wherever the wall is.
    let before = part(&s.model, id).clone();
    run(&mut s, "move", json!({"ids": [wall, id], "by": [0, 0, 100]}));
    assert_eq!(*part(&s.model, id), before);
    run(&mut s, "move", json!({"ids": [wall, id], "by": [1000, 500]}));
    assert_eq!(*part(&s.model, id), before);
    run(&mut s, "move", json!({"ids": [wall], "by": [-1000, -500]}));
    assert_eq!(*part(&s.model, id), before);
}

#[test]
fn a_copied_element_brings_its_parts_and_what_was_said_of_them() {
    let (mut s, wall) = historic();
    let ids = three(&mut s, wall);
    leave_out(&mut s, ids[0]);
    let same = |s: &Session, twin: Id| {
        let theirs = s.model.parts_of(twin);
        assert_eq!(theirs.len(), 3);
        for (from, to) in ids.iter().zip(&theirs) {
            let was = part(&s.model, *from).clone();
            assert_eq!(*part(&s.model, *to), BuildingPart { host: s.model.guid(twin), ..was });
        }
        theirs
    };
    let copied = made(&run(&mut s, "copy", json!({"ids": [wall], "by": [0, 5000]})));
    assert_eq!(copied[1..], same(&s, copied[0])[..]);
    // Picked with their wall they come once, a raised copy's too.
    let copied = made(&run(&mut s, "copy", json!({"ids": [ids[1], wall, ids[0]], "by": [0, 10000, 500]})));
    let twin = *copied.iter().find(|id| s.model.wall(**id).is_some()).unwrap();
    assert_eq!(copied.len(), 4);
    same(&s, twin);
    let image = made(&run(&mut s, "mirror", json!({"ids": [wall], "axis": [[0, -1000], [1000, -1000]], "copy": true})));
    same(&s, image[0]);
    assert_eq!(s.model.parts_of(wall), ids);
}

#[test]
fn a_component_on_a_copied_wall_brings_its_parts_too() {
    let (mut s, wall) = historic();
    run(
        &mut s,
        "family",
        json!({"name": "Plaque", "category": "generic", "types": {"A": {}}, "options": {"work_plane_based": true},
            "forms": [{"profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]], "to": 50}]}),
    );
    let face = json!({"face": {"element": wall, "face": "exterior"}});
    let plaque = id_of(&run(&mut s, "component", json!({"family": "Plaque", "host": face, "at": [2000, 0, 1500]})));
    let one = put(&mut s, |m| BuildingPart::new(m.guid(plaque), Source::Whole));
    let copied = made(&run(&mut s, "copy", json!({"ids": [wall], "by": [0, 5000]})));
    let twin = *copied.iter().find(|id| matches!(s.model.elements.get(**id), Some(Element::Component(_)))).unwrap();
    assert_eq!(s.model.parts_of(twin).len(), 1);
    let clip = run(&mut s, "copy_to_clipboard", json!({"ids": [wall], "view": 100000}));
    assert_eq!(clip["count"], 3, "the wall, the plaque and its part: {clip}");
    assert_eq!(s.model.parts_of(plaque), [one]);
}

#[test]
fn a_split_wall_keeps_its_parts_on_both_sides_of_the_split() {
    let (mut s, wall) = historic();
    let ids = three(&mut s, wall);
    leave_out(&mut s, ids[1]);
    let halves = made(&run(&mut s, "split", json!({"id": wall, "at": [1500, 0]})));
    assert_eq!((halves[0], s.model.parts_of(wall)), (wall, ids.to_vec()));
    let theirs = s.model.parts_of(halves[1]);
    assert_eq!(theirs.len(), 3);
    for (from, to) in ids.iter().zip(&theirs) {
        let was = part(&s.model, *from).clone();
        assert_eq!(*part(&s.model, *to), BuildingPart { host: s.model.guid(halves[1]), ..was });
    }
}

#[test]
fn the_clipboard_takes_parts_with_their_element_and_never_alone() {
    let (mut s, wall) = historic();
    let ids = three(&mut s, wall);
    leave_out(&mut s, ids[2]);
    let e = fails(&mut s, "copy_to_clipboard", json!({"ids": [ids[0]], "view": 100000}));
    assert!(e.contains(&format!("part {}: copy element {wall}, which it is a part of", ids[0])), "{e}");
    assert_eq!(run(&mut s, "copy_to_clipboard", json!({"ids": [wall], "view": 100000}))["count"], 4);
    let pasted = made(&run(&mut s, "paste", json!({"mode": "levels", "levels": ["Level 2"]})));
    let twin = *pasted.iter().find(|id| s.model.wall(**id).is_some()).unwrap();
    let theirs = s.model.parts_of(twin);
    assert_eq!((pasted.len(), theirs.len()), (4, 3));
    assert!(part(&s.model, theirs[2]).excluded && !part(&s.model, theirs[1]).excluded);
    assert_eq!(s.model.level_of(s.model.elements.get(theirs[0]).unwrap()), Some(s.model.guid(100_001)));
    // Cut, they go with their wall; pasted in another project, they are layers of the type that comes along.
    let cut = run(&mut s, "cut_to_clipboard", json!({"ids": [wall], "view": 100000}));
    assert_eq!(cut["count"], 4);
    assert!(ids.iter().all(|id| !s.model.elements.contains_key(*id)));
    let mut other = Session::new();
    let pasted = made(&run(&mut other, "paste", json!({"clipboard": cut["clipboard"], "view": 100000, "by": [0, 0]})));
    let m = &other.model;
    let parts: Vec<Id> = pasted.into_iter().filter(|id| matches!(m.elements.get(*id), Some(Element::Part(_)))).collect();
    assert_eq!(parts.len(), 3);
    assert!(parts.iter().all(|id| m.part_conflict(part(m, *id)).is_none()));
}

#[test]
fn a_part_inserted_from_a_file_brings_its_host_and_a_link_brings_no_part() {
    let (mut s, wall) = historic();
    let ids = three(&mut s, wall);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wall.bimc");
    run(&mut s, "save", json!({"path": path}));
    let kinds = |m: &Model, cat: &str| m.elements.values().filter(|e| e.category() == cat).count();
    let mut to = Session::new();
    run(&mut to, "insert", json!({"path": path, "ids": [ids[0]]}));
    assert_eq!((kinds(&to.model, "wall"), kinds(&to.model, "part")), (1, 1));
    // As a wall without its doors, a wall picked alone comes without its parts.
    let mut to = Session::new();
    run(&mut to, "insert", json!({"path": path, "ids": [wall]}));
    assert_eq!((kinds(&to.model, "wall"), kinds(&to.model, "part")), (1, 0));
    let mut to = Session::new();
    run(&mut to, "link", json!({"path": path}));
    let seen = to.seen();
    assert_eq!((kinds(&seen, "wall"), kinds(&seen, "part")), (1, 0));
}

#[test]
fn a_part_is_in_the_phase_and_the_option_of_its_element_unless_it_says_its_own() {
    use crate::phasing::{CREATED, DEMOLISHED, OPTION, value};
    let (mut s, wall) = historic();
    let ids = three(&mut s, wall);
    let said = |s: &Session, id: Id, key: &str| value(&s.model, s.model.elements.get(id).unwrap(), key).map(str::to_string);
    run(&mut s, "modify", json!({"id": wall, "params": {"Phase Demolished": "New Construction"}}));
    assert_eq!(said(&s, ids[0], DEMOLISHED).as_deref(), Some("New Construction"));
    // One part taken down on its own: the plaster hacked off, the wall kept.
    run(&mut s, "modify", json!({"id": wall, "params": {"Phase Demolished": null}}));
    run(&mut s, "modify", json!({"id": ids[0], "params": {"Phase Demolished": "New Construction"}}));
    assert_eq!((said(&s, ids[0], DEMOLISHED).as_deref(), said(&s, ids[1], DEMOLISHED)), (Some("New Construction"), None));
    // Made while the work is on New Construction, in an option, a part is no new work: it is of its wall. A copied wall is
    // made in them, and its parts with it, taken down no more than it is.
    run(&mut s, "option", json!({"set": "Facade", "options": ["Brick", "Glass"]}));
    run(&mut s, "option", json!({"now": "Facade: Brick"}));
    run(&mut s, "phase", json!({"now": "New Construction"}));
    let half = made(&run(&mut s, "split", json!({"id": wall, "at": [1500, 0]})))[1];
    let second = s.model.parts_of(half)[1];
    assert!(part(&s.model, second).params.is_empty(), "{:?}", part(&s.model, second).params);
    let twin = made(&run(&mut s, "copy", json!({"ids": [wall], "by": [0, 5000]})))[0];
    for id in s.model.parts_of(twin) {
        assert!(part(&s.model, id).params.is_empty(), "{:?}", part(&s.model, id).params);
        assert_eq!(said(&s, id, CREATED).as_deref(), Some("New Construction"));
        assert_eq!(said(&s, id, OPTION).as_deref(), Some("Facade: Brick"));
    }
    // A phase before the first pins what was made in it, and a part still follows its wall.
    run(&mut s, "phase", json!({"name": "Survey", "before": "Existing"}));
    assert!(part(&s.model, ids[1]).params.is_empty());
    assert_eq!(said(&s, ids[1], CREATED).as_deref(), Some("Existing"));
}

#[test]
fn a_part_holds_values_of_the_projects_parameters_for_parts() {
    let (mut s, wall) = historic();
    let ids = three(&mut s, wall);
    let e = fails(&mut s, "modify", json!({"id": ids[0], "params": {"Surveyed By": "A. Rossi"}}));
    assert!(e.contains("`Surveyed By` isn't a parameter of parts; add it with `parameter`"), "{e}");
    run(&mut s, "parameter", json!({"name": "Surveyed By", "categories": ["parts"]}));
    run(&mut s, "parameter", json!({"name": "Sample Depth", "kind": "length", "categories": ["part", "wall"]}));
    run(&mut s, "modify", json!({"id": ids[0], "params": {"Surveyed By": "A. Rossi", "Sample Depth": 35}}));
    assert_eq!(part(&s.model, ids[0]).params["Surveyed By"], "A. Rossi");
    // In a file, keyed by the parameters' GUIDs as any element's; read back, by their names.
    let text = s.model.to_json().unwrap();
    let file: Value = serde_json::from_str(&text).unwrap();
    let held = file["elements"][ids[0].to_string()]["params"].as_object().unwrap();
    assert!(held.keys().all(|k| Guid::parse(k).is_some_and(|g| g.pending().is_none())), "{held:?}");
    let back = Model::from_json(&text).unwrap();
    assert_eq!(part(&back, ids[0]).params, part(&s.model, ids[0]).params);
    // Renamed, the part's value goes by the new name.
    run(&mut s, "parameter", json!({"name": "Surveyed By", "rename": "Surveyor"}));
    assert_eq!(part(&s.model, ids[0]).params["Surveyor"], "A. Rossi");
    // It has no type, so no type parameter.
    let e = fails(&mut s, "parameter", json!({"name": "Mix", "categories": ["part"], "scope": "type"}));
    assert!(e.contains("have no types") || e.contains("no type"), "{e}");
}

#[test]
fn a_part_is_found_by_its_id_its_guid_and_its_host_and_no_view_draws_it() {
    let (mut s, wall) = historic();
    let ids = three(&mut s, wall);
    let guid = s.model.guid(ids[1]);
    for text in [ids[1].to_string(), guid.to_string()] {
        let found = run(&mut s, "select_by_id", json!({"text": text}));
        assert_eq!(found["ids"], json!([ids[1]]), "{text}");
    }
    // Selected with its wall and filtered by category, it is one of the parts.
    let by = run(&mut s, "filter_selection", json!({"ids": [wall, ids[0], ids[1]]}));
    assert_eq!(by["groups"], json!([{"value": "part", "count": 2, "ids": [ids[0], ids[1]]}, {"value": "wall", "count": 1, "ids": [wall]}]));
    let of_wall = run(&mut s, "elements", json!({"host": wall}));
    assert_eq!(of_wall["count"], 3);
    // Plans and the 3D view draw the wall as they did, and no part.
    let level = s.model.levels()[0].0;
    let boxes = crate::view3d::solids(&s.model).len();
    let with = crate::render::svg(&crate::render::plan(&s.model, level, 400, 300));
    run(&mut s, "delete", json!({"ids": ids}));
    assert_eq!(crate::render::svg(&crate::render::plan(&s.model, level, 400, 300)), with);
    assert_eq!(crate::view3d::solids(&s.model).len(), boxes);
}

#[test]
fn a_view_hides_no_part() {
    let (mut s, wall) = historic();
    let id = put(&mut s, |m| layer_part(m, wall, 0));
    let level = s.model.levels()[0].0;
    // No view draws a part, so a view has nothing of it to hide. Its wall may be hidden, as ever.
    let e = fails(&mut s, "graphics", json!({"view": level, "hide_elements": [id]}));
    assert!(e.contains(&format!("element {id} is a part, and views don't draw those")), "{e}");
    run(&mut s, "graphics", json!({"view": level, "hide_elements": [wall]}));
}

// ---------- in a file ----------

#[test]
fn a_file_holds_its_parts_among_its_elements_and_an_older_build_refuses_it() {
    let (mut s, wall) = historic();
    let plaster = put(&mut s, |m| BuildingPart { excluded: true, ..layer_part(m, wall, 0) });
    let masonry = put(&mut s, |m| layer_part(m, wall, 1));
    let text = s.model.to_json().unwrap();
    let file: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(file["format"], json!(FORMAT));
    // Each as an element is written: its GUID, its host by GUID, and only what it says.
    let layer = |k: usize| json!({"layer": layers(&s.model, "Historic - 500mm")[k]});
    assert_eq!(
        file["elements"][plaster.to_string()],
        json!({"category": "part", "guid": s.model.guid(plaster), "host": s.model.guid(wall), "source": layer(0), "excluded": true})
    );
    assert_eq!(
        file["elements"][masonry.to_string()],
        json!({"category": "part", "guid": s.model.guid(masonry), "host": s.model.guid(wall), "source": layer(1)})
    );
    // Read back, by either reader, the project is what it was.
    let budget = crate::memory::Budget::none();
    for (mut back, left_out) in [Model::read_parts(&text, &budget).unwrap().unwrap(), Model::read_whole(&text, &budget).unwrap()] {
        back.names_from_file();
        assert_eq!(left_out, Vec::<String>::new());
        assert_eq!(back.check(), Ok(()));
        assert_eq!(back.elements, s.model.elements);
    }
    // A file of a later format is refused, which is what a build of an earlier one answers this file.
    let mut newer = file.clone();
    newer["format"] = json!(FORMAT + 1);
    let e = Model::read(&newer.to_string()).unwrap_err();
    assert!(e.contains("saved by a newer BIMCraft") && e.contains(&format!("reads up to {FORMAT}")), "{e}");
}

#[test]
fn a_file_of_the_format_before_parts_opens_as_it_was() {
    let (s, _) = historic();
    let mut old: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    old["format"] = json!(FORMAT - 1);
    let (m, left_out) = Model::read(&old.to_string()).unwrap();
    assert_eq!((m.format, left_out), (FORMAT, Vec::new()));
    assert_eq!(m.check(), Ok(()));
    assert_eq!(m, *s.model);
}

#[test]
fn a_file_is_read_kindly_whatever_its_parts_hold() {
    let (mut s, wall) = historic();
    let id = put(&mut s, |m| layer_part(m, wall, 0));
    let text = s.model.to_json().unwrap();
    let file: Value = serde_json::from_str(&text).unwrap();
    // A field of a part this BIMCraft doesn't know is left out and named, as any element's.
    let mut later = file.clone();
    later["elements"][id.to_string()]["weathering_index"] = json!(7);
    let (m, left_out) = Model::read(&later.to_string()).unwrap();
    assert_eq!(left_out, [format!("/elements/{id}/weathering_index")]);
    assert_eq!(m.elements, s.model.elements);
    // What is no part at all is refused as a hostile element is, with its id.
    let mut f = file.clone();
    f["elements"][id.to_string()] = json!({"category": "part", "host": "not a guid"});
    let e = Model::read(&f.to_string()).unwrap_err();
    assert!(e.contains(&format!("element {id}")), "{e}");
}

// ---------- what a part is of its host now ----------

#[test]
fn a_part_whose_recipe_no_longer_applies_is_in_conflict_and_says_what_to_fix() {
    let (mut s, wall) = historic();
    let [outer, core, inner] = three(&mut s, wall);
    let conflict = |s: &Session, id: Id| s.model.part_conflict(part(&s.model, id));
    assert!([outer, core, inner].iter().all(|id| conflict(&s, *id).is_none()));
    // The wall given another type: its parts are layers of the type it was of.
    run(&mut s, "modify", json!({"id": wall, "type": "Generic - 200mm"}));
    assert_eq!(s.model.check(), Ok(()), "a conflict is the part's to report, never the model's to refuse");
    assert_eq!(
        conflict(&s, core).unwrap(),
        format!(
            "it is layer 2 of wall type Historic - 500mm, and wall {wall} is of wall type `Generic - 200mm` now, which has no such \
             layer: say which layer of that type it is now (`part` with `layer`, null for all of the wall), give the wall its type \
             back, or delete it"
        )
    );
    let one = shown(&mut s, core);
    assert!(one["conflict"].is_string() && one.get("layer").is_none() && one.get("thickness").is_none(), "{one}");
    // A part of all of the wall has no layer to lose.
    let whole = put(&mut s, |m| BuildingPart::new(m.guid(wall), Source::Whole));
    assert_eq!((conflict(&s, whole), &shown(&mut s, whole)["thickness"]), (None, &json!(200.0)));
    // Its type given back, they are what they were, and the part of all of it is the one too many.
    run(&mut s, "modify", json!({"id": wall, "type": "Historic - 500mm"}));
    assert_eq!(conflict(&s, core), None);
    assert!(conflict(&s, whole).is_some_and(|c| c.contains("would be counted twice with them")));
    run(&mut s, "delete", json!({"ids": [whole]}));
    // The type losing its last layer: the part of it is in conflict, the others follow the two that stay.
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Historic - 500mm", "layers": [
            {"function": "finish", "material": "Lime Plaster", "thickness": 20},
            {"function": "structure", "material": "Rubble Masonry", "thickness": 480},
        ]}),
    );
    assert_eq!(shown(&mut s, core)["thickness"], 480.0);
    let said = conflict(&s, inner).unwrap();
    assert_eq!(
        said,
        format!(
            "wall type `Historic - 500mm`, which wall {wall} is of, hasn't the layer it was made of: say which layer of that type \
             it is now (`part` with `layer`, null for all of the wall), or delete it"
        )
    );
    // A layer as thin as nothing (a membrane) has nothing to it.
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Historic - 500mm", "layers": [
            {"function": "membrane", "thickness": 0},
            {"function": "structure", "material": "Rubble Masonry", "thickness": 500},
        ]}),
    );
    let said = conflict(&s, outer).unwrap();
    assert!(said.starts_with("layer 1 of its type has no thickness, so there is nothing of it"), "{said}");
    assert_eq!(s.model.check(), Ok(()));
    // A curtain wall draws its panels and mullions, no layers.
    run(&mut s, "modify", json!({"id": wall, "type": "Curtain Wall", "location": "exterior-finish"}));
    assert!(conflict(&s, core).is_some_and(|c| c.contains("is a curtain wall now")));
    assert_eq!(s.model.check(), Ok(()));
}

/// A wall type's layers, for `type`: what each does, its material and its thickness.
fn table(layers: &[(&str, &str, f64)]) -> Value {
    layers.iter().map(|(function, material, t)| json!({"function": function, "material": material, "thickness": t})).collect()
}

#[test]
fn a_layer_added_to_a_type_or_taken_out_of_it_leaves_the_others_parts_theirs() {
    let (mut s, wall) = historic();
    let (ext, core, int) = (("finish", "Lime Plaster", 20.0), ("structure", "Rubble Masonry", 460.0), ("finish", "Lime Plaster", 15.0));
    let edit = |s: &mut Session, layers: Value| run(s, "type", json!({"category": "wall", "name": "Historic - 500mm", "layers": layers}));
    edit(&mut s, table(&[ext, core, int]));
    let ids = three(&mut s, wall);
    // What each part is now: its layer's place and thickness, none in conflict.
    let now = |s: &Session| ids.map(|id| s.model.part_layer(part(&s.model, id)).ok().flatten().map(|(k, l)| (k + 1, l.thickness)));
    let was = [Some((1, 20.0)), Some((2, 460.0)), Some((3, 15.0))];
    assert_eq!(now(&s), was);
    // The exterior plaster hacked off: its part says so, the masonry's and the interior plaster's are theirs still.
    edit(&mut s, table(&[core, int]));
    assert_eq!(now(&s), [None, Some((1, 460.0)), Some((2, 15.0))]);
    run(&mut s, "undo", json!({}));
    // A coat over it, and a membrane inside: neither is anyone's part yet.
    edit(&mut s, table(&[("finish", "Lime Plaster", 5.0), ext, core, ("membrane", "", 1.0), int]));
    assert_eq!(now(&s), [Some((2, 20.0)), Some((3, 460.0)), Some((5, 15.0))]);
    assert_eq!(made(&run(&mut s, "create_parts", json!({"id": wall}))).len(), 2);
    run(&mut s, "undo", json!({"count": 2}));
    // The same layers, each changed: the ones that stand where they stood.
    edit(&mut s, table(&[("finish", "Lime Plaster", 15.0), ("structure", "Lime Plaster", 400.0), ("finish", "Lime Plaster", 20.0)]));
    assert_eq!(now(&s), [Some((1, 15.0)), Some((2, 400.0)), Some((3, 20.0))]);
    run(&mut s, "undo", json!({}));
    // A layer named by its GUID is that one wherever it is put, and no other takes it.
    let guids = layers(&s.model, "Historic - 500mm");
    let mut named = table(&[("finish", "Rubble Masonry", 30.0), core]);
    named[0]["guid"] = json!(guids[1]);
    edit(&mut s, named);
    let here = layers(&s.model, "Historic - 500mm");
    assert!(here[0] == guids[1] && here[1] != guids[1], "{here:?} of {guids:?}");
    assert_eq!(now(&s)[1], Some((1, 30.0)));
}

#[test]
fn parts_brought_where_the_project_has_their_type_are_of_its_layers() {
    let (mut s, wall) = historic();
    let ids = three(&mut s, wall);
    leave_out(&mut s, ids[1]);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wall.bimc");
    run(&mut s, "save", json!({"path": path}));
    let clip = run(&mut s, "copy_to_clipboard", json!({"ids": [wall], "view": 100000}))["clipboard"].clone();
    let parts = |s: &Session| -> Vec<BuildingPart> {
        s.model.elements.values().filter_map(|e| if let Element::Part(p) = e { Some(p.clone()) } else { None }).collect()
    };
    // Another project's type of that name, made there: the same layers, each with a GUID of its own.
    for (command, p) in [("paste", json!({"clipboard": clip, "view": 100000, "by": [0, 0]})), ("insert", json!({"path": path}))] {
        let (mut to, own) = historic();
        run(&mut to, command, p);
        let came = parts(&to);
        let here = layers(&to.model, "Historic - 500mm").into_iter().map(Source::Layer).collect::<Vec<_>>();
        assert_eq!(came.iter().map(|p| p.source).collect::<Vec<_>>(), here, "{command}");
        assert_eq!((came[1].excluded, came[0].excluded, to.model.parts_of(own).len()), (true, false, 0));
        assert!(came.iter().all(|p| to.model.part_quantities(p).is_ok()), "{command}");
    }
    // One of other layers has none that is the plaster: the part comes, and says so without saying that a layer went.
    let (mut to, _) = historic();
    let layers = table(&[("structure", "Rubble Masonry", 500.0)]);
    run(&mut to, "type", json!({"category": "wall", "name": "Historic - 500mm", "layers": layers}));
    run(&mut to, "insert", json!({"path": path}));
    let said: Vec<Option<String>> = parts(&to).iter().map(|p| to.model.part_quantities(p).err()).collect();
    assert_eq!(said[1], None, "the masonry is the masonry");
    for k in [0, 2] {
        assert!(
            said[k].as_ref().is_some_and(|e| e.contains("`Historic - 500mm`") && e.contains("hasn't the layer it was made of")),
            "{said:?}"
        );
    }
}

#[test]
fn a_listing_shows_what_a_part_is_now_beside_what_it_holds() {
    let (mut s, wall) = historic();
    let id = put(&mut s, |m| layer_part(m, wall, 0));
    let core = put(&mut s, |m| layer_part(m, wall, 1));
    let listed = run(&mut s, "elements", json!({"category": "part"}));
    let one = &listed["elements"][0];
    assert_eq!(one["id"], id);
    assert_eq!((&one["host_category"], &one["layer"], &one["function"]), (&json!("wall"), &json!(1), &json!("finish")));
    assert_eq!((&one["material"], &one["own_material"], &one["thickness"]), (&json!("Lime Plaster"), &json!(false), &json!(20.0)));
    assert!(one.get("conflict").is_none());
    let other = &listed["elements"][1];
    assert_eq!((&other["id"], &other["layer"]), (&json!(core), &json!(2)));
    // `modify` changes a part as any element: its own material, which the listing then shows as what it is made of.
    run(&mut s, "modify", json!({"id": core, "material": "Lime Plaster"}));
    let one = shown(&mut s, core);
    assert_eq!((&one["material"], &one["own_material"]), (&json!("Lime Plaster"), &json!(true)));
    // In conflict, it says so, and is no layer of the type its wall is of now.
    run(&mut s, "modify", json!({"id": wall, "type": "Generic - 200mm"}));
    let one = shown(&mut s, id);
    assert!(one["conflict"].as_str().unwrap().contains("which has no such layer"), "{one}");
    assert!(one.get("thickness").is_none() && one.get("layer").is_none(), "{one}");
}

// ---------- a part's values by name ----------

/// The historic wall and a plain one beside it, each taken apart, and what a survey says of the first one's parts, in project
/// parameters of parts (`Unit` and `Period`): the session, the historic wall, its three parts, exterior plaster first, and the plain
/// wall's one.
fn surveyed() -> (Session, Id, [Id; 3], Id) {
    let (mut s, wall) = historic();
    let plain = run(&mut s, "wall", json!({"points": [[0, 5000], [4000, 5000]], "type": "Generic - 200mm"}))["ids"][0].as_u64().unwrap();
    let ids = three(&mut s, wall);
    let whole = put(&mut s, |m| BuildingPart::new(m.guid(plain), Source::Whole));
    for name in ["Unit", "Period"] {
        run(&mut s, "parameter", json!({"name": name, "categories": ["parts"]}));
    }
    run(&mut s, "modify", json!({"id": ids[0], "params": {"Unit": "USR 3", "Period": "18th century"}}));
    run(&mut s, "modify", json!({"id": ids[1], "params": {"Unit": "USM 1", "Period": "Late medieval"}}));
    (s, wall, ids, whole)
}

#[test]
fn a_parts_values_are_fields_read_by_name_as_any_elements() {
    let (s, wall, ids, whole) = surveyed();
    let m = &s.model;
    let fields = schedule::fields(m, "part");
    let names: Vec<&str> = fields.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "Id",
            "Host",
            "Host Category",
            "Host Type",
            "Level",
            "Layer",
            "Function",
            "Material",
            "Thickness",
            "Net Area",
            "Net Volume",
            "Mass",
            "Excluded",
            "Conflict",
            "Count",
            "Phase Created",
            "Phase Demolished",
            "Design Option",
            "Period",
            "Unit",
            "Elevation from Level",
        ]
    );
    let kind = |name: &str| fields.iter().find(|(n, _)| n == name).unwrap().1;
    assert_eq!([kind("Unit"), kind("Layer"), kind("Thickness"), kind("Excluded")], [Kind::Text, Kind::Number, Kind::Length, Kind::YesNo]);
    // Each value as a schedule would show it; none where the part has none.
    let text = |id: Id, name: &str| schedule::field_text(m, id, name);
    let of = |id: Id, names: &[&str]| -> Vec<Option<String>> { names.iter().map(|n| text(id, n)).collect() };
    let some = |values: &[&str]| -> Vec<Option<String>> { values.iter().map(|v| Some(v.to_string())).collect() };
    assert_eq!(of(ids[0], &["Unit", "Period"]), some(&["USR 3", "18th century"]));
    assert_eq!(
        of(ids[0], &["Host", "Host Category", "Host Type", "Level", "Layer", "Function", "Material"]),
        some(&[&wall.to_string(), "wall", "Historic - 500mm", "Level 1", "1", "finish", "Lime Plaster"])
    );
    assert_eq!(of(ids[0], &["Thickness", "Excluded"]), some(&["20", "No"]));
    assert_eq!(of(ids[0], &["Conflict", "Phase Demolished"]), [None, None]);
    assert_eq!(of(ids[2], &["Unit", "Period"]), [None, None], "nobody said: none");
    // A part of all of a plain wall: no layer, no function, no material its type names.
    assert_eq!(of(whole, &["Layer", "Function", "Material", "Thickness"]), [None, None, None, Some("200".into())]);
    assert_eq!(text(wall, "Unit"), None, "a wall has no such field");
    // A name a part has of its own is no name for a project parameter of parts.
    let mut t = s.clone();
    let e = fails(&mut t, "parameter", json!({"name": "Net Area", "categories": ["part"]}));
    assert!(e.contains("parts have a `Net Area` of their own; name it otherwise"), "{e}");
}

#[test]
fn rules_pick_parts_by_their_values() {
    let (mut s, wall, ids, whole) = surveyed();
    let parts = ["part".to_string()];
    let rule = |field: &str, op: Op, value: Value| Filter { field: field.into(), op, value, ..Filter::default() };
    let picked = |m: &Model, rules: &[Filter]| -> Vec<Id> { schedule::picks(m, &parts, rules).into_iter().collect() };
    let m = &s.model;
    assert_eq!(picked(m, &[]), [ids[0], ids[1], ids[2], whole]);
    assert_eq!(picked(m, &[rule("Unit", Op::Equals, json!("usr 3"))]), [ids[0]]);
    assert_eq!(picked(m, &[rule("Period", Op::HasValue, Value::Null)]), [ids[0], ids[1]]);
    assert_eq!(picked(m, &[rule("Layer", Op::GreaterOrEqual, json!(2))]), [ids[1], ids[2]]);
    assert_eq!(picked(m, &[rule("Layer", Op::HasNoValue, Value::Null)]), [whole]);
    assert_eq!(picked(m, &[rule("Period", Op::Contains, json!("medieval"))]), [ids[1]]);
    assert_eq!(picked(m, &[rule("Unit", Op::BeginsWith, json!("US")), rule("Thickness", Op::Greater, json!(100))]), [ids[1]]);
    assert_eq!(picked(m, &[rule("Host", Op::Equals, json!(wall)), rule("Function", Op::Equals, json!("structure"))]), [ids[1]]);
    assert_eq!(picked(m, &[rule("Thickness", Op::Less, json!(100))]), [ids[0], ids[2]]);
    assert_eq!(picked(m, &[rule("Conflict", Op::HasValue, Value::Null)]), Vec::<Id>::new());
    // Sound rules name a part's fields and compare what they hold.
    assert_eq!(schedule::check_rules(m, &parts, &[rule("Layer", Op::Greater, json!(2))]), Ok(()));
    let e = schedule::check_rules(m, &parts, &[rule("Colour", Op::Equals, json!("red"))]).unwrap_err();
    assert!(e.contains("`Colour` isn't a field of parts; there are: Id, Host, Host Category"), "{e}");
    let e = schedule::check_rules(m, &parts, &[rule("Layer", Op::Contains, json!("4"))]).unwrap_err();
    assert!(e.contains("it holds a number, and only text contains, begins or ends"), "{e}");
    // The wall given another type: its parts are in conflict, and a rule finds them by it.
    run(&mut s, "modify", json!({"id": wall, "type": "Generic - 200mm"}));
    assert_eq!(picked(&s.model, &[rule("Conflict", Op::HasValue, Value::Null)]), ids);
    assert_eq!(picked(&s.model, &[rule("Thickness", Op::HasValue, Value::Null)]), [whole]);
    assert!(schedule::field_text(&s.model, ids[0], "Conflict").is_some_and(|c| c.contains("which has no such layer")));
}

#[test]
fn filter_on_a_selection_groups_parts_by_their_values_and_a_part_reads_its_hosts_phase() {
    let (mut s, wall, ids, whole) = surveyed();
    let all = json!([ids[0], ids[1], ids[2], whole]);
    let by = run(&mut s, "filter_selection", json!({"ids": all, "by": "Period"}));
    assert_eq!(
        by["groups"],
        json!([
            {"value": "18th century", "count": 1, "ids": [ids[0]]},
            {"value": "Late medieval", "count": 1, "ids": [ids[1]]},
            {"value": "", "count": 2, "ids": [ids[2], whole]},
        ])
    );
    assert!(by["fields"].as_array().unwrap().contains(&json!("Net Volume")));
    let kept = run(&mut s, "filter_selection", json!({"ids": all, "by": "Material", "keep": ["Lime Plaster"]}));
    assert_eq!(kept["ids"], json!([ids[0], ids[2]]));
    // With their wall, what they share with it: its level, a thickness, its phases, and how high it is over its level.
    let mixed = run(&mut s, "filter_selection", json!({"ids": [wall, ids[0]]}));
    assert_eq!(
        mixed["fields"],
        json!(["Category", "Id", "Level", "Thickness", "Phase Created", "Phase Demolished", "Design Option", "Elevation from Level"])
    );
    // A part with no phase of its own reads its host's, as a door its wall's; its own, once it has one.
    run(&mut s, "modify", json!({"id": wall, "params": {"Phase Demolished": "New Construction"}}));
    assert_eq!(schedule::field_text(&s.model, ids[0], "Phase Demolished").as_deref(), Some("New Construction"));
    assert_eq!(schedule::field_text(&s.model, whole, "Phase Demolished"), None);
    assert_eq!(schedule::field_text(&s.model, ids[0], "Phase Created").as_deref(), Some("Existing"));
    // A project parameter for parts is a field of theirs too.
    run(&mut s, "parameter", json!({"name": "Surveyed By", "categories": ["parts"]}));
    run(&mut s, "modify", json!({"id": ids[1], "params": {"Surveyed By": "A. Rossi"}}));
    assert_eq!(schedule::field_text(&s.model, ids[1], "Surveyed By").as_deref(), Some("A. Rossi"));
    let picked = schedule::picks(
        &s.model,
        &["part".to_string()],
        &[Filter { field: "Surveyed By".into(), op: Op::HasValue, value: Value::Null, ..Filter::default() }],
    );
    assert_eq!(picked.into_iter().collect::<Vec<_>>(), [ids[1]]);
}

#[test]
fn a_schedule_of_parts_has_a_row_for_each_but_the_excluded() {
    let (mut s, wall, ids, whole) = surveyed();
    let fields = json!(["Id", "Unit", "Layer", "Thickness"]);
    let r = run(&mut s, "schedule", json!({"name": "Units", "category": "parts", "fields": fields, "sort": ["Id"]}));
    assert_eq!(
        r["rows"],
        json!([
            [ids[0] as f64, "USR 3", 1, 20.0],
            [ids[1] as f64, "USM 1", 2, 460.0],
            [ids[2] as f64, null, 3, 20.0],
            [whole as f64, null, null, 200.0]
        ]),
        "no layer: nothing, never 0"
    );
    // An excluded part is left out, unless the schedule filters by it.
    run(&mut s, "modify", json!({"id": ids[1], "excluded": true}));
    assert_eq!(run(&mut s, "schedule", json!({"name": "Units"}))["rows"].as_array().unwrap().len(), 3);
    let filters = json!([{"field": "Excluded", "op": "equals", "value": true}]);
    let r = run(&mut s, "schedule", json!({"name": "Left out", "category": "parts", "fields": ["Id"], "filters": filters}));
    assert_eq!(r["rows"], json!([[ids[1] as f64]]));
    // Of its host's type, which an edit of the type changes: the table kept for a view reads it again.
    let id = crate::schedule::named(&s.model, "Units").unwrap();
    let Some(Element::Schedule(sc)) = s.model.elements.get(id).cloned() else { panic!("no schedule") };
    assert_eq!(schedule::table_kept(&s.model, Some(id), &sc).unwrap().rows[0][3], json!(20.0));
    let mut m = (*s.model).clone();
    m.types.wall.get_mut("Historic - 500mm").unwrap().layers[0].thickness = 35.0;
    assert_eq!(schedule::table_kept(&m, Some(id), &sc).unwrap().rows[0][3], json!(35.0));
    // One in conflict is listed, and says so.
    run(&mut s, "modify", json!({"id": wall, "type": "Generic - 200mm"}));
    let r =
        run(&mut s, "schedule", json!({"name": "Broken", "category": "parts", "fields": ["Id", "Thickness", "Conflict"], "sort": ["Id"]}));
    assert_eq!((&r["rows"][0][0], &r["rows"][0][1]), (&json!(ids[0] as f64), &Value::Null));
    assert!(r["rows"][0][2].as_str().is_some_and(|c| c.contains("which has no such layer")), "{r}");
}

#[test]
fn a_multi_category_schedule_counts_an_element_and_not_its_parts_again() {
    let (mut s, ..) = surveyed();
    assert!(schedule::categories().contains(&"part") && !schedule::built().contains(&"part"));
    let r = run(&mut s, "schedule", json!({"name": "All", "category": "multicategory", "fields": ["Category", "Count"]}));
    assert_eq!(r["rows"], json!([["wall", 1.0], ["wall", 1.0]]));
    let e = fails(&mut s, "schedule", json!({"name": "Both", "category": "multicategory", "categories": ["walls", "parts"]}));
    assert!(e.contains("isn't a category a multi-category schedule lists"), "{e}");
}

#[test]
fn a_part_cannot_bring_back_a_component_left_out_of_a_paste() {
    let (mut s, wall) = historic();
    run(
        &mut s,
        "family",
        json!({"name": "Plaque", "category": "generic", "types": {"A": {}}, "options": {"work_plane_based": true},
            "forms": [{"profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]], "to": 50}]}),
    );
    let face = json!({"face": {"element": wall, "face": "exterior"}});
    let plaque = id_of(&run(&mut s, "component", json!({"family": "Plaque", "host": face, "at": [2000, 0, 1500]})));
    run(&mut s, "create_parts", json!({"id": plaque}));
    let clip = run(&mut s, "copy_to_clipboard", json!({"ids": [plaque], "view": 100000}));
    let mut other = Session::new();
    let before = other.model.clone();
    let result = other.execute("paste", &json!({"clipboard": clip["clipboard"], "view": 100000, "by": [0, 5000]}));
    let reason = result.expect_err("the plaque was copied without its wall");
    assert!(reason.contains("nothing was pasted"), "{reason}");
    assert_eq!(*other.model, *before);
}
