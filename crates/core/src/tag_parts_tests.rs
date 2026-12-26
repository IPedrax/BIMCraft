//! Material tags: a layer or a face, what it says, where its leader ends, and what a changed type does to it.
use crate::engine::Session;
use crate::geom::P2;
use crate::ids::{Guid, Id};
use crate::model::{Element, Tag};
use crate::render;
use serde_json::{Value, json};

fn run(s: &mut Session, command: &str, params: Value) -> Value {
    s.execute(command, &params).unwrap_or_else(|e| panic!("{command} {params}: {e}"))
}

fn layer(function: &str, material: &str, thickness: f64) -> Value {
    json!({"function": function, "material": material, "thickness": thickness})
}

fn typed(s: &mut Session, category: &str, layers: Value) {
    run(s, "type", json!({"category": category, "name": "T", "layers": layers}));
}

/// A wall 6 m along x, 100 mm of brick outside (north), 140 of timber and 15 of plaster, a floor under it of concrete under plaster, and a
/// section across both looking west. The wall, the floor and the section.
fn house(s: &mut Session) -> (Id, Id, Id) {
    typed(s, "wall", json!([layer("finish", "Brick", 100.0), layer("structure", "Timber", 140.0), layer("finish", "Plaster", 15.0)]));
    typed(s, "floor", json!([layer("finish", "Plaster", 20.0), layer("structure", "Concrete", 200.0)]));
    let wall = run(s, "wall", json!({"points": [[0, 0], [6000, 0]], "type": "T"}))["ids"][0].as_u64().unwrap();
    let floor = run(s, "floor", json!({"boundary": [[0, -3000], [6000, -3000], [6000, 0], [0, 0]], "type": "T"}))["id"].as_u64().unwrap();
    let section = run(s, "section", json!({"name": "Across", "start": [3000, 3000], "end": [3000, -4000]}))["id"].as_u64().unwrap();
    (wall, floor, section)
}

fn tag(s: &Session, id: Id) -> &Tag {
    match s.model.elements.get(id) {
        Some(Element::Tag(t)) => t,
        e => panic!("{id} is no tag: {e:?}"),
    }
}

fn says(s: &Session, id: Id) -> String {
    s.model.tag_text(tag(s, id))
}

/// Where tag `id`'s leader ends, in its view.
fn end(s: &Session, id: Id) -> P2 {
    let t = tag(s, id);
    s.model.tag_end(t, s.model.tag_anchor(t).unwrap())
}

fn guids(s: &Session, category: &str) -> Vec<Guid> {
    s.model.type_layers(category, "T").iter().map(|l| l.guid).collect()
}

#[test]
fn a_click_in_a_cut_wall_tags_the_layer_there_with_a_leader_to_its_middle() {
    let mut s = Session::new();
    let (wall, _, _) = house(&mut s);
    let w = s.model.wall(wall).unwrap().clone();
    let bounds = crate::walls::boundaries(&s.model, &w);
    let of = guids(&s, "wall");
    for (k, material) in ["Brick", "Timber", "Plaster"].into_iter().enumerate() {
        let mid = (bounds[k] + bounds[k + 1]) / 2.0;
        // Near one side of the layer: the leader ends in its middle.
        let v = run(&mut s, "tag", json!({"ids": [wall], "material": true, "at": [2000, bounds[k] - 3.0]}));
        assert_eq!(v["materials"], json!([material]));
        let id = v["ids"][0].as_u64().unwrap();
        assert_eq!((says(&s, id).as_str(), tag(&s, id).part), (material, Some(of[k])));
        assert!(end(&s, id).dist(P2(2000.0, mid)) < 0.01, "{material}: {:?}, not {mid}", end(&s, id));
    }
    // None of them is the wall's own tag: Tag All still finds it without one.
    let v = run(&mut s, "tag", json!({"category": "wall"}));
    assert_eq!(v["ids"].as_array().unwrap().len(), 1);
}

#[test]
fn in_a_section_a_walls_and_a_floors_layers_are_tagged_off_to_the_nearer_side_one_under_another() {
    let mut s = Session::new();
    let (wall, floor, section) = house(&mut s);
    // Along the section's line, from 3 m north of the wall.
    let w = s.model.wall(wall).unwrap().clone();
    let bounds: Vec<f64> = crate::walls::boundaries(&s.model, &w).into_iter().map(|b| 3000.0 - b).collect();
    let mut heads: Vec<(P2, Id)> = Vec::new();
    for (k, material) in ["Brick", "Timber", "Plaster"].into_iter().enumerate() {
        let at = (bounds[k] + bounds[k + 1]) / 2.0;
        let v = run(&mut s, "tag", json!({"ids": [wall], "view": section, "material": true, "at": [at, 1500]}));
        assert_eq!(v["materials"], json!([material]));
        let id = v["ids"][0].as_u64().unwrap();
        assert!(end(&s, id).dist(P2(at, 1500.0)) < 0.01, "{material}: {:?}", end(&s, id));
        let head = s.model.tag_head(tag(&s, id)).unwrap().1;
        assert!(head.0 < bounds[0] || head.0 > bounds[3], "{material}: its words {head:?} are off the wall");
        heads.push((head, id));
    }
    // Brick is by the outside, plaster by the inside.
    assert!(heads[0].0.0 < bounds[0] && heads[2].0.0 > bounds[3], "{heads:?}");
    // Another of the brick at the same height goes under or over the first, not on it.
    let again = run(&mut s, "tag", json!({"ids": [wall], "view": section, "material": true, "at": [(bounds[0] + bounds[1]) / 2.0, 1500]}));
    let id = again["ids"][0].as_u64().unwrap();
    let head = s.model.tag_head(tag(&s, id)).unwrap().1;
    assert!((head.0 - heads[0].0.0).abs() < 1e-3 && (head.1 - heads[0].0.1).abs() > 100.0, "{head:?} by {:?}", heads[0]);
    // A floor's, by height.
    for (z, material) in [(-10.0, "Plaster"), (-120.0, "Concrete")] {
        let v = run(&mut s, "tag", json!({"ids": [floor], "view": section, "material": true, "at": [4500, z]}));
        assert_eq!(v["materials"], json!([material]));
        let id = v["ids"][0].as_u64().unwrap();
        assert!(end(&s, id).dist(P2(4500.0, z)) < 0.01, "{material}: {:?}", end(&s, id));
        let pixels = render::section_fit(&s.model, section, 1200, 800);
        assert!(render::section(&s.model, section, pixels).owners.contains(&Some(id)), "{material}: drawn");
    }
}

#[test]
fn a_layer_made_thicker_or_moved_keeps_its_tag_in_its_middle() {
    let mut s = Session::new();
    let (wall, _, _) = house(&mut s);
    let brick = guids(&s, "wall")[0];
    let id = run(&mut s, "tag", json!({"ids": [wall], "layer": brick, "at": [1000, 0]}))["ids"][0].as_u64().unwrap();
    typed(
        &mut s,
        "wall",
        json!([
            layer("finish", "Plaster", 30.0),
            layer("finish", "Brick", 200.0),
            layer("structure", "Timber", 140.0),
            layer("finish", "Plaster", 15.0)
        ]),
    );
    assert_eq!((says(&s, id).as_str(), tag(&s, id).part), ("Brick", Some(brick)));
    let w = s.model.wall(wall).unwrap();
    let b = crate::walls::boundaries(&s.model, w);
    assert!(end(&s, id).dist(P2(1000.0, (b[1] + b[2]) / 2.0)) < 0.01, "{:?} in {b:?}", end(&s, id));
}

#[test]
fn another_type_gives_the_tag_the_same_layer_or_says_that_it_names_another_or_none() {
    let mut s = Session::new();
    let (wall, _, _) = house(&mut s);
    let of = guids(&s, "wall");
    let at = |s: &mut Session, k: usize| run(s, "tag", json!({"ids": [wall], "layer": of[k], "at": [1000, 0]}))["ids"][0].as_u64().unwrap();
    let (brick, timber, plaster) = (at(&mut s, 0), at(&mut s, 1), at(&mut s, 2));
    // Timber as sheathing here, and no brick or plaster but one finish of concrete.
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Other", "layers": [layer("substrate", "Timber", 20.0), layer("structure", "Concrete", 200.0)]}),
    );
    let v = run(&mut s, "modify", json!({"id": wall, "type": "Other"}));
    assert_eq!(says(&s, timber), "Timber", "the only one of its material, whatever it does");
    for lost in [brick, plaster] {
        assert_eq!(says(&s, lost), "?");
        assert!(s.model.tag_lost_part(tag(&s, lost)));
        assert!(v["now_names"].as_array().unwrap().contains(&json!({"tag": lost, "material": null})), "{v}");
    }
    // They are what Check Tags says are empty.
    let level = s.model.levels()[0].0;
    let found = crate::tag_spots::check(&s.model, level, false);
    assert!(found.empty.contains(&brick) && found.empty.contains(&plaster), "{found:?}");
    // Back to the first type, they name what they did.
    run(&mut s, "modify", json!({"id": wall, "type": "T"}));
    assert_eq!([brick, timber, plaster].map(|id| says(&s, id)), ["Brick", "Timber", "Plaster"]);
}

#[test]
fn a_type_for_materials_says_their_parameters_and_an_elevation_tags_the_face_it_sees() {
    let mut s = Session::new();
    let (wall, _, _) = house(&mut s);
    run(&mut s, "material", json!({"name": "Brick", "parameters": {"Mark": "BR-1"}}));
    run(
        &mut s,
        "tag_type",
        json!({"name": "Finish", "of": "material", "parts": [{"parameter": "Mark", "suffix": " -"}, {"parameter": "Name"}]}),
    );
    let north = run(&mut s, "elevation", json!({"name": "North", "start": [6000, 3000], "end": [0, 3000], "depth": 9000}))["id"].clone();
    let south = run(&mut s, "elevation", json!({"name": "South", "start": [0, -5000], "end": [6000, -5000], "depth": 9000}))["id"].clone();
    let on = |s: &mut Session, view: &Value| {
        run(s, "tag", json!({"ids": [wall], "view": view, "type": "Finish", "at": [2000, 1200]}))["ids"][0].as_u64().unwrap()
    };
    let (n, so) = (on(&mut s, &north), on(&mut s, &south));
    assert_eq!((says(&s, n).as_str(), says(&s, so).as_str()), ("BR-1 - Brick", "Plaster"));
    assert_eq!(end(&s, n), P2(2000.0, 1200.0));
    // Painted, it says the paint.
    run(&mut s, "paint", json!({"id": wall, "face": "exterior", "material": "Concrete"}));
    assert_eq!((says(&s, n).as_str(), says(&s, so).as_str()), ("Concrete", "Plaster"));
    // Turned round, it says what is seen there now.
    run(&mut s, "flip", json!({"ids": [wall]}));
    assert_eq!((says(&s, n).as_str(), says(&s, so).as_str()), ("Plaster", "Concrete"));
    let field = s.execute("tag_type", &json!({"name": "Bad", "of": "material", "parts": [{"parameter": "Height"}]})).unwrap_err();
    assert!(field.contains("has no field `Height`"), "{field}");
}

#[test]
fn a_point_just_off_a_cut_wall_names_its_nearest_layer_and_one_farther_off_nothing() {
    let mut s = Session::new();
    let (wall, floor, section) = house(&mut s);
    let w = s.model.wall(wall).unwrap().clone();
    let bounds = crate::walls::boundaries(&s.model, &w);
    let (out, inside) = (bounds[0].max(bounds[3]), bounds[0].min(bounds[3]));
    // 6 mm off either side, in a plan and in a section.
    for (y, material) in [(inside - 6.0, "Plaster"), (out + 6.0, "Brick")] {
        let v = run(&mut s, "tag", json!({"ids": [wall], "material": true, "at": [2000, y]}));
        assert_eq!(v["materials"], json!([material]));
        assert!(tag(&s, v["ids"][0].as_u64().unwrap()).part.is_some());
        let v = run(&mut s, "tag", json!({"ids": [wall], "view": section, "material": true, "at": [3000.0 - y, 1500]}));
        assert_eq!(v["materials"], json!([material]));
    }
    // Just over its top and under its foot, the layer there, and the leader ends in it.
    let top = s.model.top_z(&w);
    for (z, k, material) in [(top + 50.0, 1, "Timber"), (top + 90.0, 2, "Plaster"), (-50.0, 0, "Brick")] {
        let mid = 3000.0 - (bounds[k] + bounds[k + 1]) / 2.0;
        let v = run(&mut s, "tag", json!({"ids": [wall], "view": section, "material": true, "at": [mid, z]}));
        assert_eq!(v["materials"], json!([material]), "at {z}");
        let id = v["ids"][0].as_u64().unwrap();
        assert!(tag(&s, id).part.is_some() && (0.0..=top).contains(&end(&s, id).1), "{:?}", end(&s, id));
    }
    let mut no = |p: Value, why: &str| {
        let e = s.execute("tag", &p).unwrap_err();
        assert!(e.contains(why), "{p}: {e}");
    };
    no(json!({"ids": [wall], "material": true, "at": [2000, 900]}), "isn't there");
    no(json!({"ids": [wall], "view": section, "material": true, "at": [1500, 1500]}), "isn't there");
    // Over its top, and past its end.
    no(json!({"ids": [wall], "view": section, "material": true, "at": [3000, 9000]}), "isn't there");
    no(json!({"ids": [wall], "material": true, "at": [9000, 0]}), "cuts none of its layers there");
    // Nowhere said, it is no one layer.
    no(json!({"ids": [wall], "material": true}), "say which");
    no(json!({"ids": [wall], "view": section, "material": true}), "say which");
    no(json!({"ids": [wall, floor], "view": section, "material": true, "at": [3000, 1500]}), "one element");
}

#[test]
fn a_view_that_does_not_see_a_wall_does_not_tag_its_material() {
    let mut s = Session::new();
    house(&mut s);
    // Behind the section's line, which looks east.
    let behind = run(&mut s, "wall", json!({"points": [[1000, -500], [1000, -2500]], "type": "T"}))["ids"][0].as_u64().unwrap();
    let section = run(&mut s, "section", json!({"name": "East", "start": [3000, 3000], "end": [3000, -4000]}))["id"].clone();
    let plain = s.execute("tag", &json!({"ids": [behind], "view": section})).unwrap_err();
    let material = s.execute("tag", &json!({"ids": [behind], "view": section, "material": true, "at": [4500, 1500]})).unwrap_err();
    assert!(plain.contains("doesn't see") && material.contains("doesn't see"), "{plain} / {material}");
}

#[test]
fn several_notes_of_one_wall_are_not_tags_of_it_twice() {
    let mut s = Session::new();
    let (wall, _, _) = house(&mut s);
    let level = s.model.levels()[0].0;
    let of = guids(&s, "wall");
    for guid in &of {
        run(&mut s, "tag", json!({"ids": [wall], "layer": guid, "at": [1000, 0]}));
    }
    run(&mut s, "tag", json!({"ids": [wall]}));
    let twice = |s: &Session| crate::tag_spots::check(&s.model, level, false).twice;
    assert!(twice(&s).is_empty());
    run(&mut s, "tag", json!({"ids": [wall], "layer": of[0], "at": [5000, 0]}));
    assert_eq!(twice(&s), [wall]);
}

#[test]
fn an_assembly_turned_inside_out_and_a_tag_given_another_wall_keep_their_materials() {
    let mut s = Session::new();
    let (wall, _, _) = house(&mut s);
    let of = guids(&s, "wall");
    let tags: Vec<Id> =
        (of.iter()).map(|g| run(&mut s, "tag", json!({"ids": [wall], "layer": g, "at": [1000, 0]}))["ids"][0].as_u64().unwrap()).collect();
    let said = |s: &Session| tags.iter().map(|id| says(s, *id)).collect::<Vec<_>>();
    typed(&mut s, "wall", json!([layer("finish", "Plaster", 15.0), layer("structure", "Timber", 140.0), layer("finish", "Brick", 100.0)]));
    assert_eq!(said(&s), ["Brick", "Timber", "Plaster"]);
    // A wall of another type with plaster on both sides: the tag goes to the one on its side, not to nothing.
    let both = json!([layer("finish", "Plaster", 15.0), layer("structure", "Timber", 90.0), layer("finish", "Plaster", 15.0)]);
    run(&mut s, "type", json!({"category": "wall", "name": "In", "layers": both}));
    let other = run(&mut s, "wall", json!({"points": [[0, -6000], [6000, -6000]], "type": "In"}))["ids"][0].as_u64().unwrap();
    let last = s.model.type_layers("wall", "In").iter().map(|l| l.guid).collect::<Vec<_>>();
    typed(&mut s, "wall", json!([layer("finish", "Brick", 100.0), layer("structure", "Timber", 140.0), layer("finish", "Plaster", 15.0)]));
    run(&mut s, "modify", json!({"id": tags[2], "host": other}));
    assert_eq!((says(&s, tags[2]).as_str(), tag(&s, tags[2]).part), ("Plaster", Some(last[2])));
    let v = run(&mut s, "modify", json!({"id": tags[0], "host": other}));
    assert_eq!((says(&s, tags[0]).as_str(), &v["now_names"]), ("?", &json!([{"tag": tags[0], "material": null}])));
    // A part is one its host has.
    for part in [json!(5), json!(of[0])] {
        let e = s.execute("modify", &json!({"id": tags[2], "part": part})).unwrap_err();
        assert!(e.contains("has no layer"), "{e}");
    }
    let e = s.execute("modify", &json!({"id": tags[2], "part": null})).unwrap_err();
    assert!(e.contains("names a layer"), "{e}");
    run(&mut s, "modify", json!({"id": tags[2], "part": last[1]}));
    assert_eq!(says(&s, tags[2]), "Timber");
}

#[test]
fn what_has_no_layer_there_is_refused_with_what_to_do() {
    let mut s = Session::new();
    let (wall, floor, section) = house(&mut s);
    let e = s.execute("tag", &json!({"ids": [wall], "layer": 5})).unwrap_err();
    assert!(e.contains("has no layer 5") && e.contains("Timber"), "{e}");
    let e = s.execute("tag", &json!({"ids": [wall], "at": [0, 0]})).unwrap_err();
    assert!(e.contains("`material: true`"), "{e}");
    let e = s.execute("tag", &json!({"ids": [wall], "material": true, "type": "Wall Tag"})).unwrap_err();
    assert!(e.contains("not a material"), "{e}");
    // A plan sees the top of a floor, not its layers.
    let v = run(&mut s, "tag", json!({"ids": [floor], "material": true, "at": [3000, -1500]}));
    assert_eq!(v["materials"], json!(["Plaster"]));
    assert_eq!(tag(&s, v["ids"][0].as_u64().unwrap()).part, None);
    let concrete = guids(&s, "floor")[1];
    let v = run(&mut s, "tag", json!({"ids": [floor], "view": section, "layer": concrete}));
    assert_eq!(v["materials"], json!(["Concrete"]));
}

/// A family "Board", 25 mm out and 200 mm up from its origin, for a sweep or a fascia.
fn board(s: &mut Session) {
    run(
        s,
        "family",
        json!({"name": "Board", "category": "profile", "types": {"T": {}}, "profile": [{"start": [0, 0], "end": [25, 0]}, {"start": [25, 0], "end": [25, 200]},
               {"start": [25, 200], "end": [0, 200]}, {"start": [0, 200], "end": [0, 0]}]}),
    );
}

#[test]
fn a_walls_trim_is_tagged_by_its_own_material_and_the_leader_follows_it() {
    let mut s = Session::new();
    let (wall, _, section) = house(&mut s);
    board(&mut s);
    run(&mut s, "wall_sweep", json!({"walls": [wall], "profile": "Board", "type": "T", "height": 1000, "material": "Metal"}));
    let north = run(&mut s, "elevation", json!({"name": "North", "start": [6000, 3000], "end": [0, 3000], "depth": 9000}))["id"].clone();
    run(&mut s, "tag_type", json!({"name": "Finish", "of": "material", "parts": [{"parameter": "Name"}]}));
    let on = |s: &mut Session, view: &Value, at: [f64; 2]| {
        run(s, "tag", json!({"ids": [wall], "view": view, "type": "Finish", "at": at}))["ids"][0].as_u64().unwrap()
    };
    // Seen in an elevation, beside the wall's own face; cut in a section, and the brick behind it.
    let (seen, face) = (on(&mut s, &north, [2000.0, 1100.0]), on(&mut s, &north, [2000.0, 2000.0]));
    assert_eq!((says(&s, seen).as_str(), says(&s, face).as_str()), ("Metal", "Brick"));
    let w = s.model.wall(wall).unwrap().clone();
    let out = 3000.0 - crate::walls::boundaries(&s.model, &w)[0];
    let (cut, brick) = (on(&mut s, &json!(section), [out - 12.0, 1100.0]), on(&mut s, &json!(section), [out + 50.0, 1100.0]));
    assert_eq!((says(&s, cut).as_str(), says(&s, brick).as_str()), ("Metal", "Brick"));
    assert_eq!(end(&s, seen), P2(2000.0, 1100.0));
    // Put higher, both leaders go up to it.
    run(&mut s, "wall_sweep_set", json!({"wall": wall, "sweep": 0, "height": 1800}));
    for t in [seen, cut] {
        assert!((1800.0..=2000.0).contains(&end(&s, t).1), "{:?}", end(&s, t));
        assert_eq!(says(&s, t), "Metal");
    }
    // Taken away, its tags say so.
    let v = run(&mut s, "wall_sweep_remove", json!({"wall": wall, "sweep": 0}));
    assert_eq!(says(&s, seen), "?");
    assert!(v["now_names"].as_array().unwrap().contains(&json!({"tag": seen, "material": null})), "{v}");
    assert_eq!(says(&s, brick), "Brick");
}

#[test]
fn a_roofs_fascia_is_tagged_by_its_types_material() {
    let mut s = Session::new();
    board(&mut s);
    run(&mut s, "type", json!({"category": "fascia", "name": "Trim", "profile": "Board", "profile_type": "T", "material": "Metal"}));
    let roof = run(&mut s, "roof", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "slope": 30}))["id"].as_u64().unwrap();
    run(&mut s, "fascia", json!({"roof": roof, "type": "Trim"}));
    let south = run(&mut s, "elevation", json!({"name": "South", "start": [0, -2000], "end": [4000, -2000], "depth": 9000}))["id"].clone();
    let built = crate::fascia::built(&s.model, roof);
    let z = (built[0].bottom + built[0].top) / 2.0;
    let v = run(&mut s, "tag", json!({"ids": [roof], "view": south, "material": true, "at": [2000, z]}));
    assert_eq!(v["materials"], json!(["Metal"]));
}

#[test]
fn a_floors_layers_are_tagged_as_the_phase_of_the_view_has_them() {
    let mut s = Session::new();
    run(&mut s, "phase", json!({"name": "Renovation"}));
    let (_, floor, section) = house(&mut s);
    let later = run(&mut s, "section", json!({"name": "Later", "start": [2500, 3000], "end": [2500, -4000]}))["id"].as_u64().unwrap();
    run(&mut s, "graphics", json!({"view": section, "phase": "New Construction"}));
    run(&mut s, "graphics", json!({"view": later, "phase": "Renovation"}));
    let laid = json!([layer("finish", "Brick", 20.0), layer("structure", "Concrete", 200.0)]);
    run(&mut s, "floor_composition", json!({"id": floor, "phase": "Renovation", "layers": laid}));
    let ids: Vec<Id> = [(section, "Plaster"), (later, "Brick")]
        .into_iter()
        .map(|(view, material)| {
            let v = run(&mut s, "tag", json!({"ids": [floor], "view": view, "material": true, "at": [4500, -10]}));
            assert_eq!(v["materials"], json!([material]));
            v["ids"][0].as_u64().unwrap()
        })
        .collect();
    // An edit of something else leaves both what they were.
    run(&mut s, "level", json!({"name": "Attic", "elevation": 6000}));
    assert_eq!(ids.iter().map(|id| says(&s, *id)).collect::<Vec<_>>(), ["Plaster", "Brick"]);
    assert!(ids.iter().all(|id| !s.model.tag_lost_part(tag(&s, *id))));
}
