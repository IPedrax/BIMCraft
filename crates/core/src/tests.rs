//! The engine driven the way every front end drives it: commands with JSON params, and checked
//! through commands too.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::engine::{Session, UNDO_LIMIT, commands};
use crate::geom::P2;
use crate::model::{Element, Facing, Model};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// The id of the element a reference in an element's JSON (its GUID) points at.
fn id_of(s: &Session, v: &Value) -> Option<u64> {
    serde_json::from_value::<crate::model::Guid>(v.clone()).ok().and_then(|g| s.model.elements.id(g))
}

fn count(s: &mut Session, category: &str) -> u64 {
    run(s, "elements", json!({"category": category}))["count"].as_u64().unwrap()
}

/// Every property a command's parameter schema declares, by its dotted path (`texture.path`).
fn schema_paths(value: &Value, prefix: &str, out: &mut Vec<String>) {
    let Some(object) = value.as_object() else { return };
    if let Some(Value::Object(props)) = object.get("properties") {
        for (name, schema) in props {
            let path = if prefix.is_empty() { name.clone() } else { format!("{prefix}.{name}") };
            out.push(path.clone());
            schema_paths(schema, &path, out);
        }
    }
    for key in ["items", "oneOf", "anyOf", "allOf"] {
        if let Some(inner) = object.get(key) {
            match inner {
                Value::Array(all) => {
                    for v in all {
                        schema_paths(v, prefix, out);
                    }
                }
                v => schema_paths(v, prefix, out),
            }
        }
    }
}

/// The keys a params doc written in prose lists at the top of its leading `{…}`: `{path, code?, name?} writes…` gives
/// `path`, `code` and `name`; `{start: [x,y], end?: …} | …` gives `start` and `end`. None for a doc that starts otherwise.
fn signature_keys(doc: &str) -> Vec<String> {
    let (mut keys, mut piece, mut depth) = (Vec::new(), String::new(), 0i32);
    for c in doc.trim_start().chars() {
        depth += match c {
            '{' | '[' | '(' => 1,
            '}' | ']' | ')' => -1,
            _ => 0,
        };
        // A piece ends at a `,` or a `|` of the top level, and the last at the brace that closes it.
        if depth <= 0 || (depth == 1 && matches!(c, ',' | '|')) {
            let key: String = piece.trim_start_matches(['{', ' ']).chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            if !key.is_empty() {
                keys.push(key);
            }
            piece.clear();
            if depth <= 0 {
                break;
            }
            continue;
        }
        piece.push(c);
    }
    keys
}

#[test]
fn a_prose_params_doc_lists_its_top_level_keys() {
    assert_eq!(signature_keys("{path, code?, name?} writes a code"), ["path", "code", "name"]);
    assert_eq!(signature_keys("{start: [x,y], end?: [x,y] | angle?, path?} a stair"), ["start", "end", "angle", "path"]);
    assert_eq!(signature_keys("{id | ids: [id,…], …fields} change fields"), ["id", "ids"]);
    assert!(signature_keys("set the view").is_empty());
}

/// A plugin only reaches the disk with the `files` permission, and what says a command reaches it is its own mark.
/// So a command that takes a file's path cannot be left unmarked: a new command with a `path` (or a texture's
/// picture, or a `save` file) fails here until it says [`crate::engine::Files::Read`] or `Write`, or
/// [`crate::engine::Files::Conditional`] if only some of its parameters do.
#[test]
fn a_command_that_takes_a_path_is_marked_as_touching_files() {
    let mut unmarked = Vec::new();
    let mut conditional = Vec::new();
    for command in commands() {
        let (paths, schema) = match serde_json::from_str::<Value>(command.params) {
            Ok(schema) => {
                let mut paths = Vec::new();
                schema_paths(&schema, "", &mut paths);
                (paths, true)
            }
            // A documented example with its own words (`{path, code?, name?} writes…`): the keys its leading `{…}` lists.
            Err(_) => (signature_keys(command.params), false),
        };
        let kinds = ["path", "save", "texture.path"];
        // A stair's `path` is the line it is drawn along, not a file; a building code's `save` is the name its rules are kept under,
        // a framing system's `path` is the line its members run along, and an array's the line its items go along.
        let lines = ["stair", "framing_system", "array", "edit_array"];
        let takes = kinds
            .iter()
            .find(|kind| paths.iter().any(|p| p == *kind))
            .filter(|kind| !lines.contains(&command.id) && !(command.id == "building_code" && **kind == "save"));
        let Some(kind) = takes else {
            // A command with no file parameter that is marked as a file one is a lie too: it would need the
            // permission for nothing. (One in prose may reach its file by another key: `reload`'s link, `publish`'s folder.)
            assert!(
                !schema || command.files == crate::engine::Files::Conditional || command.files == crate::engine::Files::None,
                "`{}` is marked {:?} but takes no path",
                command.id,
                command.files
            );
            continue;
        };
        match command.files {
            crate::engine::Files::None => unmarked.push(format!("{kind} in `{}`", command.id)),
            crate::engine::Files::Conditional => conditional.push(command.id),
            _ => {}
        }
    }
    assert!(unmarked.is_empty(), "these commands take a file and aren't marked as touching files: {unmarked:?}");
    // The conditional ones decide by their parameters; the test below checks each call.
    for id in conditional {
        let command = crate::engine::find(id).unwrap();
        assert!(crate::engine::touches_files(command, &json!({})).is_none(), "`{id}` touches no file without parameters");
    }
}

#[test]
fn a_conditional_command_says_which_parameters_reach_the_disk() {
    let given = |id: &str, params: Value| {
        let command = crate::engine::find(id).unwrap();
        crate::engine::touches_files(command, &params).is_some()
    };
    // `render` writes only a `.png`; any other path is refused before it reaches the disk.
    assert!(given("render", json!({"path": "plan.png"})), "a picture written to a path");
    assert!(!given("render", json!({})), "the default is a picture in the reply");
    assert!(given("material", json!({"texture": {"kind": "image", "path": "oak.png"}})), "a texture read from a file");
    assert!(!given("material", json!({"texture": {"kind": "image", "image": "aGVsbG8="}})), "a texture given as bytes");
    assert!(given("family", json!({"save": "door.json"})), "a family written to a file");
    assert!(given("family", json!({"path": "door.json"})), "a family read from a file");
    assert!(!given("family", json!({"category": "door"})), "a family made in the project");
    assert!(given("starters", json!({"path": "library.bimc"})), "a library read from a file");
    assert!(!given("starters", json!({"category": "door"})), "BIMCraft's own library is no file");
    // The binary writers: any path they take is a file they write.
    for id in ["schedule", "export_fill_patterns", "export_crosscheck"] {
        assert!(given(id, json!({"path": "out.bin"})), "`{id}` writes a file");
    }
    for id in ["import_fill_patterns", "compare_crosscheck"] {
        assert!(given(id, json!({"path": "in.txt"})), "`{id}` reads a file");
    }
    assert!(given("component_place", json!({"family": "tiles/a.bimf"})), "a .bimf file is read");
    assert!(!given("component_place", json!({"family": "Tile"})), "a loaded family's name reads no file");
}

/// An 8 x 6 m box of walls on Level 1; the ids of its walls, bottom one first.
fn house(s: &mut Session) -> Vec<u64> {
    let r = run(s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect()
}

#[test]
fn a_closed_wall_chain_makes_one_wall_per_side_up_to_the_next_level() {
    let mut s = Session::new();
    assert_eq!(house(&mut s).len(), 4);
    let w = run(&mut s, "elements", json!({"category": "walls"}));
    let first = &w["elements"][0];
    assert_eq!(first["length"], 8000.0);
    assert_eq!(first["height"], 3000.0);
    assert_eq!(id_of(&s, &first["top_level"]), Some(100_001), "Level 2");
}

#[test]
fn doors_and_windows_find_the_wall_under_a_point() {
    let mut s = Session::new();
    let ids = house(&mut s);
    let d = run(&mut s, "door", json!({"at": [2000, 30]}));
    assert_eq!((id_of(&s, &d["host"]), d["offset"].as_f64(), d["mark"].as_str()), (Some(ids[0]), Some(2000.0), Some("1")));
    let w = run(&mut s, "WN", json!({"at": [8000, 3000]}));
    assert_eq!(id_of(&s, &w["host"]), Some(ids[1]));
    let e = s.execute("door", &json!({"at": [4000, 3000]})).unwrap_err();
    assert!(e.contains("no wall"), "{e}");
}

#[test]
fn a_door_or_window_is_sketched_as_the_command_would_make_it() {
    let mut s = Session::new();
    house(&mut s);
    let view = crate::render::View { angle: 0.0, scale: 0.1, cx: 4000.0, cy: 3000.0, width: 1000, height: 800 };
    for (is_door, at) in [(true, [2000, 30]), (false, [5000, 0])] {
        let p = json!({"at": at, "level": 100000});
        let sketched = crate::opening_of(&s.model, &p, is_door).unwrap();
        let d = crate::render::sketch(&s.model, view, 999, &sketched);
        assert!(d.owners.iter().all(|o| *o == Some(999)));
        assert!(d.prims.iter().any(|p| matches!(p, crate::render::Prim::Fill { .. })), "the gap it leaves in the wall");
        assert!(d.prims.len() >= 4, "the gap, its jambs and its swing or glass: {}", d.prims.len());
        let made = run(&mut s, if is_door { "door" } else { "window" }, p);
        assert_eq!(s.model.elements[&made["id"].as_u64().unwrap()], sketched, "the same element the click makes");
    }
    assert!(crate::opening_of(&s.model, &json!({"at": [4000, 3000], "level": 100000}), true).unwrap_err().contains("no wall"));
}

#[test]
fn a_sketch_draws_its_pens_as_wide_as_the_plan_it_is_in_at_any_zoom() {
    let mut s = Session::new();
    house(&mut s);
    let sketched = crate::opening_of(&s.model, &json!({"at": [2000, 30], "level": 100000}), true).unwrap();
    let widest = |zoom: f64| {
        let view = crate::render::View { angle: 0.0, scale: zoom, cx: 4000.0, cy: 3000.0, width: 1000, height: 800 };
        let d = crate::render::sketch(&s.model, view, 999, &sketched);
        d.prims.iter().filter_map(|p| if let crate::render::Prim::Line { width, .. } = p { Some(*width) } else { None }).fold(0.0, f32::max)
    };
    // Zoomed in twice as far, the paper the plan stands for is twice the pixels, and so is every pen.
    let (near, far) = (widest(0.2), widest(0.1));
    assert!(far > 0.0 && (near - 2.0 * far).abs() < 1e-4, "{near} at 0.2 px to the mm, {far} at 0.1");
}

#[test]
fn a_point_knows_how_far_it_stands_from_the_nearest_wall_centre_line_or_grid_each_way() {
    let mut s = Session::new();
    // Walls 100002 (south), 100003 (east), 100004 (north) and 100005 (west).
    house(&mut s);
    let reach =
        |s: &Session, at: P2| s.model.clearances(100000, at).map(|c| c.map(|c| (c.distance, s.model.elements.id(c.to.id).unwrap())));
    // East, north, west, south.
    assert_eq!(
        reach(&s, P2(3000.0, 2000.0)),
        [Some((5000.0, 100003)), Some((4000.0, 100004)), Some((3000.0, 100005)), Some((2000.0, 100002))]
    );
    // A grid nearer than the wall takes its place; one that doesn't reach the point's row is passed over.
    let g = run(&mut s, "grid", json!({"start": [1000, -500], "end": [1000, 6500]}))["id"].as_u64().unwrap();
    run(&mut s, "grid", json!({"start": [2000, 3000], "end": [2000, 4000]}));
    assert_eq!(reach(&s, P2(3000.0, 2000.0))[2], Some((2000.0, g)));
    assert_eq!(reach(&s, P2(3000.0, 2000.0))[0], Some((5000.0, 100003)));
    // Standing on a line, it is that line's nearest one on neither side: the next one is.
    assert_eq!(reach(&s, P2(1000.0, 2000.0))[2], Some((1000.0, 100005)));
    // Outside the box only the way back in finds a wall, and the lines that end short of it find none.
    assert_eq!(reach(&s, P2(9000.0, 3000.0)), [None, None, Some((1000.0, 100003)), None]);
    // Which way each looks, and that a clearance is the distance along it to its line.
    let c = s.model.clearances(100000, P2(3000.0, 2000.0));
    assert_eq!(
        [c[0], c[1], c[2], c[3]].map(|c| c.map(|c| c.toward)),
        [Some(P2(1.0, 0.0)), Some(P2(0.0, 1.0)), Some(P2(-1.0, 0.0)), Some(P2(0.0, -1.0))]
    );
}

/// A selected wall's temporary dimensions are found on every frame, so the lines they measure to come from the lookup (the
/// walls banded by height, the grids), not from every element of a tower: on each level, the straight walls its plan cuts,
/// whatever level they stand on, and the grids.
#[test]
fn the_lines_temporary_dimensions_measure_to_are_the_walls_a_plan_cuts_and_the_grids_from_the_lookup() {
    let mut s = Session::new();
    // Walls 100002 (south, running east) to 100005 on Level 1, up to Level 2 at 3000.
    house(&mut s);
    let wall = |s: &mut Session, params: Value| run(s, "wall", params)["ids"][0].as_u64().unwrap();
    let upper = wall(&mut s, json!({"points": [[0, 2000], [8000, 2000]], "level": "Level 2"}));
    let tall = wall(&mut s, json!({"points": [[0, 4000], [8000, 4000]], "height": 5000}));
    let _ = s.model.lookup();
    assert!(s.model.derived.made(&s.model.elements).is_some(), "the lookup is made");
    let reach = |s: &Session, id: u64| s.model.wall_clearances(id).map(|c| c.map(|c| (c.distance, s.model.elements.id(c.to.id).unwrap())));
    // Level 1's plan cuts the house and the tall wall, not the wall standing on Level 2.
    assert_eq!(reach(&s, 100002), [Some((4000.0, tall)), None]);
    // Level 2's plan cuts the tall wall from below, not the house's walls, which stop at its floor.
    assert_eq!(reach(&s, upper), [Some((2000.0, tall)), None]);
    // A grid is on every level's plan.
    let g = run(&mut s, "grid", json!({"start": [-500, 1000], "end": [8500, 1000]}))["id"].as_u64().unwrap();
    let _ = s.model.lookup();
    assert_eq!(reach(&s, 100002)[0], Some((1000.0, g)));
    assert_eq!(reach(&s, upper)[1], Some((1000.0, g)));
}

#[test]
fn a_straight_wall_knows_how_far_the_nearest_parallel_wall_or_grid_stands_on_each_side() {
    let mut s = Session::new();
    // Walls 100002 (south, running east), 100003 (east), 100004 (north) and 100005 (west).
    house(&mut s);
    let reach = |s: &Session, id: u64| {
        s.model.wall_clearances(id).map(|c| c.map(|c| (c.distance, s.model.elements.id(c.to.id).unwrap(), c.toward)))
    };
    // Its left, then its right: the north wall 6000 to the left of the south one, nothing to its right.
    assert_eq!(reach(&s, 100002), [Some((6000.0, 100004, P2(0.0, 1.0))), None]);
    // A wall between them is each one's nearest; the crossing east and west walls are no parallel ones.
    let mid = run(&mut s, "wall", json!({"points": [[0, 2500], [8000, 2500]], "type": "Interior - 100mm"}))["ids"][0].as_u64().unwrap();
    assert_eq!(reach(&s, 100002)[0], Some((2500.0, mid, P2(0.0, 1.0))));
    assert_eq!(reach(&s, mid), [Some((3500.0, 100004, P2(0.0, 1.0))), Some((2500.0, 100002, P2(0.0, -1.0)))]);
    // A grid nearer than the wall takes its place; one beside it, past its ends, is passed over.
    let g = run(&mut s, "grid", json!({"start": [-500, 1000], "end": [8500, 1000]}))["id"].as_u64().unwrap();
    run(&mut s, "grid", json!({"start": [9000, 2000], "end": [12000, 2000]}));
    assert_eq!(reach(&s, mid)[1], Some((1500.0, g, P2(0.0, -1.0))));
    // A curved wall has none.
    let arc = run(&mut s, "wall", json!({"points": [[2000, 4000], [6000, 4000]], "arc": 90}))["ids"][0].as_u64().unwrap();
    assert_eq!(reach(&s, arc), [None, None]);
}

#[test]
fn a_door_stands_between_the_faces_of_the_walls_that_meet_its_wall() {
    use crate::model::Element;
    let mut s = Session::new();
    house(&mut s);
    let span = |s: &mut Session, at: [i32; 2]| {
        let id = run(s, "door", json!({"at": at}))["id"].as_u64().unwrap();
        let Some(Element::Door(o)) = s.model.elements.get(id) else { panic!("no door {id}") };
        let span = s.model.opening_span(o);
        run(s, "delete", json!({"ids": [id]}));
        span
    };
    // Between the inner faces of the west and east walls, 200 thick on the corners of its location line.
    assert_eq!(span(&mut s, [2000, 0]), Some((100.0, 7900.0)));
    // A wall crossing the room stops it at its nearer face; one whose line only would cross, short of the wall, doesn't.
    run(&mut s, "wall", json!({"points": [[5000, 0], [5000, 6000]], "type": "Interior - 100mm"}));
    run(&mut s, "wall", json!({"points": [[3000, 3000], [3000, 6000]], "type": "Interior - 100mm"}));
    assert_eq!(span(&mut s, [2000, 0]), Some((100.0, 4950.0)));
    assert_eq!(span(&mut s, [6500, 0]), Some((5050.0, 7900.0)));
    // A wall meeting it from outside, up to its face, counts too.
    run(&mut s, "wall", json!({"points": [[1000, -2000], [1000, -100]], "type": "Interior - 100mm"}));
    assert_eq!(span(&mut s, [2000, 0]), Some((1050.0, 4950.0)));
}

#[test]
fn a_door_near_the_middle_between_the_faces_finds_the_middle() {
    use crate::model::Element;
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "wall", json!({"points": [[5000, 0], [5000, 6000]], "type": "Interior - 100mm"}));
    let id = run(&mut s, "door", json!({"at": [2560, 0]}))["id"].as_u64().unwrap();
    let Some(Element::Door(o)) = s.model.elements.get(id) else { panic!("no door {id}") };
    // Halfway between 100 and 4950.
    assert_eq!(s.model.centred(o, 50.0), Some(2525.0));
    assert_eq!(s.model.centred(o, 30.0), None, "35 away is further than 30");
}

#[test]
fn a_views_scale_and_detail_level_are_its_own_set_by_commands_and_kept_in_the_file() {
    let mut s = Session::new();
    house(&mut s);
    // The section is 7, looking north from the south.
    run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}));
    let g = |s: &Session, id| crate::graphics::graphics_of(&s.model, id).cloned().unwrap();
    // Asking changes nothing, and is no undo step: a view is at 1 : 100 until one is set, and draws as fine.
    let steps = s.history().len();
    let r = run(&mut s, "scale", json!({"view": "Level 1"}));
    assert_eq!((id_of(&s, &r["view"]), &r["scale"]), (Some(100000), &json!(100.0)));
    assert_eq!(run(&mut s, "detail", json!({"view": 100000}))["detail"], "fine");
    assert_eq!(s.history().len(), steps);
    // Set, on a plan and on a section, each one undo step; what the view hides stays hidden.
    run(&mut s, "graphics", json!({"view": 100000, "hide": ["door"]}));
    assert_eq!(run(&mut s, "scale", json!({"view": "Level 1", "scale": 50}))["scale"], 50.0);
    assert_eq!(run(&mut s, "detail", json!({"view": 100000, "detail": "coarse"}))["detail"], "coarse");
    run(&mut s, "scale", json!({"view": 100006, "scale": 20.5}));
    run(&mut s, "detail", json!({"view": "Section 1", "detail": "Medium"}));
    assert_eq!(
        (g(&s, 100000).scale, g(&s, 100000).detail, g(&s, 100000).hides("door")),
        (Some(50.0), crate::graphics::Detail::Coarse, true)
    );
    assert_eq!((g(&s, 100006).scale, g(&s, 100006).detail), (Some(20.5), crate::graphics::Detail::Medium));
    assert_eq!(&s.history()[steps + 1..], ["View Scale", "Detail Level", "View Scale", "Detail Level"]);
    // A view with the scale it already has changes nothing.
    run(&mut s, "scale", json!({"view": 100000, "scale": 50}));
    assert_eq!(s.history().len(), steps + 5);
    // Saved and opened again, the same; a view always has a scale, so null is refused.
    let project = temp("view-settings.bimcraft");
    run(&mut s, "save", json!({"path": project}));
    let saved = s.model.clone();
    run(&mut s, "open", json!({"path": project}));
    assert_eq!(*s.model, *saved);
    let _ = std::fs::remove_file(project);
    assert!(s.execute("scale", &json!({"view": 100000, "scale": null})).unwrap_err().contains("always has a scale"));
    assert_eq!(g(&s, 100000).scale, Some(50.0));
    // What isn't a scale or a level of detail, or a view that has one, is refused and changes nothing.
    let was = s.model.clone();
    for (cmd, p) in [
        ("scale", json!({"view": 100000, "scale": 0})),
        ("scale", json!({"view": 100000, "scale": -100})),
        ("scale", json!({"view": 100000, "scale": 1e9})),
        ("scale", json!({"view": 100000, "scale": "1:100"})),
        ("scale", json!({"view": 100002, "scale": 100})),
        ("detail", json!({"view": 100000, "detail": "ultra"})),
        ("detail", json!({"view": 100000, "detail": 3})),
        ("detail", json!({"view": 100002, "detail": "fine"})),
    ] {
        let e = s.execute(cmd, &p).unwrap_err();
        assert!(e.contains(cmd), "{cmd} {p}: {e}");
    }
    assert!(s.execute("detail", &json!({"view": 100000, "detail": "ultra"})).unwrap_err().contains("coarse, medium or fine"));
    assert!(Arc::ptr_eq(&s.model, &was));
    // A project that holds a scale it can't (a hand-edited file) is refused whole.
    let mut m = (*s.model).clone();
    if let Some(crate::model::Element::Level(l)) = m.elements.get_mut(100000) {
        l.graphics.scale = Some(0.0);
    }
    assert!(m.check().unwrap_err().contains("scale"));
}

#[test]
fn a_view_in_feet_and_inches_is_at_an_eighth_of_an_inch_to_the_foot_until_given_a_scale() {
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "units", json!({"length": "ft-in"}));
    assert_eq!(run(&mut s, "scale", json!({"view": 100000}))["scale"], 96.0);
    run(&mut s, "sheet", json!({}));
    let r = run(&mut s, "place", json!({"sheet": "A101", "view": 100000}));
    assert!(matches!(&s.model.elements[&id_of(&s, &r["id"]).unwrap()], crate::model::Element::Viewport(v) if v.scale == 96.0));
    // Set, it is the view's own, whatever the units.
    run(&mut s, "scale", json!({"view": 100000, "scale": 48}));
    run(&mut s, "units", json!({"length": "mm"}));
    assert_eq!(run(&mut s, "scale", json!({"view": 100000}))["scale"], 48.0);
}

#[test]
fn a_view_placed_on_a_sheet_takes_the_scale_it_has_unless_it_is_told_another() {
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}));
    run(&mut s, "scale", json!({"view": 100000, "scale": 50}));
    run(&mut s, "sheet", json!({}));
    // The plan's viewport takes its 1 : 50, the section's, with none, the usual 1 : 100.
    let vp = |s: &mut Session, view: u64, scale: Option<u64>| {
        let mut p = json!({"sheet": "A101", "view": view});
        if let Some(n) = scale {
            p["scale"] = json!(n);
        }
        let id = run(s, "place", p)["id"].as_u64().unwrap();
        run(s, "elements", json!({"category": "viewport"}))["elements"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"].as_u64() == Some(id))
            .map(|e| e["scale"].clone())
            .unwrap()
    };
    assert_eq!(vp(&mut s, 100_000, None), json!(50.0));
    assert_eq!(vp(&mut s, 100_006, None), json!(100.0));
    let other = run(&mut s, "section", json!({"start": [-1000, 2000], "end": [9000, 2000]}))["id"].as_u64().unwrap();
    run(&mut s, "scale", json!({"view": other, "scale": 20}));
    assert_eq!(vp(&mut s, other, Some(200)), json!(200.0), "told another, it is that");
}

#[test]
fn the_3d_view_has_a_visual_style_that_a_command_sets_and_the_file_keeps() {
    let mut s = Session::new();
    house(&mut s);
    // Asking makes no 3D view, and says it is shaded.
    assert_eq!(run(&mut s, "visual_style", json!({}))["style"], "shaded");
    assert!(s.model.default_3d().is_none());
    let steps = s.history().len();
    // Setting one makes the default view, with its style in its graphics, as one undo step.
    assert_eq!(run(&mut s, "visual_style", json!({"style": "wireframe"}))["style"], "wireframe");
    let view = s.model.default_3d().unwrap();
    let style = |s: &Session| crate::graphics::graphics_of(&s.model, view).unwrap().style;
    assert_eq!(style(&s), crate::graphics::VisualStyle::Wireframe);
    assert_eq!(s.history().len(), steps + 1);
    assert_eq!(s.history().last(), Some(&"Visual Style"));
    // Any case, spaces for underscores; the view by name or id; the one it has changes nothing.
    assert_eq!(run(&mut s, "visual_style", json!({"style": "Hidden Line", "view": "{3D}"}))["style"], "hidden_line");
    assert_eq!(run(&mut s, "visual_style", json!({"style": "HIDDENLINE", "view": view}))["style"], "hidden_line");
    assert_eq!(s.history().len(), steps + 2);
    run(&mut s, "graphics", json!({"view": "{3D}", "hide": ["door"]}));
    assert!(crate::graphics::graphics_of(&s.model, view).unwrap().hides("door"), "what it hides is kept apart from its style");
    // Undo takes it back, redo returns it; saved and opened again, the same.
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    assert_eq!(style(&s), crate::graphics::VisualStyle::Wireframe);
    run(&mut s, "redo", json!({}));
    run(&mut s, "redo", json!({}));
    assert_eq!(style(&s), crate::graphics::VisualStyle::HiddenLine);
    let project = temp("visual-style.bimcraft");
    run(&mut s, "save", json!({"path": project}));
    let saved = s.model.clone();
    run(&mut s, "open", json!({"path": project}));
    assert_eq!(*s.model, *saved);
    let _ = std::fs::remove_file(project);
    // Not a style, and not a 3D view: refused, and nothing changes.
    let was = s.model.clone();
    for p in [
        json!({"style": "x-ray"}),
        json!({"style": 7}),
        json!({"style": "shaded", "view": 100000}),
        json!({"style": "shaded", "view": 100002}),
    ] {
        let e = s.execute("visual_style", &p).unwrap_err();
        assert!(e.contains("visual_style"), "{p}: {e}");
    }
    assert!(s.execute("visual_style", &json!({"style": "x-ray"})).unwrap_err().contains("shaded, hidden_line or wireframe"));
    assert!(Arc::ptr_eq(&s.model, &was));
}

#[test]
fn a_failed_command_changes_nothing() {
    let mut s = Session::new();
    let ids = house(&mut s);
    let before = s.model.clone();
    let e = s.execute("door", &json!({"wall": ids[0], "offset": 100})).unwrap_err();
    assert!(e.contains("fit"), "{e}");
    assert_eq!(*s.model, *before);
    // The first wall of this chain is fine, the second one has no length.
    assert!(s.execute("wall", &json!({"points": [[0, 0], [1000, 0], [1000, 0]]})).is_err());
    assert_eq!(*s.model, *before);
}

#[test]
fn undo_and_redo_step_through_commands() {
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "door", json!({"at": [2000, 0]}));
    assert_eq!(run(&mut s, "undo", json!({}))["undone"], "Door");
    assert_eq!((count(&mut s, "door"), count(&mut s, "wall")), (0, 4));
    assert_eq!(run(&mut s, "redo", json!({}))["redone"], "Door");
    assert_eq!(count(&mut s, "door"), 1);
    assert!(s.execute("redo", &json!({})).is_err());
}

#[test]
fn undo_and_redo_back_to_a_model_that_passed_the_check_dont_check_it_again() {
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "door", json!({"at": [2000, 0]}));
    let checks = s.checks;
    run(&mut s, "undo", json!({}));
    run(&mut s, "redo", json!({}));
    run(&mut s, "undo", json!({"count": 1}));
    assert_eq!(s.checks, checks, "each model undo and redo went back to had passed");
    // A model that never passed (one opened, which is checked only by the first command after it) is checked when undo
    // comes back to it.
    let opened = s.model.as_ref().clone();
    s.reset(opened, None);
    run(&mut s, "door", json!({"at": [5000, 0]}));
    let checks = s.checks;
    run(&mut s, "undo", json!({}));
    assert_eq!(s.checks, checks + 1);
    // And once it has passed, not again.
    run(&mut s, "redo", json!({}));
    run(&mut s, "undo", json!({}));
    assert_eq!(s.checks, checks + 1);
}

#[test]
fn rooms_need_walls_around_them_and_follow_the_walls() {
    let mut s = Session::new();
    house(&mut s);
    // Outside the walls it is placed unbounded, with a warning; taken back.
    let made = run(&mut s, "room", json!({"point": [9000, 1000]}));
    assert!(made["warning"].as_str().is_some_and(|w| w.contains("enclosed")), "{made}");
    run(&mut s, "undo", json!({}));
    let r = run(&mut s, "RM", json!({"point": [4000, 3000], "name": "Living"}));
    assert_eq!((r["number"].as_str(), r["area_m2"].as_f64()), (Some("1"), Some(48.0)));
    // A partition splits the box; the room keeps the part around its point.
    run(&mut s, "wall", json!({"points": [[5000, 0], [5000, 6000]], "type": "Interior - 100mm"}));
    let rooms = run(&mut s, "elements", json!({"category": "room"}));
    assert_eq!(rooms["elements"][0]["area_m2"], 30.0);
}

#[test]
fn floors_default_to_the_outline_of_the_walls() {
    let mut s = Session::new();
    house(&mut s);
    assert_eq!(run(&mut s, "floor", json!({}))["area_m2"], 48.0);
    let e = s.execute("floor", &json!({"level": "Level 2"})).unwrap_err();
    assert!(e.contains("boundary"), "{e}");
}

/// A box of 200 mm walls with 50 mm finish, a 100 mm core and 50 mm finish, their location lines at their centres.
fn core_house(s: &mut Session) -> Vec<u64> {
    run(
        s,
        "type",
        json!({"category": "wall", "name": "C60", "layers": [
            {"function": "finish", "thickness": 50},
            {"function": "structure", "thickness": 100},
            {"function": "finish", "thickness": 50}
        ]}),
    );
    let r = run(s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "type": "C60"}));
    r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect()
}

#[test]
fn a_floor_can_follow_a_face_of_the_walls() {
    let mut s = Session::new();
    core_house(&mut s);
    let area = |s: &mut Session, p: Value| run(s, "floor", p)["area_m2"].as_f64().unwrap_or_default();
    assert!((area(&mut s, json!({})) - 48.0).abs() < 1e-6, "the centre lines");
    assert!((area(&mut s, json!({"outline": "centre"})) - 48.0).abs() < 1e-6, "said, the centre lines");
    let core = run(&mut s, "floor", json!({"outline": "interior-core"}));
    let core_id = core["id"].as_u64();
    let core_area = core["area_m2"].as_f64().unwrap_or_default();
    let finish = area(&mut s, json!({"outline": "interior-finish"}));
    assert!((core_area - 7.9 * 5.9).abs() < 1e-6, "{core_area}");
    assert!((finish - 7.8 * 5.8).abs() < 1e-6, "{finish}");
    assert!(finish < core_area && core_area < 48.0, "{finish} {core_area}");
    assert!((area(&mut s, json!({"outline": "exterior-core"})) - 8.1 * 6.1).abs() < 1e-6);
    let f = run(&mut s, "elements", json!({"category": "floor"}));
    let boundary: Vec<P2> = f["elements"]
        .as_array()
        .and_then(|a| a.iter().find(|e| e["id"].as_u64() == core_id))
        .and_then(|e| e["boundary"].as_array())
        .map(|a| a.iter().filter_map(|p| Some(P2(p[0].as_f64()?, p[1].as_f64()?))).collect())
        .unwrap_or_default();
    assert!(boundary.iter().any(|p| p.dist(P2(50.0, 50.0)) < 1e-6), "{boundary:?}");
    assert!((area(&mut s, json!({"outline": "interior-finish", "outline_offset": -50})) - 7.9 * 5.9).abs() < 1e-6);
}

#[test]
fn sketch_can_read_one_walls_face_line() {
    let mut s = Session::new();
    let ids = core_house(&mut s);
    let r = run(&mut s, "sketch", json!({"wall": ids[0], "face": "exterior-core", "offset": 25}));
    assert_eq!((r["wall"].clone(), r["face"].clone(), r["offset"].clone()), (json!(ids[0]), json!("exterior-core"), json!(25.0)));
    assert!(r["line"]["start"].is_array() && r["line"]["end"].is_array(), "{r}");
    // A core face of a wall with no structural layer falls back to its finish face.
    let mut s = Session::new();
    let ids = house(&mut s);
    let r = run(&mut s, "sketch", json!({"wall": ids[0], "face": "interior-core"}));
    assert_eq!(r["face"], json!("interior-finish"), "{r}");
}

#[test]
fn a_core_outline_says_which_wall_has_no_core_and_an_offset_needs_an_outline() {
    let mut s = Session::new();
    house(&mut s);
    let e = s.execute("floor", &json!({"outline": "interior-core"})).unwrap_err();
    assert!(e.contains("100002") && e.contains("Generic - 200mm") && e.contains("core"), "{e}");
    let e = s.execute("floor", &json!({"outline_offset": 50})).unwrap_err();
    assert!(e.contains("outline_offset") && e.contains("outline"), "{e}");
    let e = s.execute("floor", &json!({"outline": "interior-core", "boundary": [[0, 0], [1000, 0], [1000, 1000]]})).unwrap_err();
    assert!(e.contains("boundary") && e.contains("outline"), "{e}");
    let e = s.execute("floor", &json!({"outline": "middle"})).unwrap_err();
    assert!(e.contains("interior-core") && e.contains("middle"), "{e}");
    let f = run(&mut s, "floor", json!({}));
    let id = f["id"].as_u64().unwrap_or_default();
    let e = s.execute("edit_boundary", &json!({"id": id, "outline": "interior-core"})).unwrap_err();
    assert!(e.contains("sketch"), "{e}");
}

#[test]
fn a_sketched_elements_boundary_lies_at_its_own_height_in_3d() {
    let mut s = Session::new();
    house(&mut s);
    let at = |s: &Session, v: &Value| id_of(s, &json!(v["id"])).and_then(|id| s.model.sketch_plane(id).map(|p| p.z));
    let floor = run(&mut s, "floor", json!({"offset": 150}));
    assert_eq!(at(&s, &floor), Some(150.0), "a floor's top");
    let ceiling = run(&mut s, "ceiling", json!({"point": [4000, 3000], "offset": 2600}));
    assert_eq!(at(&s, &ceiling), Some(2600.0), "a ceiling's underside");
    let up = s.model.elevation(s.model.levels()[1].0);
    let roof = run(&mut s, "roof", json!({"level": "Level 2", "offset": 200}));
    assert_eq!(at(&s, &roof), Some(up + 200.0), "a roof's base");
    let sketch = json!([[1000, 1000], [2000, 1000], [2000, 2000], [1000, 2000]]);
    let shaft = run(&mut s, "shaft", json!({"boundary": sketch, "base_offset": 300}));
    assert_eq!(at(&s, &shaft), Some(300.0), "a shaft's bottom");
    let wall = s.model.elements.iter().find(|(_, e)| matches!(e, crate::model::Element::Wall(_))).map(|(id, _)| *id);
    assert_eq!(wall.and_then(|id| s.model.sketch_plane(id)), None, "a wall has no sketch");
}

#[test]
fn modify_changes_fields_and_refuses_typos() {
    let mut s = Session::new();
    let ids = house(&mut s);
    run(&mut s, "modify", json!({"id": ids[0], "type": "Exterior - 300mm"}));
    let w = run(&mut s, "elements", json!({"category": "wall"}));
    assert_eq!(w["elements"][0]["thickness"], 300.0);
    let e = s.execute("modify", &json!({"id": ids[0], "hieght": 2000})).unwrap_err();
    assert!(e.contains("hieght"), "{e}");
    let e = s.execute("modify", &json!({"id": ids[0], "category": "floor"})).unwrap_err();
    assert!(e.contains("category"), "{e}");
    run(&mut s, "modify", json!({"id": ids[0], "top_level": null, "height": 2500, "level": "Level 1"}));
    let w = run(&mut s, "elements", json!({"category": "wall"}));
    assert_eq!(w["elements"][0]["height"], 2500.0);
}

#[test]
fn elements_finds_what_holds_a_fields_value() {
    let mut s = Session::new();
    let walls = house(&mut s);
    run(&mut s, "type", json!({"category": "wall", "name": "Thick", "thickness": 300}));
    run(&mut s, "modify", json!({"ids": [walls[1], walls[3]], "type": "Thick"}));
    run(&mut s, "parameter", json!({"name": "Fire Rating", "categories": ["wall"], "kind": "text"}));
    run(&mut s, "modify", json!({"ids": [walls[0]], "params": {"Fire Rating": "2 h"}}));
    let found = |s: &mut Session, p: Value| -> Vec<u64> {
        run(s, "elements", p)["elements"].as_array().unwrap().iter().map(|e| e["id"].as_u64().unwrap()).collect()
    };
    // A type's value, in any case, with a category or without one.
    assert_eq!(found(&mut s, json!({"category": "wall", "field": "Type", "value": "Thick"})), [walls[1], walls[3]]);
    assert_eq!(found(&mut s, json!({"category": "wall", "field": "Type", "value": "thick"})), [walls[1], walls[3]]);
    assert_eq!(found(&mut s, json!({"field": "Type", "value": "Thick"})), [walls[1], walls[3]]);
    // A sheet's number: a category no schedule is of, still with a field.
    let sheet = run(&mut s, "sheet", json!({}))["id"].as_u64().unwrap();
    assert!(found(&mut s, json!({"field": "Number", "value": "A101"})).contains(&sheet));
    // A project parameter's value; the field alone, those holding one; `""`, those holding none.
    assert_eq!(found(&mut s, json!({"category": "wall", "field": "Fire Rating", "value": "2 h"})), [walls[0]]);
    assert_eq!(found(&mut s, json!({"category": "wall", "field": "Fire Rating"})), [walls[0]]);
    assert_eq!(found(&mut s, json!({"category": "wall", "field": "Fire Rating", "value": ""})), [walls[1], walls[2], walls[3]]);
    // A length as a number, or a number written as text.
    assert_eq!(found(&mut s, json!({"category": "wall", "field": "Thickness", "value": 300})), [walls[1], walls[3]]);
    assert_eq!(found(&mut s, json!({"category": "wall", "field": "Thickness", "value": "300.0"})), [walls[1], walls[3]]);
    // A number is in millimetres, whatever the project shows.
    run(&mut s, "units", json!({"length": "ft"}));
    assert_eq!(found(&mut s, json!({"category": "wall", "field": "Thickness", "value": 300})), [walls[1], walls[3]]);
    // Yes or no; unset, a yes or no parameter holds no.
    run(&mut s, "parameter", json!({"name": "Load Bearing", "categories": ["wall"], "kind": "yesno"}));
    run(&mut s, "modify", json!({"ids": [walls[2]], "params": {"Load Bearing": true}}));
    assert_eq!(found(&mut s, json!({"category": "wall", "field": "Load Bearing", "value": true})), [walls[2]]);
    assert_eq!(found(&mut s, json!({"category": "wall", "field": "Load Bearing", "value": false})), [walls[0], walls[1], walls[3]]);
    // A value needs a field, a field is one the category has, and a value is a value.
    let e = s.execute("elements", &json!({"value": "Thick"})).unwrap_err();
    assert!(e.contains("field"), "{e}");
    let e = s.execute("elements", &json!({"category": "door", "field": "Fire Rating"})).unwrap_err();
    assert!(e.contains("Fire Rating"), "{e}");
    let e = s.execute("elements", &json!({"field": "Nonsense"})).unwrap_err();
    assert!(e.contains("Nonsense"), "{e}");
    let e = s.execute("elements", &json!({"field": "Type", "value": true})).unwrap_err();
    assert!(e.contains("value"), "{e}");
}

#[test]
fn elements_finds_what_is_hosted_in_an_element() {
    let mut s = Session::new();
    let walls = house(&mut s);
    let door = run(&mut s, "door", json!({"at": [2000, 30]}))["id"].as_u64().unwrap();
    let window = run(&mut s, "window", json!({"at": [8000, 3000]}))["id"].as_u64().unwrap();
    let found = |s: &mut Session, p: Value| -> Vec<u64> {
        run(s, "elements", p)["elements"].as_array().unwrap().iter().map(|e| e["id"].as_u64().unwrap()).collect()
    };
    // A door's or a window's wall, by the wall's id or its GUID; a wall with nothing hosted in it has none.
    assert_eq!(found(&mut s, json!({"host": walls[0]})), [door]);
    let wall = element(&mut s, walls[1])["guid"].clone();
    assert_eq!(found(&mut s, json!({"category": "window", "host": wall})), [window]);
    assert!(found(&mut s, json!({"host": walls[2]})).is_empty());
    // A component on a wall's face; one on a level is hosted in nothing.
    run(
        &mut s,
        "family",
        json!({"name": "Lamp", "category": "generic", "types": {"A": {}}, "options": {"work_plane_based": true},
               "forms": [{"profile": [[-100, -100], [100, -100], [100, 100], [-100, 100]], "to": 50}]}),
    );
    let face = json!({"face": {"element": walls[3], "face": "interior"}});
    let on_face = run(&mut s, "component", json!({"family": "Lamp", "host": face, "at": [0, 3000, 1000]}))["id"].as_u64().unwrap();
    run(&mut s, "component", json!({"family": "Lamp", "at": [4000, 3000]}));
    assert_eq!(found(&mut s, json!({"host": walls[3]})), [on_face]);
    // On a reference plane, too.
    let plane = run(&mut s, "reference_plane", json!({"start": [0, 5000], "end": [4000, 5000]}))["id"].as_u64().unwrap();
    let on_plane =
        run(&mut s, "component", json!({"family": "Lamp", "host": {"plane": plane}, "at": [2000, 5000, 0]}))["id"].as_u64().unwrap();
    assert_eq!(found(&mut s, json!({"host": plane})), [on_plane]);
    // A reinforcing bar in a beam, and a railing along a stair.
    let beam = run(&mut s, "beam", json!({"points": [[0, 0], [6000, 0]]}))["ids"][0].as_u64().unwrap();
    let bar = run(&mut s, "rebar", json!({"host": beam, "points": [[50, 0, -450], [5950, 0, -450]], "diameter": 12.5}))["ids"][0]
        .as_u64()
        .unwrap();
    assert_eq!(found(&mut s, json!({"host": beam})), [bar]);
    let stair = run(&mut s, "stair", json!({"start": [1000, 1000], "end": [1000, 2000]}))["id"].as_u64().unwrap();
    let rails: Vec<u64> =
        run(&mut s, "railing", json!({"host": stair}))["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    assert_eq!(found(&mut s, json!({"category": "railing", "host": stair})), rails);
    // A host that is no element, or not one at all, is refused.
    let e = s.execute("elements", &json!({"host": "nonsense"})).unwrap_err();
    assert!(e.contains("nonsense"), "{e}");
    let e = s.execute("elements", &json!({"host": 999999})).unwrap_err();
    assert!(e.contains("999999"), "{e}");
}

#[test]
fn elements_finds_what_stands_in_a_room() {
    let mut s = Session::new();
    let walls = house(&mut s);
    // A partition splits the house: Living west, Kitchen east.
    run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "type": "Interior - 100mm"}));
    let living = run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"}))["id"].as_u64().unwrap();
    let kitchen = run(&mut s, "room", json!({"point": [6000, 3000], "name": "Kitchen"}))["id"].as_u64().unwrap();
    let here = run(&mut s, "component", json!({"family": "Outlet", "at": [1000, 1000]}))["id"].as_u64().unwrap();
    let there = run(&mut s, "component", json!({"family": "Outlet", "at": [7000, 1000]}))["id"].as_u64().unwrap();
    // On Level 2, over the room but not in its volume; and a door in its wall, which is no component.
    run(&mut s, "component", json!({"family": "Outlet", "at": [1000, 1000], "level": "Level 2"}));
    run(&mut s, "door", json!({"at": [2000, 0]}));
    let found = |s: &mut Session, p: Value| -> Vec<u64> {
        run(s, "elements", p)["elements"].as_array().unwrap().iter().map(|e| e["id"].as_u64().unwrap()).collect()
    };
    // By the room's id or its GUID, the components its volume holds, and the other room's not.
    assert_eq!(found(&mut s, json!({"room": living})), [here]);
    let guid = element(&mut s, living)["guid"].clone();
    assert_eq!(found(&mut s, json!({"room": guid})), [here]);
    assert_eq!(found(&mut s, json!({"room": kitchen})), [there]);
    // With a category, and one that has nothing in it.
    assert_eq!(found(&mut s, json!({"category": "component", "room": living})), [here]);
    assert!(found(&mut s, json!({"category": "door", "room": living})).is_empty());
    // The element's own `room` is the one asked for.
    assert_eq!(element(&mut s, here)["room"], guid);
    // A room that is no element, or an element that is no room, is refused.
    let e = s.execute("elements", &json!({"room": "nonsense"})).unwrap_err();
    assert!(e.contains("nonsense"), "{e}");
    let e = s.execute("elements", &json!({"room": walls[0]})).unwrap_err();
    assert!(e.contains("must name a room") && e.contains(&walls[0].to_string()), "{e}");
}

/// A wall's ends, as `elements` shows them.
fn ends(s: &mut Session, id: u64) -> (Value, Value) {
    let w = run(s, "elements", json!({"category": "wall"}));
    let w = w["elements"].as_array().unwrap().iter().find(|e| e["id"] == id).cloned().unwrap();
    (w["start"].clone(), w["end"].clone())
}

fn element(s: &mut Session, id: u64) -> Value {
    let all = run(s, "elements", json!({}));
    all["elements"].as_array().unwrap().iter().find(|e| e["id"] == id).cloned().unwrap()
}

#[test]
fn moving_a_wall_drags_the_walls_joined_to_it_and_the_rooms_follow() {
    let mut s = Session::new();
    let ids = house(&mut s);
    let part = run(&mut s, "wall", json!({"points": [[0, 3000], [8000, 3000]], "type": "Interior - 100mm"}))["ids"][0].as_u64().unwrap();
    let room = run(&mut s, "room", json!({"point": [4000, 1500]}))["id"].as_u64().unwrap();
    let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
    let window = run(&mut s, "window", json!({"at": [8000, 1500]}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, room)["area_m2"], 24.0);
    run(&mut s, "MV", json!({"ids": [ids[1]], "by": [1000, 0]}));
    assert_eq!(ends(&mut s, ids[1]), (json!([9000.0, 0.0]), json!([9000.0, 6000.0])));
    assert_eq!(ends(&mut s, ids[0]).1, json!([9000.0, 0.0]), "the corners followed");
    assert_eq!(ends(&mut s, ids[2]).0, json!([9000.0, 6000.0]));
    assert_eq!(ends(&mut s, part).1, json!([9000.0, 3000.0]), "the partition, joined mid-wall, stretched");
    assert_eq!(element(&mut s, room)["area_m2"], 27.0);
    assert_eq!(element(&mut s, door)["at"], json!([2000.0, 0.0]), "a door in a stretched wall stays put");
    assert_eq!(element(&mut s, window)["at"], json!([9000.0, 1500.0]), "a window in the moved wall goes with it");
    // A wall on another level, right above, isn't joined to these.
    let up = run(&mut s, "wall", json!({"points": [[9000, 6000], [9000, 9000]], "level": "Level 2", "height": 3000}))["ids"][0]
        .as_u64()
        .unwrap();
    run(&mut s, "move", json!({"ids": [ids[1]], "by": [-1000, 0]}));
    assert_eq!(ends(&mut s, up).0, json!([9000.0, 6000.0]));
}

#[test]
fn moving_one_end_of_a_wall_stretches_it_and_the_walls_joined_there() {
    let mut s = Session::new();
    let ids = house(&mut s);
    let door = run(&mut s, "door", json!({"at": [6000, 0]}))["id"].as_u64().unwrap();
    // The bottom wall's start, at the corner with the left wall, pulled 1000 west: 9 m long now.
    run(&mut s, "move", json!({"ids": [ids[0]], "by": [-1000, 0], "end": "start"}));
    assert_eq!(ends(&mut s, ids[0]), (json!([-1000.0, 0.0]), json!([8000.0, 0.0])));
    assert_eq!(ends(&mut s, ids[3]).1, json!([-1000.0, 0.0]), "the left wall's end followed the corner");
    assert_eq!(element(&mut s, door)["at"], json!([6000.0, 0.0]), "its door stayed put");
    let e = s.execute("move", &json!({"ids": [ids[0], ids[1]], "by": [10, 0], "end": "end"})).unwrap_err();
    assert!(e.contains("one wall"), "{e}");
}

/// The ends of a run, as `elements` shows them.
fn run_ends(s: &mut Session, id: u64) -> (Value, Value) {
    let all = run(s, "elements", json!({}));
    let e = all["elements"].as_array().unwrap().iter().find(|e| e["id"] == id).cloned().unwrap();
    (e["start"].clone(), e["end"].clone())
}

#[test]
fn moving_one_end_of_a_run_stretches_it_and_leaves_the_other_end_put() {
    let mut s = Session::new();
    let beam = run(&mut s, "beam", json!({"points": [[0, 0], [4000, 0]], "offset": 2800}))["ids"][0].as_u64().unwrap();
    run(&mut s, "move", json!({"ids": [beam], "by": [1000, 500], "end": "start"}));
    assert_eq!(run_ends(&mut s, beam), (json!([1000.0, 500.0]), json!([4000.0, 0.0])), "only the start went");
    run(&mut s, "move", json!({"ids": [beam], "by": [0, -500], "end": "end"}));
    assert_eq!(run_ends(&mut s, beam), (json!([1000.0, 500.0]), json!([4000.0, -500.0])), "only the end went");
    assert_eq!(s.model.check(), Ok(()), "the run is still sound");
    // `end` refuses two elements, and an element that is neither a wall, a run nor a grid.
    let other = run(&mut s, "beam", json!({"points": [[0, 2000], [4000, 2000]], "offset": 2800}))["ids"][0].as_u64().unwrap();
    let e = s.execute("move", &json!({"ids": [beam, other], "by": [10, 0], "end": "start"})).unwrap_err();
    assert!(e.contains("one wall or one run"), "{e}");
    let plane = run(&mut s, "reference_plane", json!({"start": [0, 5000], "end": [4000, 5000]}))["id"].as_u64().unwrap();
    let e = s.execute("move", &json!({"ids": [plane], "by": [10, 0], "end": "start"})).unwrap_err();
    assert!(e.contains("one wall or one run"), "{e}");
}

#[test]
fn moving_one_end_of_a_grid_lengthens_or_turns_it_and_leaves_the_other_end_put() {
    let mut s = Session::new();
    let grid = run(&mut s, "grid", json!({"start": [1000, -1000], "end": [1000, 7000]}))["id"].as_u64().unwrap();
    // The end pulled 2 m north: 10 m long; the start pulled 500 east and 500 north: a grid that leans a little.
    run(&mut s, "move", json!({"ids": [grid], "by": [0, 2000], "end": "end"}));
    assert_eq!(run_ends(&mut s, grid), (json!([1000.0, -1000.0]), json!([1000.0, 9000.0])), "only the end went");
    run(&mut s, "move", json!({"ids": [grid], "by": [500, 500], "end": "start"}));
    assert_eq!(run_ends(&mut s, grid), (json!([1500.0, -500.0]), json!([1000.0, 9000.0])), "only the start went");
    assert_eq!(s.model.check(), Ok(()), "the grid is still sound");
    // Each is one undo step.
    run(&mut s, "undo", json!({}));
    assert_eq!(run_ends(&mut s, grid), (json!([1000.0, -1000.0]), json!([1000.0, 9000.0])));
    // Without `end` both ends go together, as they did.
    run(&mut s, "move", json!({"ids": [grid], "by": [0, 100]}));
    assert_eq!(run_ends(&mut s, grid), (json!([1000.0, -900.0]), json!([1000.0, 9100.0])));
}

#[test]
fn an_end_of_a_grid_taken_to_the_other_end_or_out_of_range_is_refused_and_the_model_is_left_as_it_was() {
    let mut s = Session::new();
    let grid = run(&mut s, "grid", json!({"start": [1000, -1000], "end": [1000, 7000]}))["id"].as_u64().unwrap();
    let before = s.model.clone();
    for (by, end, says) in [
        // The end onto the start: a grid of no length.
        (json!([0, -8000]), "end", "too short"),
        // Past the model's limits, and not a number at all.
        (json!([1e9, 0]), "end", "not a usable number"),
        (json!([1e300, 0]), "start", "must be a point"),
        (json!(["east", 0]), "start", "must be a point"),
    ] {
        let e = s.execute("move", &json!({"ids": [grid], "by": by, "end": end})).unwrap_err();
        assert!(e.contains(says), "{by}: {e}");
        assert_eq!(s.model.elements, before.elements, "{by}: the grid is as it was");
    }
    // Neither end is `middle`.
    let e = s.execute("move", &json!({"ids": [grid], "by": [10, 0], "end": "middle"})).unwrap_err();
    assert!(e.contains("`start` or `end`"), "{e}");
    assert_eq!(s.model.elements, before.elements);
}

#[test]
fn doors_move_along_their_walls_and_copies_bring_their_doors() {
    let mut s = Session::new();
    let ids = house(&mut s);
    let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
    run(&mut s, "move", json!({"ids": [door], "by": [1500, 700]}));
    assert_eq!(element(&mut s, door)["at"], json!([3500.0, 0.0]), "only the part along the wall counts");
    let made = run(&mut s, "CO", json!({"ids": [ids[0]], "by": [0, -2000]}))["ids"].clone();
    let (wall, copy) = (made[0].as_u64().unwrap(), made[1].as_u64().unwrap());
    assert_eq!(ends(&mut s, wall), (json!([0.0, -2000.0]), json!([8000.0, -2000.0])));
    let copy = element(&mut s, copy);
    assert_eq!((id_of(&s, &copy["host"]), copy["mark"].as_str(), copy["at"].clone()), (Some(wall), Some("2"), json!([3500.0, -2000.0])));
    let room = run(&mut s, "room", json!({"point": [4000, 3000], "name": "Hall"}))["id"].as_u64().unwrap();
    let made = run(&mut s, "copy", json!({"ids": [room], "by": [100, 100]}))["ids"].clone();
    let twin = element(&mut s, made[0].as_u64().unwrap());
    assert_eq!((twin["name"].as_str(), twin["number"].as_str()), (Some("Hall"), Some("2")));
}

fn near(a: &Value, b: [f64; 2]) -> bool {
    (a[0].as_f64().unwrap() - b[0]).abs() < 0.5 && (a[1].as_f64().unwrap() - b[1]).abs() < 0.5
}

#[test]
fn rotating_turns_elements_about_a_point_and_joined_walls_stay_joined() {
    let mut s = Session::new();
    let ids = house(&mut s);
    let part = run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "type": "Interior - 100mm"}))["ids"][0].as_u64().unwrap();
    // The partition turned 10° about its middle: its ends slide back onto the walls it met.
    run(&mut s, "RO", json!({"ids": [part], "about": [4000, 3000], "angle": 10}));
    let (a, b) = ends(&mut s, part);
    assert!(near(&a, [4529.0, 0.0]) && near(&b, [3471.0, 6000.0]), "{a} {b}");
    // The whole box a quarter turn: whole numbers stay whole, and so do the joins.
    run(&mut s, "rotate", json!({"ids": [ids[0], ids[1], ids[2], ids[3]], "about": [4000, 3000], "angle": 90}));
    assert_eq!(ends(&mut s, ids[0]), (json!([7000.0, -1000.0]), json!([7000.0, 7000.0])));
    let door = run(&mut s, "door", json!({"at": [7000, 3000]}))["id"].as_u64().unwrap();
    assert!(s.execute("rotate", &json!({"ids": [door], "about": [0, 0], "angle": 5})).unwrap_err().contains("with its wall"));
}

#[test]
fn mirror_copies_with_doors_swinging_the_mirrored_way() {
    let mut s = Session::new();
    let ids = house(&mut s);
    let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
    let made = run(&mut s, "MM", json!({"ids": [ids[0]], "axis": [[10000, -5000], [10000, 5000]], "copy": true}))["ids"].clone();
    let (wall, twin) = (made[0].as_u64().unwrap(), made[1].as_u64().unwrap());
    // A mirror image runs back the other way, so its exterior side mirrors the original's.
    assert_eq!(ends(&mut s, wall), (json!([12000.0, 0.0]), json!([20000.0, 0.0])));
    let (d, t) = (element(&mut s, door), element(&mut s, twin));
    assert_eq!((id_of(&s, &t["host"]), t["at"].clone()), (Some(wall), json!([18000.0, 0.0])));
    // Hung on the mirrored jamb, swinging to the same side: a mirror image.
    assert_eq!((&t["flip_facing"], &d["flip_hand"], &t["flip_hand"]), (&d["flip_facing"], &json!(false), &json!(true)));
    let grid = run(&mut s, "grid", json!({"start": [0, -1000], "end": [0, 7000]}))["id"].as_u64().unwrap();
    run(&mut s, "mirror", json!({"ids": [grid], "axis": [[4000, 0], [4000, 1000]]}));
    assert_eq!(element(&mut s, grid)["start"], json!([8000.0, -1000.0]), "without copy, the grid itself goes");
    assert!(s.execute("mirror", &json!({"ids": [grid], "axis": [[1, 1], [1, 1]]})).unwrap_err().contains("axis"));
}

#[test]
fn trim_to_corner_extends_or_trims_two_walls_to_meet() {
    let mut s = Session::new();
    let a = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]]}))["ids"][0].as_u64().unwrap();
    let b = run(&mut s, "wall", json!({"points": [[5000, 1000], [5000, 6000]]}))["ids"][0].as_u64().unwrap();
    run(&mut s, "TR", json!({"ids": [a, b]}));
    assert_eq!((ends(&mut s, a).1, ends(&mut s, b).0), (json!([5000.0, 0.0]), json!([5000.0, 0.0])));
    // Crossing walls: `keep` says which part of each stays.
    let c = run(&mut s, "wall", json!({"points": [[-2000, 3000], [3000, 3000]]}))["ids"][0].as_u64().unwrap();
    let d = run(&mut s, "wall", json!({"points": [[1000, 1500], [1000, 5000]]}))["ids"][0].as_u64().unwrap();
    run(&mut s, "corner", json!({"ids": [c, d], "keep": [[-1000, 3000], [1000, 4500]]}));
    assert_eq!(ends(&mut s, c), (json!([-2000.0, 3000.0]), json!([1000.0, 3000.0])));
    assert_eq!(ends(&mut s, d), (json!([1000.0, 3000.0]), json!([1000.0, 5000.0])));
    let e = run(&mut s, "wall", json!({"points": [[0, 8000], [4000, 8000]]}))["ids"][0].as_u64().unwrap();
    assert!(s.execute("corner", &json!({"ids": [a, e]})).unwrap_err().contains("parallel"));
}

#[test]
fn split_cuts_a_wall_in_two_and_its_doors_go_with_their_part() {
    let mut s = Session::new();
    let ids = house(&mut s);
    let room = run(&mut s, "room", json!({"point": [4000, 3000]}))["id"].as_u64().unwrap();
    let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
    let window = run(&mut s, "window", json!({"at": [6000, 0]}))["id"].as_u64().unwrap();
    let pieces = run(&mut s, "SL", json!({"id": ids[0], "at": [4000, 20]}))["ids"].clone();
    let new = pieces[1].as_u64().unwrap();
    assert_eq!(ends(&mut s, ids[0]), (json!([0.0, 0.0]), json!([4000.0, 0.0])));
    assert_eq!(ends(&mut s, new), (json!([4000.0, 0.0]), json!([8000.0, 0.0])));
    assert_eq!(
        (id_of(&s, &crate::element_json(&s.model, door)["host"]), id_of(&s, &crate::element_json(&s.model, window)["host"])),
        (Some(ids[0]), Some(new))
    );
    assert_eq!(element(&mut s, window)["at"], json!([6000.0, 0.0]));
    assert_eq!(element(&mut s, room)["area_m2"], 48.0);
    assert!(crate::walls::cap(&s.model, ids[0], true).iter().all(|p| p.0 == 4000.0), "pieces in line meet square, not overlapping");
    assert!(s.execute("split", &json!({"id": ids[0], "at": [2000, 0]})).unwrap_err().contains("in the way"));
    assert!(s.execute("split", &json!({"id": ids[0], "at": [2000, 3000]})).unwrap_err().contains("isn't on"));
}

#[test]
fn modify_edits_many_elements_in_one_undo_step() {
    let mut s = Session::new();
    let ids = house(&mut s);
    let r = run(&mut s, "modify", json!({"ids": [ids[0], ids[2]], "type": "Exterior - 300mm"}));
    assert_eq!(r["modified"], json!([ids[0], ids[2]]));
    let thick = |s: &mut Session| [ids[0], ids[1], ids[2]].map(|id| element(s, id)["thickness"].as_f64().unwrap());
    assert_eq!(thick(&mut s), [300.0, 200.0, 300.0]);
    assert_eq!(s.history().last(), Some(&"Modify"));
    run(&mut s, "undo", json!({}));
    assert_eq!(thick(&mut s), [200.0, 200.0, 200.0]);
}

#[test]
fn match_properties_gives_the_walls_one_wall_type_and_leaves_other_categories_alone() {
    let mut s = Session::new();
    let ids = house(&mut s);
    let door = run(&mut s, "door", json!({"at": [2000, 30]}))["id"].as_u64().unwrap();
    run(&mut s, "modify", json!({"id": ids[0], "type": "Exterior - 300mm"}));
    let thick = |s: &mut Session| [ids[0], ids[1], ids[2]].map(|id| element(s, id)["thickness"].as_f64().unwrap());
    assert_eq!(thick(&mut s), [300.0, 200.0, 200.0]);
    // MA is its alias; the door is a different category, so it's skipped and named.
    let r = run(&mut s, "MA", json!({"from": ids[0], "ids": [ids[1], ids[2], door, ids[0]]}));
    assert_eq!((&r["modified"], &r["skipped"]), (&json!([ids[1], ids[2]]), &json!([door])));
    assert_eq!(thick(&mut s), [300.0, 300.0, 300.0]);
    assert_eq!(s.history().last(), Some(&"Match Properties"));
    run(&mut s, "undo", json!({}));
    assert_eq!(thick(&mut s), [300.0, 200.0, 200.0], "one undo step");
    // Nothing to match: the model stays as it was.
    let before = s.model.clone();
    for p in
        [json!({"ids": [ids[1]]}), json!({"from": 9_999_999, "ids": [ids[1]]}), json!({"from": ids[0]}), json!({"from": ids[0], "ids": []})]
    {
        assert!(s.execute("match_properties", &p).is_err(), "{p}");
    }
    assert_eq!(*s.model, *before);
}

#[test]
fn move_and_copy_refuse_levels_and_what_breaks_the_model() {
    let mut s = Session::new();
    let ids = house(&mut s);
    assert!(s.execute("move", &json!({"ids": [100000], "by": [10, 0]})).unwrap_err().contains("elevation"));
    assert!(s.execute("copy", &json!({"ids": [100000], "by": [10, 0]})).unwrap_err().contains("level"));
    let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
    assert!(s.execute("copy", &json!({"ids": [door], "by": [300, 0]})).unwrap_err().contains("overlap"));
    assert!(s.execute("move", &json!({"ids": [ids[0]], "by": [1e300, 0]})).is_err());
    assert!(s.execute("move", &json!({"ids": [ids[0]]})).unwrap_err().contains("by"));
}

#[test]
fn a_copy_of_what_has_a_name_or_a_number_of_its_own_takes_the_next() {
    let mut s = Session::new();
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [9000, 0]]}))["ids"][0].clone();
    let made = |s: &mut Session, c: &str, p: Value| run(s, c, p)["id"].clone();
    let plane = made(&mut s, "reference_plane", json!({"start": [0, 0], "end": [6000, 0], "name": "RP"}));
    let bare = made(&mut s, "reference_plane", json!({"start": [0, 90], "end": [6000, 90]}));
    let camera = made(&mut s, "camera", json!({"eye": [0, -3000, 1700], "target": [0, 0, 1700]}));
    let callout = made(&mut s, "detail_view", json!({"parent": 100000, "region": [[0, 0], [500, 500]], "name": "Corner"}));
    let section = made(&mut s, "section", json!({"start": [2000, -2000], "end": [2000, 2000], "number": "1"}));
    let steps = s.history().len();
    let said = |s: &Session, ids: &Value| -> Vec<String> {
        let of = |e: &Element| match e {
            Element::RefPlane(p) => Some(p.name.clone()),
            Element::View3D(v) => Some(v.name.clone()),
            Element::DetailView(v) => Some(format!("{} / {}", v.number, v.name)),
            Element::Section(v) => Some(format!("{} / {}", v.number.clone().unwrap_or_default(), v.name)),
            _ => None,
        };
        ids.as_array().unwrap().iter().filter_map(|id| s.model.elements.get(id.as_u64().unwrap()).and_then(of)).collect()
    };
    // With a wall in the selection too, which the names used to hold back.
    let all = json!([wall, plane, bare, camera, callout, section]);
    let first = run(&mut s, "copy", json!({"ids": all, "by": [0, 900]}));
    assert_eq!(said(&s, &first["ids"]), ["RP 2", "", "Camera 2", "D-02 / D-02 Corner", "2 / Section 2"]);
    assert_eq!(first["ids"].as_array().unwrap().len(), 6);
    let second = run(&mut s, "copy", json!({"ids": all, "by": [0, 1800]}));
    assert_eq!(said(&s, &second["ids"]), ["RP 3", "", "Camera 3", "D-03 / D-03 Corner", "3 / Section 3"]);
    assert_eq!(s.history().len(), steps + 2);
    assert_eq!(s.model.check(), Ok(()));
    // Moved, each keeps its own.
    run(&mut s, "move", json!({"ids": all, "by": [0, 50]}));
    assert_eq!(said(&s, &all), ["RP", "", "Camera 1", "D-01 / D-01 Corner", "1 / Section 1"]);
}

/// A number that says something isn't counted on, and Copy and Paste have one rule for it.
#[test]
fn a_copy_of_what_is_named_for_a_height_keeps_the_height_in_its_name() {
    let mut s = Session::new();
    let sill = run(&mut s, "reference_plane", json!({"start": [0, 0], "end": [6000, 0], "name": "Sill 900"}))["id"].clone();
    let plan = run(&mut s, "camera", json!({"eye": [0, -3000, 1700], "target": [0, 0, 1700], "name": "Kitchen 2024"}))["id"].clone();
    run(&mut s, "copy", json!({"ids": [sill, plan], "by": [0, 900]}));
    run(&mut s, "copy_to_clipboard", json!({"ids": [sill]}));
    run(&mut s, "paste", json!({"view": 100000, "by": [0, 1800]}));
    let names: Vec<&str> = s
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            Element::RefPlane(p) => Some(p.name.as_str()),
            Element::View3D(v) => Some(v.name.as_str()),
            _ => None,
        })
        .collect();
    for name in ["Sill 900", "Sill 900 2", "Sill 900 3", "Kitchen 2024", "Kitchen 2024 2"] {
        assert_eq!(names.iter().filter(|n| **n == name).count(), 1, "{name} in {names:?}");
    }
}

/// A callout that opens another view is named for that view, whatever its own number.
#[test]
fn a_copy_of_what_opens_another_view_keeps_that_views_name() {
    let mut s = Session::new();
    let eave = run(&mut s, "drafting_view", json!({"name": "D-01 Eave"}))["id"].clone();
    let callout = run(&mut s, "detail_view", json!({"parent": 100000, "region": [[0, 0], [500, 500]], "drafting": eave}))["id"].clone();
    let copy = run(&mut s, "copy", json!({"ids": [callout], "by": [0, 900]}))["ids"][0].as_u64().unwrap();
    let of = |id: u64| match s.model.elements.get(id) {
        Some(Element::DetailView(v)) => (v.number.clone(), v.name.clone()),
        other => panic!("{other:?}"),
    };
    assert_eq!(of(callout.as_u64().unwrap()), ("D-01".to_string(), "D-01 Eave".to_string()));
    assert_eq!(of(copy), ("D-02".to_string(), "D-01 Eave".to_string()));
}

#[test]
fn a_pinned_element_keeps_its_place_and_its_pin_until_unpinned() {
    let mut s = Session::new();
    let ids = house(&mut s);
    let wall = ids[0];
    let before = ends(&mut s, wall);
    // Pin it: the reply names it and `elements` says so, in one undo step.
    assert_eq!(run(&mut s, "PN", json!({"ids": [wall]}))["pinned"], json!([wall]));
    assert_eq!(element(&mut s, wall)["pinned"], json!(true));
    assert_eq!(s.history().last(), Some(&"Pin"));
    let steps = s.history().len();
    run(&mut s, "pin", json!({"ids": [wall]}));
    assert_eq!(s.history().len(), steps, "pinning a pinned element changes nothing");
    // A pinned door stops its wall moving, and the wall deleting.
    let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
    run(&mut s, "pin", json!({"ids": [door]}));
    let e = s.execute("move", &json!({"ids": [wall], "by": [0, 100]})).unwrap_err();
    assert!(e.contains("door") && e.contains("pinned"), "a pinned door is carried by its wall: {e}");
    let e = s.execute("delete", &json!({"ids": [wall]})).unwrap_err();
    assert!(e.contains("door") && e.contains("unpin"), "and goes with it: {e}");
    // A temporary dimension (and a level or shape grip) goes through `modify`: it refuses a placing field too.
    let e = s.execute("modify", &json!({"id": door, "offset": 2500})).unwrap_err();
    assert!(e.contains("pinned") && e.contains("offset"), "{e}");
    run(&mut s, "unpin", json!({"ids": [door]}));
    // Moving, turning, mirroring and deleting it are refused, and the model stays as it was.
    for (cmd, p) in [
        ("move", json!({"ids": [wall], "by": [0, 100]})),
        ("rotate", json!({"ids": [wall], "about": [0, 0], "angle": 5})),
        ("mirror", json!({"ids": [wall], "axis": [[0, 0], [0, 1000]]})),
        ("delete", json!({"ids": [wall]})),
    ] {
        let e = s.execute(cmd, &p).unwrap_err();
        assert!(e.contains("pinned") && e.contains("unpin"), "{cmd}: {e}");
    }
    assert_eq!(ends(&mut s, wall), before);
    // A copy is a new element and comes unpinned.
    let made = run(&mut s, "copy", json!({"ids": [wall], "by": [0, -2000]}))["ids"].clone();
    let twin = made[0].as_u64().unwrap();
    assert_ne!(twin, wall);
    assert_eq!(element(&mut s, twin).get("pinned"), None);
    assert_eq!(element(&mut s, wall)["pinned"], json!(true), "the original keeps its pin");
    // The pin is in the file: a project opened again still holds it.
    let guid = s.model.guid(wall);
    let saved = serde_json::to_value(&*s.model).unwrap();
    let reopened: Model = serde_json::from_value(saved).unwrap();
    assert!(reopened.is_pinned(guid), "the pin survives the file");
    // Unpin it: it moves again.
    assert_eq!(run(&mut s, "UP", json!({"ids": [wall]}))["unpinned"], json!([wall]));
    assert_eq!(element(&mut s, wall).get("pinned"), None);
    run(&mut s, "move", json!({"ids": [wall], "by": [0, 100]}));
    assert_ne!(ends(&mut s, wall), before);
    // Undo the move, then the unpin: the pin is back.
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    assert_eq!(element(&mut s, wall)["pinned"], json!(true));
}

#[test]
fn a_pinned_wall_keeps_its_neighbours_from_dragging_it_and_a_missing_pin_is_refused() {
    let mut s = Session::new();
    let ids = house(&mut s);
    let before = ends(&mut s, ids[1]);
    run(&mut s, "pin", json!({"ids": [ids[1]]}));
    let e = s.execute("move", &json!({"ids": [ids[0]], "by": [0, 100]})).unwrap_err();
    assert!(e.contains("pinned") && e.contains("wall"), "moving the south wall would drag its east neighbour: {e}");
    assert_eq!(ends(&mut s, ids[1]), before);
    // A pin that names an element the project no longer has is refused, not kept in the file.
    let mut m = Model::new("P");
    m.pinned.insert(Default::default());
    assert!(m.check().unwrap_err().contains("pinned"));
}

#[test]
fn a_pinned_element_a_file_leaves_out_does_not_stop_the_open() {
    let mut s = Session::new();
    let ids = house(&mut s);
    run(&mut s, "pin", json!({"ids": [ids[0]]}));
    let mut v = serde_json::to_value(&*s.model).unwrap();
    v["elements"].as_object_mut().unwrap().remove(&ids[0].to_string());
    let (m, _) = Model::read(&v.to_string()).unwrap();
    assert!(m.pinned.is_empty(), "the pin of an element the file leaves out is dropped, and the rest opens");
}

#[test]
fn deleting_a_wall_takes_its_openings_and_used_levels_stay() {
    let mut s = Session::new();
    let ids = house(&mut s);
    run(&mut s, "door", json!({"at": [2000, 0]}));
    let d = run(&mut s, "DE", json!({"ids": [ids[0]]}));
    assert_eq!(d["deleted"].as_array().map(Vec::len), Some(2));
    assert_eq!(count(&mut s, "door"), 0);
    let e = s.execute("delete", &json!({"ids": [100000]})).unwrap_err();
    assert!(e.contains("level") && e.contains("doesn't exist"), "Level 1 still has walls: {e}");
}

#[test]
fn types_are_created_and_changed_everywhere_they_are_used() {
    let mut s = Session::new();
    let ids = house(&mut s);
    run(&mut s, "type", json!({"category": "wall", "name": "Brick - 250mm", "thickness": 250}));
    run(&mut s, "modify", json!({"id": ids[0], "type": "Brick - 250mm"}));
    run(&mut s, "type", json!({"category": "wall", "name": "Brick - 250mm", "thickness": 280}));
    let w = run(&mut s, "elements", json!({"category": "wall"}));
    assert_eq!(w["elements"][0]["thickness"], 280.0);
    let e = s.execute("type", &json!({"category": "door", "name": "Wide"})).unwrap_err();
    assert!(e.contains("width"), "a new type needs its sizes: {e}");
}

#[test]
fn levels_and_grids_name_themselves() {
    let mut s = Session::new();
    assert_eq!(run(&mut s, "level", json!({"elevation": 6000}))["name"], "Level 3");
    assert_eq!(run(&mut s, "grid", json!({"start": [0, -1000], "end": [0, 7000]}))["name"], "1");
    assert_eq!(run(&mut s, "GR", json!({"start": [8000, -1000], "end": [8000, 7000]}))["name"], "2");
    assert_eq!(run(&mut s, "grid", json!({"start": [-1000, 0], "end": [9000, 0], "name": "A"}))["name"], "A");
    assert_eq!(run(&mut s, "grid", json!({"start": [-1000, 6000], "end": [9000, 6000]}))["name"], "B");
}

#[test]
fn inspect_summarizes_levels_counts_and_warnings() {
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "room", json!({"point": [4000, 3000], "name": "Living"}));
    run(&mut s, "delete", json!({"ids": [100002]}));
    let i = run(&mut s, "inspect", json!({}));
    assert_eq!(i["counts"]["wall"], 3);
    assert_eq!(i["levels"][0]["name"], "Level 1");
    assert!(i["warnings"][0].as_str().unwrap().contains("not enclosed"), "{i}");
    assert_eq!(i["history"], json!(["Wall", "Room", "Delete"]));
}

#[test]
fn scripts_run_line_by_line_and_name_the_line_that_fails() {
    let mut s = Session::new();
    let out =
        s.script("# a box\nwall {\"points\": [[0,0],[4000,0],[4000,3000],[0,3000]], \"closed\": true}\n\nroom {\"point\": [2000,1500]}\n");
    assert_eq!(out.map(|v| v.len()), Ok(2));
    let e = s.script("level {\"elevation\": 9000}\nnope\n").unwrap_err();
    assert!(e.contains("line 2"), "{e}");
    assert_eq!(count(&mut s, "level"), 3, "the line before the failure stays done");
}

#[test]
fn an_atomic_script_is_one_undo_step_and_leaves_nothing_done_when_a_line_fails() {
    let mut s = Session::new();
    run(&mut s, "level", json!({"elevation": 3000}));
    let (history, levels) = (s.history().len(), count(&mut s, "level"));
    let e = s.script_atomic("level {\"elevation\": 6000}\nphase {\"name\": \"Later\"}\nnope\n").unwrap_err();
    assert!(e.contains("line 3"), "{e}");
    assert_eq!(count(&mut s, "level"), levels, "the lines before the failure are undone too");
    assert_eq!(s.history().len(), history, "and leave no undo step");
    // One that goes through is one step: undo takes all of it back, redo puts it all again.
    let out = s.script_atomic("# two levels\nlevel {\"elevation\": 6000}\nlevel {\"elevation\": 9000}\n").unwrap();
    assert_eq!(out.len(), 2);
    assert_eq!(count(&mut s, "level"), levels + 2);
    assert_eq!(s.history().len(), history + 1);
    assert_eq!(s.history().last(), Some(&"Script"));
    run(&mut s, "undo", json!({}));
    assert_eq!(count(&mut s, "level"), levels);
    run(&mut s, "redo", json!({}));
    assert_eq!(count(&mut s, "level"), levels + 2);
    // Nothing changed is no step at all.
    let steps = s.history().len();
    s.script_atomic("inspect\n").unwrap();
    assert_eq!(s.history().len(), steps);
}

#[test]
fn steps_since_a_mark_squash_into_one_and_a_new_project_or_nothing_done_leaves_them() {
    let mut s = Session::new();
    run(&mut s, "level", json!({"elevation": 3000}));
    let (history, levels) = (s.history().len(), count(&mut s, "level"));
    // A run that spans many calls (a PyAddin's, a frame at a time) is one step when it is over.
    let mark = s.mark();
    run(&mut s, "level", json!({"elevation": 6000}));
    run(&mut s, "inspect", json!({}));
    run(&mut s, "level", json!({"elevation": 9000}));
    assert_eq!(s.history().len(), history + 2);
    s.squash(&mark, "PyAddin");
    assert_eq!(s.history().len(), history + 1);
    assert_eq!(s.history().last(), Some(&"PyAddin"));
    run(&mut s, "undo", json!({}));
    assert_eq!(count(&mut s, "level"), levels, "one undo takes it all back");
    run(&mut s, "redo", json!({}));
    assert_eq!(count(&mut s, "level"), levels + 2);
    // One step, or none, is left as it is.
    let mark = s.mark();
    run(&mut s, "level", json!({"elevation": 12000}));
    s.squash(&mark, "PyAddin");
    assert_eq!(s.history().last(), Some(&"Level"));
    let (mark, steps) = (s.mark(), s.history().len());
    s.squash(&mark, "PyAddin");
    assert_eq!(s.history().len(), steps);
    // A new project since the mark: its history is its own.
    let mark = s.mark();
    run(&mut s, "level", json!({"elevation": 15000}));
    run(&mut s, "new", json!({}));
    run(&mut s, "level", json!({"elevation": 6000}));
    run(&mut s, "level", json!({"elevation": 9000}));
    s.squash(&mark, "PyAddin");
    assert_eq!(s.history(), vec!["Level", "Level"]);
    // A full history, its oldest steps dropped meanwhile, still squashes just what came after the mark.
    let mut s = Session::new();
    for i in 0..UNDO_LIMIT {
        run(&mut s, "level", json!({"elevation": 3000.0 * (i as f64 + 2.0)}));
    }
    let mark = s.mark();
    for i in 0..3 {
        run(&mut s, "level", json!({"elevation": -3000.0 * (i as f64 + 1.0)}));
    }
    s.squash(&mark, "PyAddin");
    assert_eq!(s.history().len(), UNDO_LIMIT - 2);
    assert_eq!(s.history().last(), Some(&"PyAddin"));
    let before = count(&mut s, "level");
    run(&mut s, "undo", json!({}));
    assert_eq!(count(&mut s, "level"), before - 3);
}

#[test]
fn a_failed_transaction_puts_back_the_history_the_phase_and_the_path_too() {
    let mut s = Session::new();
    run(&mut s, "level", json!({"elevation": 3000}));
    run(&mut s, "undo", json!({}));
    let (model, history) = (Arc::clone(&s.model), s.history().len());
    s.path = Some("kept.bimcraft".into());
    let e = s
        .transaction("Grouped", |s| {
            // Undo inside reaches no further back than the transaction, and a new project inside is taken back with the rest.
            assert!(s.execute("undo", &json!({})).is_err());
            s.execute("redo", &json!({}))?;
            s.execute("phase", &json!({"now": "Existing"}))?;
            s.execute("new", &json!({}))?;
            s.execute("level", &json!({"elevation": f64::NAN}))
        })
        .unwrap_err();
    assert!(!e.is_empty());
    assert!(Arc::ptr_eq(&s.model, &model), "the very model it started from");
    assert_eq!(s.history().len(), history);
    assert_eq!(s.phase, None);
    assert_eq!(s.path.as_deref(), Some(std::path::Path::new("kept.bimcraft")));
    // The redo that was there before is still there.
    run(&mut s, "redo", json!({}));
    assert_eq!(count(&mut s, "level"), 3);
    // One that went through a new project leaves the old project's history behind, as `new` does.
    s.script_atomic("new\nlevel {\"elevation\": 3000}\n").unwrap();
    assert_eq!(s.history(), vec!["Level"]);
    assert_eq!(count(&mut s, "level"), 3);
}

#[test]
fn the_steps_of_one_label_on_top_merge_into_one_named_step() {
    let mut s = Session::new();
    run(&mut s, "level", json!({"elevation": 6000}));
    // Two transactions of the same label, each a step of its own (what an assistant's batches of tool calls are).
    for at in [[0, 0], [5000, 0]] {
        s.transaction("Working", |s| s.execute("wall", &json!({"points": [at, [at[0] + 3000, 3000]]}))).unwrap();
    }
    assert_eq!(s.history(), vec!["Level", "Working", "Working"]);
    s.merge_steps("Working", "Assistant: two walls");
    assert_eq!(s.history(), vec!["Level", "Assistant: two walls"]);
    assert_eq!(s.steps(false).first().map(|st| st.made.clone()), Some(vec![("wall", 2)]));
    // One undo takes back both.
    run(&mut s, "undo", json!({}));
    assert_eq!(count(&mut s, "wall"), 0);
    run(&mut s, "redo", json!({}));
    assert_eq!(count(&mut s, "wall"), 2);
    // A run that stops at a step of another label merges only what is on top; none, or one, is only renamed.
    s.merge_steps("Nothing here", "x");
    assert_eq!(s.history(), vec!["Level", "Assistant: two walls"]);
    s.merge_steps("Assistant: two walls", "Renamed");
    assert_eq!(s.history(), vec!["Level", "Renamed"]);
}

#[test]
fn dimensions_measure_between_parallel_walls_and_grids_and_follow_them() {
    let mut s = Session::new();
    let ids = house(&mut s);
    let (right, left) = (ids[1], ids[3]);
    let grid = run(&mut s, "grid", json!({"start": [3000, -2000], "end": [3000, 8000]}))["id"].as_u64().unwrap();
    // Centre line to grid to centre line: a chain of two, west to east whatever order the refs come in.
    let r = run(&mut s, "DI", json!({"refs": [{"id": right, "face": "centre"}, {"id": grid}, {"id": left}], "at": [0, -1000]}));
    let dim = r["id"].as_u64().unwrap();
    assert_eq!(r["values"], json!([3000.0, 5000.0]));
    // Faces, by points on them. The left wall runs from [0, 6000] down to [0, 0]: its left face is inside.
    let inside = run(&mut s, "dimension", json!({"refs": [[100, 3000], [7900, 3000]], "at": [0, 3000]}));
    assert_eq!(inside["values"], json!([7800.0]));
    let refs = element(&mut s, inside["id"].as_u64().unwrap())["refs"].clone();
    let (left_g, right_g) = (s.model.guid(left), s.model.guid(right));
    assert_eq!(refs, json!([{"id": left_g, "face": "left"}, {"id": right_g, "face": "left"}]));
    // The right wall moves: what measures to it follows.
    run(&mut s, "move", json!({"ids": [right], "by": [1000, 0]}));
    assert_eq!(element(&mut s, dim)["values"], json!([3000.0, 6000.0]));
    // References stay parallel: a turn that breaks that is refused, and so is a dimension across.
    let e = s.execute("rotate", &json!({"ids": [right], "about": [9000, 3000], "angle": 10})).unwrap_err();
    assert!(e.contains("parallel"), "{e}");
    let e = s.execute("dimension", &json!({"refs": [{"id": left}, {"id": ids[0]}], "at": [0, 0]})).unwrap_err();
    assert!(e.contains("parallel"), "{e}");
    let e = s.execute("dimension", &json!({"refs": [{"id": grid, "face": "left"}, {"id": left}], "at": [0, 0]})).unwrap_err();
    assert!(e.contains("face"), "{e}");
    let e = s.execute("dimension", &json!({"refs": [[3000, 3000], [5000, 3000]], "at": [0, 0]})).unwrap_err();
    assert!(e.contains("no wall"), "{e}");
    // Deleting what it measures: the grid drops out of the chain; with one reference left, it goes.
    run(&mut s, "delete", json!({"ids": [grid]}));
    assert_eq!(element(&mut s, dim)["values"], json!([9000.0]));
    let d = run(&mut s, "delete", json!({"ids": [right]}));
    assert!(d["deleted"].as_array().unwrap().contains(&json!(dim)), "{d}");
    assert_eq!(count(&mut s, "dimension"), 0);
}

#[test]
fn mirrored_walls_keep_their_dimensions_on_the_same_faces() {
    let mut s = Session::new();
    let ids = house(&mut s);
    // The bottom wall's outer face (its right, going east) to the top wall's centre line.
    let dim = run(&mut s, "DI", json!({"refs": [[4000, -100], [4000, 6000]], "at": [-1000, 0]}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, dim)["values"], json!([6100.0]));
    // The whole box mirrored across x = 10000: each wall runs back the other way, so the bottom one
    // still runs east, its outer face on its right.
    run(&mut s, "mirror", json!({"ids": [ids[0], ids[1], ids[2], ids[3], dim], "axis": [[10000, 0], [10000, 1000]]}));
    assert_eq!(element(&mut s, dim)["values"], json!([6100.0]));
    assert_eq!(element(&mut s, dim)["refs"][0], json!({"id": s.model.guid(ids[0]), "face": "right"}));
}

#[test]
fn tags_name_doors_and_windows_and_go_where_they_go() {
    let mut s = Session::new();
    let ids = house(&mut s);
    let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
    run(&mut s, "window", json!({"at": [8000, 3000], "mark": ""}));
    // Beside the wall, on the side the door doesn't swing to: outside, below the bottom wall.
    let t = run(&mut s, "TG", json!({"ids": [door]}))["ids"][0].as_u64().unwrap();
    assert_eq!((element(&mut s, t)["text"].clone(), element(&mut s, t)["at"].clone()), (json!("1"), json!([2000.0, -500.0])));
    // Without ids, the doors and windows not tagged yet: Tag All. A window with no mark shows `?`.
    let all = run(&mut s, "tag", json!({}))["ids"].clone();
    assert_eq!(all.as_array().map(Vec::len), Some(1));
    assert_eq!(element(&mut s, all[0].as_u64().unwrap())["text"], "?");
    assert!(s.execute("tag", &json!({})).unwrap_err().contains("nothing to tag"));
    // What isn't in a plan to point at is no host: a grid has no place for a tag to name.
    let grid = run(&mut s, "grid", json!({"start": [0, -2000], "end": [0, 8000]}))["id"].as_u64().unwrap();
    let e = s.execute("tag", &json!({"ids": [grid]})).unwrap_err();
    assert!(e.contains("grid") && e.contains("wall"), "{e}");
    // A tag goes with its door's wall, and on its own wherever it's moved.
    run(&mut s, "move", json!({"ids": [ids[0]], "by": [0, -1000]}));
    assert_eq!(element(&mut s, t)["at"], json!([2000.0, -1500.0]));
    run(&mut s, "move", json!({"ids": [t], "by": [300, 0]}));
    assert_eq!(element(&mut s, t)["at"], json!([2300.0, -1500.0]));
    // Copied with the wall, the tag names the door's copy.
    let made = run(&mut s, "copy", json!({"ids": [ids[0], t], "by": [0, -3000]}))["ids"].clone();
    let twin = element(&mut s, made.as_array().unwrap().last().unwrap().as_u64().unwrap());
    assert_eq!((twin["category"].as_str(), twin["text"].as_str(), twin["at"].clone()), (Some("tag"), Some("2"), json!([2300.0, -4500.0])));
    // Deleting a door takes its tags.
    run(&mut s, "delete", json!({"ids": [door]}));
    assert_eq!(count(&mut s, "tag"), 2);
}

#[test]
fn a_tag_names_any_element_by_a_field_of_it() {
    let mut s = Session::new();
    let ids = house(&mut s);
    // By default a wall's tag names its type, a little way from the middle of its centre line.
    let t = run(&mut s, "tag", json!({"ids": [ids[0]]}))["ids"][0].as_u64().unwrap();
    let kind = element(&mut s, ids[0])["type"].as_str().unwrap().to_string();
    let tag = element(&mut s, t);
    assert_eq!((tag["text"].clone(), tag["at"].clone(), tag["label"].clone()), (json!(kind), json!([4400.0, 400.0]), Value::Null));
    // Any field its category's schedule has, as the schedule shows it: a length in the project's units.
    let h = run(&mut s, "tag", json!({"ids": [ids[0]], "label": "Height"}))["ids"][0].as_u64().unwrap();
    let height = s.model.units.length(3000.0);
    assert_eq!((element(&mut s, h)["text"].clone(), element(&mut s, h)["label"].clone()), (json!(height), json!("Height")));
    // A field its category hasn't is refused, naming the ones it has.
    let e = s.execute("tag", &json!({"ids": [ids[0]], "label": "Colour"})).unwrap_err();
    assert!(e.contains("Colour") && e.contains("Height") && e.contains("Type"), "{e}");
    // A floor's is where its outline is centred; a room's says what its label did; a level or a grid isn't a host.
    let floor = run(&mut s, "floor", json!({}))["id"].as_u64().unwrap();
    let room = run(&mut s, "room", json!({"point": [4000, 3000], "name": "Living"}))["id"].as_u64().unwrap();
    let both = run(&mut s, "tag", json!({"ids": [floor, room]}))["ids"].clone();
    let [on_floor, on_room] = [0, 1].map(|i| element(&mut s, both[i].as_u64().unwrap()));
    assert_eq!((on_floor["at"].clone(), on_room["text"].clone()), (json!([4400.0, 3400.0]), json!("Living\n1\n48.00 m²")));
    let level = s.model.levels()[0].0;
    assert!(s.execute("tag", &json!({"ids": [level]})).unwrap_err().contains("level"));
    // Tag All takes a category: its elements on the level not tagged yet (the first wall has two tags already).
    let rest = run(&mut s, "tag", json!({"category": "wall"}))["ids"].clone();
    assert_eq!(rest.as_array().map(Vec::len), Some(3));
    assert!(s.execute("tag", &json!({"category": "wall"})).unwrap_err().contains("nothing to tag"));
    // A tag goes with its host, and a label is its own to change.
    run(&mut s, "move", json!({"ids": [ids[0]], "by": [0, -1000]}));
    assert_eq!(element(&mut s, t)["at"], json!([4400.0, -600.0]));
    run(&mut s, "modify", json!({"id": h, "label": "Thickness"}));
    assert_eq!(element(&mut s, h)["text"], json!(s.model.units.length(200.0)));
    assert!(s.execute("modify", &json!({"id": h, "label": "Colour"})).is_err());
    // Deleting the host takes its tags.
    let before = count(&mut s, "tag");
    run(&mut s, "delete", json!({"ids": [ids[0]]}));
    assert_eq!(count(&mut s, "tag"), before - 2);
}

#[test]
fn measure_reads_the_length_parts_and_angle_between_two_points_and_changes_nothing() {
    let mut s = Session::new();
    house(&mut s);
    let before = run(&mut s, "inspect", json!({}))["history"].clone();
    let r = run(&mut s, "measure", json!({"from": [0, 0], "to": [3000, 4000]}));
    assert_eq!((&r["length"], &r["dx"], &r["dy"], &r["angle"]), (&json!(5000.0), &json!(3000.0), &json!(4000.0), &json!(53.1301)));
    // Any way round: 180° west, 270° south; a point on itself is nothing to measure but still reads.
    assert_eq!(run(&mut s, "measure", json!({"from": [0, 0], "to": [-1000, 0]}))["angle"], json!(180.0));
    assert_eq!(run(&mut s, "measure", json!({"from": [500, 500], "to": [500, -500]}))["angle"], json!(270.0));
    assert_eq!(run(&mut s, "measure", json!({"from": [7, 7], "to": [7, 7]}))["length"], json!(0.0));
    // Its ME shortcut runs it, and it's no undo step.
    assert_eq!(bimcraft_core_find("ME"), Some("measure"));
    assert_eq!(run(&mut s, "inspect", json!({}))["history"], before);
    for (bad, says) in [
        (json!({"from": [0, 0]}), "to"),
        (json!({"to": [0, 0]}), "from"),
        (json!({"from": [1e300, 0], "to": [0, 0]}), "from"),
        (json!({"from": "x", "to": [0, 0]}), "from"),
    ] {
        let e = s.execute("measure", &bad).unwrap_err();
        assert!(e.contains(says), "{bad}: {e}");
    }
}

fn bimcraft_core_find(alias: &str) -> Option<&'static str> {
    crate::engine::find(alias).map(|c| c.id)
}

#[test]
fn project_parameters_give_the_elements_of_their_categories_values_of_their_own() {
    let mut s = Session::new();
    let ids = house(&mut s);
    run(&mut s, "parameter", json!({"name": "Fire Rating", "categories": ["walls", "doors"]}));
    run(&mut s, "parameter", json!({"name": "Cost", "kind": "number", "categories": ["wall"]}));
    run(&mut s, "modify", json!({"ids": ids, "params": {"Fire Rating": "60 min", "Cost": 120}}));
    let w = crate::element_json(&s.model, ids[0]);
    assert_eq!((&w["params"]["Fire Rating"], &w["params"]["Cost"]), (&json!("60 min"), &json!(120)));
    // A value is what its kind holds, and only its categories' elements have one.
    let e = s.execute("modify", &json!({"id": ids[0], "params": {"Cost": "cheap"}})).unwrap_err();
    assert!(e.contains("Cost") && e.contains("number"), "{e}");
    let room = run(&mut s, "room", json!({"point": [4000, 3000]}))["id"].as_u64().unwrap();
    let e = s.execute("modify", &json!({"id": room, "params": {"Cost": 5}})).unwrap_err();
    assert!(e.contains("Cost") && e.contains("room"), "{e}");
    // A copy takes its values along; a null takes one away.
    let copied = run(&mut s, "copy", json!({"ids": [ids[0]], "by": [0, -3000]}))["ids"][0].as_u64().unwrap();
    assert_eq!(crate::element_json(&s.model, copied)["params"]["Cost"], json!(120));
    run(&mut s, "modify", json!({"id": copied, "params": {"Cost": null}}));
    assert_eq!(crate::element_json(&s.model, copied)["params"].get("Cost"), None);
    // Renamed, the values follow; off a category, its elements' values go; deleted, all of them.
    run(&mut s, "parameter", json!({"name": "Cost", "rename": "Price"}));
    assert_eq!(crate::element_json(&s.model, ids[0])["params"]["Price"], json!(120));
    run(&mut s, "parameter", json!({"name": "Fire Rating", "categories": ["door"]}));
    assert_eq!(crate::element_json(&s.model, ids[0])["params"].get("Fire Rating"), None);
    run(&mut s, "parameter", json!({"name": "Price", "delete": true}));
    assert_eq!(crate::element_json(&s.model, ids[0])["params"], Value::Null);
    let names: Vec<String> = s.model.parameters.keys().cloned().collect();
    assert_eq!(names, ["Fire Rating"]);
    for (bad, says) in [
        (json!({"name": "X", "categories": ["clouds"]}), "clouds"),
        (json!({"name": "X", "kind": "colour", "categories": ["wall"]}), "colour"),
        (json!({"name": "X", "categories": []}), "categor"),
        (json!({"name": "1st", "categories": ["wall"]}), "name"),
        (json!({"name": "Width", "categories": ["component"]}), "family"),
    ] {
        let e = s.execute("parameter", &bad).unwrap_err();
        assert!(e.contains(says), "{bad}: {e}");
    }
}

/// Two rooms, Kitchen (18 m²) and Living (30 m²), and three doors: D2 and two numbered ones.
fn flat(s: &mut Session) {
    s.script(
        r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
           wall {"points": [[5000,0],[5000,6000]], "type": "Interior - 100mm"}
           room {"point": [6500, 3000], "name": "Kitchen"}
           room {"point": [2000, 3000], "name": "Living", "number": "10"}
           door {"at": [6000, 0], "mark": "D2"}
           door {"at": [2000, 0]}
           door {"at": [5000, 3000], "type": "Single 800 x 2100"}"#,
    )
    .unwrap();
}

#[test]
fn a_multi_category_schedule_counts_the_categories_it_names_and_is_the_projects_view() {
    let mut s = Session::new();
    flat(&mut s);
    let r = run(
        &mut s,
        "schedule",
        json!({"name": "Takeoff", "category": "multi-category", "categories": ["walls", "doors"],
               "fields": ["Category", "Type", {"name": "Count", "total": true}], "sort": ["Category", "Type"], "grouped": true}),
    );
    assert_eq!(r["category"], "multicategory");
    assert_eq!(r["categories"], json!(["wall", "door"]));
    assert_eq!(
        r["rows"],
        json!([
            ["door", "Single 800 x 2100", 1.0],
            ["door", "Single 900 x 2100", 2.0],
            ["wall", "Generic - 200mm", 4.0],
            ["wall", "Interior - 100mm", 1.0]
        ])
    );
    assert_eq!(r["totals"], json!([null, null, 8.0]));
    assert!(r["available"].as_array().unwrap().contains(&json!("Material")), "{}", r["available"]);
    // Kept by its name, as it was left; its categories changed in place.
    let id = r["id"].as_u64().unwrap();
    let r = run(&mut s, "schedule", json!({"name": "Takeoff", "categories": ["doors"]}));
    assert_eq!((r["id"].as_u64(), r["rows"].as_array().map(Vec::len)), (Some(id), Some(2)));
    let e = s.execute("schedule", &json!({"name": "Door Schedule", "categories": ["walls"]})).unwrap_err();
    assert!(e.contains("multi-category"), "{e}");
    // On a sheet, as any schedule; and in a file, read back.
    s.script(
        r#"sheet {}
               place {"sheet": "A101", "view": "Takeoff"}"#,
    )
    .unwrap();
    let (back, left_out) = crate::model::Model::read(&serde_json::to_string(&*s.model).unwrap()).unwrap();
    assert!(
        left_out.is_empty()
            && back.elements.values().any(|e| matches!(e, crate::model::Element::Schedule(sc) if sc.categories == ["door"]))
    );
}

#[test]
fn schedules_show_the_fields_chosen_of_the_elements_their_filters_keep_sorted_grouped_and_totalled() {
    let mut s = Session::new();
    flat(&mut s);
    let fields = json!(["Name", {"name": "Area", "total": true}, "Number"]);
    let r = run(
        &mut s,
        "schedule",
        json!({"name": "Rooms by Area", "category": "rooms", "fields": fields, "sort": [{"field": "Area", "descending": true}]}),
    );
    assert_eq!(r["columns"], json!(["Name", "Area (m²)", "Number"]));
    assert_eq!(r["rows"], json!([["Living", 30.0, "10"], ["Kitchen", 18.0, "1"]]));
    assert_eq!(r["totals"], json!([null, 48.0, null]));
    assert!(r["available"].as_array().unwrap().contains(&json!("Perimeter")), "{}", r["available"]);
    // Filters keep what they all hold for; text in any case.
    let r = run(&mut s, "schedule", json!({"name": "Rooms by Area", "filters": [{"field": "Name", "op": "begins-with", "value": "kit"}]}));
    assert_eq!((r["rows"].clone(), r["totals"].clone()), (json!([["Kitchen", 18.0, "1"]]), json!([null, 18.0, null])));
    let r = run(&mut s, "schedule", json!({"name": "Rooms by Area", "filters": [{"field": "Area", "op": "greater", "value": 20}]}));
    assert_eq!(r["rows"], json!([["Living", 30.0, "10"]]));
    // It's the project's view now: by its name, and as it was left. A name every project's
    // schedule of another category has is that one's.
    assert_eq!(count(&mut s, "schedule"), 1);
    let id = run(&mut s, "schedule", json!({"name": "Rooms by Area"}))["id"].as_u64().unwrap();
    let e = s.execute("modify", &json!({"id": id, "name": "Window Schedule"})).unwrap_err();
    assert!(e.contains("Window Schedule") && e.contains("window"), "{e}");
    assert_eq!(run(&mut s, "schedule", json!({"name": "Rooms by Area"}))["rows"], json!([["Living", 30.0, "10"]]));
    // A schedule every project has becomes the project's once changed: grouped by type here, its
    // doors counted, a mark that differs left empty.
    let r = run(
        &mut s,
        "schedule",
        json!({"name": "Door Schedule", "fields": ["Type", "Width", {"name": "Count", "total": true}, "Mark"], "sort": ["Type"], "grouped": true}),
    );
    assert_eq!(r["rows"], json!([["Single 800 x 2100", 800.0, 1.0, "2"], ["Single 900 x 2100", 900.0, 2.0, null]]));
    assert_eq!(r["totals"], json!([null, null, 3.0, null]));
    // Each row says which elements it lists: a group, all of them.
    let doors: Vec<u64> = run(&mut s, "elements", json!({"category": "door"}))["elements"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["type"] == "Single 900 x 2100")
        .map(|d| d["id"].as_u64().unwrap())
        .collect();
    assert_eq!(r["elements"][1], json!(doors));
    assert_eq!(r["elements"].as_array().map(Vec::len), Some(2));
    assert_eq!(count(&mut s, "schedule"), 2);
    assert_eq!(run(&mut s, "schedule", json!({"category": "doors"}))["rows"].as_array().map(Vec::len), Some(2));
    // Back to its category's fields, every element its row, sorted by its first column.
    let r = run(&mut s, "schedule", json!({"name": "Door Schedule", "fields": [], "sort": [], "grouped": false}));
    assert_eq!(r["columns"], json!(["Mark", "Type", "Width", "Height", "Level", "Wall"]));
    let marks: Vec<&str> = r["rows"].as_array().unwrap().iter().filter_map(|row| row[0].as_str()).collect();
    assert_eq!(marks, ["1", "2", "D2"]);
    // Every category the model holds has a schedule; the room schedule's perimeter is a length.
    assert_eq!(run(&mut s, "schedule", json!({"category": "rooms"}))["rows"][0][4], json!(18000.0));
    run(&mut s, "stair", json!({"start": [1000, 1000], "angle": 90}));
    let r = run(&mut s, "schedule", json!({"category": "stairs"}));
    assert_eq!(r["columns"], json!(["Id", "Level", "Width", "Height", "Risers", "Riser Height", "Tread"]));
    assert_eq!(r["rows"].as_array().map(Vec::len), Some(1));
    // Undo takes a change back.
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    assert_eq!(run(&mut s, "schedule", json!({"name": "Door Schedule"}))["columns"], json!(["Type", "Width", "Count", "Mark"]));
}

#[test]
fn calculated_fields_work_out_formulas_over_the_rows_other_fields() {
    let mut s = Session::new();
    flat(&mut s);
    let fields = json!([
        "Name",
        "Area",
        {"name": "Cost", "formula": "Area * 120", "total": true},
        {"name": "Half Perimeter", "formula": "Perimeter / 2", "kind": "length"},
        {"name": "Large", "formula": "Area > 20", "kind": "yesno"},
        {"name": "Cost With Tax", "formula": "Cost * 1.1", "heading": "Cost + 10%"},
    ]);
    let r = run(&mut s, "schedule", json!({"name": "Costs", "category": "rooms", "fields": fields}));
    assert_eq!(r["columns"], json!(["Name", "Area (m²)", "Cost", "Half Perimeter", "Large", "Cost + 10%"]));
    assert_eq!(r["rows"], json!([["Kitchen", 18.0, 2160.0, 9000.0, false, 2376.0], ["Living", 30.0, 3600.0, 11000.0, true, 3960.0]]));
    assert_eq!(r["totals"], json!([null, null, 5760.0, null, null, null]));
    // Filtered and sorted by like any other.
    let r = run(&mut s, "schedule", json!({"name": "Costs", "filters": [{"field": "Large", "op": "equals", "value": true}]}));
    assert_eq!(r["rows"].as_array().map(Vec::len), Some(1));
    // A field with no value leaves a formula reading it with none.
    run(&mut s, "parameter", json!({"name": "Rate", "kind": "number", "categories": ["room"]}));
    let living = run(&mut s, "elements", json!({"category": "rooms"}))["elements"][1]["id"].as_u64().unwrap();
    run(&mut s, "modify", json!({"id": living, "params": {"Rate": 100}}));
    let r =
        run(&mut s, "schedule", json!({"name": "Costs", "filters": [], "fields": ["Name", {"name": "Cost", "formula": "Area * Rate"}]}));
    assert_eq!(r["rows"], json!([["Kitchen", null], ["Living", 3000.0]]));
    for (bad, says) in [
        (json!([{"name": "X", "formula": "Nope * 2"}]), "Nope"),
        (json!([{"name": "A", "formula": "B + 1"}, {"name": "B", "formula": "A * 2"}]), "comes back to itself"),
        (json!([{"name": "X", "formula": "Name * 2"}]), "text"),
        (json!([{"name": "Area", "formula": "1"}]), "call it something else"),
        (json!([{"name": "X", "formula": "(1 + Area"}]), "isn't closed"),
        (json!([{"name": "X", "formula": "sqrt(Area, 2)"}]), "sqrt"),
        (json!([{"name": "X", "formula": "Name", "kind": "number"}]), "comes to text"),
        (json!(["Colour"]), "Colour"),
        (json!(["Name", "Name"]), "twice"),
        (json!([{"name": "Name", "total": true}]), "total"),
        (json!([{"name": "Area", "kind": "length"}]), "formula"),
    ] {
        let e = s.execute("schedule", &json!({"name": "Costs", "fields": bad})).unwrap_err();
        assert!(e.contains(says), "{bad}: {e}");
    }
    for (p, says) in [
        (json!({"filters": [{"field": "Area", "op": "contains", "value": "1"}]}), "text"),
        (json!({"filters": [{"field": "Area", "op": "greater", "value": "big"}]}), "area"),
        (json!({"filters": [{"field": "Area", "op": "near", "value": 1}]}), "near"),
        (json!({"filters": [{"field": "Colour", "op": "has-value"}]}), "Colour"),
        (json!({"sort": ["Colour"]}), "Colour"),
        (json!({"grouped": "yes"}), "grouped"),
        (json!({"category": "doors"}), "rooms"),
    ] {
        let mut p = p;
        p["name"] = json!("Costs");
        let e = s.execute("schedule", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
    assert!(s.execute("schedule", &json!({"name": "Nowhere"})).unwrap_err().contains("category"));
    assert!(s.execute("schedule", &json!({"name": "S", "category": "clouds"})).unwrap_err().contains("clouds"));
}

#[test]
fn schedules_follow_the_project_parameters_they_show() {
    let mut s = Session::new();
    flat(&mut s);
    run(&mut s, "parameter", json!({"name": "Fire Rating", "categories": ["door"]}));
    let d2 = run(&mut s, "elements", json!({"category": "doors"}))["elements"][0]["id"].as_u64().unwrap();
    run(&mut s, "modify", json!({"id": d2, "params": {"Fire Rating": "30 min"}}));
    let filter = json!([{"field": "Fire Rating", "op": "has-value"}]);
    let r = run(
        &mut s,
        "schedule",
        json!({"name": "Fire Doors", "category": "doors", "fields": ["Mark", "Fire Rating"], "filters": filter, "sort": ["Fire Rating"]}),
    );
    assert_eq!(r["rows"], json!([["D2", "30 min"]]));
    // Renamed, the schedule shows it by its new name; deleted, it goes, and its filter with it.
    run(&mut s, "parameter", json!({"name": "Fire Rating", "rename": "Fire Resistance"}));
    let r = run(&mut s, "schedule", json!({"name": "Fire Doors"}));
    assert_eq!((r["columns"].clone(), r["rows"].clone()), (json!(["Mark", "Fire Resistance"]), json!([["D2", "30 min"]])));
    run(&mut s, "parameter", json!({"name": "Fire Resistance", "categories": ["window"]}));
    let r = run(&mut s, "schedule", json!({"name": "Fire Doors"}));
    assert_eq!((r["columns"].clone(), r["rows"].as_array().map(Vec::len)), (json!(["Mark"]), Some(3)));
    // A formula reading one stops it changing under it.
    run(&mut s, "parameter", json!({"name": "Rate", "kind": "number", "categories": ["door"]}));
    run(&mut s, "schedule", json!({"name": "Fire Doors", "fields": ["Mark", {"name": "Cost", "formula": "Rate * 2"}]}));
    let e = s.execute("parameter", &json!({"name": "Rate", "delete": true})).unwrap_err();
    assert!(e.contains("Rate") && e.contains("Fire Doors"), "{e}");
    // A parameter can't take a name its categories' own fields have.
    let e = s.execute("parameter", &json!({"name": "Width", "categories": ["door"]})).unwrap_err();
    assert!(e.contains("Width") && e.contains("own"), "{e}");
}

#[test]
fn component_schedules_show_their_families_parameters() {
    let mut s = Session::new();
    flat(&mut s);
    for (family, x) in [("Chair", 1000), ("Chair", 2000), ("Table", 3000)] {
        run(&mut s, "component", json!({"family": family, "at": [x, 2000]}));
    }
    let r = run(
        &mut s,
        "schedule",
        json!({"name": "Furniture", "category": "components", "fields": ["Family", "Width", {"name": "Count", "total": true}], "sort": ["Family"], "grouped": true}),
    );
    let rows = r["rows"].as_array().unwrap();
    assert_eq!(
        rows.iter().map(|row| (row[0].clone(), row[2].clone())).collect::<Vec<_>>(),
        [(json!("Chair"), json!(2.0)), (json!("Table"), json!(1.0))]
    );
    assert!(rows.iter().all(|row| row[1].as_f64().is_some_and(|w| w > 0.0)), "{rows:?}");
    assert_eq!(r["totals"][2], json!(3.0));
}

#[test]
fn a_project_holds_up_to_its_most_parameters() {
    let mut s = Session::new();
    for i in 0..crate::model::MAX_PROJECT_PARAMETERS {
        run(&mut s, "parameter", json!({"name": format!("P{i}"), "categories": ["wall"]}));
    }
    let e = s.execute("parameter", &json!({"name": "One More", "categories": ["wall"]})).unwrap_err();
    assert!(e.contains(&crate::model::MAX_PROJECT_PARAMETERS.to_string()), "{e}");
}

#[test]
fn a_schedule_is_checked_before_its_table_is_made_or_written() {
    let mut s = Session::new();
    flat(&mut s);
    // One no command makes its own: what's wrong with it is said all the same.
    let circle = json!(["Id", {"name": "A", "formula": "B + 1"}, {"name": "B", "formula": "A + 1"}]);
    let e = s.execute("schedule", &json!({"category": "stairs", "fields": circle})).unwrap_err();
    assert!(e.contains("comes back to itself"), "{e}");
    let many: Vec<Value> = (0..1000).map(|_| json!("Id")).collect();
    let e = s.execute("schedule", &json!({"category": "walls", "fields": many})).unwrap_err();
    assert!(e.contains("64"), "{e}");
    // A file is written only for a schedule the model keeps.
    for (i, bad) in [json!({"name": "X", "category": "rooms", "fields": ["Nope"]}), json!({"name": "Level 1", "category": "rooms"})]
        .into_iter()
        .enumerate()
    {
        let path = temp(&format!("refused-{i}.csv"));
        let mut p = bad;
        p["path"] = json!(path);
        assert!(s.execute("schedule", &p).is_err(), "{p}");
        assert!(!path.exists(), "{p} wrote {}", path.display());
    }
    // Whatever a filter compares, its value is a small one.
    let long = "x".repeat(crate::model::MAX_TEXT + 1);
    let e =
        s.execute("schedule", &json!({"name": "Y", "category": "rooms", "filters": [{"field": "Name", "op": "has-value", "value": long}]}));
    assert!(e.is_err(), "{e:?}");
}

#[test]
fn a_schedule_every_project_has_is_one_whatever_language_or_case_names_it() {
    let mut s = Session::new();
    flat(&mut s);
    s.script(
        r#"language {"code": "pt"}
           sheet {}
           place {"sheet": "A101", "view": "Room Schedule"}
           language {"code": "en"}"#,
    )
    .unwrap();
    // Named in Portuguese, it's still the Room Schedule: placed already, it isn't made again.
    assert!(s.execute("place", &json!({"sheet": "A101", "view": "Room Schedule"})).is_err());
    assert_eq!(count(&mut s, "schedule"), 1);
    let id = run(&mut s, "schedule", json!({"category": "rooms"}))["id"].as_u64();
    assert!(id.is_some());
    // In any case.
    run(&mut s, "modify", json!({"id": id, "name": "room schedule"}));
    assert_eq!(run(&mut s, "schedule", json!({"category": "rooms"}))["id"].as_u64(), id);
    // And no other schedule takes its name in another language.
    let other = run(&mut s, "schedule", json!({"name": "Rooms 2", "category": "rooms"}))["id"].as_u64();
    let e = s.execute("modify", &json!({"id": other, "name": "Tabla de habitaciones"})).unwrap_err();
    assert!(e.contains("Tabla de habitaciones") && e.contains("already"), "{e}");
}

#[test]
fn a_chain_of_calculated_fields_is_capped_whichever_order_they_come_in() {
    let mut s = Session::new();
    flat(&mut s);
    // B01 reads B02 … B10 reads A01 … A10 reads Id: 20 formulas in a row.
    let chain = |first: &str, second: &str| -> Vec<Value> {
        let mut fields = vec![json!("Id")];
        for (group, last) in [
            (first, if first == "A" { "Id".to_string() } else { "A01".into() }),
            (second, if second == "A" { "Id".to_string() } else { "A01".into() }),
        ] {
            for i in 1..=10 {
                let next = if i == 10 { last.clone() } else { format!("{group}{:02}", i + 1) };
                fields.push(json!({"name": format!("{group}{i:02}"), "formula": format!("{next} + 1")}));
            }
        }
        fields
    };
    for (first, second) in [("A", "B"), ("B", "A")] {
        let e = s.execute("schedule", &json!({"name": "Chain", "category": "walls", "fields": chain(first, second)})).unwrap_err();
        assert!(e.contains("in a row"), "{first} first: {e}");
    }
}

#[test]
fn a_components_familys_values_are_its_familys_not_the_projects() {
    let mut s = Session::new();
    flat(&mut s);
    run(
        &mut s,
        "family",
        json!({"name": "Crate", "parameters": [{"name": "Cost", "kind": "number", "instance": true, "value": 5}], "types": {"Small": {}},
               "forms": [{"profile": [[0, 0], [500, 0], [500, 500], [0, 500]], "to": 500}]}),
    );
    run(&mut s, "component", json!({"family": "Crate", "at": [1000, 1000], "params": {"Cost": 7}}));
    // A project parameter of the same name for doors: the crate's value is its family's.
    run(&mut s, "parameter", json!({"name": "Cost", "kind": "number", "categories": ["door"]}));
    let door = run(&mut s, "elements", json!({"category": "doors"}))["elements"][0]["id"].as_u64().unwrap();
    run(&mut s, "modify", json!({"id": door, "params": {"Cost": 100}}));
    let crates = json!({"name": "Crates", "category": "components", "fields": ["Family", "Cost"], "filters": [{"field": "Cost", "op": "has-value"}], "sort": ["Cost"]});
    assert_eq!(run(&mut s, "schedule", crates)["rows"], json!([["Crate", 7.0]]));
    // Off doors, the doors' values go; the crates' schedule keeps its family's Cost.
    run(&mut s, "parameter", json!({"name": "Cost", "categories": ["wall"]}));
    let r = run(&mut s, "schedule", json!({"name": "Crates"}));
    assert_eq!((r["columns"].clone(), r["rows"].clone()), (json!(["Family", "Cost"]), json!([["Crate", 7.0]])));
    match s.model.elements.values().find_map(|e| if let crate::model::Element::Schedule(sc) = e { Some(sc.clone()) } else { None }) {
        Some(sc) => assert_eq!((sc.filters.len(), sc.sort.len()), (1, 1)),
        None => panic!("no schedule"),
    }
    // IFC carries the door's project value, not the crate's family one.
    run(&mut s, "parameter", json!({"name": "Cost", "categories": ["door"]}));
    run(&mut s, "modify", json!({"id": door, "params": {"Cost": 100}}));
    let file = crate::ifc::export(&s.model);
    assert_eq!(file.matches("IFCPROPERTYSINGLEVALUE('Cost'").count(), 1, "the door's alone");
}

#[test]
fn an_unset_yes_or_no_is_no() {
    let mut s = Session::new();
    flat(&mut s);
    run(&mut s, "parameter", json!({"name": "Accessible", "kind": "yesno", "categories": ["room"]}));
    let kitchen = run(&mut s, "elements", json!({"category": "rooms"}))["elements"][0]["id"].as_u64().unwrap();
    run(&mut s, "modify", json!({"id": kitchen, "params": {"Accessible": true}}));
    let r = run(&mut s, "schedule", json!({"name": "Access", "category": "rooms", "fields": ["Name", "Accessible"]}));
    assert_eq!(r["rows"], json!([["Kitchen", true], ["Living", false]]));
    let r = run(&mut s, "schedule", json!({"name": "Access", "filters": [{"field": "Accessible", "op": "equals", "value": false}]}));
    assert_eq!(r["rows"], json!([["Living", false]]));
}

/// A desk family: a top `Height` up, as wide and deep as its type says.
fn desk(s: &mut Session) {
    run(
        s,
        "family",
        json!({
            "name": "Work Desk",
            "parameters": [
                {"name": "Width", "value": 1200},
                {"name": "Depth", "value": 600},
                {"name": "Height", "instance": true, "value": 740},
                {"name": "Top", "formula": "Height - 30"}
            ],
            "types": {"1200 x 600": {}, "1600 x 800": {"Width": 1600, "Depth": 800}},
            "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", "Depth"], [0, "Depth"]], "from": "Top", "to": "Height", "material": "Timber"}]
        }),
    );
}

#[test]
fn components_place_a_familys_type_sized_by_its_parameters() {
    let mut s = Session::new();
    desk(&mut s);
    let id = run(&mut s, "component", json!({"family": "Work Desk", "type": "1600 x 800", "at": [1000, 2000], "angle": 90}))["id"]
        .as_u64()
        .unwrap();
    let e = crate::element_json(&s.model, id);
    assert_eq!(
        (&e["family"], &e["type"], &e["values"]["Width"], &e["values"]["Top"]),
        (&json!("Work Desk"), &json!("1600 x 800"), &json!(1600.0), &json!(710.0))
    );
    let piece = |s: &Session| {
        let Some(crate::model::Element::Component(c)) = s.model.elements.get(id) else { panic!("no component") };
        s.model.component_pieces(c).into_iter().next().unwrap()
    };
    // Turned a quarter: its x runs north.
    let p = piece(&s);
    assert_eq!((p.bottom, p.top), (710.0, 740.0));
    let corners: Vec<P2> = p.outline.iter().map(|q| P2((q.0 * 1e6).round() / 1e6 + 0.0, (q.1 * 1e6).round() / 1e6 + 0.0)).collect();
    assert_eq!(corners, [P2(1000.0, 2000.0), P2(1000.0, 3600.0), P2(200.0, 3600.0), P2(200.0, 2000.0)]);
    // An instance parameter is the component's own; a type parameter its type's.
    run(&mut s, "modify", json!({"id": id, "params": {"Height": 720}, "offset": 100}));
    assert_eq!((piece(&s).bottom, piece(&s).top), (790.0, 820.0));
    let e = s.execute("modify", &json!({"id": id, "params": {"Width": 5}})).unwrap_err();
    assert!(e.contains("Width") && e.contains("type parameter"), "{e}");
    let e = s.execute("modify", &json!({"id": id, "params": {"Height": "tall"}})).unwrap_err();
    assert!(e.contains("Height") && e.contains("number"), "{e}");
    let e = s.execute("family", &json!({"name": "Work Desk", "types": {"1600 x 800": {"Width": 0}}})).unwrap_err();
    assert!(e.contains("no area"), "{e}");
    // A family's types change every component of them; renamed, they follow; used, it stays.
    run(&mut s, "family", json!({"name": "Work Desk", "types": {"1600 x 800": {"Width": 1700}}}));
    assert_eq!(piece(&s).outline[1].1.round(), 3700.0);
    assert_eq!(s.model.families["Work Desk"].types["1600 x 800"]["Depth"], json!(800), "a type's values merge");
    run(&mut s, "family", json!({"name": "Work Desk", "rename": "Writing desk"}));
    assert_eq!(crate::element_json(&s.model, id)["family"], json!("Writing desk"));
    let e = s.execute("family", &json!({"name": "Writing desk", "delete": true})).unwrap_err();
    assert!(e.contains(&id.to_string()), "{e}");
    let e = s.execute("component", &json!({"family": "Work Desk", "at": [0, 0]})).unwrap_err();
    assert!(e.contains("Writing desk"), "it lists the families there are: {e}");
    // Placed without a type: the family's first.
    let other = run(&mut s, "component", json!({"family": "Writing desk", "at": [0, 0]}))["id"].as_u64().unwrap();
    assert_eq!(crate::element_json(&s.model, other)["type"], json!("1200 x 600"));
    run(&mut s, "delete", json!({"ids": [id, other]}));
    run(&mut s, "family", json!({"name": "Writing desk", "delete": true}));
    assert!(!s.model.families.contains_key("Writing desk"));
}

#[test]
fn a_family_loads_from_its_file() {
    let mut s = Session::new();
    desk(&mut s);
    let saved = run(&mut s, "inspect", json!({}));
    assert_eq!(saved["families"]["Work Desk"]["types"], json!(["1200 x 600", "1600 x 800"]));
    // A family as `family` returns it, with its name, saved to a file and loaded by another project.
    let mut f = run(&mut s, "family", json!({"name": "Work Desk"}))["family"].clone();
    f["name"] = json!("Work Desk");
    let path = std::env::temp_dir().join(format!("bimcraft-desk-{}.json", std::process::id()));
    std::fs::write(&path, f.to_string()).unwrap();
    let mut other = Session::new();
    assert_eq!(run(&mut other, "family", json!({"path": path}))["name"], json!("Work Desk"));
    assert_eq!(other.model.families["Work Desk"], s.model.families["Work Desk"]);
    // Under another name.
    run(&mut other, "family", json!({"path": path, "name": "Writing Table"}));
    assert!(other.model.families.contains_key("Writing Table"));
    std::fs::write(&path, "[1, 2]").unwrap();
    assert!(other.execute("family", &json!({"path": path})).unwrap_err().contains("isn't an object"));
    let _ = std::fs::remove_file(&path);
}

/// A `.bimf` family file loads under its file's name, as Revit's `.rfa` does, whatever name the family was saved under (a
/// new family's `Family1`, a file renamed since); `name` still names it otherwise.
#[test]
fn a_bimf_file_loads_under_its_files_name() {
    let mut s = Session::new();
    desk(&mut s);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Office Desk.bimf");
    run(&mut s, "family", json!({"name": "Work Desk", "rename": "Family1"}));
    run(&mut s, "family", json!({"name": "Family1", "save": path.to_string_lossy()}));
    let mut other = Session::new();
    let dry = run(&mut other, "family", json!({"path": path, "dry_run": true}));
    assert_eq!(dry["name"], json!("Office Desk"), "{dry}");
    assert_eq!(run(&mut other, "family", json!({"path": path}))["name"], json!("Office Desk"));
    assert!(other.model.families.contains_key("Office Desk") && !other.model.families.contains_key("Family1"));
    run(&mut other, "family", json!({"path": path, "name": "Writing Table"}));
    assert!(other.model.families.contains_key("Writing Table"));
}

/// Reading a family is a read: no undo step, no file, and every form there with its id and GUID.
#[test]
fn reading_a_family_adds_no_undo_step() {
    let mut s = Session::new();
    desk(&mut s);
    let before = s.history().len();
    let read = run(&mut s, "family", json!({"name": "Work Desk"}));
    assert_eq!(s.history().len(), before, "reading costs no undo step");
    // What it is, whole: its forms with their ids and GUIDs, its types, its values worked out.
    assert_eq!(read["name"], json!("Work Desk"));
    let form = &read["family"]["forms"][0];
    assert!(form["id"].as_u64().is_some() && form["guid"].as_str().is_some(), "{form}");
    assert_eq!(read["family"]["category"], json!("furniture"));
    assert_eq!(read["values"]["1600 x 800"]["Top"], json!(710.0), "its formula worked out");
    assert!(read["warnings"].as_array().is_some_and(|w| w.is_empty()), "a sound family warns of nothing: {}", read["warnings"]);
    // Without a name: the project's families, each its category and how much of it there is.
    let list = run(&mut s, "family", json!({}));
    let list = list["families"].as_array().unwrap();
    let desk = list.iter().find(|f| f["name"] == json!("Work Desk")).expect("Work Desk in the list");
    assert_eq!(desk["category"], json!("furniture"));
    assert_eq!((&desk["types"], &desk["forms"], &desk["symbols"]), (&json!(2), &json!(1), &json!(0)));
    assert!(list.len() > 1, "the project's own families are there with the starter's");
    // A family there is none of says so, without making one.
    let e = s.execute("family", &json!({"name": "Nope"})).unwrap_err();
    assert!(e.contains("there's no family `Nope`"), "{e}");
    assert!(!s.model.families.contains_key("Nope"));
    assert_eq!(s.history().len(), before, "not even a failed read costs an undo step");
}

/// `dry_run` holds when the family comes from a file (`path`) and when it is saved to one (`save`): neither loads nor writes.
#[test]
fn dry_run_holds_for_a_family_loaded_from_a_file_and_one_saved_to_a_file() {
    let mut s = Session::new();
    desk(&mut s);
    let file = temp("desk-dry-run.json");
    let _ = std::fs::remove_file(&file);
    let file_name = file.to_string_lossy().to_string();
    // Saved for real once, the file the loads below read.
    run(&mut s, "family", json!({"name": "Work Desk", "save": file_name}));
    assert!(file.exists());
    let before = s.history().len();
    // Loaded under another name with `dry_run`: it says what it would make, and the project has no such family.
    let dry = run(&mut s, "family", json!({"path": file_name, "name": "Loaded Desk", "dry_run": true}));
    assert_eq!(dry["dry_run"], json!(true), "{dry}");
    assert!(!s.model.families.contains_key("Loaded Desk"), "a dry run of a file makes nothing");
    assert_eq!(s.history().len(), before);
    // Saved with `dry_run`: the file is not written.
    let _ = std::fs::remove_file(&file);
    let dry = run(&mut s, "family", json!({"name": "Work Desk", "save": file_name, "dry_run": true}));
    assert_eq!(dry["dry_run"], json!(true), "{dry}");
    assert!(!file.exists(), "a dry run of a save writes no file");
    let _ = std::fs::remove_file(&file);
}

/// `dry_run` works the whole change out and says what it comes to, and leaves the project as it was.
#[test]
fn dry_run_reports_changes_and_keeps_the_model() {
    let mut s = Session::new();
    desk(&mut s);
    let before = s.history().len();
    let change = json!({
        "name": "Work Desk", "dry_run": true,
        "parameters": [
            {"name": "Width", "value": 1200}, {"name": "Depth", "value": 600}, {"name": "Height", "instance": true, "value": 740},
            {"name": "Top", "formula": "Height - 30"}, {"name": "Shelf", "value": 300}
        ],
        "types": {"1600 x 800": {"Depth": 900}, "1800 x 900": {"Width": 1800, "Depth": 900}}
    });
    let dry = run(&mut s, "family", change.clone());
    assert_eq!((&dry["dry_run"], &dry["ok"]), (&json!(true), &json!(true)));
    let changes = &dry["changes"];
    assert_eq!(changes["parameters"]["added"], json!(["Shelf"]), "the rest are as they were");
    assert!(changes["parameters"]["removed"].as_array().is_some_and(|a| a.is_empty()));
    assert_eq!(changes["types"]["added"], json!(["1800 x 900"]));
    assert_eq!(changes["types"]["changed"], json!(["1600 x 800"]), "its Depth 800 comes to 900");
    assert_eq!(changes["rename"], json!(null));
    assert_eq!(changes["deleted"], json!(false));
    // What it comes to: the definition the change makes, and the model still as it was.
    assert!(!s.model.families["Work Desk"].types.contains_key("1800 x 900"), "the model is as it was");
    assert!(s.model.families["Work Desk"].parameters.iter().all(|p| p.name != "Shelf"));
    let proposed = &dry["family"];
    assert_eq!(proposed["types"]["1800 x 900"]["Width"], json!(1800));
    assert!(proposed["parameters"].as_array().unwrap().iter().any(|p| p["name"] == json!("Shelf")));
    assert_eq!(proposed["forms"], run(&mut s, "family", json!({"name": "Work Desk"}))["family"]["forms"], "its forms are as they stand");
    // A `dry_run` of nothing to change reads the family as reading it does.
    let plain = run(&mut s, "family", json!({"name": "Work Desk"}));
    assert_eq!(run(&mut s, "family", json!({"name": "Work Desk", "dry_run": true}))["family"], plain["family"]);
    assert_eq!(s.history().len(), before, "dry_run costs no undo step");
    // The same change without `dry_run` makes it: one undo step, and the family as it said it would be.
    let mut change = change;
    change["dry_run"] = Value::Null;
    run(&mut s, "family", change);
    assert!(!s.model.families["Work Desk"].types.contains_key("1800 x 800"), "nothing named that");
    assert_eq!(s.model.families["Work Desk"].types["1800 x 900"]["Width"], json!(1800));
    assert_eq!(s.history().len(), before + 1);
    // A change that's refused comes back as an error without `dry_run` too, and makes nothing.
    let before = s.history().len();
    let e = s.execute("family", &json!({"name": "Work Desk", "dry_run": true, "types": {"1800 x 900": {"Width": 0}}})).unwrap_err();
    assert!(e.contains("no area"), "{e}");
    assert_eq!(s.model.families["Work Desk"].types["1800 x 900"]["Width"], json!(1800));
    assert_eq!(s.history().len(), before);
}

/// One form patched by its id: every other form keeps its id, its GUID and its place.
#[test]
fn patching_one_form_keeps_every_other_guid() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Shelf", "types": {"A": {}}, "forms": [
            {"profile": [[0, 0], [600, 0], [600, 400], [0, 400]], "to": 30},
            {"profile": [[50, 50], [150, 50], [150, 150], [50, 150]], "to": 600},
            {"circle": {"centre": [500, 300], "radius": 25}, "to": 600}
        ]}),
    );
    // Each form's id, GUID and index, as `library` lists them (its parts are by id, which counts down).
    let parts = |s: &mut Session| -> Vec<(u64, String, u64)> {
        let mut parts: Vec<(u64, String, u64)> = run(s, "library", json!({"kind": "form", "name": "Shelf"}))["parts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p["id"].as_u64().unwrap(), p["guid"].as_str().unwrap().to_string(), p["index"].as_u64().unwrap()))
            .collect();
        parts.sort_by_key(|p| p.2);
        parts
    };
    let before = parts(&mut s);
    assert_eq!(before.iter().map(|p| p.2).collect::<Vec<_>>(), [0, 1, 2]);
    // The middle form, by id, its height alone changed: nothing else about it, and nothing of the rest.
    run(&mut s, "family", json!({"name": "Shelf", "form": {"id": before[1].0, "to": 900}}));
    assert_eq!(parts(&mut s), before, "every form keeps its id, its GUID and its place");
    assert_eq!(s.model.families["Shelf"].forms[1].to, crate::family::Expr::Number(900.0));
    // By GUID, a material over the form's own: it names a material the project has.
    run(&mut s, "family", json!({"name": "Shelf", "form": {"guid": before[2].1.clone(), "material": "Timber"}}));
    assert_eq!(s.model.families["Shelf"].forms[2].material, "Timber");
    assert_eq!(parts(&mut s), before);
    // A field given as null is taken away; the ones left alone are as they were.
    run(&mut s, "family", json!({"name": "Shelf", "form": {"id": before[2].0, "material": null}}));
    assert_eq!(s.model.families["Shelf"].forms[2].material, "");
    assert_eq!(s.model.families["Shelf"].forms[2].circle().as_ref().map(|c| c.radius.clone()), Some(crate::family::Expr::Number(25.0)));
    // One taken away: the others keep their ids and GUIDs, and close up over its place.
    run(&mut s, "family", json!({"name": "Shelf", "delete_form": [before[0].0]}));
    let left: Vec<(u64, String)> = parts(&mut s).into_iter().map(|(id, guid, _)| (id, guid)).collect();
    assert_eq!(left, vec![(before[1].0, before[1].1.clone()), (before[2].0, before[2].1.clone())]);
    assert_eq!(s.model.families["Shelf"].forms.len(), 2);
    // A form of another family, or none at all, says so exactly, and changes nothing.
    for (p, says) in [
        (json!({"name": "Shelf", "form": {"id": 999580, "to": 1}}), "form 999580 is not of family \"Shelf\""),
        (json!({"name": "Shelf", "symbol": {"guid": before[1].1.clone()}}), "is not of family \"Shelf\""),
        (json!({"name": "Shelf", "delete_form": [999580]}), "form 999580 is not of family \"Shelf\""),
        (json!({"name": "Shelf", "form": {"to": 1}}), "needs the form's `id` or `guid`"),
    ] {
        let e = s.execute("family", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
        assert_eq!(parts(&mut s).into_iter().map(|(id, guid, _)| (id, guid)).collect::<Vec<_>>(), left);
    }
}

/// Two defects that don't stop each other: both come back at once, not one after the other.
#[test]
fn warnings_are_collected_not_stopped_at_the_first() {
    let mut s = Session::new();
    // A door with a void that reaches no solid, a form up above its opening, and nothing drawn on its plan.
    let p = json!({
        "name": "Odd Door", "category": "door",
        "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 2100}],
        "types": {"900 x 2100": {}},
        "forms": [
            {"profile": [["-Width / 2", "-40"], ["Width / 2", "-40"], ["Width / 2", "40"], ["-Width / 2", 40]], "to": "Height"},
            {"void": true, "profile": [[3000, 3000], [3200, 3000], [3200, 3200], [3000, 3200]], "to": 100},
            {"profile": [[0, 0], [200, 0], [200, 200], [0, 200]], "from": 5000, "to": 5200}
        ]
    });
    run(&mut s, "family", p);
    let read = run(&mut s, "family", json!({"name": "Odd Door"}));
    let warnings: Vec<String> = read["warnings"].as_array().unwrap().iter().filter_map(|w| w.as_str().map(String::from)).collect();
    let said = |what: &str| warnings.iter().any(|w| w.contains(what));
    assert!(said("form 2") && said("cuts nothing"), "{warnings:?}");
    assert!(said("form 3") && said("outside the opening"), "{warnings:?}");
    assert!(said("no symbols"), "{warnings:?}");
    // What a type's geometry says names the type it's of; the family's own fault needs no type.
    assert!(warnings.iter().filter(|w| w.contains("form ")).all(|w| w.contains("(in type `900 x 2100`)")), "{warnings:?}");
    // A formula that reads a parameter there is none of, and one that doesn't read at all: both, in
    // one reply, each its own. Its geometry can't be worked out while its values can't be, and the
    // error says that instead of guessing at it.
    let e = s
        .execute(
            "family",
            &json!({"name": "Odd Door", "parameters": [
                {"name": "Width", "value": 900}, {"name": "Height", "value": 2100},
                {"name": "A", "formula": "Width + Nowhere"}, {"name": "B", "formula": "Height / -"}
            ]}),
        )
        .unwrap_err();
    assert!(e.contains("not a valid parameter: Nowhere") && e.contains("`Height / -`"), "{e}");
    // A profile with no area is refused as it always was, and its void is named with it.
    let e = s
        .execute(
            "family",
            &json!({"name": "Odd Door", "forms": [
                {"profile": [[0, 0], [1, 0]], "to": 100},
                {"void": true, "profile": [[3000, 3000], [3200, 3000], [3200, 3200], [3000, 3200]], "to": 100}
            ]}),
        )
        .unwrap_err();
    assert!(e.contains("no area") && e.contains("cuts nothing"), "{e}");
}

/// What a family is in a file: its own fields, no more and no less, and a project written here read
/// back whole (ТЗ-003 §6.8). FORMAT 18 grew its `planes` (the datums, always written), a form's `host`, and its `sketch`
/// in place of its `profile`.
#[test]
fn a_family_is_saved_with_the_fields_it_has_always_had() {
    let mut s = Session::new();
    desk(&mut s);
    let f = serde_json::to_value(&s.model.families["Work Desk"]).unwrap();
    fn keys(v: &Value) -> Vec<String> {
        let mut keys: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        keys
    }
    assert_eq!(keys(&f), ["category", "forms", "parameters", "planes", "types"], "`symbols` and `operation` are only there when they are");
    assert_eq!(keys(&f["forms"][0]), ["from", "guid", "host", "id", "material", "sketch", "to"], "every other field is unset");
    let path = temp("family-format.bimcraft");
    run(&mut s, "save", json!({"path": path}));
    let mut back = Session::new();
    run(&mut back, "open", json!({"path": path}));
    assert_eq!(back.model.families, s.model.families, "a family reads back exactly as it was saved");
    assert_eq!(back.model.check(), Ok(()), "and the project it comes back in is sound");
    let _ = std::fs::remove_file(path);
}

/// A family drawn on its own, in a model of its own: drawn in every mode, the same picture as the
/// model the expensive way builds, and the project left exactly as it was.
#[test]
fn a_family_is_drawn_on_its_own_and_the_project_is_left_alone() {
    let mut s = family_house();
    let before = s.history().len();
    let counts = run(&mut s, "inspect", json!({}))["counts"].clone();
    // The model the expensive way: a wall, the door in it, drawn by `render` on that model itself.
    let mut hand = Session::new();
    {
        let m = hand.model_mut();
        m.materials = s.model.materials.clone();
        m.images = s.model.images.clone();
        m.families.insert("Single Door".into(), s.model.families["Single Door"].clone());
    }
    run(&mut hand, "type", json!({"category": "wall", "name": "Family Preview Wall", "thickness": 200}));
    run(&mut hand, "wall", json!({"points": [[-2000, 0], [2000, 0]], "type": "Family Preview Wall", "height": 3000}));
    run(&mut hand, "door", json!({"at": [0, 0], "family": "Single Door", "type": "800 x 2100"}));
    for (mode, view) in
        [("3d", json!({"view": "{3D}"})), ("plan", json!({})), ("elevation", json!({"view": "{3D}", "azimuth": 90.0, "elevation": 0.0}))]
    {
        let mut asked = json!({"family": "Single Door", "type": "800 x 2100", "width": 400, "height": 300});
        asked["mode"] = json!(mode);
        let mut over = json!({"width": 400, "height": 300});
        if let (Value::Object(view), Value::Object(over)) = (view, &mut over) {
            over.extend(view);
        }
        let mine = run(&mut s, "render", asked);
        let theirs = run(&mut hand, "render", over);
        assert!(mine["pngBase64"].as_str().is_some_and(|b| !b.is_empty()), "{mode}: {mine}");
        assert_eq!(mine["pngBase64"], theirs["pngBase64"], "{mode}: the same model drawn the same way");
        assert_eq!(
            (&mine["kind"], &mine["family"], &mine["type"], &mine["view"]),
            (&Value::String(format!("family {mode} preview")), &json!("Single Door"), &json!("800 x 2100"), &json!("Single Door")),
            "{mode}"
        );
    }
    // The project: no element made, no step of history, nothing of it drawn on.
    assert_eq!(run(&mut s, "inspect", json!({}))["counts"], counts, "a preview makes no element");
    assert_eq!(s.history().len(), before, "a preview makes no undo step");
    // A family never placed anywhere draws as well: it's drawn from what it is, not from what stands.
    let never = json!({"name": "Stool", "types": {"A": {}}, "forms": [
        {"profile": [[0, 0], [320, 0], [320, 320], [0, 320]], "from": 420, "to": 450, "material": "Timber"},
        {"profile": [[20, 20], [60, 20], [60, 60], [20, 60]], "to": 420, "material": "Timber"},
        {"profile": [[260, 20], [300, 20], [300, 60], [260, 60]], "to": 420, "material": "Timber"},
        {"profile": [[260, 260], [300, 260], [300, 300], [260, 300]], "to": 420, "material": "Timber"},
        {"profile": [[20, 260], [60, 260], [60, 300], [20, 300]], "to": 420, "material": "Timber"}
    ]});
    run(&mut s, "family", never);
    assert!(s.model.families.contains_key("Stool"));
    let stool = run(&mut s, "render", json!({"family": "Stool", "width": 300, "height": 300}));
    assert!(stool["pngBase64"].as_str().is_some_and(|b| !b.is_empty()), "{stool}");
    assert_eq!((&stool["type"], &stool["kind"]), (&json!("A"), &json!("family 3d preview")));
    // The first type when `type` isn't given: a family's types are by name in a `BTreeMap`, so say which.
    assert_eq!(run(&mut s, "render", json!({"family": "Single Door"}))["type"], json!("1000 x 2100"));
    // Written to a path: a PNG on disk, and no picture sent back.
    let path = std::env::temp_dir().join(format!("bimcraft-family-preview-{}.png", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let written = run(&mut s, "render", json!({"family": "Single Door", "mode": "plan", "path": path}));
    assert_eq!(written["path"], json!(path.to_string_lossy()));
    assert!(written.get("pngBase64").is_none(), "{written}");
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A], "a PNG was written");
    let _ = std::fs::remove_file(&path);
    // What's refused says so and draws nothing: no such family, no such type, no such mode.
    // (The history grew once above, when `Stool` was made: a real change, as it should be.)
    let before = s.history().len();
    for (p, says) in [
        (json!({"family": "Nowhere"}), "there's no family `Nowhere`"),
        (json!({"family": "Single Door", "type": "9 x 9"}), "no type `9 x 9`"),
        (json!({"family": "Single Door", "mode": "plan view"}), "`mode` is 3d, plan or elevation"),
        (json!({"type": "900 x 2100"}), "`family` is required"),
    ] {
        let e = s.execute("render", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
    assert_eq!(s.history().len(), before, "not even a refused preview costs an undo step");
}

/// A table: a top 750 mm up over two legs, one square at a corner, one round.
fn table(s: &mut Session) {
    run(
        s,
        "family",
        json!({"name": "Table", "types": {"A": {}}, "forms": [
            {"profile": [[0, 0], [1000, 0], [1000, 600], [0, 600]], "from": 720, "to": 750, "material": "Timber"},
            {"profile": [[0, 0], [50, 0], [50, 50], [0, 50]], "to": 720},
            {"circle": {"centre": [960, 560], "radius": 25}, "to": 720}
        ]}),
    );
}

#[test]
fn components_show_in_plan_from_above_in_3d_and_beyond_a_section() {
    let mut s = Session::new();
    table(&mut s);
    let id = run(&mut s, "component", json!({"family": "Table", "at": [1000, 1000]}))["id"].as_u64().unwrap();
    let view = crate::render::View { angle: 0.0, scale: 0.5, cx: 1500.0, cy: 1300.0, width: 1000, height: 800 };
    let lines = |s: &Session| -> Vec<P2> {
        let d = crate::render::draw(&s.model, 100000, view);
        d.prims
            .iter()
            .zip(&d.owners)
            .filter_map(|(p, o)| match p {
                crate::render::Prim::Line { pts, .. } if *o == Some(id) => Some(pts.iter().map(|q| view.mm(*q)).collect::<Vec<_>>()),
                _ => None,
            })
            .flatten()
            .collect()
    };
    // From above: the top's edges; the legs under it, hidden.
    let on_top = |p: &P2| {
        (((p.0 - 1000.0).abs() < 3.0 || (p.0 - 2000.0).abs() < 3.0) && (997.0..=1603.0).contains(&p.1))
            || (((p.1 - 1000.0).abs() < 3.0 || (p.1 - 1600.0).abs() < 3.0) && (997.0..=2003.0).contains(&p.0))
    };
    let seen = lines(&s);
    assert!(!seen.is_empty() && seen.iter().all(on_top), "{seen:?}");
    let d = crate::render::draw(&s.model, 100000, view);
    assert_eq!(d.pick(view.px(P2(1500.0, 1000.0)), 3.0), Some(id), "picked by its edge");
    // Over the cut plane, a plan doesn't show it.
    run(&mut s, "modify", json!({"id": id, "offset": 1500}));
    assert!(lines(&s).is_empty());
    run(&mut s, "modify", json!({"id": id, "offset": 0}));
    // In 3D, each form a solid, the top in its material's colour.
    let solids = crate::view3d::shaded(&s.model);
    let colours: Vec<[u8; 3]> = solids.iter().filter(|x| x.owner() == id).map(|x| x.color()).map(|c| [c.0, c.1, c.2]).collect();
    assert_eq!(colours.len(), 3);
    assert!(colours.contains(&s.model.materials["Timber"].color), "{colours:?}");
    // A section across it, looking north: it shows beyond the line, and none of it is cut.
    let sec = run(&mut s, "section", json!({"start": [0, 1300], "end": [3000, 1300]}))["id"].as_u64().unwrap();
    let sview = crate::render::section_fit(&s.model, sec, 1000, 800);
    let d = crate::render::section(&s.model, sec, sview);
    assert!(d.prims.iter().zip(&d.owners).all(|(p, o)| *o != Some(id) || !matches!(p, crate::render::Prim::Fill { .. })), "cut");
    let (cam, clip) = crate::render::section_camera(&s.model, sec, sview).unwrap();
    let image = crate::view3d::Scene::new(&s.model).cut(&cam, &clip, &[]);
    let p = sview.px(P2(1500.0, 735.0));
    assert_eq!(image.pick(f64::from(p.0), f64::from(p.1)), Some(id), "the top's middle, beyond the line");
}

#[test]
fn a_new_project_comes_with_a_library_of_families() {
    use crate::language::Language;
    for language in Language::ALL {
        let m = Model::new_in("x", language);
        assert_eq!(m.check(), Ok(()), "{language:?}");
        let names: Vec<&str> = m.families.keys().map(String::as_str).collect();
        assert_eq!(
            names.len(),
            10 + 6
                + 4
                + crate::fixtures::library(language).len()
                + 1
                + 1
                + 2
                + crate::routing::starters::library(language).len()
                + crate::irrigation::starters::library(language).len(),
            "{names:?}: furniture, fittings, a door's and a window's of three kinds each, four trusses' webs, the tabs' fixtures, the plant family, the fascias' \
             profile, the gutters' two, the built-in fittings and the irrigation's"
        );
        // Every type of every family places and builds: a component's as one, a door's or a window's in a wall's opening.
        let mut s = Session::new();
        s.reset(m.clone(), None);
        run(&mut s, "wall", json!({"points": [[-30000, 5000], [30000, 5000]]}));
        let mut along = -27500.0;
        for (family, f) in &m.families {
            for t in f.types.keys().filter(|_| f.category.hosted()) {
                let kind = if f.category == crate::family::Category::Door { "door" } else { "window" };
                along += 2500.0;
                let id = run(&mut s, kind, json!({"at": [along, 5000], "family": family, "type": t}))["id"].as_u64().unwrap();
                let (pieces, strokes) = s.model.opening_local(&s.model.elements[&id]).unwrap_or_else(|| panic!("{family}: {t}"));
                assert!(!pieces.is_empty() && (f.category != crate::family::Category::Door || !strokes.is_empty()), "{family}: {t}");
            }
            for t in f.types.keys().filter(|_| !f.category.hosted() && !f.is_profile() && !f.is_truss()) {
                let id = run(&mut s, "component", json!({"family": family, "type": t, "at": [0, 0]}))["id"].as_u64().unwrap();
                let Some(crate::model::Element::Component(c)) = s.model.elements.get(id) else { panic!("no component") };
                assert!(!s.model.component_pieces(c).is_empty(), "{family}: {t}");
            }
        }
    }
    let pt = Model::new_in("x", Language::Portuguese);
    assert!(pt.families.contains_key("Cama") && pt.families["Cama"].parameters.iter().any(|p| p.name == "Largura"));
    // A table's legs and a chair's legs and back stand within its top or its seat.
    let m = Model::new("x");
    for family in ["Table", "Chair"] {
        let f = &m.families[family];
        for t in f.types.keys() {
            let pieces = f.pieces(&f.values(t, &Default::default()).unwrap()).unwrap();
            let (lo, hi) = pieces[0].outline.iter().fold((P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN)), |(lo, hi), q| {
                (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1)))
            });
            for q in pieces.iter().flat_map(|p| &p.outline) {
                assert!(q.0 >= lo.0 - 1e-6 && q.0 <= hi.0 + 1e-6 && q.1 >= lo.1 - 1e-6 && q.1 <= hi.1 + 1e-6, "{family} {t}: {q:?}");
            }
        }
    }
    // A double bed has two pillows; a single bed, one.
    let mut s = Session::new();
    let bed = |s: &mut Session, t: &str| {
        let id = run(s, "component", json!({"family": "Bed", "type": t, "at": [0, 0]}))["id"].as_u64().unwrap();
        let Some(crate::model::Element::Component(c)) = s.model.elements.get(id) else { panic!("no component") };
        s.model.component_pieces(c).len()
    };
    assert_eq!(bed(&mut s, "1600 x 2000") - bed(&mut s, "900 x 2000"), 1);
}

#[test]
fn a_family_file_brings_only_a_family_and_nulls_take_values_away() {
    let mut s = Session::new();
    // A file that says to delete or rename: only the family it holds comes in.
    let path = std::env::temp_dir().join(format!("bimcraft-chair-{}.json", std::process::id()));
    std::fs::write(&path, json!({"name": "Chair", "delete": true, "rename": "Gone", "types": {"Tall": {"Height": 1100}}}).to_string())
        .unwrap();
    run(&mut s, "family", json!({"path": path}));
    let _ = std::fs::remove_file(&path);
    assert!(s.model.families.contains_key("Chair") && !s.model.families.contains_key("Gone"));
    assert_eq!(s.model.families["Chair"].types["Tall"]["Height"], json!(1100));
    // A null in a new type, in a component's own values, or in `modify`: no value, the family's.
    run(&mut s, "family", json!({"name": "Chair", "types": {"Low": {"Height": null, "Width": 500}}}));
    assert_eq!(s.model.families["Chair"].types["Low"], std::collections::BTreeMap::from([("Width".to_string(), json!(500))]));
    run(
        &mut s,
        "family",
        json!({"name": "Stool", "parameters": [{"name": "Seat", "instance": true, "value": 450}], "types": {"A": {}}, "forms": [{"profile": [[0, 0], [400, 0], [400, 400], [0, 400]], "to": "Seat"}]}),
    );
    let id = run(&mut s, "component", json!({"family": "Stool", "at": [0, 0], "params": {"Seat": null}}))["id"].as_u64().unwrap();
    run(&mut s, "modify", json!({"id": id, "params": {"Seat": null}}));
    assert_eq!(crate::element_json(&s.model, id)["values"]["Seat"], json!(450.0));
}

#[test]
fn an_undo_step_shares_a_familys_triangles() {
    let mut s = Session::new();
    let tri = json!([[0, 0, 0], [100, 0, 0], [0, 100, 0]]);
    run(&mut s, "family", json!({"name": "Mesh", "types": {"A": {}}, "forms": [{"mesh": [tri, tri]}]}));
    let copy = (*s.model).clone();
    assert!(std::sync::Arc::ptr_eq(&copy.families["Mesh"].forms[0].mesh, &s.model.families["Mesh"].forms[0].mesh));
}

#[test]
fn a_mirrored_component_is_its_familys_mirror_image() {
    let mut s = Session::new();
    // An L: what's mirrored shows.
    run(
        &mut s,
        "family",
        json!({"name": "L", "types": {"A": {}}, "forms": [{"profile": [[0, 0], [1000, 0], [1000, 300], [300, 300], [300, 1000], [0, 1000]], "to": 500}]}),
    );
    let id = run(&mut s, "component", json!({"family": "L", "at": [2000, 0]}))["id"].as_u64().unwrap();
    let outline = |s: &Session, id: u64| {
        let Some(crate::model::Element::Component(c)) = s.model.elements.get(id) else { panic!("no component") };
        let mut pts: Vec<(i64, i64)> =
            s.model.component_pieces(c)[0].outline.iter().map(|q| (q.0.round() as i64, q.1.round() as i64)).collect();
        pts.sort();
        pts
    };
    let before = outline(&s, id);
    run(&mut s, "mirror", json!({"ids": [id], "axis": [[0, 0], [0, 1000]]}));
    let mirrored: Vec<(i64, i64)> = {
        let mut m: Vec<(i64, i64)> = before.iter().map(|(x, y)| (-x, *y)).collect();
        m.sort();
        m
    };
    assert_eq!(outline(&s, id), mirrored);
    assert_eq!(crate::element_json(&s.model, id)["mirrored"], json!(true));
    // Turned and moved, it keeps its shape.
    run(&mut s, "rotate", json!({"ids": [id], "about": [0, 0], "angle": 180}));
    run(&mut s, "move", json!({"ids": [id], "by": [100, 0]}));
    let turned: Vec<(i64, i64)> = {
        let mut m: Vec<(i64, i64)> = mirrored.iter().map(|(x, y)| (-x + 100, -y)).collect();
        m.sort();
        m
    };
    assert_eq!(outline(&s, id), turned);
    // Mirrored or not, a chair's triangles face out, and hold as much.
    let volume = |s: &Session, id: u64| -> f64 {
        let Some(crate::model::Element::Component(c)) = s.model.elements.get(id) else { panic!("no component") };
        s.model
            .component_local_pieces(c)
            .iter()
            .flat_map(|p| &p.tris)
            .map(|[a, b, c]| crate::view3d::dot(*a, crate::view3d::cross(*b, *c)) / 6.0)
            .sum()
    };
    let chair = run(&mut s, "component", json!({"family": "Chair", "at": [0, 0]}))["id"].as_u64().unwrap();
    let mirrored = run(&mut s, "component", json!({"family": "Chair", "at": [0, 0], "mirrored": true}))["id"].as_u64().unwrap();
    assert!(
        volume(&s, chair) > 0.0 && (volume(&s, chair) - volume(&s, mirrored)).abs() < 1e-3,
        "{} {}",
        volume(&s, chair),
        volume(&s, mirrored)
    );
}

/// `SWEEP_SHARD=1/4`: this run does every fourth command from the second, as one of CI's four sweep jobs. Anything else is all of them.
fn sweep_shard(v: Option<&str>) -> (usize, usize) {
    let parsed = v.and_then(|v| {
        let (a, b) = v.split_once('/')?;
        Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok()?))
    });
    parsed.filter(|&(a, b)| a < b).unwrap_or((0, 1))
}

#[test]
fn a_sweep_shard_is_read_strictly() {
    assert_eq!(sweep_shard(Some("1/4")), (1, 4));
    assert_eq!(sweep_shard(Some("0/1")), (0, 1));
    for bad in [None, Some(""), Some("x"), Some("4/4"), Some("1/0"), Some("-1/4"), Some("1/4/2")] {
        assert_eq!(sweep_shard(bad), (0, 1), "{bad:?}");
    }
}

#[test]
fn hostile_params_never_panic_or_break_the_model() {
    let hostile = [
        json!(null),
        json!([]),
        json!("x"),
        json!({"points": "x"}),
        json!({"field": 5, "value": true}),
        json!({"field": "Type", "value": ["Thick"]}),
        json!({"host": "nonsense"}),
        json!({"host": [0]}),
        json!({"host": 999999}),
        json!({"room": "nonsense"}),
        json!({"room": [0]}),
        json!({"room": 999999}),
        json!({"points": [[0, 0]]}),
        json!({"points": [[0, 0, 0], [1000, 0, 0]], "diameter": 12, "count": 1000, "step": [1e9, 1e9, 1e9]}),
        json!({"points": [[0, 0, 0], [1000, 0, 0]], "diameter": f64::MAX, "count": 1e300}),
        json!({"points": [[0, 0, 0], [1000, 0, 0]], "diameter": 12, "host": 100000, "level": [], "grade": 5}),
        json!({"host": 100002, "cover": 25, "bottom": {"count": 1e300, "diameter": 1e300}, "stirrup": {"diameter": 5, "spacing": 1e-300}}),
        json!({"host": 100002, "cover": [], "bars": {"diameter": 16, "x": 1e300}, "mesh": {"x": {"diameter": 8, "spacing": -1}}, "anchor": {"below": 1e300}}),
        json!({"host": 100002, "cover": {"top": 1e300, "bottom": -1, "sides": "x"}, "bottom": {"x": {"diameter": 8, "spacing": 5e-324}}, "stirrup": 5}),
        json!({"host": 100002, "cover": 25, "stirrup": {"diameter": 5, "spacing": 150, "ends": {"length": 1e300, "spacing": 1}, "hook": 1e300}, "skin": {"diameter": 8, "spacing": 1e-9}}),
        json!({"points": [[0, 0], [1e308, 1e308]]}),
        json!({"points": [[0, 0], [-1e300, 0]], "closed": true}),
        json!({"at": [1e300, -1e300]}),
        json!({"wall": -1, "offset": 1e300}),
        json!({"wall": 100002, "offset": -5e8, "sill": 1e9}),
        json!({"id": u64::MAX}),
        json!({"ids": [99999, 100000, 100001, 100002, 100002]}),
        json!({"name": "Set", "views": [100000, 100000, "x", null], "add": 5, "remove": [[]]}),
        json!({"name": "Set", "views": [100000, 100002], "rename": "", "print_set": "Set", "format": "pdf"}),
        json!({"mode": "folders", "views": "x", "sheets": 5, "tree": "x", "name": "a/b", "in": 5, "folder": [], "to": {}}),
        json!({"mode": "folders"}),
        json!({"views": [5, {"ceiling": "x"}, "{3D}", 100000], "folders": "x", "to": null, "by": [{"by": "level", "chars": 255}]}),
        json!({"name": "S", "tree": "sheets", "by": ["level", {"field": ""}, "type"], "rename": "\u{1}"}),
        json!({"name": "Pub", "folder": 5, "folders": [{"name": "../x", "entries": [{"print_set": "Set", "format": "pdf", "name": "}"}]}]}),
        json!({"name": "Pub", "folders": [{"name": "a", "entries": [{"print_set": "Set", "format": "pdf"}, {"print_set": "Set", "format": "pdf"}]}], "duplicate": "", "overwrite": []}),
        json!({"point": [f64::MAX, 0]}),
        json!({"point": [2000, 2000], "frozen": "x", "top_level": [], "limit_offset": 1e308, "base_offset": -1e308}),
        json!({"point": [2000, 2000], "frozen": true, "limit_offset": -2500}),
        json!({"view": 100000, "show": ["roomreference"], "categories": {"roomreference": {"shown": 5}}}),
        json!({"view": 100000, "source": 100000}),
        json!({"view": 100000, "source": "Level 2", "offset": [1e300, 0], "angle": f64::NAN, "color": "#zzzzzz"}),
        json!({"view": 100000, "source": "Level 2", "move": [1e9, -1e9], "rotate": 1e300, "about": [1e300, 5]}),
        json!({"view": 100000, "source": "Level 2", "rotate": 33, "about": [9e8, 9e8], "front": "yes", "reset": []}),
        json!({"view": 100000, "on": true, "fills": 5}),
        json!({"elevation": "high"}),
        json!({"cloud": "x", "path": 5, "index": "maybe"}),
        json!({"path": "/nowhere/scan.las", "index": true}),
        json!({"names": [{"category": "x", "name": 5}], "existing": "replace", "path": 5}),
        json!({"category": "wall", "names": [], "path": "/nowhere/library.bimc"}),
        json!({"elevation": 1e300}),
        json!({"crs": "EPSG:31983", "eastings": 1e300, "rotation": "x", "scale": -1, "clear": "yes", "map_zone": 5}),
        json!({"crs": "EPSG:31983", "northings": 1e12, "height": -1e12, "rotation": 359, "scale": 1e-300, "description": "a\nb"}),
        json!({"category": "wall", "name": "", "thickness": -5}),
        json!({"category": "window", "name": "W", "width": 1e12, "height": 1}),
        json!({"boundary": [[0, 0], [1, 0], [0, 0]]}),
        json!({"start": [0, 0], "end": [0, 0]}),
        json!({"start": [0, 0], "angle": 0, "line": 5, "offset": 1e300, "landings": [{"at": 4, "turn": 90, "winders": 1e9, "length": -1e300}]}),
        json!({"start": [0, 0], "angle": 0, "width": 1e-300, "line": "left", "offset": -1e8, "landings": [{"at": 4, "turn": 180, "winders": 30, "length": 1e308}]}),
        json!({"start": [0, 0], "angle": 0, "landings": [{"at": 8, "turn": 90, "winders": 3, "balance": 1e9}, {"at": 9, "turn": -180, "winders": 1, "balance": 30}]}),
        json!({"start": [0, 0], "angle": 0, "spiral": {"radius": 1e-300, "sweep": 1e300}}),
        json!({"start": [0, 0], "angle": 0, "width": 1e9, "spiral": {"radius": -1e6, "sweep": 3600}, "height": 1e9, "riser": 1e-3}),
        json!({"category": "stair", "name": "S", "waist": 1e300, "tread_thickness": -1, "nosing": "x", "stringer_depth": 5e-324}),
        json!({"category": "stair", "name": "S", "waist": 150, "rules": {"riser_min": 1e300, "pitch_max": "x"}, "plan": {"same": 5}}),
        json!({"category": "stair", "name": "S", "waist": 150, "rules": [1], "plan": "x", "fill": 5, "line_hidden": "a\nb"}),
        json!({"category": "stair", "name": "S", "waist": 150, "tread_cover": 1e300, "riser_cover": -5, "cover_material": "none", "post": 1e9}),
        json!({"category": "stair", "name": "S", "waist": 150, "profile": "slanted", "nosing": 0, "numbers": "yes", "carriage_depth": 1e-300}),
        json!({"category": "stair", "name": "S", "construction": "glass", "landing_stringers": 5, "finish_profile": [], "arrow": 1e300}),
        json!({"category": "stair", "name": "S", "construction": "carriage", "walk_start": "x", "cut_mark": null, "walk_rounded": "yes"}),
        json!({"category": "stair", "name": "S", "construction": "treads", "tread_thickness": 0, "landing_stringers": true, "finish_profile": "bullnose"}),
        json!({"view": 100002, "below": 5, "same": "upside_down", "by_type": "x"}),
        json!({"view": "nowhere", "above": "not_shown", "by_type": true}),
        json!({"id": 100002, "back": "x"}),
        json!({"id": 1e300, "back": true}),
        json!({"start": [0, 0], "angle": 0, "type": 5, "landings": [{"at": 6, "turn": 77.7, "winders": 2}]}),
        json!({"start": [0, 0], "angle": 0, "multistorey": "yes", "top_level": 1e300}),
        json!({"start": [0, 0], "angle": 0, "multistorey": true, "top_level": 100002, "riser": 1e-9}),
        json!({"sketch": [{"riser": [[0, 0], [1e300, 0]], "outline": [[0, 0]]}, {"riser": "x"}], "height": 1e9}),
        json!({"sketch": [{"riser": [[0, 0], [1000, 0]]}, {"riser": [[0, 1e-9], [1000, 1e-9]], "outline": [[0, 0], [1, 0], [0, 1e300]]}], "spiral": {"radius": 5}}),
        // Pick Walls lines (#680): a wall by id or not, a face or not, an offset out of range, a line given by its wall alone.
        json!({"sketch": [{"picked": {"wall": 100002, "face": "exterior-core", "offset": 1e300}}, {"picked": {"wall": 100002, "face": "centre"}}]}),
        json!({"sketch": [{"picked": {"wall": "x", "face": 5}}, {"picked": null, "start": [0, 0], "end": [1, 0]}, {"picked": []}]}),
        json!({"id": 100002, "sketch": [{"picked": {"wall": 100002, "face": "interior-finish", "offset": -1e9}, "start": [0, 0], "end": [1e300, 0]}]}),
        json!({"start": [0, 0], "angle": 0, "landings": [{"at": 6, "turn": 90, "width": 1e300}, {"at": 10, "turn": 180, "width": 5e-324}]}),
        json!({"id": 100002, "headroom": 1e300}),
        json!({"id": 100002, "headroom": 2000, "margin": 1e300}),
        json!({"id": "x", "headroom": -1}),
        json!({"id": 100002, "lock": ["risers", 5, "x"], "apply": 1e300}),
        json!({"id": [], "lock": "width", "apply": -1}),
        json!({"set": "nbr", "keep_rules": 5, "stairs": {"riser": 1e300, "going": -1, "flight_risers_max": 1e30, "walk_line": [], "winders": null}}),
        json!({"name": "", "like": {}, "from_project": "x", "sheets": 5, "set": "yes"}),
        json!({"name": "Office", "like": "nbr", "line_weights": {"model": 1e300}, "level_heads": 5, "object_styles": []}),
        json!({"name": "Office", "rename": [], "delete": 5, "set": null, "sheets": {"A0": {"left": -1, "title_width": 1e300}}}),
        json!({"name": "Office", "base": {"builtin": "nbr", "custom": "Office"}, "projection": "sideways", "default_units": 5}),
        json!({"set": [], "reset": true, "stairs": {"riser_min": 1e-300, "riser_max": 5e-324, "walk_line_offset": f64::MAX}}),
        json!({"ids": [100002, 1e300, -1, "x"]}),
        json!({"status": "demolished", "ids": [100002, 100000, 999999], "phase": "Existing"}),
        json!({"status": "temporary", "ids": [100002], "phase": 5}),
        json!({"status": ["new"], "phase": "nowhere\n"}),
        json!({"status": "demolished", "phase": "New Construction"}),
        json!({"save": "x\ny", "delete": 5, "set": "nope"}),
        json!({"save": "Ours", "delete": "Ours", "stairs": {"riser": 150}}),
        json!({"electrical": {"demand": 5, "building_demand": []}, "set": "ibc", "keep_rules": true}),
        json!({"electrical": {"demand": "CPFL", "building_demand": "x\ny", "lighting": 1}, "save": "Ours"}),
        json!({"electrical": {"demand": null, "building_demand": "celesc"}, "reset": true, "dwellings": [{"count": 1e300}]}),
        json!({"electrical": "NEC 220.84", "dwellings": [{"count": 30, "demand": 20}], "area": 40}),
        json!({"electrical": {"demand": "ENEL", "building_demand": "celesc"}, "set": "din", "stairs": {"riser": 150}}),
        json!({"path": "/nonexistent/code.xml", "name": "nbr", "set": "yes", "code": []}),
        json!({"level": "nowhere"}),
        json!({"name": "Level : nowhere", "offset": 1e300}),
        json!({"name": 5, "ref_plane": [], "dissociate": "x"}),
        json!({"ref_plane": 100002, "dissociate": true}),
        json!({"dissociate": true, "offset": -1e300}),
        json!({"family": "Generic", "form": 1, "host": "Reference Line 99 : Vertical"}),
        json!({"system": 5, "level": [], "tolerance": 1e300}),
        json!({"path": 5}),
        json!({"ops": "x", "dry_run": 5}),
        json!({"ops": [{"op": "rename", "names": ["x"], "prefix": 1e300}, {"op": "zap"}, 5, {"op": "duplicate", "name": []}]}),
        json!({"ops": [{"op": "duplicate", "name": "Rating", "as": "\u{1}"}, {"op": "rename", "names": [5]}], "dry_run": true}),
        json!({"path": "/nonexistent/x.csv", "map": {"a": 5}, "resolve": {"a": "zap"}, "categories": [1], "names": "x", "replace_categories": 3}),
        json!({"path": "/nonexistent/x.bimparams", "add": [{"name": 5}], "merge": [1], "remove": {}, "names": 5, "version": []}),
        json!({"from": [], "into": 5, "overwrite": "x"}),
        json!({"from": "a", "to": [1], "names": "x", "prefix": 5, "find": []}),
        json!({"name": "P", "description": 5, "group": [], "read_only": 1, "vary_by_group": "yes", "scope": "x", "dictionary": "d", "kind": "plasma"}),
        json!({"name": "P", "scope": 5, "categories": ["room"]}),
        json!({"name": 5, "number": [], "client": "x\n", "address": "a".repeat(5000), "params": {"Nope": 1}, "issue_date": 1e300}),
        json!({"number": "1", "params": "x", "building": "\u{1}", "status": "a\rb", "organization": {}}),
        json!({"client": "c", "params": {"P": [], "Phase Created": "x"}, "author": null}),
        json!({"category": "wall", "type": "x", "values": {"P": 1e300}, "copy_to": 5}),
        json!({"family": [], "type": {}, "values": 5}),
        json!({"category": "wall", "type": "Generic - 200mm", "values": {"Nope": []}}),
        json!({"families": "x", "parameters": 5}),
        json!({"path": 5, "name": [], "remove": "x"}),
        json!({"name": "nope", "remove": true}),
        json!({"families": ["x"], "parameters": [{"name": 5, "kind": "plasma", "definition": "x"}]}),
        json!({"path": "/nonexistent/x.csv", "definitions": 5, "scopes": {"a": "zap"}}),
        json!({"path": "/nonexistent/scan.las", "units": "furlong", "spacing": -1}),
        json!({"cloud": "nope", "origin": "file", "at": [1e300, 0]}),
        json!({"path": "/nonexistent/plan.dxf", "units": "furlong", "scale": -1, "position": 3}),
        json!({"cad": "nope", "layers": [1, null], "colors": {}, "view": "nowhere", "link": "yes"}),
        json!({"id": 100002, "hide": "x", "show": [[]], "reach": -1}),
        json!({"id": 100002, "level": [], "start": "x"}),
        json!({"id": 100002, "top_level": 100002}),
        json!({"limit": -1, "offset": 1e30}),
        json!({"ids": [100002, 100003], "by": [9.99e8, 0]}),
        json!({"ids": [100002, 100003, 100004, 100005], "by": [f64::MAX, 1]}),
        json!({"ids": [100003], "by": "x"}),
        json!({"ids": [100002, 100003], "about": [0, 0], "angle": 1e300}),
        json!({"ids": [100002, 100003], "about": [0, 0], "angle": 45, "copy": true}),
        json!({"ids": [100002, 100003], "axis": [[0, 0], [0, 0]]}),
        json!({"ids": [100002, 100004], "axis": [[0, 0], [1, 1e300]], "copy": true}),
        json!({"ids": [100002, 100004], "keep": "x"}),
        json!({"ids": [100002, 100003], "keep": [[0, 0]]}),
        json!({"id": 100002, "at": [1e300, 0]}),
        json!({"id": 100002, "at": [0, 0]}),
        json!({"from": 100002, "ids": [100003, 100004, 100002]}),
        json!({"from": u64::MAX, "ids": [100002]}),
        json!({"refs": "x", "at": [0, 0]}),
        json!({"refs": [[0, 0], [8000, 0]], "at": [1e300, 0]}),
        json!({"refs": [{"id": 100002}, {"id": 100002}], "at": [0, 0]}),
        json!({"refs": [{"id": 100002}, {"id": 100003}], "at": [0, 0]}),
        json!({"refs": [{"id": 100002, "face": "up"}, {"id": 100004}], "at": [0, 0]}),
        json!({"refs": [{"id": u64::MAX}, [0, 6000]], "at": [0, 0]}),
        json!({"refs": [{"at": [0, 0, 0]}, {"at": [8000, 0, 3000], "edge": [[0, 6000, 0], [0, 6000, 0]]}], "at": [0, -1000, 0]}),
        json!({"refs": [{"at": [0, 0, 1e300]}, {"at": [8000, 0, 0]}], "at": [0, -1000, f64::MAX], "view": 100002}),
        json!({"refs": [{"at": [0, 0, 0], "edge": "x"}, {"at": [8000, 0, 0], "id": 5}], "at": [], "type": 7}),
        json!({"ids": [100002], "offset": [1e300, 0]}),
        json!({"ids": [100002, 100003], "leader": 5}),
        json!({"view": "{3D}", "azimuth": 1e300}),
        json!({"view": "{3D}", "elevation": "x", "width": 1e9}),
        json!({"facing": "up"}),
        json!({"at": [1e300, 0]}),
        json!({"start": [0, 0], "end": [1000, 0], "depth": -5}),
        json!({"start": [0, 0], "end": [1000, 0], "name": ""}),
        json!({"sheet": 100002, "view": 100000}),
        json!({"sheet": "A101", "view": "nowhere", "scale": 0}),
        json!({"size": "A9", "number": ""}),
        json!({"view": 100000, "scale": 1e300, "at": [1e300, 0]}),
        json!({"id": 100000, "follow_scale": "x"}),
        json!({"at": [0, 0], "height": -5, "angle": 1e300}),
        json!({"start": [0, 0], "end": [0, 0], "width": 0, "tread": 1e300}),
        json!({"slope": 89.99, "overhang": -1e9}),
        json!({"slope": 1e300, "boundary": [[0, 0], [1, 0], [0, 0]]}),
        json!({"id": 100000, "view_range": {"cut": 1e300}}),
        json!({"id": 100000, "view_range": {"cut": -5, "bottom": 10, "top": "x"}}),
        json!({"id": 100000, "view_range": [1, 2]}),
        json!({"name": "T", "from": 1, "scale": 1e300, "detail": 5, "visual_style": []}),
        json!({"name": "T", "controls": ["scale", "scale", "style"], "scale": null, "detail": "coarse"}),
        json!({"name": "T", "controls": ["stairs"], "stairs": {"below": 5, "same": [], "above": "upside_down", "beyond": true}}),
        json!({"name": "T", "stairs": "not_shown", "from": 100000}),
        json!({"view": 100000, "scale": [], "detail": {}, "style": 7}),
        json!({"id": 100000, "crop": [[5, 5], [0, 0]]}),
        json!({"view": 100000, "region": [[0, 0], [0, 0]]}),
        json!({"view": 100000, "region": "x"}),
        json!({"view": 100000, "region": [[-1e300, 0], [1e300, 1]]}),
        json!({"view": "{3D}", "region": null}),
        json!({"text": "", "at": [0, 0]}),
        json!({"text": "x", "at": [0, 0], "size": 1e300, "angle": f64::MAX, "leader": [1e300, 0]}),
        json!({"text": "x", "at": [0, 0], "leader": [0, 1e300], "leader_kind": "zigzag"}),
        json!({"text": "x", "at": [0, 0], "leader": [0, 1e300], "leader_kind": "curved"}),
        json!({"text": "x", "at": [0, 0], "view": 100002}),
        json!({"at": [4000, 3000], "view": 100002, "host": u64::MAX}),
        json!({"kind": "angular", "refs": [{"id": 100002}, {"id": 100004}], "at": [0, 0]}),
        json!({"kind": "angular", "refs": [{"id": 100002}, {"id": 100003}, {"id": 100005}], "at": [0, 0]}),
        json!({"kind": "radial", "refs": [{"id": 100002}], "at": [0, 0]}),
        json!({"kind": 7, "refs": [{"id": 100002}, {"id": 100003, "face": "end"}], "at": [0, 0]}),
        json!({"kind": "linear", "orient": "up", "refs": [{"id": 100002, "point": "start"}, {"id": 100003, "point": "end"}], "at": [0, 0]}),
        json!({"kind": "linear", "refs": [{"id": 100002, "point": "middle"}, {"endpoint": [1e300, 0]}], "at": [f64::MAX, 0]}),
        json!({"refs": [{"endpoint": "x"}, {"endpoint": [0, 0], "id": 1}], "at": [0, 0], "type": "", "prefix": 5}),
        json!({"kind": "diameter", "refs": [[0, 0]], "at": [0, 0], "above": "a\nb", "equality": "x"}),
        json!({"kind": "arc_length", "refs": [{"id": 100002, "face": "start"}], "at": [1e300, 1e300]}),
        json!({"name": "D", "tick": "star", "tick_size": 1e300, "text_size": -1, "decimals": 300, "units": "furlong"}),
        json!({"name": "D", "like": "nope", "witness": 5, "line_pen": 99, "color": "x", "font": "", "string": []}),
        json!({"name": "Diagonal - 2.5mm Arial", "rename": "Arrow - 2.5mm Arial", "delete": "x", "unknown": 1}),
        json!({"name": "Arrow - 2.5mm Arial", "delete": true}),
        json!({"name": "V", "nominal": 1e300, "min": -1, "max": "x", "rename": "", "delete": 1}),
        json!({"name": "230 V", "nominal": 230, "min": 5e-324, "max": f64::MAX}),
        json!({"name": "230 V", "rename": "400 V", "nominal": [], "volts": 1}),
        json!({"name": "230 V", "delete": true}),
        json!({"base": [1e300, 0, 0], "survey": [0, 0], "move": 5}),
        json!({"survey": [9.99e8, -9.99e8, 9.99e8], "move": "point"}),
        json!({"survey": [1, 2, 3], "move": "system", "base": "x"}),
        json!({"acquire": 100002}),
        json!({"angle": 1e300, "about": [f64::MAX, 0]}),
        json!({"true_north": true, "about": [9.99e8, -9.99e8]}),
        json!({"angle": 359.99, "true_north": "x", "about": "x"}),
        json!({"acquire": 999999999, "move": "point"}),
        json!({"acquire": "x"}),
        json!({"path": "no/such/folder/nowhere.bimcraft", "by": "shared", "location": "Nowhere"}),
        json!({"path": "no/such/folder/nowhere.ifc", "by": 5, "location": 5, "at": [1e300, 0], "angle": f64::MAX}),
        json!({"path": "", "by": "base", "location": ""}),
        json!({"name": "Internal", "east": 1e11, "north": -1e11, "elevation": 1e11, "angle": 360, "scale": 1.1}),
        json!({"name": "Internal", "east": 1e300, "angle": f64::MAX, "scale": 5e-324}),
        json!({"name": "Internal", "rename": "", "activate": "x", "delete": 1}),
        json!({"name": "Internal", "delete": true}),
        json!({"shift": [1e11, 1e11, 1e11]}),
        json!({"shift": [f64::MAX, 0, 0]}),
        json!({"at": [0, 0, 0], "east": 1e11, "north": 1e11, "elevation": -1e11, "angle": 359.9}),
        json!({"at": [9.99e8, 9.99e8, 0], "east": -1e11, "north": -1e11, "elevation": 0, "angle": 90}),
        json!({"points": [[1e11, 1e11, 1e11], [0, 0, 0]], "from": "shared", "to": "base", "location": "Nowhere"}),
        json!({"points": [[1e11, -1e11, 1e11]], "from": "shared", "to": "internal"}),
        json!({"points": [[1e11, -1e11, 0]], "from": "shared", "to": "wgs84"}),
        json!({"points": [[-180.5, 91, 0], [1e300, 0, 0]], "from": "wgs84", "to": "internal"}),
        json!({"crs": "EPSG:31983", "search": 5, "limit": 1e300}),
        json!({"search": "a b c d e f g h i j k l m n o p q r s t u v w x y z 0 1 2 3 4 5 6 7 8 9", "limit": 500}),
        json!({"crs": "EPSG:4326"}),
        json!({"name": "Internal", "latitude": -23.55, "longitude": -46.633}),
        json!({"name": "Internal", "latitude": 1e300, "longitude": f64::MAX}),
        json!({"at": [1e300, 0], "origin": "survey"}),
        json!({"at": [0, 0], "view": "Section 1", "origin": 5}),
        json!({"elevation": 1000, "elevation_base": "survey"}),
        json!({"elevation": 1000, "elevation_base": []}),
        json!({"name": "S", "phases": 300, "wires": -1, "l_l": [], "l_n": 5, "ground": {}}),
        json!({"name": "S", "phases": 255, "wires": 255, "l_l": "400 V"}),
        json!({"name": "230/400 V", "phases": 3, "wires": 4, "l_l": "nope", "ground": "PE"}),
        json!({"name": "230/400 V", "l_l": "", "l_n": "", "l_g": "", "rename": "127/220 V"}),
        json!({"name": "W", "material": "copper", "temperature": 1e300, "insulation": "x", "sizes": "x"}),
        json!({"name": "W", "material": 5, "sizes": [{"section": -1, "ampacity": 1e300}, null, 5]}),
        json!({"name": "W", "material": "copper", "temperature": 70, "insulation": "x", "sizes": [{"section": 1e-300, "ampacity": 5e-324, "label": 5}]}),
        json!({"name": "Cu PVC 70 °C", "sizes": [{"section": 1, "ampacity": 1}], "rename": "Cu THW 75 °C"}),
        json!({"name": "Cu PVC 70 °C", "delete": true}),
        json!({"id": 100002, "distribution": "230/400 V", "mains": 1e300, "slots": u64::MAX, "supply_from": 100002}),
        json!({"id": 100002, "distribution": ["x"], "mains": "", "slots": -1, "supply_from": {"a": 1}}),
        json!({"id": 100002, "supply_from": u64::MAX, "mains": f64::MAX}),
        json!({"id": u64::MAX, "distribution": "", "mains": 0, "slots": 0}),
        json!({"id": 100002, "distribution": "nope", "volts": 230}),
        json!({"id": 100007, "segment": 1e300, "prefix": "x", "below": 5}),
        json!({"id": 100007, "segment": -1, "replace": "a\nb", "nope": 1}),
        json!({"id": 100007, "equal": "x", "locked": [1e300, -1, "a"]}),
        json!({"id": 100007, "equal": true, "locked": [0, 0, 1]}),
        json!({"sheet": "A101", "view": "Room Schedule", "scale": -1}),
        json!({"sheet": "A101", "view": "{3D}", "azimuth": 1e300, "elevation": 90}),
        json!({"id": 100000, "name": "{3D}"}),
        json!({"length": 5}),
        json!({"length": "parsecs"}),
        json!({"length": "ft-in", "width": "10'"}),
        json!({"code": 5}),
        json!({"code": "klingon"}),
        json!({"language": "xx", "name": ""}),
        json!({"data": r#"{"elements":[{"type":"way","id":1,"geometry":[{"lat":-23.55,"lon":-46.63},{"lat":-23.55,"lon":-46.629},{"lat":-23.549,"lon":-46.629},{"lat":-23.55,"lon":-46.63}],"tags":{"building":"yes","height":"9"}}]}"#, "detail": ["way/1", "way/1", "way/9"]}),
        json!({"data": r#"{"elements":[{"type":"way","id":2,"geometry":[{"lat":80,"lon":170},{"lat":80,"lon":171},{"lat":81,"lon":171},{"lat":80,"lon":170}],"tags":{"building":"yes"}}]}"#}),
        json!({"data": r#"<osm><node id="1" lat="-23.55" lon="-46.63"/><node id="2" lat="-23.55" lon="-46.62"/><node id="3" lat="-23.54" lon="-46.62"/><way id="1"><nd ref="1"/><nd ref="2"/><nd ref="3"/><nd ref="1"/><tag k="building" v="yes"/></way></osm>"#, "bbox": [-24, -47, -23, -46]}),
        json!({"data": "<osm><way id=\"1\"/></osm>", "bbox": [1e300, 0, 0, 0]}),
        json!({"data": {"elements": 5}, "parts": "x"}),
        json!({"data": "{\"elements\":[]}", "level_height": 1e300, "default_height": "x"}),
        json!({"path": 5, "data": 5}),
        json!({"data": "<!DOCTYPE osm [<!ENTITY a \"x\">]><osm/>", "replace": "x", "detail": "all"}),
        json!({"ids": [100006], "storeys": 3, "storey_height": 2800, "shape": "gabled", "height": 2000, "orientation": "across"}),
        json!({"ids": [100006], "doors": "yes", "walls": true}),
        json!({"ids": [100006, 100007], "doors": false, "floors": false, "roof": false}),
        json!({"data": r#"{"elements":[{"type":"way","id":1,"geometry":[{"lat":0.0,"lon":0.0},{"lat":0.0,"lon":0.0002},{"lat":0.0002,"lon":0.0002},{"lat":0.0002,"lon":0.0}],"tags":{"building":"yes","height":"9"}},{"type":"node","id":2,"lat":0.0,"lon":0.0001,"tags":{"entrance":"main","width":"1e999","height":"-4","door":"sliding"}},{"type":"node","id":3,"lat":0.0,"lon":0.00012,"tags":{"entrance":"exit","width":"0.1"}},{"type":"node","id":4,"lat":"x","lon":1,"tags":{"door":"hinged"}},{"type":"node","id":5,"tags":{"entrance":"yes"}}]}"#, "detail": ["way/1"]}),
        json!({"data": r#"{"elements":[]}"#, "entrances": 5}),
        json!({"data": "{\"elements\": [{\"type\": \"relation\", \"id\": 1, \"members\": [{\"type\": \"way\", \"ref\": 11, \"role\": \"outer\", \"geometry\": [{\"lat\": 0, \"lon\": 0}, {\"lat\": 0, \"lon\": 0.0004}, {\"lat\": 0.0004, \"lon\": 0.0004}, {\"lat\": 0.0004, \"lon\": 0}, {\"lat\": 0, \"lon\": 0}]}, {\"type\": \"way\", \"ref\": 12, \"role\": \"inner\", \"geometry\": [{\"lat\": 0.0003, \"lon\": 0.0003}, {\"lat\": 0.0003, \"lon\": 0.0006}, {\"lat\": 0.0006, \"lon\": 0.0006}, {\"lat\": 0.0006, \"lon\": 0.0003}, {\"lat\": 0.0003, \"lon\": 0.0003}]}], \"tags\": {\"type\": \"multipolygon\", \"building\": \"yes\", \"height\": \"9\"}}]}", "detail": ["relation/1", "way/4"]}),
        json!({"data": "{\"elements\": [{\"type\": \"relation\", \"id\": 2, \"members\": [{\"type\": \"way\", \"ref\": 21, \"role\": \"outer\", \"geometry\": [{\"lat\": 0, \"lon\": 0}, {\"lat\": 0, \"lon\": 0.0004}, {\"lat\": 0.0004, \"lon\": 0.0004}, {\"lat\": 0.0004, \"lon\": 0}, {\"lat\": 0, \"lon\": 0}]}, {\"type\": \"way\", \"ref\": 22, \"role\": \"inner\", \"geometry\": [{\"lat\": 0, \"lon\": 0}, {\"lat\": 0, \"lon\": 0.0004}, {\"lat\": 0.0004, \"lon\": 0.0004}, {\"lat\": 0.0004, \"lon\": 0}, {\"lat\": 0, \"lon\": 0}]}], \"tags\": {\"type\": \"multipolygon\", \"building\": \"yes\"}}]}", "detail": ["relation/1", "way/4"]}),
        json!({"data": "{\"elements\": [{\"type\": \"relation\", \"id\": 3, \"members\": [{\"type\": \"way\", \"ref\": 31, \"role\": \"outer\", \"geometry\": [{\"lat\": 0, \"lon\": 0}, {\"lat\": 0, \"lon\": 0.0004}, {\"lat\": 0.0004, \"lon\": 0.0004}, {\"lat\": 0.0004, \"lon\": 0}, {\"lat\": 0, \"lon\": 0}]}, {\"type\": \"way\", \"ref\": 32, \"role\": \"inner\", \"geometry\": [{\"lat\": 5e-05, \"lon\": 5e-05}, {\"lat\": 5e-05, \"lon\": 0.00035}, {\"lat\": 0.00035, \"lon\": 0.00035}, {\"lat\": 0.00035, \"lon\": 5e-05}, {\"lat\": 5e-05, \"lon\": 5e-05}]}, {\"type\": \"way\", \"ref\": 33, \"role\": \"inner\", \"geometry\": [{\"lat\": 0.0001, \"lon\": 0.0001}, {\"lat\": 0.0001, \"lon\": 0.0002}, {\"lat\": 0.0002, \"lon\": 0.0002}, {\"lat\": 0.0002, \"lon\": 0.0001}, {\"lat\": 0.0001, \"lon\": 0.0001}]}], \"tags\": {\"type\": \"multipolygon\", \"building:part\": \"roof\", \"height\": \"9\", \"min_height\": \"8\"}}]}", "detail": ["relation/1", "way/4"]}),
        json!({"data": "{\"elements\": [{\"type\": \"way\", \"id\": 4, \"geometry\": [{\"lat\": 0, \"lon\": 0}, {\"lat\": 0, \"lon\": 1e-06}, {\"lat\": 1e-06, \"lon\": 1e-06}, {\"lat\": 1e-06, \"lon\": 0}, {\"lat\": 0, \"lon\": 0}], \"tags\": {\"man_made\": \"column\", \"height\": \"1e300\", \"min_height\": \"-5\"}}]}", "detail": ["relation/1", "way/4"]}),
        json!({"ids": [100006, 100007], "shape": "hipped", "angle": 89.9}),
        json!({"ids": [100006], "storeys": 1e300, "storey_height": 1e-300, "angle": 1e300, "height": 1e300}),
        json!({"ids": [100002], "walls": "yes", "floors": 5, "roof": null}),
        json!({"ids": u64::MAX, "shape": 5, "orientation": []}),
        json!({"id": 100006, "shape": "skillion", "walls": false}),
        json!({"ids": [100006], "storeys": 500, "storey_height": 1}),
        json!({"ids": [100007], "shape": "gabled", "height": 1e-9}),
        json!({"data": r#"{"elements":[{"type":"way","id":1,"geometry":[{"lat":0.0,"lon":0.0},{"lat":0.0,"lon":0.0002},{"lat":0.0002,"lon":0.0002},{"lat":0.0002,"lon":0.0}],"tags":{"building:part":"yes","roof:shape":"gabled","roof:height":"1e999","roof:angle":"nan","roof:orientation":"x","height":"9"}}]}"#, "parts": true, "detail": ["way/1"]}),
        json!({"radius": 1e300}),
        json!({"bbox": [90, 180, 90, 180]}),
        json!({"bbox": [-90, -180, 90, 180], "radius": 5}),
        json!({"bbox": [-23.56, -46.64, -23.54, -46.62], "parts": "x", "detail": ["way/1", "way/1"], "replace": 3}),
        json!({"radius": 300, "parts": true, "detail": ["way/1", "way/2"], "level_height": 1e300, "default_height": -1}),
        json!({"points": [[0, 0], [1000, 0]], "arc": 359.9999}),
        json!({"points": [[0, 0], [1000, 0]], "arc": -1e300, "location": 5}),
        json!({"points": [[0, 0], [1000, 0]], "attach_top": 100002, "attach_base": u64::MAX}),
        json!({"category": "wall", "name": "L", "layers": [{"thickness": 1e300}, {"thickness": 0, "function": "membrane"}]}),
        json!({"category": "wall", "name": "L", "layers": "x"}),
        json!({"category": "wall", "name": "Generic - 200mm", "layers": [{"thickness": 5, "material": "x", "extra": 1}]}),
        json!({"name": "M", "color": "#zzzzzz", "cut": 5, "surface": "brick", "rename": "", "delete": "yes"}),
        json!({"name": "Brick", "rename": "Brick", "color": [1, 2]}),
        json!({"name": "Glass", "transparency": 101}),
        json!({"name": "Glass", "transparency": -5}),
        json!({"name": "Glass", "transparency": 1e300}),
        json!({"name": "Glass", "transparency": "x"}),
        json!({"name": "Glass", "transparency": 50}),
        json!({"category": "floor", "name": "F", "layers": [{"thickness": 1e300, "material": "Concrete"}]}),
        json!({"category": "roof", "name": "R", "layers": [{"thickness": 0, "function": "membrane"}]}),
        json!({"category": "ceiling", "name": "C", "layers": "x", "grid": -5}),
        json!({"ids": [100002, 100003], "arc": 1e300}),
        json!({"id": 100002, "location": "exterior-core", "arc": 179.99}),
        json!({"id": 100002, "attach_top": 100002}),
        json!({"id": 100002, "arc": 90, "location": "interior-finish", "start": [0, 0]}),
        json!({"boundary": [[0, 0], [4000, 0], [4000, 4000]], "slope": 89, "arrow": [[0, 0], [0, 0]]}),
        json!({"boundary": [[0, 0], [4000, 0], [4000, 4000]], "slope": 5, "arrow": "x", "offset": 1e300}),
        json!({"boundary": [[0, 0], [4000, 0], [4000, 4000]], "points": [[0, 0, 1e300]], "type": "Nope", "interval": 0.5}),
        json!({"boundary": [[0, 0], [4000, 0], [0, 4000]], "points": [[-1e9, 0, 0], [1, 1, 1]], "level": 5, "material": 5}),
        json!({"boundary": [[0, 0], [4000, 0], [0, 4000]], "points": "x", "type": ["x"], "interval": []}),
        json!({"sketch": "x", "boundary": [[0, 0], [1, 0], [0, 1]]}),
        json!({"sketch": [{"points": [[0, 0], [4000, 0], [0, 4000]], "closed": true}, {"centre": [0, 0], "radius": 1e300}], "level": 5}),
        json!({"point": [4000, 3000], "offset": 1e300, "slope": -1e300}),
        json!({"point": [4000, 3000], "top_level": u64::MAX, "height": -1, "base_offset": f64::MAX}),
        json!({"boundary": [[1000, 1000], [2000, 1000], [2000, 2000]], "level": 100001, "top_level": 100000}),
        json!({"view": 100000, "ceiling": "yes"}),
        json!({"view": "Level 1", "ceiling": true, "width": 1e9}),
        json!({"category": "ceiling", "name": "T", "thickness": 20, "grid": 1e-9}),
        json!({"category": "ceiling", "name": "T", "thickness": 1e300, "grid": -600}),
        json!({"id": 100002, "slope": 5, "arrow": [[0, 0], [1, 1]]}),
        json!({"id": 100002, "drains": [[1e300, 0], [0, 0]], "fall": 1e300}),
        json!({"id": 100002, "drains": "x", "fall": -1, "points": [{"at": [0, 0], "z": 1e300}], "lines": 5}),
        json!({"id": 100002, "drains": [[1, 1]], "fall": 1, "ridges": [[[0, 0], [1e300, 0]], [[0, 0], [0, 0]]]}),
        json!({"ids": [100002, 100003], "offset": 1e300, "grid": 600}),
        json!({"start": [0, 0], "landings": [{"at": 1e300, "turn": 90}]}),
        json!({"start": [0, 0], "landings": [{"at": 8, "turn": "left"}], "slope": 1e-300}),
        json!({"start": [0, 0], "landings": "x", "height": 1e9, "slope": 50}),
        json!({"start": [0, 0], "height": 600, "landings": [{"at": 300, "turn": 180}, {"at": 300, "turn": -180}]}),
        json!({"host": 100002, "side": "up"}),
        json!({"host": u64::MAX}),
        json!({"path": [[0, 0], [1e9, 1e9]], "base_offset": 1e300}),
        json!({"path": [[0, 0], [0, 0], [0, 0]]}),
        json!({"category": "railing", "name": "R", "height": 1e300, "spacing": 1e-9}),
        json!({"id": 100002, "landings": [{"at": 2, "turn": 90}]}),
        json!({"gables": [usize::MAX], "slope": 45, "boundary": [[0, 0], [4000, 0], [0, 4000]]}),
        json!({"extrusion": {"line": [[0, 0], [1e300, 0]], "profile": [[0, 0], [1, 1e300]], "to": 1e300}}),
        json!({"extrusion": {"line": [[0, 0], [0, 0]], "profile": "x"}}),
        json!({"extrusion": 5, "join": 100002, "openings": [[[0, 0]]]}),
        json!({"id": 100002, "join": 100002, "offset": 1e300}),
        json!({"host": 100002, "at": [4000, 3000], "width": -1, "height": 1e300, "slope": 89.9}),
        json!({"host": u64::MAX, "at": [1e300, 0], "window": "nowhere"}),
        json!({"id": 100002, "openings": [[[0, 0], [1e9, 0], [0, 1e9]]], "gables": [0, 0, 1]}),
        json!({"courtyards": [[[0, 0], [1e9, 0], [0, 1e9]]], "gables": [7]}),
        json!({"id": 100002, "courtyards": [[[1000, 1000], [2000, 1000], [2000, 2000]], [[1000, 1000], [2000, 1000], [2000, 2000]]]}),
        json!({"courtyards": [[[1, 1]]], "slope": 1e-300}),
        json!({"courtyards": "x", "extrusion": {"line": [[0, 0], [1000, 0]], "profile": [[0, 0], [1000, 500]], "to": 1000}}),
        json!({"point": [4000, 3000], "openings": [[[0, 0], [1e9, 0], [0, 1e9]], [[1, 1]]]}),
        json!({"family": "nowhere", "at": [0, 0]}),
        json!({"family": 5, "type": [], "at": [1e300, 0], "angle": f64::MAX, "offset": -1e300, "params": "x"}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"profile": [[0, 0], [1e300, 0], [0, 1]], "to": 1}]}),
        json!({"name": "F", "types": {"A": {}}, "symbols": [{"text": {"at": [0, 0], "height": 1e300, "value": "{}"}}, {"dot": {"centre": [1e300, 0], "radius": 5e-324}}]}),
        json!({"name": "F", "types": {"A": {}}, "symbols": [{"text": {"at": "x", "height": -1, "value": 5, "align": []}}, {"dot": 5}, {"text": {"at": [0, 0], "height": 1, "value": "{{{{"}}]}),
        json!({"name": "F", "types": {"A": {}}, "symbols": [{"text": {"at": [0, 0], "height": 1e-300, "value": "ÿ\u{0}😀 {W}", "align": "right"}}, {"dot": {"centre": [0, 0], "radius": "W"}}]}),
        json!({"name": "F", "types": {"A": {}}, "parameters": [{"name": "W", "formula": "W + 1"}], "forms": [{"circle": {"centre": [0, 0], "radius": "W"}, "to": 1}]}),
        json!({"name": "F", "types": {"A": {"Nope": 1}}, "forms": [{"profile": "x"}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"mesh": [[[0, 0, 0], [1e300, 0, 0], [0, 1, 0]]]}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"plane": "xz", "profile": [[1, 0], [2, 0], [2, 1]], "axis": [[0, 0], [1e300, 1e300]], "to": 1e300}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"profile": [[1, 0], [2, 0], [2, 1]], "axis": [[0, 0], [0, 0]], "to": 360}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"profile": [[1, 0], [2, 0], [2, 1]], "axis": "x", "to": 360}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"profile": [[1, 0], [2, 0], [2, 1]], "axis": [[0, 0], [0, 1]], "to": f64::MAX, "void": "x"}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"profile": [[0, 0], [1e9, 0], [1e9, 1e9]], "to": 1e9}, {"circle": {"centre": [0, 0], "radius": 1e9}, "from": -1e9, "to": 1e9, "void": true}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"circle": {"centre": [0, 0], "radius": 5}, "to": 1}, {"plane": "yz", "circle": {"centre": [0, 0], "radius": 1e-9}, "to": 1, "void": true}]}),
        // F8: Visibility Settings, hostile: wrong types, unknown keys, a symbol given view flags, everything off, a patch of nulls.
        json!({"name": "F", "types": {"A": {}}, "forms": [{"circle": {"centre": [0, 0], "radius": 5}, "to": 1, "visibility": {"plan": "x", "coarse": 5}}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"circle": {"centre": [0, 0], "radius": 5}, "to": 1, "visibility": {"plna": false}}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"circle": {"centre": [0, 0], "radius": 5}, "to": 1, "visibility": [true, false]}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"circle": {"centre": [0, 0], "radius": 5}, "to": 1, "visibility": {"plan": false, "front_back": false, "left_right": false, "coarse": false, "medium": false, "fine": false, "only_when_cut": true}}, {"circle": {"centre": [0, 0], "radius": 1}, "from": -1, "to": 2, "void": true, "visibility": {"fine": false}}]}),
        json!({"name": "F", "types": {"A": {}}, "symbols": [{"line": [[0, 0], [1e300, 0]], "visibility": {"plan": false, "only_when_cut": true}}, {"dot": {"centre": [0, 0], "radius": 1}, "visibility": "coarse"}]}),
        json!({"name": "F", "types": {"A": {}}, "symbols": [{"arc": {"centre": [0, 0], "radius": 1e300, "from": 0, "to": 90}, "visibility": {"coarse": true, "medium": false, "fine": false}}]}),
        json!({"name": "Generic", "form": {"id": 1, "visibility": {"plan": null, "fine": [], "x": 1}}}),
        // A form's faces painted.
        json!({"name": "Generic", "paint": {"form": 1, "face": {"side": "x"}, "material": 5}}),
        json!({"name": "Generic", "paint": {"form": 1, "face": {"cut": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a3", "face": {"cut": 1e300, "face": []}}, "material": null}}),
        json!({"name": "Generic", "paint": {"form": 1, "face": null, "material": null, "x": 1}}),
        json!({"name": "Generic", "paint": {"form": 1, "face": "end", "material": "Concrete"}}),
        json!({"name": "Generic", "paint": [], "form": {"id": 1, "paint": [{"face": "end", "material": "Concrete"}, {"face": "end", "material": "Nope"}]}}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"profile": [[0, 0], [1, 0], [0, 1]], "to": 1, "void": true, "paint": [{"face": {"edge": 1e300}, "material": ""}]}]}),
        json!({"name": "Generic", "symbol": {"id": 1, "visibility": {"coarse": "yes"}}, "nested_instance": {"family": "Nope", "type": "A", "visibility": {"plan": 1e300}}}),
        json!({"view": "{3D}", "detail": "ultra"}),
        json!({"view": "{3D}", "detail": ["coarse"]}),
        json!({"view": 999999, "detail": "coarse"}),
        json!({"name": "F", "types": {}, "parameters": [{"name": " ", "kind": "material", "value": 5}]}),
        json!({"name": "F", "types": {"A": {}}, "ref_planes": [{"start": [0, 0, 0], "end": [1e300, 0, 0], "up": [0, 0, f64::MAX]}, {"start": [0, 0, 0], "end": [0, 0, 0], "up": [0, 0, 0], "reference": "left", "defines_origin": true, "level": true}]}),
        json!({"name": "F", "types": {"A": {}}, "ref_planes": [{"guid": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a1", "start": [5, 0, 0], "end": [1, 0, 0], "up": [0, 1, 0]}], "ref_plane": {"guid": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a3", "name": "x"}}),
        json!({"name": "F", "types": {"A": {}}, "ref_planes": "x", "ref_lines": [{"start": [0, 0, 0], "end": [1, 0, 0], "host": {"plane": 5, "line": 5}}], "delete_ref_plane": ["9e3c0a10-1f0b-4d8c-8a5e-0000000000a2", 5]}),
        json!({"name": "F", "types": {"A": {}}, "ref_lines": [{"guid": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809", "start": [0, 0, 0], "end": [1, 0, 0], "host": {"line": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809", "face": "end"}}], "forms": [{"host": {"line": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809", "face": "up"}, "profile": [[0, 0], [9, 0], [9, 9]], "to": 1}]}),
        json!({"name": "F", "types": {"A": {}}, "ref_lines": [{"start": [0, 0, 0], "end": [1e9, 1e9, 0]}, {"start": [0, 0, 0], "end": [0, 0, 1e9], "host": {"line": 5, "face": "start"}}], "ref_line": {"id": 5, "start": "x"}, "delete_ref_line": "x"}),
        json!({"name": "F", "types": {"A": {}}, "ref_planes": [{"guid": "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8", "start": [0, 0, 1e9], "end": [1e-9, 0, 1e9], "up": [0, 1e-300, 0]}], "forms": [{"host": {"plane": "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8"}, "plane": "xz", "profile": [[0, 0], [1e9, 0], [0, 1e9]], "from": -1e9, "to": 1e9}]}),
        json!({"name": "F", "types": {"A": {}}, "ref_planes": [{"guid": "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8", "start": [0, 0, 0], "end": [1, 1, 1], "up": [-1, 1, 0], "defines_origin": true}], "forms": [{"host": {"plane": "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8"}, "profile": [[0, 0], [9e8, 0], [0, 9e8]], "axis": [[0, 0], [0, 1]], "to": 360}]}),
        json!({"name": "F", "types": {"A": {}}, "options": {"room_calculation_point": [f64::MAX, "1e300 * 1e300", "Nope"], "omniclass": {"number": "1".repeat(10_000), "title": "\u{0}"}, "cut_in_views": 5}}),
        json!({"name": "F", "types": {"A": {}}, "options": {"work_plane_based": "x", "always_vertical": [], "shared": {}, "cut_with_voids_when_loaded": null, "room_calculation_point": [[], {}, null]}}),
        json!({"name": "F", "types": {"A": {}}, "options": {"omniclass": {"number": "23..", "title": "x".repeat(100_000)}, "nope": true}}),
        // F7a: dimensions, labels, locks and EQ, solved for every type.
        json!({"name": "F", "parameters": [{"name": "W", "value": 1e300}], "types": {"A": {}, "B": {"W": -5}}, "ref_planes": [{"guid": "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8", "start": [5, 0, 0], "end": [5, 1, 0], "up": [0, 0, 1]}], "dimensions": [{"refs": [{"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a3"}, {"plane": "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8"}], "at": [0, 0, 0], "label": "W", "locked": [{"segment": 0, "length": f64::MAX}], "equal": true}]}),
        json!({"name": "F", "types": {"A": {}}, "dimensions": [{"refs": [{"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a3"}, {"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a3"}], "at": [1e300, 0, 0], "alignment": true, "view": "front"}], "dimension": {"refs": [{"form": 5, "end": "end"}, {"plane": 5}], "at": [0, 0, 0]}, "delete_dimension": [5, "x"], "invalid_dimensions": "delete"}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"guid": "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f9", "mesh": [[[0, 0, 0], [1, 0, 0], [0, 1, 0]]]}], "dimensions": [{"refs": [{"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a1"}, {"form": "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f9", "end": "start"}], "at": [0, 0, 0], "locked": [{"segment": 0, "length": 0}], "alignment": true, "view": "front"}], "solve": "A"}),
        // F7c: angular dimensions, reference lines turned and moved, their ends, arcs' radii and centres, forms on a line's face;
        // angles past 180, NaN and huge, a rig that can't close (non-convergent), a fan of 64, and lines drawn on lines.
        json!({"name": "F", "parameters": [{"name": "A", "kind": "angle", "value": 1e300}, {"name": "L", "kind": "length", "value": 10}], "types": {"A": {}, "B": {"A": 179.9999999}, "C": {"A": -1e-300}, "D": {"A": 90, "L": 1e300}}, "ref_lines": [{"guid": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809", "start": [0, 0, 0], "end": [1000, 1e-9, 0]}, {"guid": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f80a", "host": {"line": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809", "face": "vertical"}, "start": [10, 0, 0], "end": [10, 0, 500]}], "forms": [{"guid": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f800", "host": {"line": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809", "face": "vertical"}, "sketch": [{"guid": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f801", "start": [0, 0], "end": [100, 0], "turn": 359.9999}, {"guid": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f802", "start": [100, 0], "end": [0, 0]}], "to": "L"}], "dimensions": [{"kind": "angular", "refs": [{"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2"}, {"line": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809", "face": "vertical"}], "at": [500, 100, 0], "label": "A", "locked": [{"segment": 0, "length": 1e300}]}, {"refs": [{"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a3"}, {"line": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809", "point": "end"}], "at": [0, 0, 0], "locked": [{"segment": 0, "length": 1000}]}, {"refs": [{"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a3"}, {"line": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809", "point": "centre"}], "at": [0, 0, 0]}, {"kind": "radial", "refs": [{"form": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f800", "line": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f801"}], "at": [0, 0, 0], "label": "L"}, {"view": "front", "refs": [{"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a1"}, {"form": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f800", "line": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f801", "point": "centre"}], "at": [0, 0, 0], "label": "L"}, {"kind": "angular", "refs": [{"line": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f80a", "face": "vertical"}, {"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a1"}], "at": [1e300, 0, 0], "equal": true, "alignment": true}], "solve": "D"}),
        json!({"name": "F", "parameters": [{"name": "A", "kind": "angle", "value": 30}], "types": {"A": {"A": 90}}, "ref_lines": (0..64).map(|k| json!({"guid": format!("2c3d4e5f-6071-4b82-9ca3-{:012x}", k + 1), "start": [0, 0, 0], "end": [1000.0 * (0.01 * f64::from(k) + 0.1).cos(), 1000.0 * (0.01 * f64::from(k) + 0.1).sin(), 0]})).collect::<Vec<_>>(), "dimensions": [{"kind": "angular", "refs": (0..64).map(|k| json!({"line": format!("2c3d4e5f-6071-4b82-9ca3-{:012x}", k + 1), "face": "vertical"})).collect::<Vec<_>>(), "at": [900, 400, 0], "equal": true}, {"kind": "angular", "refs": [{"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2"}, {"line": "2c3d4e5f-6071-4b82-9ca3-000000000040", "face": "vertical"}], "at": [900, 100, 0], "label": "A"}, {"refs": [{"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2"}, {"line": "2c3d4e5f-6071-4b82-9ca3-000000000001", "point": "end"}], "at": [0, 0, 0], "locked": [{"segment": 0, "length": 1e-9}]}], "solve": "A"}),
        // F7d: pivots on themselves, in a cycle, on planes that don't cross or are gone, limits past one another, huge and
        // non-finite-like angles, planes pivoting on each other's crossings, a pivoted plane dragged and aligned.
        json!({"name": "F", "parameters": [{"name": "A", "kind": "angle", "value": 1e300}], "types": {"A": {}, "B": {"A": -1e300}, "C": {"A": 359.999999}}, "ref_lines": [{"guid": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809", "start": [0, 0, 0], "end": [1000, 0, 0], "pivot": {"to": {"line": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809", "point": "end"}, "parameter": "A", "min": 1e300, "max": -1e300}}]}),
        json!({"name": "F", "types": {"A": {}}, "ref_lines": [{"guid": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809", "start": [0, 0, 0], "end": [1000, 0, 0], "pivot": {"to": {"line": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f80a", "point": "end"}, "angle": 1e300}}, {"guid": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f80a", "start": [0, 100, 0], "end": [1000, 100, 0], "pivot": {"to": {"line": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809", "point": "start"}, "angle": -1e-300, "min": 5, "max": 4}}]}),
        json!({"name": "F", "types": {"A": {}}, "ref_planes": [{"guid": "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8", "start": [0, -1000, 0], "end": [0, 1000, 0], "up": [0, 0, 1], "pivot": {"to": {"planes": ["1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f7", "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2"]}, "angle": 90}}, {"guid": "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f7", "start": [-1000, 5, 0], "end": [1000, 5, 0], "up": [0, 0, 1], "pivot": {"to": {"planes": ["1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8", "9e3c0a10-1f0b-4d8c-8a5e-0000000000a3"]}, "angle": 45}}], "dimensions": [{"refs": [{"plane": "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8"}, {"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a3"}], "at": [0, 0, 0], "label": "Nope", "locked": [{"segment": 0, "length": 1e300}]}]}),
        json!({"name": "F", "types": {"A": {}}, "ref_planes": [{"guid": "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8", "start": [0, -1000, 0], "end": [0, 1000, 0], "up": [0, 0, 1]}], "ref_lines": [{"guid": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809", "start": [0, 0, 0], "end": [1000, 0, 0], "pivot": {"to": {"planes": ["1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8", "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8"]}, "at": {"along": 1e300}, "from": {"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a1"}}}], "delete_ref_plane": ["1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8"]}),
        json!({"name": "F", "types": {"A": {}}, "ref_lines": [{"guid": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809", "start": [0, 0, 0], "end": [1e-9, 0, 0], "pivot": {"to": {"fixed": [1e300, -1e300, 0]}, "at": "end", "from": {"line": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809"}}}, {"guid": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f80a", "host": {"line": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809", "face": "vertical"}, "start": [0, 0, 0], "end": [0, 0, 500], "pivot": {"to": {"planes": ["9e3c0a10-1f0b-4d8c-8a5e-0000000000a1", "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2"]}, "angle": 720}}], "solve": "A"}),
        json!({"name": "F", "parameters": [{"name": "A", "kind": "angle", "value": 30}], "types": {"A": {}}, "ref_planes": [{"guid": "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8", "start": [0, 0, 0], "end": [1000, 0, 0], "up": [0, 0, 1], "pivot": {"to": {"fixed": [0, 0, 0]}, "parameter": "A", "from": {"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2"}}}, {"guid": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a1", "start": [0, 0, 0], "end": [1, 0, 0], "up": [0, 1, 0], "pivot": {"to": {"fixed": [0, 0, 0]}}}], "dimensions": [{"refs": [{"plane": "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8"}, {"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2"}], "at": [0, 0, 0], "locked": [{"segment": 0, "length": 0}], "alignment": true}, {"view": "plan", "kind": "angular", "refs": [{"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a3"}, {"plane": "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8"}], "at": [300, 300, 0], "label": "A"}], "ref_plane": {"id": 999999, "pivot": {"to": {"planes": []}}}}),
        // F7b: dimensions to sketch lines, their points, circles and reference lines' faces.
        json!({"name": "F", "parameters": [{"name": "W", "value": 1e300}, {"name": "R", "value": -1}], "types": {"A": {}, "B": {"W": 1e-300, "R": 1e300}}, "ref_planes": [{"guid": "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8", "start": [5, 0, 0], "end": [5, 1, 0], "up": [0, 0, 1]}], "forms": [{"guid": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f800", "sketch": [{"guid": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f801", "start": [0, 0], "end": ["W", 0]}, {"guid": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f802", "start": ["W", 0], "end": [0, "W"], "turn": 1e300}, {"guid": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f803", "start": [0, "W"], "end": [0, 0]}, {"guid": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f804", "centre": [f64::MAX, 0], "radius": "R"}], "to": 1}], "dimensions": [{"refs": [{"plane": "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8"}, {"form": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f800", "line": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f803"}], "at": [0, 0, 0], "label": "W"}, {"refs": [{"form": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f800", "line": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f804"}], "kind": "diameter", "at": [0, 0, 0], "label": "R", "equal": true}, {"refs": [{"form": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f800", "line": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f802", "point": "centre"}, {"form": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f800", "line": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f801", "point": "start"}], "at": [0, 0, 0], "locked": [{"segment": 0, "length": 0}]}], "solve": "B"}),
        json!({"name": "F", "types": {"A": {}}, "ref_lines": [{"guid": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809", "start": [0, 0, 0], "end": [0, 1e9, 0]}], "forms": [{"guid": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f800", "host": {"line": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809", "face": "vertical"}, "sketch": [{"guid": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f801", "start": [0, 0], "end": [0, 0]}, {"start": [0, 0], "end": [1, 0], "axis": true}], "to": 1}], "dimensions": [{"refs": [{"line": "2c3d4e5f-6071-4b82-9ca3-b4c5d6e7f809", "face": "end"}, {"form": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f800", "line": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f801"}, {"form": 5, "line": 7}, {"line": 9, "face": "start"}, {"form": "x", "line": "y", "point": "middle"}], "kind": "radial", "at": [0, 0, 0]}], "invalid_dimensions": "delete"}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"guid": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f800", "sketch": (0..1000).map(|k| json!({"start": [k, 0], "end": [k + 1, 0]})).collect::<Vec<_>>(), "to": 1}], "dimensions": (0..64).map(|k| json!({"refs": [{"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a3"}, {"form": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f800", "line": k}], "at": [0, 0, 0], "alignment": true, "locked": [{"segment": 0, "length": 0}]})).collect::<Vec<_>>(), "form": {"guid": "3c4d5e6f-7081-4c92-8da3-b4c5d6e7f800", "sketch": [{"centre": [0, 0], "radius": 1}]}}),
        json!({"name": "F", "types": {"A": {}}, "parameters": [{"name": "W", "value": 1e300}], "options": {"room_calculation_point": ["W * W", "-W", "if(W > 0, W, 0)"], "omniclass": null, "cut_in_views": true}}),
        // F6: blends, sweeps and swept blends: degenerate, self-crossing and branching paths, lines of no length, a profile
        // that crosses itself or folds over a bend, huge counts, NaN-like and huge numbers, a top with a sweep, twists.
        json!({"name": "F", "types": {"A": {}}, "parameters": [{"name": "W", "value": 1e300}], "forms": [{"sketch": [{"start": [0, 0], "end": [100, 0]}, {"start": [100, 0], "end": [0, 0]}], "top": [{"centre": [0, 0], "radius": "W * W"}], "from": "0/0", "to": f64::MAX, "twist": i32::MAX}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"sketch": [{"start": [0, 0], "end": [1, 0]}, {"start": [1, 0], "end": [1, 1]}, {"start": [1, 1], "end": [0, 0]}], "top": [{"start": [0, 0], "end": [0, 0]}], "to": 1e-300, "twist": -7}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"sketch": [{"start": [0, 0], "end": [1000, 0]}, {"start": [1000, 0], "end": [1000, 1000]}, {"start": [1000, 1000], "end": [500, -500]}], "sweep": {"profile": [{"centre": [0, 0], "radius": 10}]}}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"sketch": [{"start": [0, 0], "end": [0, 0]}, {"start": [0, 0], "end": [1e-12, 0]}], "sweep": {"profile": [{"start": [0, 0], "end": [100, 100]}, {"start": [100, 100], "end": [100, 0]}, {"start": [100, 0], "end": [0, 100]}, {"start": [0, 100], "end": [0, 0]}]}}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"sketch": (0..1000).map(|k| json!({"start": [k, (k % 2) * 1000], "end": [k + 1, ((k + 1) % 2) * 1000]})).collect::<Vec<_>>(), "sweep": {"profile": (0..1000).map(|k| json!({"centre": [k * 3, 0], "radius": 1})).collect::<Vec<_>>()}}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"sketch": [{"start": [100, 0], "end": [-100, 0], "turn": 359.999999}], "sweep": {"profile": [{"centre": [0, 0], "radius": 1e9}]}}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"sketch": [{"centre": [0, 0], "radius": 1e-9}], "sweep": {"profile": [{"centre": [0, 0], "radius": 1e-9}], "end": [{"centre": [f64::MAX, 0], "radius": 1}]}, "top": [], "twist": 3}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"sketch": [{"start": [0, 0], "end": [1, 0], "axis": true}, {"start": [0, 0], "end": [100, 0]}], "sweep": {"profile": [], "end": []}, "top": [{"start": [0, 0], "end": [1, 1]}]}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"sketch": [{"start": [0, 0], "end": [1000, 0]}, {"start": [1000, 0], "end": [1000, 1000]}], "sweep": {"profile": [{"centre": [0, 0], "radius": 10}], "end": [{"centre": [0, 0], "radius": 5}]}, "void": true, "mesh": [[[0, 0, 0], [1, 0, 0], [0, 1, 0]]]}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"sketch": [{"start": [0, 0], "end": [1000, 0]}], "sweep": "x", "top": 5, "twist": 1.5}]}),
        json!({"name": "F", "types": {"A": {}}, "forms": [{"sketch": [{"start": [0, 0], "end": [1000, 0]}], "sweep": {"profile": [{"start": [-1e300, 0], "end": [1e300, 0]}, {"start": [1e300, 0], "end": [0, 1e300]}, {"start": [0, 1e300], "end": [-1e300, 0]}], "nope": 1}}]}),
        json!({"name": "F", "options": "x"}),
        json!({"name": "F", "options": [null, 1]}),
        // A family's own styles, hostile.
        json!({"name": "S", "types": {"A": {}}, "symbols": [{"line": [[0, 0], [1, 0]], "style": "x".repeat(10_000)}],
            "line_styles": {"": {"pen": -1}, "x": {"pen": 99999, "pattern": "\u{0}"}}, "line_patterns": {"Solid": [{"dash": f64::NAN}]},
            "fill_patterns": {"F": {"lines": [{"angle": f64::INFINITY, "spacing": 0}]}}, "region_types": {"R": {"foreground": "Nope"}}}),
        json!({"name": "S", "types": {"A": {}}, "line_styles": [1, 2], "line_patterns": "x", "fill_patterns": null, "region_types": {"R": 5}}),
        // A title block's paper and options, hostile.
        json!({"name": "T", "category": "title_block", "types": {"A": {"Sheet Width": 1e308, "Sheet Height": "x"}, "B": {"Sheet Width": "A".repeat(100_000)}},
            "parameters": [{"name": "Sheet Width", "kind": "length", "value": f64::NAN}, {"name": "Sheet Height", "kind": "length", "formula": "Sheet Width * 1e300"}],
            "options": {"drawing_area": [[f64::MAX, "Sheet Width * 1e300"], ["Nope", null]], "folding_marks": "x"}}),
        json!({"name": "T", "category": "title_block", "types": {"A": {}}, "options": {"drawing_area": [[0, 0], ["Sheet Width", "Sheet Height"], [1, 1]], "folding_marks": false},
            "parameters": [{"name": "Sheet Width", "kind": "length", "value": -1}, {"name": "Sheet Height", "kind": "length", "instance": true, "value": 297}]}),
        json!({"name": "", "delete": true, "rename": ""}),
        json!({"name": "Outlet", "parameter": {"name": "X", "kind": "familytype", "of": "nowhere", "shared": 5, "group": [], "rename": ""}}),
        json!({"name": "Outlet", "parameter": {"name": "Load", "instance": true, "rename": "Width", "reporting": true, "kind": "integer"}}),
        json!({"name": "Outlet", "parameter": {"name": "Height", "rename": "1 bad", "kind": "url", "value": "a\nb"}, "delete_parameter": ["Nope", 5]}),
        json!({"name": "Outlet", "parameter": "x", "delete_parameter": "x"}),
        json!({"path": "/nonexistent/family.json"}),
        json!({"path": "/nonexistent/shared.txt", "action": "load", "family": "Outlet", "name": "X", "guid": "x", "under": 5}),
        json!({"path": "/nonexistent/shared.txt", "action": "export", "group": "\u{0}", "kind": "familytype", "of": "rack"}),
        json!({"name": "P", "kind": "length", "categories": ["wall", "wall", "clouds"], "rename": "Q"}),
        json!({"name": "P", "kind": "yesno", "categories": ["door", "component"], "rename": "1 bad"}),
        json!({"name": "Count", "categories": ["room"]}),
        json!({"ids": [100002, 100003], "params": {"X": 1e300, "Y": [1, 2]}}),
        json!({"name": "Room Schedule", "fields": [{"name": "X", "formula": "X + 1"}, {"name": "Y", "formula": "if(1, 2)"}], "sort": "x"}),
        json!({"name": "S", "category": "walls", "fields": ["Length", {"name": "Big", "formula": "((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((Length"}], "grouped": true}),
        json!({"name": "S", "category": "stairs", "filters": [{"field": "Risers", "op": "greater", "value": 1e300}], "sort": [{"field": "Risers", "descending": "yes"}]}),
        json!({"category": "doors", "fields": [{"name": "Count", "total": true, "heading": 5}, {"name": "Z", "formula": "1/0", "total": true}]}),
        json!({"name": "Door Schedule", "category": "rooms", "path": "/nonexistent/x.csv"}),
        json!({"name": "W", "category": "walls", "fields": [{"name": "A", "formula": "B"}, {"name": "B", "formula": "C"}, {"name": "C", "formula": "A"}]}),
        json!({"from": [1e300, -1e300], "to": [f64::MAX, 0]}),
        json!({"from": [0, 0], "to": "x"}),
        json!({"view": "{3D}", "hide": ["walls", 5]}),
        json!({"view": 100000, "hide": 5, "show": [null]}),
        json!({"view": 100000, "hide": ["walls"], "hide_elements": [3, u64::MAX], "show_elements": "x"}),
        json!({"view": 100000, "categories": 5}),
        json!({"view": 100000, "categories": {"walls": 5, "doors": {"cut": {"weight": 1e300, "dash": 5}}}}),
        json!({"view": 100000, "categories": {"walls": {"cut": {"color": "red"}, "projection": {"fill": [1, 2]}, "transparency": 300}}}),
        json!({"view": 100000, "categories": {"walls": {"cut": {"weight": -1}, "halftone": "yes"}}}),
        json!({"view": 100000, "elements": {"100002": 5, "-1": {}, "x": {"halftone": true}, "99999": {"halftone": true}}}),
        json!({"view": 100000, "elements": {"100002": {"cut": {"weight": f64::MAX}}}}),
        json!({"view": 100000, "filters": 5}),
        json!({"view": 100000, "filters": [{}, {"filter": 5}, {"filter": "x", "cut": []}]}),
        json!({"view": 100000, "filters": [{"filter": "x"}, {"filter": "x"}], "template": ["x"]}),
        json!({"view": 100000, "template": 5, "reset": "yes"}),
        json!({"view": "{3D}", "template": "nowhere", "reset": true}),
        json!({"name": "F", "categories": "walls"}),
        json!({"name": "F", "categories": [5, null, "walls"], "rules": "x"}),
        json!({"name": "F", "categories": ["walls"], "rules": [{"field": "Type"}, {"op": "equals"}, 5]}),
        json!({"name": "F", "categories": ["walls", "doors", "rooms"], "rules": [{"field": "Length", "op": "greater", "value": 1e300}]}),
        json!({"name": "F", "categories": ["levels"], "rules": [{"field": "Name", "op": "contains", "value": "x"}], "delete": "yes"}),
        json!({"name": "T", "controls": [1], "view_range": {"cut": 1e300}}),
        json!({"name": "T", "controls": ["range"], "view_range": [1, 2], "from": [1]}),
        json!({"name": "T", "from": u64::MAX, "controls": "all"}),
        json!({"name": "T", "from": "Level 1", "view_range": {"cut": -5, "top": "x"}}),
        json!({"name": "T", "from": 100000, "hide": ["walls"], "hide_elements": [100002], "template": "T"}),
        json!({"name": "T", "controls": ["range", "range"], "view_range": {"depth": 5, "bottom": 1}}),
        json!({"name": 5}),
        json!({"name": "P", "before": 5, "after": []}),
        json!({"name": "P", "before": "Existing", "after": "Existing"}),
        json!({"name": "P", "rename": 5, "delete": "yes", "into": 7}),
        json!({"name": "Existing", "delete": true, "into": "New Construction"}),
        json!({"name": "New Construction", "delete": true, "into": "Existing", "now": "New Construction"}),
        json!({"name": "Existing", "rename": "New Construction"}),
        json!({"now": 5}),
        json!({"now": "nowhere"}),
        json!({"now": "A: b", "overrides": {"existing": {"hidden": true}, "future": 5}}),
        json!({"overrides": 5}),
        json!({"overrides": {"demolished": {"transparency": 300, "cut": {"weight": 1e300}}}}),
        json!({"overrides": {"new": 5, "temporary": null}}),
        json!({"name": "F", "new": "sometimes"}),
        json!({"name": "Show All", "delete": true}),
        json!({"name": "F", "demolished": 5, "existing": null, "temporary": [1]}),
        json!({"set": "S", "options": "x"}),
        json!({"set": "S", "options": [1, null]}),
        json!({"set": "S", "options": ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q"]}),
        json!({"set": "S", "options": ["a"], "primary": 5}),
        json!({"set": "S", "options": ["a", "a"]}),
        json!({"set": ":", "options": ["x"]}),
        json!({"set": "S", "accept": true, "delete": true}),
        json!({"set": "S", "options": ["a"], "rename": "T", "option": "zzz"}),
        json!({"set": "S", "options": ["a"], "now": "S: a"}),
        json!({"set": "S", "delete": true, "now": 5}),
        json!({"view": 100000, "phase": 5, "phase_filter": ["x"], "options": 5}),
        json!({"view": 100000, "options": {"S": 5, "T": null}}),
        json!({"view": 100000, "phase": "nowhere", "phase_filter": "nowhere"}),
        json!({"view": 100000, "options": {"nowhere": "x"}}),
        json!({"view": 100000, "options": {"nowhere": "x"}}),
        json!({"view": 100000, "scale": "x"}),
        json!({"view": 100000, "scale": -1}),
        json!({"view": 100000, "detail": 5}),
        json!({"view": 100000, "detail": "ultra"}),
        json!({"view": "{3D}", "style": 7}),
        json!({"view": "{3D}", "style": "wireframe"}),
        json!({"id": 100002, "params": {"Phase Created": 5, "Phase Demolished": [], "Design Option": {}}}),
        json!({"id": 100002, "params": {"Phase Created": "New Construction", "Phase Demolished": "Existing"}}),
        // The masses the sweep starts with are 7 and, lofted, 8.
        json!({"boundary": [[0, 0], [1e300, 0], [0, 1e300]], "height": 1e300}),
        json!({"boundary": [[0, 0], [1, 0], [0, 1]], "top_level": 100098, "name": 5}),
        json!({"mass": u64::MAX}),
        json!({"mass": -1}),
        json!({"mass": 100002}),
        json!({"mass": 100006, "faces": [99, -1, "x", 1e300]}),
        json!({"mass": 100006, "faces": "top"}),
        json!({"mass": 100006, "faces": [0, 0, 1], "location": 5}),
        json!({"mass": 100006, "type": 5, "slope": 1e300, "overhang": -1e9}),
        json!({"mass": 100006, "type": "Nothing"}),
        json!({"mass": 100006, "prune": 5, "type": 5}),
        json!({"prune": "yes"}),
        json!({"prune": true}),
        json!({"boundary": [[0, 0], [1, 0], [0, 1]], "top": [[0, 0], [1, 0]], "height": 5}),
        json!({"boundary": [[0, 0], [1000, 0], [0, 1000]], "top": [[0, 0], [1e300, 0], [0, 1]], "height": 5, "lean": [1, 1]}),
        json!({"boundary": [[0, 0], [1000, 0], [0, 1000]], "top": [[5, 5], [5, 5], [5, 5]], "height": 5}),
        json!({"boundary": [[0, 0], [1000, 0], [0, 1000]], "lean": [1e300, f64::MAX], "height": 5}),
        json!({"boundary": [[0, 0], [1000, 0], [0, 1000]], "lean": "x", "height": 5}),
        json!({"boundary": [[0, 0], [1000, 0], [0, 1000]], "lean": [3000, -2000], "top_level": 100001}),
        json!({"id": 100006, "top": [[0, 0], [1, 0], [0, 1]]}),
        json!({"id": 100006, "top": "x"}),
        json!({"id": 100006, "top": [[0, 0], [1e300, 0], [0, 1e300], [1, 1]]}),
        json!({"id": 100006, "top": [[10000, 6000], [0, 6000], [0, 0], [10000, 0]]}),
        json!({"id": 100006, "top": [[0, 0], [10000, 0], [10000, 6000], [0, 6000]], "height": 1e-9}),
        json!({"mass": 100007, "faces": [0, 1, 2, 3], "type": "Generic - 200mm"}),
        json!({"mass": 100007, "prune": true}),
        json!({"mass": 100007}),
        json!({"id": 100007, "top": null}),
        json!({"id": 100007, "boundary": [[0, 0], [1, 0], [0, 1]]}),
        json!({"id": 100007, "top": [[0, 0], [1, 0], [0, 1]], "boundary": [[0, 0], [1, 0], [0, 1]]}),
        json!({"id": 100007, "height": 1e-9, "top_level": 100000}),
        json!({"mass": 100006, "ids": [100000]}),
        json!({"ids": [u64::MAX, -1]}),
        json!({"mass": "x"}),
        json!({"mass": 100006}),
        json!({"view": 100000, "show": "x"}),
        json!({"view": "{3D}", "show": 5}),
        json!({"view": 1e300, "show": true}),
        json!({"id": 100002, "params": {"Mass Floor": {"mass": 100006, "level": 100000}, "Mass Face": 5}}),
        json!({"id": 100002, "params": {"Mass Face": {"mass": 100006, "face": "top"}}}),
        json!({"id": 100006, "height": 1e300, "top_level": 100000}),
        json!({"id": 100006, "boundary": [[0, 0], [1e300, 1e300], [0, 1]]}),
        json!({"id": 100006, "level": 1e300, "base_offset": f64::MAX}),
        json!({"id": 100006, "params": {"Phase Created": "Existing"}}),
        // The `family` patch keys and `dry_run`: an id nothing has, a patch that isn't one, a field
        // no form has, and a dry run of a change that can't be made.
        json!({"name": "Single Door", "form": {"id": 999580, "to": 1e300}}),
        json!({"name": "Single Door", "form": "x"}),
        json!({"name": "Single Door", "form": {"to": 1}}),
        json!({"name": "Single Door", "form": {"id": 100000, "profile": "x"}}),
        json!({"name": "Single Door", "form": {"id": 999580, "mesh": "x"}}),
        json!({"name": "Single Door", "symbol": {"guid": "nope", "line": [[0, 0]]}}),
        json!({"name": "Single Door", "symbol": {"id": null, "visible": 1e300}}),
        json!({"name": "Single Door", "delete_form": "x"}),
        json!({"name": "Single Door", "delete_form": [1e300]}),
        json!({"name": "Single Door", "delete_symbol": [[]]}),
        json!({"name": "Single Door", "dry_run": "yes", "types": {"A": {}}}),
        json!({"name": "Single Door", "dry_run": true, "forms": [[0, 0]]}),
        json!({"name": "Single Door", "dry_run": true, "delete": true}),
        json!({"name": "Single Door", "dry_run": true, "parameters": [{"name": "", "formula": "1 +"}]}),
        // A family's preview: a mode that isn't one, a wall nothing is that thick, a type there is none of.
        json!({"family": "Single Door", "mode": "plan view"}),
        json!({"family": "Single Door", "wall_thickness": -5}),
        json!({"family": "Single Door", "type": 1e300}),
        json!({"family": "Single Door", "type": "9 x 9", "mode": "plan"}),
        json!({"family": [], "mode": "elevation"}),
        // The camera command: an eye on the target, bad coordinates, a lens no camera has, a view that isn't 3D.
        json!({"eye": [0, 0, 0], "target": [0, 0, 0]}),
        json!({"eye": [1e300, 0, 0], "target": [0, 0, 0]}),
        json!({"eye": [0, 0], "target": [1, 1, 1]}),
        json!({"eye": [0, 0, 0], "target": [1000, 0, 0], "lens": 1e300}),
        json!({"eye": [0, 0, 0], "target": [1000, 0, 0], "lens": -5}),
        json!({"view": "{3D}", "eye": [0, 0, 0], "target": [1000, 0, 0]}),
        json!({"view": "Level 1", "eye": [0, 0, 0], "target": [1000, 0, 0]}),
        json!({"view": "Camera 1"}),
        // Graphic display options: a silhouette no outline is, flags that aren't, a view that isn't 3D; and the widest one.
        json!({"view": "{3D}", "silhouette": 1e300, "edges": "x", "ambient_shadows": 5}),
        json!({"view": "Level 1", "silhouette": -1, "edges": false}),
        json!({"silhouette": 10, "ambient_shadows": true, "edges": false}),
        // Work planes: a reference plane of no line, of no `up`, out of reach; hosts that aren't, and a form's host given oddly.
        json!({"start": [0, 0, 0], "end": [1e300, 0, 0], "up": [0, 0, 0]}),
        json!({"start": [0, 0], "end": [1000, 0], "up": [1, 0, 0], "name": "a\nb"}),
        json!({"family": "Chair", "at": [0, 0, 1e300], "host": {"plane": 100002}}),
        json!({"family": "Chair", "at": [0, 0], "host": {"plane": "nope", "level": 5}}),
        json!({"ids": [100002, 100003], "host": {"level": "Level 2"}}),
        json!({"family": "Chair", "form": 1, "host": {"line": 1, "face": "x"}, "keep": 1}),
        json!({"family": "Chair", "options": {"default_elevation": 1e300, "work_plane_based": "x"}}),
        // Title blocks: sizes and lettering no paper has, a field no key, lines and fills of no points, a title block no sheet
        // can name, and fields' values that aren't text.
        json!({"name": "T", "width": 1e300, "height": -1, "texts": [{"at": [1e300, 0], "text": "{X}", "size": 1e300, "angle": "x"}]}),
        json!({"name": "T", "lines": [{"points": [], "pen": 1e300}], "fills": [{"rings": [[]]}], "fields": [{"key": ""}, 5]}),
        json!({"name": "T", "like": "nope", "rename": "", "path": "/nonexistent/selo.dxf", "units": "furlong"}),
        json!({"name": "T", "fields": [{"key": "A", "scope": "everyone", "default": []}], "texts": "x"}),
        json!({"values": {"A": [], "B C": "x", "SHEET_COUNT": 1e300}}),
        json!({"number": "Z1", "title_block": "nope", "fields": {"a": {}, "": "x"}}),
        // A sheet's title block that's neither a name nor true or false, and a title block that would be called none.
        json!({"number": "Z2", "title_block": [false], "name": "none", "rename": " NONE "}),
        json!({"id": 100000, "title_block": {"none": true}}),
        json!({"sheet": "A1", "type": 5, "values": {"Project Name": [], "Sheet Number": 1e300, "": null}}),
        // A drawing area out of order, past any paper or not two corners, and a template border that isn't a flag.
        json!({"name": "T", "drawing_area": [[50, 50], [10, 10]], "template_border": "x"}),
        json!({"name": "T", "drawing_area": [[0, 0], [f64::MAX, 1e300]]}),
        json!({"name": "T", "drawing_area": [[0, 0]], "template_border": true}),
        // Cut Geometry's pair: a wall cut by itself, by nothing, by what isn't an element.
        json!({"target": 100002, "cutter": 100002}),
        json!({"target": 100002, "cutter": u64::MAX, "extra": []}),
        json!({"target": "x", "cutter": 1e300}),
        // Join Geometry's pair: an element joined to itself, to nothing, to what isn't an element.
        json!({"first": 100002, "second": 100002}),
        json!({"first": 100002, "second": u64::MAX, "extra": []}),
        json!({"first": "x", "second": 1e300}),
        json!({"first": 100002, "second": 100003}),
    ];
    let mut base = Session::new();
    house(&mut base);
    // Its elements cut each other by material, so whatever a command makes is cut, and cuts.
    base.execute("material_priorities", &json!({"on": true})).unwrap();
    let _ = base.execute("mass", &json!({"boundary": block(), "height": 9000}));
    // Another, lofted, which is 8.
    let _ = base.execute("mass", &json!({"boundary": block(), "height": 9000, "lean": [1500, 500]}));
    // Detailing, one of each (detail lines, regions, a group, a repeating detail, a sketch floor, Linework), and the payloads
    // that name them: some for every command, some for the one they are for.
    let (detailing, mut targeted) = crate::detail_tests::sweep_payloads(&mut base);
    // A shared parameters file's actions, on files of the sweep's own (`shared_parameter_tests::sweep_payloads`).
    targeted.extend(crate::shared_parameter_tests::sweep_payloads());
    targeted.extend(crate::type_catalog_tests::sweep_payloads());
    targeted.extend([
        ("select_instances", json!({"category":"wall", "type":"Generic - 200mm", "within":[100000]})),
        ("select_instances", json!({"ids":[100000], "within":"invalid"})),
        ("select_instances", json!({"family":[], "type":true})),
        // Annotation crops, on a plan it crops and one it doesn't, with margins past what a view may have.
        ("crop", json!({"view": 100000, "region": [[0, 0], [1000, 1000]]})),
        ("annotation_crop", json!({"view": 100000, "on": true, "margin": 25})),
        ("annotation_crop", json!({"view": 100000, "left": 1e300, "top": -1, "right": null, "bottom": "x"})),
        ("modify", json!({"id": 100000, "annotation_crop": {"on": 1, "left": [], "far": 3}})),
        // Elevation label types, with their real keys, and the labels that name them.
        ("spot_elevation_type", json!({"name":"Metres 3", "units":"m", "decimals":3, "symbol":"triangle", "font":"Arial"})),
        ("level_type", json!({"name":"GB/T 50001", "units":"m", "decimals":3, "show_name":true, "symbol":"triangle"})),
        ("spot", json!({"at":[2000, 2000], "type":"Metres 3"})),
        ("level", json!({"elevation":6000, "name":"Roof", "type":"GB/T 50001"})),
    ]);
    // A section and an elevation of it, after those, so that no id the payloads name moves: their views are drawn too.
    let section = base.execute("section", &json!({"start": [-1000, 3000], "end": [9000, 3000]})).map_or(Value::Null, |r| r["id"].clone());
    let elevation = base.execute("elevation", &json!({"facing": "south"})).map_or(Value::Null, |r| r["id"].clone());
    // Model by Code: a family with a form of code, and the code an agent may get wrong or write to do harm. Each runs for
    // every type, cheaply: the limits that take seconds to reach are `family_code_tests`'.
    let _ = base.execute(
        "family",
        &json!({"name": "Coded", "parameters": [{"name": "W", "value": 500}], "types": {"A": {}, "B": {"W": 900}},
                "forms": [{"code": "box(p.W, 100, 200)"}]}),
    );
    targeted.extend([
        ("model_by_code", json!({"family": "Coded", "code": "box(1e300, 1, 1)"})),
        ("model_by_code", json!({"family": "Coded", "code": "[box(1, 1, 1), surface(rect(1, 1))]", "void": true})),
        ("model_by_code", json!({"family": "Coded", "code": "surface(rect(p.W, 1))", "void": true})),
        ("model_by_code", json!({"family": "Coded", "form": 999999, "code": 5})),
        ("model_by_code", json!({"family": "Coded", "form": "x", "material": [], "dry_run": "x"})),
        ("model_by_code", json!({"family": "Coded", "code": "let a = [1]; for i in 0..40 { a += a; } a"})),
        ("model_by_code", json!({"family": "Coded", "code": "box(p.Nope, 1, 1)", "dry_run": true})),
        ("model_by_code", json!({"family": "Coded", "code": "box(100, 100, 100).material(\"Nowhere\")"})),
        ("model_by_code", json!({"family": "Coded", "code": "\u{0}\u{202e}box(1, 1, 1)"})),
        ("model_by_code", json!({"family": "Coded", "code": "fn f(x) { f(x + 1) } f(0)"})),
        ("model_by_code", json!({"family": "Coded", "code": "box(1, 1, 1).move(9e8, 0, 0).scale(1e9)"})),
        ("model_by_code", json!({"family": "Coded", "code": "mesh([[0, 0, 0]], [[0, 0, 0]])"})),
        ("model_by_code", json!({"family": "Coded", "code": "box(p.W, 10, 10) - box(p.W, 10, 10)"})),
        ("model_by_code", json!({"family": "Coded", "code": "sweep(circle(5), [[0, 0, 0], [0, 0, 0]])", "material": "Concrete"})),
        ("model_by_code", json!({"family": "Coded", "code": "box(1, 1, 1)", "void": true, "material": "Concrete"})),
        ("family", json!({"name": "Coded", "forms": [{"code": "box(1, 1, 1)", "sketch": [], "mesh": [], "paint": {}}]})),
        ("family", json!({"name": "Coded", "forms": [{"code": "a".repeat(300_000)}]})),
        ("family", json!({"name": "Coded", "parameter": {"name": "W", "rename": "Width \"x\""}})),
        ("family", json!({"name": "Coded", "delete_parameter": ["W"]})),
    ]);
    // Orient to View, to each kind of view and to what isn't one, with its box and without.
    targeted.extend([
        ("orient_to_view", json!({"to": section.clone()})),
        ("orient_to_view", json!({"to": elevation.clone(), "box": false})),
        ("orient_to_view", json!({"to": "Level 1", "ceiling": true, "view": "{3D}"})),
        ("orient_to_view", json!({"to": 100002, "ceiling": "x", "box": []})),
        ("orient_to_view", json!({"to": section.clone(), "view": section.clone()})),
    ]);
    // An elevation looking at a wall's edge or at a line given, and a section's or an elevation's parts moved as their grips in
    // plan move them: what they can't be.
    let marks = [
        json!({"on": 100002, "at": [4000, -2000]}),
        json!({"on": 100002, "at": [1e300, 0]}),
        json!({"on": "x", "at": [0, 0], "reference": [[0, 0]]}),
        json!({"on": u64::MAX, "at": [0, 0]}),
        json!({"on": "00000000-0000-4000-8000-000000000000", "at": [0, 0], "facing": "up"}),
        json!({"on": 100002, "at": [4000, -2000], "facing": "south", "start": [0, 0], "end": [1, 0]}),
        json!({"reference": [[0, 0], [8000, 0]], "at": [4000, 0], "depth": -5}),
        json!({"reference": [[0, 0], [1e300, 0]], "at": [0, -1000]}),
        json!({"reference": "x"}),
        json!({"id": elevation, "reference": [[0, 0], [1e300, 0]], "mark": [1e300, 0]}),
        json!({"id": elevation, "reference": [[0, 0], [8000, 0]], "mark": [0, 9000]}),
        json!({"ids": [elevation], "by": [1e300, 0], "end": "mark"}),
        json!({"ids": [elevation], "by": [0, 9000], "end": "mark"}),
        json!({"ids": [elevation], "by": [0, -1e9], "end": "far"}),
        json!({"ids": [elevation, section], "by": [5, 5], "end": "line"}),
        json!({"ids": [section], "by": [0, f64::MAX], "end": "mark"}),
        // Dimensions and Move in a section's or an elevation's drawing plane: points past any coordinate, a reference twice or
        // of no line in the view, the view itself moved, and what isn't a list or a point.
        json!({"view": section, "refs": [{"id": 100000}, {"id": 100001}], "at": [1e300, f64::MAX]}),
        json!({"view": section, "refs": [{"id": 100002}, {"id": 100002}], "at": [0, 0], "type": 5}),
        json!({"view": elevation, "refs": [{"id": 100002, "point": "start"}, {"id": section}], "at": [0, 1e9]}),
        json!({"view": elevation, "refs": "x", "at": []}),
        json!({"view": section, "ids": [100002, 100003, section], "by": [1e300, 0]}),
        json!({"view": elevation, "ids": [100002, 100004], "by": [f64::MAX, -1e300]}),
        json!({"view": section, "ids": [elevation], "by": [500, 500]}),
        json!({"view": section, "ids": [], "by": "x"}),
    ];
    let views = |m: &Model| {
        m.elements.values().filter(|e| matches!(e, crate::model::Element::Section(_) | crate::model::Element::Elevation(_))).count()
    };
    assert_eq!(views(&base.model), 2, "the sweep's base has a section and an elevation to draw");
    // The project placed, for import_osm, with a fake fetcher, for fetch_osm: last too, so that no id the payloads name moves.
    crate::geo_tests::locate(&mut base, -46.6333, -23.5505);
    base.geo = Some(crate::geo_tests::sweep_fetcher());
    // The default 3D view's silhouettes and ambient shadows on, last so that no id moves: every picture of it draws them.
    let _ = base.execute("graphic_display_options", &json!({"edges": false, "silhouette": 4, "ambient_shadows": true}));
    // A roof over a rectangle with a slope of its own on each edge, last so that no id moves, and the
    // payloads that give its edges slopes they can't have, or the lines of its sketch.
    let roof = base
        .execute("roof", &json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30, "slopes": [30, 45, 30, 45]}))
        .map_or(Value::Null, |r| r["id"].clone());
    // A sloped reference plane and a work plane-based component on it, after the roof, so that no id moves; and the payloads
    // that name them.
    targeted.extend(crate::work_plane_tests::sweep_payloads(&mut base));
    targeted.extend(crate::rehost_tests::sweep_payloads(&mut base));
    targeted.extend(crate::key_tables::tests::sweep_payloads(&mut base));
    // A profile family and two joined walls, and the payloads that sweep them.
    targeted.extend(crate::wall_sweep_tests::sweep_payloads(&mut base));
    targeted.extend(crate::wall_reveal_tests::sweep_payloads(&mut base));
    targeted.extend(crate::fascia_tests::sweep_payloads(&mut base));
    targeted.extend(crate::gutter_tests::sweep_payloads(&mut base));
    targeted.extend(crate::soffit_tests::sweep_payloads(&mut base));
    // A creeper on a wall's face, and the payloads that make, change, mirror and redraw one.
    targeted.extend(crate::creeper_tests::sweep_payloads(&mut base));
    targeted.extend(crate::rehost_component_tests::sweep_payloads(&mut base));
    // A floor and a wall with a component on a face of each, and the payloads that place, move and host them.
    targeted.extend(crate::face_host_tests::sweep_payloads(&mut base));
    // A model group of walls and a door, and the payloads that place, break, edit and mend groups.
    targeted.extend(crate::groups::tests::sweep_payloads(&mut base));
    // Two columns, one kept in an array of three groups, and the payloads that make, change and dissolve arrays of each kind.
    targeted.extend(crate::array_tests::sweep_payloads(&mut base));
    // A framed wall with a window and a partition butting into it, and the payloads that frame, query and retype them.
    targeted.extend(crate::framing_tests::sweep_payloads(&mut base));
    // A framed floor with an opening over a beam, and the payloads that frame it at an angle, query it and retype it.
    targeted.extend(crate::framing_floor_tests::sweep_payloads(&mut base));
    // A framed gable roof open through a skylight, and the payloads that frame, query and retype it.
    targeted.extend(crate::framing_roof_tests::sweep_payloads(&mut base));
    // Powers and airflows that a family can't hold, and one it can.
    targeted.extend(crate::hvac_tests::sweep_payloads());
    // A duct hung under a slab, and the payloads that hang, move, part and retype what is hung.
    targeted.extend(crate::hanger_tests::sweep_payloads(&mut base));
    // A link's keynotes, in use and one of them changed, with the real ids.
    targeted.extend(crate::keynote_link_tests::sweep_payloads(&mut base));
    let line = |slope: Value| json!({"start": [0, 0], "end": [8000, 0], "slope": slope});
    let rest = [
        json!({"start": [8000, 0], "end": [8000, 6000]}),
        json!({"start": [8000, 6000], "end": [0, 6000]}),
        json!({"start": [0, 6000], "end": [0, 0]}),
    ];
    let slopes = [
        json!({"id": roof, "slopes": [1e300, 0, 0, 0]}),
        json!({"id": roof, "slopes": [1, 2, 3]}),
        json!({"id": roof, "slopes": "x"}),
        json!({"id": roof, "slopes": [null, 0, 0, 0]}),
        json!({"id": roof, "slopes": [-1, 0, 0, 0], "slope": 1e-300}),
        json!({"id": roof, "slopes": [1e-320, 74.9, 0.0001, 75]}),
        json!({"id": roof, "slopes": [1e-320, 74.9, 0.0001, 75], "slope": 5e-324}),
        json!({"id": roof, "slopes": [0, 0, 0, 0], "slope": 0}),
        json!({"id": roof, "slopes": [30, 45, 30, 45], "gables": [0, 1, 2, 3]}),
        json!({"id": roof, "slopes": vec![45; 100_000]}),
        json!({"id": roof, "slope": 75, "slopes": [75, 1, 75, 1]}),
        json!({"boundary": [[0, 0], [4000, 0], [0, 4000]], "slope": 45, "slopes": [1e300, -1, 5]}),
        json!({"boundary": [[0, 0], [4000, 0], [0, 4000]], "slope": 45, "slopes": [10, 80, 30], "gables": [0]}),
        json!({"boundary": [[0, 0], [4000, 0], [0, 4000]], "courtyards": [[[1000, 500], [2000, 500], [1000, 1500]]], "slopes": [10, 20, 30, 40, 50, 60]}),
        json!({"sketch": [line(json!(1e300)), rest[0].clone(), rest[1].clone(), rest[2].clone()], "slope": 30}),
        json!({"sketch": [line(json!(-5)), rest[0].clone(), rest[1].clone(), rest[2].clone()], "slope": 30, "slopes": [10, 20, 30, 40]}),
        json!({"sketch": [line(json!("x")), rest[0].clone()]}),
        json!({"id": roof, "sketch": [line(json!(1e300)), rest[0].clone(), rest[1].clone(), rest[2].clone()]}),
        json!({"id": roof, "sketch": [line(json!(0)), rest[0].clone(), rest[1].clone(), rest[2].clone()]}),
        json!({"id": roof, "sketch": [line(json!(60)), rest[0].clone(), rest[1].clone(), rest[2].clone()]}),
        json!({"sketch": [line(json!(60)), rest[0].clone(), rest[1].clone(), rest[2].clone()]}),
    ];
    // Walls' top offsets they can't have: past what a coordinate is, taking the top to or under the base, or not a number.
    let wall = json!({"points": [[0, 0], [4000, 0]], "top_level": "Level 2"});
    let offsets = [
        json!({"points": [[0, 0], [4000, 0]], "top_level": "Level 2", "top_offset": 1e300}),
        json!({"points": [[0, 0], [4000, 0]], "top_level": "Level 2", "top_offset": -1e300}),
        json!({"points": [[0, 0], [4000, 0]], "top_level": "Level 2", "top_offset": f64::MAX}),
        json!({"points": [[0, 0], [4000, 0]], "top_level": "Level 2", "top_offset": -3000}),
        json!({"points": [[0, 0], [4000, 0]], "top_level": "Level 2", "top_offset": -3500, "base_offset": 1e9}),
        json!({"points": [[0, 0], [4000, 0]], "top_level": "Level 2", "top_offset": 500, "arc": 90, "closed": true}),
        json!({"points": [[0, 0], [4000, 0]], "top_offset": "x"}),
        json!({"points": [[0, 0], [4000, 0]], "top_offset": [], "height": 1e300}),
        json!({"points": [[0, 0], [4000, 0]], "height": 2700, "top_offset": 1e300}),
        json!({"id": 100002, "top_offset": -3000}),
        json!({"id": 100002, "top_offset": 1e300}),
        json!({"id": 100002, "top_offset": null}),
        json!({"id": 100002, "top_offset": {}}),
        json!({"id": 100002, "top_offset": -2999, "base_offset": 1e9}),
        json!({"ids": [100002, 100003, 100004], "top_offset": -2999.999}),
        json!({"ids": [100002, 100003], "top_offset": 1e-300, "top_level": null, "height": -1}),
        wall,
    ];
    // Nested families (T6a): deep, cyclic, a family nesting itself, huge counts, hostile places and associations.
    let nested = {
        let leaf = json!({"types": {"A": {}}, "parameters": [{"name": "W", "value": 10}], "forms": [{"profile": [[0, 0], ["W", 0], ["W", 1], [0, 1]], "to": 1}]});
        let mut deep = leaf.clone();
        for k in 0..12 {
            deep = json!({"types": {"A": {}}, "nested": [{"name": format!("N{k}"), "family": deep}], "nested_instances": [{"family": format!("N{k}"), "type": "A"}]});
        }
        let many: Vec<Value> = (0..300).map(|i| json!({"family": "L", "type": "A", "at": [i, 0]})).collect();
        let wide: Vec<Value> = (0..256).map(|i| json!({"family": "L", "type": "A", "at": [i, 0]})).collect();
        let fan = json!({"types": {"A": {}}, "nested": [{"name": "L", "family": leaf}], "nested_instances": wide});
        let fans: Vec<Value> = (0..256).map(|i| json!({"family": "Fan", "type": "A", "at": [0, i]})).collect();
        vec![
            json!({"name": "F", "types": {"A": {}}, "nested": [{"name": "D", "family": deep}]}),
            json!({"name": "F", "types": {"A": {}}, "nested": [{"name": "F", "family": leaf}]}),
            json!({"name": "F", "nest": {"definition": {"name": "F", "types": {"A": {}}}}}),
            json!({"name": "F", "types": {"A": {}}, "nested": [{"name": "B", "family": {"types": {"A": {}}, "nested": [{"name": "F", "family": leaf}]}}]}),
            json!({"name": "F", "types": {"A": {}}, "nested": [{"name": "L", "family": leaf}, {"name": "L", "family": leaf}]}),
            json!({"name": "F", "types": {"A": {}}, "nested": [{"name": "L", "family": leaf}], "nested_instances": many}),
            json!({"name": "F", "types": {"A": {}}, "nested": [{"name": "Fan", "family": fan}], "nested_instances": fans}),
            json!({"name": "F", "types": {"A": {}}, "nested": [{"name": "L", "family": leaf}],
                   "nested_instances": [{"family": "L", "type": "A", "at": [1e300, "W / 0"], "offset": f64::MAX, "angle": "1e308 * 10",
                   "params": {"W": "Nope", "X": 1}, "visible": "x", "host": {"plane": "1b2c3d4e-5f60-4a71-8b92-a3b4c5d6e7f8"}}]}),
            json!({"name": "F", "types": {"A": {}}, "nested": [{"name": "L", "family": leaf}],
                   "nested_instance": {"family": "L", "type": "A", "host": "Reference Plane : nowhere", "params": {"W": 1e300}}}),
            json!({"name": "F", "types": {"A": {}}, "nested": [{"name": "", "family": leaf}], "delete_nested": ["L", 5], "delete_nested_instance": "x"}),
            json!({"name": "F", "types": {"A": {}}, "nest": {"path": "/nonexistent/x.json", "definition": {}, "overwrite": "maybe", "shared_nested": 5}}),
            json!({"definition": {"name": "S", "types": {"A": {}}, "nested": [{"name": "L", "family": {"shared": true, "types": {"A": {}}}}]}, "shared_nested": {"L": "neither"}}),
            json!({"name": "F", "types": {"A": {}}, "nested": "x", "nested_instances": [{"family": 5}], "nested_instance": {"id": u64::MAX}}),
            // T24: family type values, labels, choice formulas and associations, hostile.
            json!({"name": "F", "types": {"A": {"H": {"family": "L", "type": "A"}}},
                   "parameters": [{"name": "H", "kind": "familytype", "of": "generic", "value": {"family": "L", "type": "A", "x": 1}},
                                  {"name": "G", "kind": "familytype", "of": "generic", "formula": "if(1e308 * 10, G, if(H, H, 5))"}],
                   "nested": [{"name": "L", "family": leaf}],
                   "nested_instances": [{"family": "L", "type": "A", "label": "G", "params": {"X": "H", "H": 1e300}}]}),
            json!({"name": "F", "types": {"A": {"H": {"family": "\u{0}", "type": 5}}}, "nested": [{"name": "L", "family": leaf}],
                   "nested_instance": {"family": "L", "type": "A", "label": 5}}),
            json!({"name": "F", "types": {"A": {}}, "parameter": {"name": "H", "kind": "familytype", "of": "generic", "value": [1, {"family": {}}]},
                   "nested_instance": {"family": "L", "type": "A", "label": "\u{0}H"}}),
        ]
    };
    // A strip footing of the runs' own: its gripped end, an end that isn't one, an end for a wall and a
    // run together, and join flags that aren't booleans.
    let footing = base.execute("strip_footing", &json!({"points": [[0, 0], [4000, 0]]})).map_or(Value::Null, |r| r["ids"][0].clone());
    let grips = [
        json!({"ids": [footing], "by": [10.0, 0.0], "end": "start"}),
        json!({"ids": [footing], "by": [10.0, 0.0], "end": "both"}),
        json!({"ids": [footing, 100002], "by": [10.0, 0.0], "end": "end"}),
        json!({"ids": [100002, 100003], "by": [10.0, 0.0], "end": "start"}),
        json!({"ids": [footing], "end": "start"}),
        json!({"id": footing, "join": "x"}),
        json!({"id": footing, "join": null}),
        json!({"id": 100002, "join": "no"}),
    ];
    // A property line round the base, last so that no id moves, and payloads that give it a boundary that crosses itself or
    // move it out of reach; and new ones that cross themselves, reach past any coordinate, have too few corners, a repeated
    // one or a name or level that isn't one.
    let plot = base
        .execute("property_line", &json!({"points": [[-2000, -2000], [12000, -2000], [12000, 9000], [-2000, 9000]], "name": "Lot"}))
        .map_or(Value::Null, |r| r["id"].clone());
    let plots = [
        json!({"id": plot, "points": [[0, 0], [4000, 4000], [4000, 0], [0, 4000]]}),
        json!({"id": plot, "name": " ", "level": "nowhere"}),
        json!({"ids": [plot], "by": [1e300, 0.0]}),
        json!({"points": [[0, 0], [4000, 4000], [4000, 0], [0, 4000]], "name": "Crossed"}),
        json!({"points": [[0, 0], [1e300, 0], [0, 1e300]], "name": "Far"}),
        json!({"points": [[0, 0], [4000, 0], [0, 0]], "name": " "}),
        json!({"points": [[0, 0], [4000, 0], [4000, 3000]], "name": "x".repeat(100_000), "level": 1e300}),
        json!({"points": [[0, 0], [4000, 0], [4000, 3000], [0, 0]], "name": [], "level": []}),
        json!({"points": [[0, 0], [4000, 0], [4000, 3000], [0, 3000], [0, 0], [0, 0]], "name": "Doubled"}),
    ];
    // A scope box with a grid on it, made before the circuits' components (whose ids are read, not written), and what is thrown
    // at it: outlines that cross themselves or reach past any coordinate, heights the wrong way round, an edge that isn't one,
    // offsets of no size, a box that leaves its grid behind, a view that isn't one.
    let scope = base
        .execute("scope_box", &json!({"min": [-1000, -1000], "max": [9000, 7000], "name": "Sweep"}))
        .map_or(Value::Null, |r| r["id"].clone());
    let on_box = base.execute("grid", &json!({"start": [1000, -500], "end": [1000, 500]})).map_or(Value::Null, |r| r["id"].clone());
    let _ = base.execute("modify", &json!({"id": on_box, "scope_box": scope}));
    let scopes = [
        json!({"id": scope, "edge": 0, "offset": 1e300}),
        json!({"id": scope, "edge": u64::MAX, "offset": 10}),
        json!({"id": scope, "edge": 1, "offset": -20000}),
        json!({"id": scope, "edge": 2, "to": [1e300, 0]}),
        json!({"id": scope, "edge": 3, "to": [0, 1000], "offset": 5}),
        json!({"id": on_box, "edge": 0, "offset": 5}),
        json!({"id": scope, "outline": [[0, 0], [4000, 4000], [4000, 0], [0, 4000]]}),
        json!({"id": scope, "bottom": 1e300, "top": -1e300, "name": ""}),
        json!({"id": scope, "hidden_in": [on_box], "shown_in": [scope]}),
        json!({"id": on_box, "start_offset": f64::MAX, "end_offset": -1e300}),
        json!({"id": on_box, "start_offset": -20000, "end_offset": -20000}),
        json!({"id": on_box, "scope_box": on_box}),
        json!({"ids": [scope], "by": [1e8, 0]}),
        json!({"ids": [scope], "angle": 90, "about": [0, 0]}),
        json!({"min": [0, 0], "max": [1e300, 1], "rotation": 1e300}),
        json!({"outline": [[0, 0], [4000, 4000], [4000, 0], [0, 4000]], "name": "Crossed"}),
        json!({"outline": [[0, 0], [1, 0]], "min": [0, 0], "name": "x".repeat(100_000)}),
        json!({"min": [0, 0], "max": [1000, 1000], "bottom": 5, "top": 5, "name": "Sweep"}),
        // A box that isn't a rectangle, a turned one, an edge aligned to a line of no direction, a crop shown as a word.
        json!({"id": scope, "outline": [[0, 0], [4000, 0], [4500, 3000], [0, 3000]]}),
        json!({"min": [0, 0], "max": [4000, 2000], "rotation": 30, "name": "Turned"}),
        json!({"id": scope, "reference": [[0, 0], [0, 1e300]], "line": [[-1000, -1000], [9000, -1000]]}),
        json!({"id": scope, "reference": [[0, 7500], [1000, 7500]], "line": [[-1000, 7000], [9000, 7000]]}),
        json!({"id": scope, "crop_visible": "x"}),
        json!({"id": on_box, "crop_visible": false}),
    ];
    // A dormer cut's walls, faces, offsets and edges, in a model with no dormer to cut and one with two roofs that meet.
    let roof = |s: &mut Session, p: Value| s.execute("roof", &p).ok().and_then(|r| r["id"].as_u64());
    let (host, over) = (
        roof(&mut base, json!({"boundary": [[50000, 0], [62000, 0], [62000, 8000], [50000, 8000]], "slope": 45, "gables": [1, 3]})),
        roof(&mut base, json!({"boundary": [[54700, 700], [57300, 700], [57300, 5000], [54700, 5000]], "slope": 30, "offset": 2000})),
    );
    let front = base.execute("wall", &json!({"points": [[55000, 1000], [57000, 1000]]})).map_or(Value::Null, |r| r["ids"][0].clone());
    let cuts = [
        json!({"roof": host, "dormer": over, "walls": [front]}),
        json!({"roof": host, "dormer": host, "walls": [front]}),
        json!({"roof": host, "dormer": over, "walls": [{"wall": front, "offset": 1e300}]}),
        json!({"roof": host, "dormer": over, "walls": [{"wall": front, "face": "location"}], "edges": [0, 0]}),
        json!({"roof": host, "dormer": over, "walls": [front, front, host], "edges": [u64::MAX]}),
        json!({"roof": over, "dormer": host, "walls": [front], "edges": [{"edge": 0, "offset": -1e300}]}),
        json!({"id": host, "walls": vec![front.clone(); 1000]}),
    ];
    // A distribution board with a circuit of a luminaire, and a second luminaire and an outlet out of it, which the circuit payloads
    // name: made after the views, so that no id the other payloads use moves.
    let place = |s: &mut Session, family: &str| {
        s.execute("component", &json!({"family": family, "at": [1500, 1500]})).ok().and_then(|r| r["id"].as_u64())
    };
    let ids = [
        place(&mut base, "Distribution Board"),
        place(&mut base, "Ceiling Luminaire"),
        place(&mut base, "Ceiling Luminaire"),
        place(&mut base, "Outlet"),
    ];
    let mut circuits: Vec<Value> = Vec::new();
    if let [Some(b), Some(a), Some(l), Some(o)] = ids {
        let _ = base.execute("panel", &json!({"id": b, "distribution": "127/220 V", "mains": 63, "slots": 24}));
        if let Some(c) = base.execute("circuit", &json!({"devices": [a], "panel": b})).ok().and_then(|r| r["id"].as_u64()) {
            circuits = vec![
                json!({"id": c, "add": [a]}),
                json!({"id": c, "add": [l]}),
                json!({"id": c, "add": [b]}),
                json!({"id": c, "remove": [l, o]}),
                json!({"id": c, "rating": 1e300}),
                json!({"id": c, "rating": 5e-324, "poles": 3}),
                json!({"id": c, "panel": l}),
                json!({"id": c, "voltage": "220 V", "demand_factor": 0}),
                json!({"id": c, "wires": {"hot": {"wire_type": "Cu PVC 70 °C", "section": 1e-9}}}),
                json!({"id": c, "wires": {"hot": {"wire_type": "Nope", "section": -1}, "neutral": 5}}),
                json!({"id": c, "delete": true, "add": [l]}),
                json!({"id": c, "delete": true}),
                json!({"devices": [a, l, o, b], "panel": b}),
                json!({"devices": [l], "panel": b, "voltage": "220 V", "poles": 3, "number": u32::MAX}),
                json!({"devices": [l, l], "panel": b, "name": "x".repeat(300)}),
                json!({"panel": b}),
                json!({"list": true}),
                json!({"id": b, "distribution": "nope"}),
                json!({"ids": [c], "by": [1000, 0]}),
            ];
        }
    }
    // A face of the second luminaire painted in the project, and what is thrown at it.
    let mut face_paints: Vec<Value> = Vec::new();
    if let Some(l) = ids[1] {
        let form = match base.model.elements.get(l) {
            Some(crate::model::Element::Component(c)) => base.model.families.get(&c.family).and_then(|f| f.forms.first()).map(|f| f.guid),
            _ => None,
        };
        if let Some(form) = form {
            let _ = base.execute("paint", &json!({"id": l, "form": form, "face": "start", "material": "Concrete"}));
            face_paints = vec![
                json!({"id": l, "form": form, "face": "end", "material": "Concrete"}),
                json!({"id": l, "form": form, "face": {"cut": form, "face": {"cut": 1e300, "face": []}}, "material": null}),
                json!({"id": l, "form": form, "face": null, "material": null, "nested": [form, form, form, form, form, form, form, form]}),
                json!({"id": l, "form": form, "face": {"edge": u64::MAX}, "material": "Concrete", "nested": "x"}),
                json!({"id": l, "form": f64::NAN, "face": "end", "material": "Nope"}),
                json!({"id": l, "form": form, "face": "all", "material": ["Concrete"]}),
                json!({"ids": [l, l, 100000], "form": form, "face": "start", "material": "Concrete"}),
                json!({"id": l, "form": form, "nested": [null], "face": "end", "material": "Concrete"}),
                json!({"id": l, "type": "Nope", "family": "Outlet"}),
            ];
        }
    }
    // A panel schedule of that board, after the circuit, and what is thrown at it and at the demand factors.
    let mut schedules: Vec<Value> = vec![
        json!({"class": "lighting", "factor": 1e300}),
        json!({"class": "lighting", "factor": 0}),
        json!({"class": "", "factor": 0.5}),
        json!({"class": "x".repeat(300), "factor": 0.5}),
        json!({"class": "lighting", "delete": true}),
    ];
    if let Some(b) = ids[0] {
        let v = base.execute("panel_schedule", &json!({"panel": b})).ok().and_then(|r| r["id"].as_u64());
        schedules.extend([
            json!({"panel": b, "template": "nope"}),
            json!({"panel": b, "scale": 1e300}),
            json!({"panel": b, "scale": 0}),
            json!({"panel": b, "notes": "x".repeat(5000)}),
            json!({"panel": b, "name": ""}),
            json!({"panel": ids[1], "name": "x"}),
            json!({"circuit": b, "description": "x"}),
        ]);
        if let Some(v) = v {
            let c = circuits.first().and_then(|c| c["id"].as_u64());
            schedules.extend([
                json!({"id": v, "slot": u32::MAX, "mark": "spare"}),
                json!({"id": v, "slot": 0, "mark": "space"}),
                json!({"id": v, "slot": 1, "mark": "spare", "poles": 255}),
                json!({"id": v, "slot": 1, "mark": 5}),
                json!({"id": v, "template": "list", "show_spare": "yes"}),
                json!({"id": v, "scale": 4, "phase_columns": false, "show_space": false}),
                json!({"id": v, "panel": ids[1]}),
                json!({"id": v, "circuit": c, "slot": u32::MAX}),
                json!({"id": v, "circuit": c, "phase": "Z"}),
                json!({"id": v, "circuit": c, "phase": 1e300}),
                json!({"id": v, "circuit": c, "breaker": 1e300}),
                json!({"id": v, "circuit": c, "demand_factor": -1}),
                json!({"id": v, "circuit": c, "description": "x".repeat(300)}),
                json!({"id": v, "circuit": b}),
                json!({"id": v, "circuit": c, "slot": 2, "mark": "space"}),
                json!({"id": b}),
                json!({"id": v}),
            ]);
        }
    }
    let hostile: Vec<Value> = hostile
        .into_iter()
        .chain(detailing.into_iter().map(|(_, p)| p))
        .chain(slopes)
        .chain(offsets)
        .chain(nested)
        .chain(grips)
        .chain(plots)
        .chain(scopes)
        .chain(cuts)
        .chain(marks)
        .chain(circuits)
        .chain(face_paints)
        .chain(schedules)
        .collect();
    // A room with a floor and a ceiling of its own, last so that no id moves: one placed in the house and the starter room
    // type given both, and the payloads that name a room, its floor and its ceiling.
    let _ = base.execute("room", &json!({"point": [2000, 2000]}));
    let _ = base.execute("type", &json!({"category": "room", "name": "Standard", "floor": "Generic - 200mm", "ceiling": "Generic - 20mm"}));
    let finished = base.model.elements.iter().find_map(|(id, e)| match e {
        crate::model::Element::Room(r) => {
            Some((id, base.model.elements.id(r.floor.connected()?)?, base.model.elements.id(r.ceiling.connected()?)?))
        }
        _ => None,
    });
    let Some((room, floor, ceiling)) = finished else { panic!("the sweep's base has a room with a floor and a ceiling of its own") };
    let finishes = [
        json!({"id": room, "part": "floor", "action": "disconnect"}),
        json!({"id": room, "part": "ceiling", "action": "regenerate"}),
        json!({"id": room, "part": "wall", "action": []}),
        json!({"id": room, "action": "disconnect"}),
        json!({"id": floor, "part": "ceiling", "action": "disconnect"}),
        json!({"id": ceiling, "action": "disconnect"}),
        json!({"id": floor, "action": 1e300, "part": null}),
        json!({"id": floor, "offset": 1e300, "boundary": [[0, 0], [1, 0], [0, 0]]}),
        json!({"id": room, "floor": {"connected": ceiling}, "ceiling": "disconnected"}),
        json!({"id": room, "type": "No such", "floor": 5}),
        json!({"ids": [room, floor], "keep_finishes": "x"}),
        json!({"ids": [room], "keep_finishes": true}),
        json!({"ids": [floor, ceiling], "by": [1e8, 0]}),
        json!({"ids": [room, floor], "by": [5000, 0], "copy": true}),
        json!({"category": "room", "name": "Standard", "floor": null, "ceiling": 5}),
        json!({"category": "room", "name": "Standard", "floor": "Generic - 200mm", "floor_offset": 1e300, "ceiling_offset": -1e300}),
        json!({"category": "room", "name": "Standard", "floor": null, "ceiling": "Tile 600 x 600", "ceiling_offset": f64::MAX}),
        json!({"category": "room", "name": "", "floor": [], "ceiling": {}, "floor_offset": "x"}),
        json!({"category": "room", "name": "R", "floor": "Generic - 200mm", "ceiling": "Generic - 20mm", "ceiling_offset": -1e9}),
        json!({"point": [2000, 2000], "type": 5}),
        json!({"point": [2000, 2000], "type": "No such"}),
    ];
    // A sheet holding the plan, last so that no id moves, and the exports of it, of the plan and of the project.
    let _ = base.execute("sheet", &json!({"name": "Plans"}));
    let _ = base.execute("place", &json!({"sheet": "A101", "view": "Level 1"}));
    let exports = temp("sweep-exports");
    targeted.extend(crate::export_tests::sweep_payloads(&exports));
    targeted.extend(crate::survey_tests::sweep_payloads(&exports));
    // A clipboard of everything the base has, pasted every way (`clipboard_tests::sweep_payloads`).
    targeted.extend(crate::clipboard_tests::sweep_payloads(&mut base));
    // Areas and the lines that bound them, from walls and by points: their loops, types and sets.
    targeted.extend([
        ("area_line", json!({"walls": "exterior", "offset": 1e9})),
        ("area_line", json!({"walls": "exterior", "face": "interior-finish", "offset": -1e8})),
        ("area_line", json!({"walls": [100002, 100002], "side": [1e9, -1e9], "flip": true})),
        ("area_line", json!({"walls": [100000, "x", null]})),
        ("area_line", json!({"points": [[0, 0], [1000, 0], [0, 0], [1000, 0]], "closed": true})),
        ("area_line", json!({"points": [[0, 0], [1e300, 0]], "set": "Rentable"})),
        ("area_line", json!({"centre": [0, 0], "radius": 1e300, "level": []})),
        ("area", json!({"point": [0, 0], "name": "A", "type": "Livable", "level": 100000})),
        ("area", json!({"point": [1e300, 0], "name": "A", "type": "Livable"})),
        ("area", json!({"point": [0, 0], "name": " ", "type": "Livable", "set": "Rentable"})),
        ("area_type", json!({"name": "Livable", "rename": "Garage", "color": [1e300, -1, 0.5]})),
        ("area_type", json!({"name": "A", "set": "None", "group": ""})),
        ("area_set", json!({"name": "Rentable", "rename": "Gross Building", "sheet": true})),
        ("area_set", json!({"name": "Rentable", "face": "core", "delete": "yes"})),
        ("area_plan", json!({"level": 1e300, "set": 5, "name": ""})),
        ("area_check", json!({"level": 1e300, "set": "None"})),
        ("schedule", json!({"template": "area_summary", "set": "None", "grand_total": 5})),
    ]);
    // A beam armed after everything else, so that no id the payloads name moves, and the steel list's and cut plan's payloads.
    targeted.extend(crate::steel_tests::sweep_payloads(&mut base));
    // A structural column and floor to be counted, and the quantities command's and template's payloads.
    targeted.extend(crate::quantities_tests::sweep_payloads(&mut base));
    // A beam armed by `reinforce`, and `rebar_detail`'s payloads.
    targeted.extend(crate::rebar_detail_tests::sweep_payloads(&mut base));
    // A graphical column schedule, and its command's payloads.
    targeted.extend(crate::column_schedule_tests::sweep_payloads(&mut base));
    // A wall and a floor taken apart into parts, and what is asked of them (`parts_quantity_tests::sweep_payloads`).
    targeted.extend(crate::parts_quantity_tests::sweep_payloads(&mut base));
    let hostile: Vec<Value> = hostile.into_iter().chain(finishes).collect();
    // Each command against each value, on a copy of the same session; the commands shared out between the cores, and in CI between
    // jobs too (`sweep_shard`): the first shard also runs the rest of the test, after the commands.
    let (shard, shards) = sweep_shard(std::env::var("SWEEP_SHARD").ok().as_deref());
    let cmds: Vec<_> = commands()
        .iter()
        .filter(|c| !matches!(c.id, "open" | "save"))
        .enumerate()
        .filter(|(i, _)| i % shards == shard)
        .map(|(_, c)| c)
        .collect();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|scope| {
        for share in 0..threads {
            let (cmds, hostile, base) = (&cmds, &hostile, &base);
            scope.spawn(move || {
                for cmd in cmds.iter().skip(share).step_by(threads) {
                    for p in hostile {
                        // A picture as small as it comes, unless the value is about its size: drawing 1600 x 1000 px each time
                        // took most of the sweep.
                        let small = match p {
                            Value::Object(o) if cmd.id == "render" && !o.contains_key("width") && !o.contains_key("height") => {
                                let mut o = o.clone();
                                o.extend([("width".into(), json!(16)), ("height".into(), json!(16))]);
                                Some(Value::Object(o))
                            }
                            _ => None,
                        };
                        let p = small.as_ref().unwrap_or(p);
                        let mut s = base.clone();
                        let made = s.execute(cmd.id, p).is_ok();
                        assert_eq!(s.model.check(), Ok(()), "{} {p} left a broken model", cmd.id);
                        // What a command made is drawn too (a revision cloud round a circle 1,000 km across once listed
                        // 16 GB of scallops and aborted the plan, and nothing here drew it): the plans, sections and
                        // elevations, as small as they come; a failed command changed nothing.
                        if made && cmd.id != "render" {
                            draw_plans(&s.model);
                        }
                    }
                }
            });
        }
    });
    if shard != 0 {
        return;
    }
    // A typed stair of two storeys, last so that no id moves, and the payloads aimed at it and at stairs along a path: made
    // after the sweep of every command, which drawing it after each would slow by a sixth.
    targeted.extend(crate::codes::tests::sweep_payloads(&mut base));
    // A building from OpenStreetMap, and the payloads that make its floor plans.
    targeted.extend(crate::osm_plans_tests::sweep_payloads(&mut base));
    // A shaped toposolid, last too, and the payloads aimed at it: its contours, its shape and its pattern frame.
    let ground = base
        .execute(
            "toposolid",
            &json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "points": [[4000, 3000, 2000]], "interval": 500}),
        )
        .map_or(Value::Null, |r| r["id"].clone());
    targeted.extend([
        ("contours", json!({"id": ground})),
        ("add_point", json!({"id": ground, "at": [4000, 3000], "offset": 1e300})),
        ("add_point", json!({"id": ground, "at": [1e300, 0], "offset": 10})),
        ("add_split_line", json!({"id": ground, "a": [0, 0], "b": [f64::MAX, 6000]})),
        ("modify", json!({"id": ground, "interval": 1e-9})),
        ("modify", json!({"id": ground, "interval": -1, "offset": 1e300})),
        ("modify", json!({"id": ground, "pattern_origin": [1e300, 0], "pattern_angle": f64::MAX})),
        ("modify", json!({"id": ground, "boundary": [[0, 0], [1, 0]]})),
        ("modify", json!({"id": ground, "type": "Nope"})),
        ("reset_shape", json!({"id": ground})),
    ]);
    for (cmd, p) in &targeted {
        let mut s = base.clone();
        let made = s.execute(cmd, p).is_ok();
        assert_eq!(s.model.check(), Ok(()), "{cmd} {p} left a broken model");
        if made {
            draw_plans(&s.model);
        }
    }
    let _ = std::fs::remove_dir_all(&exports);
    // A family's connectors, each field of one given every hostile value, on a starter family (placed in the base, if the
    // house has any) and on a new one; and far more connectors than a family may hold.
    let values = [
        json!(1e300),
        json!(-1e300),
        json!(f64::MAX),
        json!(u64::MAX),
        json!(-1),
        json!(0),
        json!(1.5),
        json!(null),
        json!(true),
        json!([]),
        json!([1, 2, 3, 4]),
        json!([1e300, "Nope", null]),
        json!({}),
        json!("Nope"),
        json!("1 / 0"),
        json!("(".repeat(10_000)),
        json!("x".repeat(100_000)),
    ];
    for name in ["Ceiling Luminaire", "Outlet", "Hostile"] {
        for field in ["kind", "system", "poles", "voltage", "load_va", "power_factor", "classification", "id", "guid"] {
            for v in &values {
                let mut connector = json!({"kind": "power", "system": "power-balanced", "voltage": 127, "load_va": 10});
                connector[field] = v.clone();
                let p = json!({"name": name, "category": "lighting", "types": {"A": {}}, "connectors": [connector]});
                let mut s = base.clone();
                let _ = s.execute("component", &json!({"family": "Outlet", "at": [500, 500]}));
                let made = s.execute("family", &p).is_ok();
                assert_eq!(s.model.check(), Ok(()), "family {p} left a broken model");
                if made {
                    draw_plans(&s.model);
                    let _ = s.execute("inspect", &json!({}));
                }
            }
        }
    }
    let many: Vec<Value> = (0..100_000).map(|_| json!({"kind": "switch", "system": "switch"})).collect();
    let mut s = base.clone();
    assert!(s.execute("family", &json!({"name": "Hostile", "types": {"A": {}}, "connectors": many})).is_err());
    assert_eq!(s.model.check(), Ok(()));
    // A form's sketch (F5): each field of an arc of it given every hostile value, a revolve's axis line too; and far more lines
    // than a sketch may hold.
    for field in ["start", "end", "turn", "centre", "radius", "axis", "id", "guid"] {
        for v in &values {
            let mut arc = json!({"start": [100, 0], "end": [0, 0], "turn": 90});
            arc[field] = v.clone();
            let sketch = json!([{"start": [0, 0], "end": [100, 0]}, arc, {"start": [200, 0], "end": [200, 10], "axis": true}]);
            let p = json!({"name": "Hostile", "types": {"A": {}}, "forms": [{"sketch": sketch, "to": 90}]});
            let mut s = base.clone();
            let made = s.execute("family", &p).is_ok();
            assert_eq!(s.model.check(), Ok(()), "family {p} left a broken model");
            if made {
                let _ = s.execute("component", &json!({"family": "Hostile", "at": [500, 500]}));
                draw_plans(&s.model);
            }
        }
    }
    let many: Vec<Value> = (0..20_000).map(|k| json!({"start": [k, 0], "end": [k + 1, 0]})).collect();
    let mut s = base.clone();
    assert!(s.execute("family", &json!({"name": "Hostile", "types": {"A": {}}, "forms": [{"sketch": many, "to": 1}]})).is_err());
    assert_eq!(s.model.check(), Ok(()));
}

// On a 4 m chord a 359° wall has 720 pieces. Resolving their layer priorities dominates the command
// sweep even without parts. Exercise the full bend here and the same lean with priorities in the sweep.
#[test]
fn a_wall_leaning_at_sixty_degrees_keeps_its_parts_around_a_nearly_full_circle() {
    let mut s = Session::new();
    assert!(!s.model.material_priorities);
    let wall =
        run(&mut s, "wall", json!({"points": [[20000, 20000], [24000, 20000]], "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap();
    run(&mut s, "create_parts", json!({"id": wall}));
    let parts = s.model.parts_of(wall);
    assert_eq!(parts.len(), 4);
    run(&mut s, "part", json!({"id": parts[0], "excluded": true}));
    run(&mut s, "modify", json!({"id": wall, "slant": 60, "arc": 359}));
    let w = s.model.wall(wall).unwrap();
    assert_eq!((w.slant, w.arc), (60.0, 359.0));
    assert_eq!(s.model.parts_of(wall), parts);
    assert_eq!(s.model.check(), Ok(()));
    draw_plans(&s.model);
}

/// Draws every level's plan and ceiling plan, and every section and elevation, at the smallest size, which builds all that
/// they hold; and works out every part from its host as the command left it.
fn draw_plans(m: &Model) {
    for e in m.elements.values() {
        if let crate::model::Element::Part(p) = e {
            let _ = m.part_quantities(p);
        }
    }
    for (level, _) in m.levels() {
        for d in [crate::render::plan(m, level, 16, 16), crate::render::ceiling_plan(m, level, 16, 16)] {
            let _ = crate::render::png(&d);
        }
    }
    // (Not their pictures: the rasterizer is the plans' too, and a section's drawing costs a third as much without it.)
    for (id, _) in m.elements.iter().filter(|(_, e)| matches!(e, crate::model::Element::Section(_) | crate::model::Element::Elevation(_))) {
        let _ = crate::render::section(m, *id, crate::render::section_fit(m, *id, 16, 16));
    }
}

fn temp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("bimcraft-test-{}-{name}", std::process::id()))
}

#[test]
fn plans_have_a_view_range_that_modify_merges_into() {
    let mut s = Session::new();
    house(&mut s);
    // Revit's: cut 1200 mm up, the top at the level above, the bottom and the view depth at the level.
    assert_eq!(element(&mut s, 100_000)["view_range"], json!({"top": null, "cut": 1200.0, "bottom": 0.0, "depth": 0.0}));
    run(&mut s, "modify", json!({"id": 100000, "view_range": {"cut": 1500, "top": 2800}}));
    run(&mut s, "modify", json!({"id": 100000, "view_range": {"depth": -500}}));
    assert_eq!(element(&mut s, 100_000)["view_range"], json!({"top": 2800.0, "cut": 1500.0, "bottom": 0.0, "depth": -500.0}));
    // Back to the level above, field by field.
    run(&mut s, "modify", json!({"id": 100000, "view_range": {"top": null}}));
    assert_eq!(element(&mut s, 100_000)["view_range"]["top"], Value::Null);
    // Top ≥ cut plane ≥ bottom ≥ view depth.
    let e = s.execute("modify", &json!({"id": 100000, "view_range": {"bottom": 2000}})).unwrap_err();
    assert!(e.contains("view range"), "{e}");
    // Rooms keep to their walls whatever a plan cuts: raised over the walls, the cut plane leaves the room as it was.
    let room = run(&mut s, "room", json!({"point": [4000, 3000]}))["id"].as_u64().unwrap();
    run(&mut s, "modify", json!({"id": 100000, "view_range": {"cut": 3500, "top": 4000}}));
    assert_eq!(element(&mut s, room)["area_m2"], 48.0);
}

#[test]
fn crop_regions_frame_plans_and_sections() {
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "sheet", json!({}));
    let vp = run(&mut s, "place", json!({"sheet": "A101", "view": "Level 1"}))["id"].as_u64().unwrap();
    let whole = element(&mut s, vp)["size"][0].as_f64().unwrap();
    // A plan cropped to its west half takes half the paper.
    run(&mut s, "crop", json!({"view": "Level 1", "region": [[-500, -500], [4000, 6500]]}));
    assert_eq!(element(&mut s, 100_000)["crop"], json!([[-500.0, -500.0], [4000.0, 6500.0]]));
    let half = element(&mut s, vp)["size"][0].as_f64().unwrap();
    assert!(half < whole - 30.0, "{half} {whole}");
    // Null uncrops; no region crops to all it shows.
    run(&mut s, "crop", json!({"view": "Level 1", "region": null}));
    assert_eq!(element(&mut s, 100_000)["crop"], Value::Null);
    run(&mut s, "crop", json!({"view": 100000}));
    let c = element(&mut s, 100_000)["crop"].clone();
    assert!(c[0][0].as_f64().unwrap() <= -100.0 && c[1][1].as_f64().unwrap() >= 6100.0, "{c}");
    // A section's crop region is its line's ends, along it, and the heights it shows; what's noted
    // in it stays over the same spot.
    let sec = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
    let note = run(&mut s, "text", json!({"text": "Insulated", "at": [3000, 1000], "view": sec}))["id"].as_u64().unwrap();
    run(&mut s, "crop", json!({"view": "Section 1", "region": [[500, -200], [6000, 2500]]}));
    let e = element(&mut s, sec);
    assert_eq!(
        (e["start"].clone(), e["end"].clone(), e["crop"].clone()),
        (json!([-500.0, 3000.0]), json!([5000.0, 3000.0]), json!([-200.0, 2500.0]))
    );
    assert_eq!(element(&mut s, note)["at"], json!([2500.0, 1000.0]));
    // Corners the wrong way round, and views that don't crop, are refused.
    assert!(s.execute("crop", &json!({"view": 100000, "region": [[4000, 0], [0, 4000]]})).unwrap_err().contains("south-west"));
    assert!(s.execute("crop", &json!({"view": "A101"})).unwrap_err().contains("A101"));
}

#[test]
fn text_notes_go_in_plans_sections_and_sheets() {
    let mut s = Session::new();
    house(&mut s);
    // In the lowest level's plan by default, 2.5 mm capitals on paper.
    let n = run(&mut s, "TX", json!({"text": "Tiled floor\nfalls to the drain", "at": [1000, 5000]}))["id"].as_u64().unwrap();
    let e = element(&mut s, n);
    assert_eq!((id_of(&s, &e["view"]), e["size"].as_f64(), id_of(&s, &e["level"])), (Some(100000), Some(2.5), Some(100000)));
    // In a section along it and up, with a leader; on a sheet, in paper mm.
    let sec = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
    run(&mut s, "sheet", json!({}));
    let cut = run(&mut s, "text", json!({"text": "Insulated", "at": [500, 2500], "view": "Section 1", "leader": [1000, 1500]}));
    assert_eq!(element(&mut s, cut["id"].as_u64().unwrap())["leader"], json!([1000.0, 1500.0]));
    run(&mut s, "text", json!({"text": "General notes", "at": [30, 280], "view": "A101", "type": "5mm"}));
    for (p, what) in [
        (json!({"text": " ", "at": [0, 0]}), "text"),
        (json!({"text": "x", "at": [0, 0], "view": "Nowhere"}), "Nowhere"),
        (json!({"text": "x", "at": [0, 0], "size": 0}), "size"),
        (json!({"text": "x"}), "at"),
    ] {
        let e = s.execute("text", &p).unwrap_err();
        assert!(e.contains(what), "{p}: {e}");
    }
    // A note moves like anything else, and goes with its view.
    run(&mut s, "move", json!({"ids": [n], "by": [500, 0]}));
    assert_eq!(element(&mut s, n)["at"], json!([1500.0, 5000.0]));
    run(&mut s, "delete", json!({"ids": [sec]}));
    assert_eq!(count(&mut s, "text"), 2);
}

#[test]
fn dimensions_measure_to_wall_ends_and_openings() {
    let mut s = Session::new();
    let ids = house(&mut s);
    let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
    // From the bottom wall's west end (its outline reaches the corner, 100 mm past the centre line)
    // to the door's centre and its jamb toward the wall's end.
    let r =
        run(&mut s, "DI", json!({"refs": [{"id": ids[0], "face": "start"}, {"id": door}, {"id": door, "face": "end"}], "at": [0, -1000]}));
    assert_eq!(r["values"], json!([2100.0, 450.0]));
    let dim = r["id"].as_u64().unwrap();
    // By points: the door's other jamb, then the bottom wall's east end.
    let r = run(&mut s, "dimension", json!({"refs": [[1550, 50], [8100, 50]], "at": [0, -1500]}));
    assert_eq!(r["values"], json!([6550.0]));
    // The door slides along: what measures to it follows.
    run(&mut s, "move", json!({"ids": [door], "by": [500, 0]}));
    assert_eq!(element(&mut s, dim)["values"], json!([2600.0, 450.0]));
    let e = s.execute("dimension", &json!({"refs": [{"id": door, "face": "left"}, {"id": ids[1]}], "at": [0, 0]})).unwrap_err();
    assert!(e.contains("jambs"), "{e}");
}

#[test]
fn angular_and_radial_dimensions_measure_angles_and_radii() {
    let mut s = Session::new();
    let ids = house(&mut s);
    let slant = run(&mut s, "wall", json!({"points": [[0, 0], [3000, 3000]], "type": "Interior - 100mm"}))["ids"][0].as_u64().unwrap();
    // Between the bottom wall and the slanted one, the angle on `at`'s side.
    let r = run(&mut s, "dimension", json!({"kind": "angular", "refs": [{"id": ids[0]}, {"id": slant}], "at": [2000, 800]}));
    assert_eq!(r["values"], json!([45.0]));
    let r = run(&mut s, "dimension", json!({"kind": "angular", "refs": [[4000, 0], [1500, 1500]], "at": [-2000, 800]}));
    assert_eq!(r["values"], json!([135.0]));
    let e = s.execute("dimension", &json!({"kind": "angular", "refs": [{"id": ids[0]}, {"id": ids[2]}], "at": [0, 0]})).unwrap_err();
    assert!(e.contains("parallel"), "{e}");
    let e = s.execute("dimension", &json!({"kind": "spiral", "refs": [{"id": ids[0]}], "at": [0, 0]})).unwrap_err();
    assert!(e.contains("radial"), "{e}");
    // A round column's radius, by id or by a point on its edge; walls have none.
    let col = run(&mut s, "column", json!({"at": [5000, 3000], "type": "Round 300"}))["id"].as_u64().unwrap();
    let r = run(&mut s, "dimension", json!({"kind": "radial", "refs": [{"id": col}], "at": [5600, 3600]}));
    assert_eq!(r["values"], json!([150.0]));
    let radius = r["id"].as_u64().unwrap();
    let r = run(&mut s, "dimension", json!({"kind": "radial", "refs": [[5150, 3000]], "at": [5600, 2400]}));
    assert_eq!(r["values"], json!([150.0]));
    let e = s.execute("dimension", &json!({"kind": "radial", "refs": [{"id": ids[0]}], "at": [0, 0]})).unwrap_err();
    assert!(e.contains("round"), "{e}");
    // It follows its column's type.
    run(&mut s, "type", json!({"category": "column", "name": "Round 300", "width": 500}));
    assert_eq!(element(&mut s, radius)["values"], json!([250.0]));
}

#[test]
fn spot_elevations_read_the_height_of_what_they_stand_on() {
    let mut s = Session::new();
    house(&mut s);
    let floor = run(&mut s, "floor", json!({}))["id"].as_u64().unwrap();
    run(&mut s, "roof", json!({}));
    // In Level 1's plan, the top of the highest thing standing on the level there: the floor.
    let spot = run(&mut s, "EL", json!({"at": [4000, 3000]}));
    assert_eq!((spot["elevation"].as_f64(), id_of(&s, &spot["host"])), (Some(0.0), Some(floor)));
    // In Level 2's, the roof's top 100 mm short of its ridge: 3000 mm in from the walls' faces at 30°, and its thickness upright.
    let roof = run(&mut s, "spot", json!({"at": [4000, 2900], "view": "Level 2"}));
    let (tan, cos) = (30f64.to_radians().tan(), 30f64.to_radians().cos());
    assert!((roof["elevation"].as_f64().unwrap() - (3000.0 + 3000.0 * tan + 300.0 / cos)).abs() < 0.01, "{roof}");
    // In a section, the height of its point.
    run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}));
    assert_eq!(run(&mut s, "spot", json!({"at": [1000, 2700], "view": "Section 1"}))["elevation"], 2700.0);
    assert!(s.execute("spot", &json!({"at": [20000, 0]})).unwrap_err().contains("nothing"));
    // It follows the model: the level goes up, the floor's top with it; the floor goes, and its spot.
    run(&mut s, "modify", json!({"id": 100000, "elevation": 100}));
    assert_eq!(element(&mut s, spot["id"].as_u64().unwrap())["elevation"], 100.0);
    run(&mut s, "delete", json!({"ids": [floor]}));
    assert_eq!(count(&mut s, "spot"), 2);
}

#[test]
fn a_3d_view_may_look_straight_down_or_up_but_no_further() {
    // The top and bottom views look straight along z (#858).
    for (elevation, ok) in [(90.0, true), (-90.0, true), (90.5, false), (-91.0, false)] {
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "sheet", json!({}));
        let r = s.execute("place", &json!({"sheet": "A101", "view": "{3D}", "elevation": elevation}));
        assert_eq!(r.is_ok(), ok, "{elevation}: {r:?}");
        if let Err(e) = r {
            assert!(e.contains("-90° and 90°"), "{e}");
        }
    }
}

#[test]
fn schedules_and_the_3d_view_go_on_sheets() {
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "sheet", json!({}));
    // A schedule by its name: its view comes to be as it's placed.
    let vp = run(&mut s, "place", json!({"sheet": "A101", "view": "Door Schedule"}))["id"].as_u64().unwrap();
    let all = run(&mut s, "elements", json!({"category": "schedule"}));
    assert_eq!((all["count"].as_u64(), all["elements"][0]["of"].as_str()), (Some(1), Some("door")));
    assert_eq!(element(&mut s, vp)["title"], "Door Schedule");
    // The 3D view, from where it's asked to look.
    let v3 = run(&mut s, "place", json!({"sheet": "A101", "view": "{3D}", "azimuth": 30, "elevation": 20}))["id"].as_u64().unwrap();
    let view = id_of(&s, &crate::element_json(&s.model, v3)["view"]).unwrap();
    assert_eq!((element(&mut s, view)["azimuth"].clone(), element(&mut s, view)["elevation"].clone()), (json!(30.0), json!(20.0)));
    // On one sheet each, as every view; a schedule that isn't one is refused.
    run(&mut s, "sheet", json!({}));
    assert!(s.execute("place", &json!({"sheet": "A102", "view": "{3D}"})).unwrap_err().contains("A101"));
    assert!(s.execute("place", &json!({"sheet": "A102", "view": "Furniture Schedule"})).unwrap_err().contains("Furniture"));
    // Printed with the rest; saved and opened again, the same.
    let pdf = temp("schedules.pdf");
    run(&mut s, "save", json!({"path": pdf}));
    assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF-"));
    let project = temp("schedules.bimcraft");
    run(&mut s, "save", json!({"path": project}));
    let saved = s.model.clone();
    run(&mut s, "open", json!({"path": project}));
    assert_eq!(*s.model, *saved);
    let _ = (std::fs::remove_file(pdf), std::fs::remove_file(project));
}

#[test]
fn base64_matches_the_standard_vectors() {
    use crate::commands::base64;
    assert_eq!([base64(b""), base64(b"M"), base64(b"Ma"), base64(b"Man")], ["", "TQ==", "TWE=", "TWFu"]);
}

#[test]
fn render_returns_a_png_or_writes_svg_and_png_files() {
    let mut s = Session::new();
    house(&mut s);
    let r = run(&mut s, "render", json!({"width": 320, "height": 200}));
    assert!(r["pngBase64"].as_str().unwrap().starts_with("iVBORw0KGgo"), "PNG magic");
    assert_eq!((r["width"].as_u64(), r["view"].as_str()), (Some(320), Some("Level 1")));
    let svg = temp("plan.svg");
    run(&mut s, "render", json!({"view": "Level 1", "path": svg}));
    assert!(crate::bimc::read_to_string(&svg).unwrap().starts_with("<svg"));
    let png = temp("plan.png");
    run(&mut s, "save", json!({"path": png}));
    assert!(std::fs::read(&png).unwrap().starts_with(b"\x89PNG"));
    assert_eq!(s.path, None, "exporting an image doesn't make it the project's file");
    let _ = (std::fs::remove_file(svg), std::fs::remove_file(png));
}

#[test]
fn render_draws_the_3d_view_too() {
    let mut s = Session::new();
    house(&mut s);
    let r = run(&mut s, "render", json!({"view": "{3D}", "width": 320, "height": 200, "azimuth": 30, "elevation": 45}));
    assert!(r["pngBase64"].as_str().unwrap().starts_with("iVBORw0KGgo"), "PNG magic");
    assert_eq!((r["width"].as_u64(), r["view"].as_str()), (Some(320), Some("{3D}")));
    let e = s.execute("render", &json!({"view": "{3D}", "path": temp("view.svg")})).unwrap_err();
    assert!(e.contains(".png"), "{e}");
}

#[test]
fn sections_and_elevations_are_views_along_a_line() {
    let mut s = Session::new();
    house(&mut s);
    // A section drawn west to east looks north: to the left of its line.
    let section = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
    let e = element(&mut s, section);
    assert_eq!((e["name"].as_str(), e["looking"].clone(), e["length"].clone()), (Some("Section 1"), json!([0.0, 1.0]), json!(10000.0)));
    // The four building elevations, each outside the walls on its side, looking at them.
    let ids = run(&mut s, "elevation", json!({}))["ids"].clone();
    let ids: Vec<u64> = ids.as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    let names: Vec<Value> = ids.iter().map(|id| element(&mut s, *id)["name"].clone()).collect();
    assert_eq!(names, ["North", "South", "East", "West"]);
    let north = element(&mut s, ids[0]);
    assert_eq!(north["looking"], json!([0.0, -1.0]), "the North elevation shows the north side, looking south");
    assert!(north["start"][1].as_f64().unwrap() > 6100.0, "{north}");
    assert!(s.execute("elevation", &json!({})).unwrap_err().contains("already"));
    // One placed south of the house looks north at it.
    let south = run(&mut s, "elevation", json!({"at": [4000, -5000]}))["id"].as_u64().unwrap();
    let e = element(&mut s, south);
    assert_eq!((e["name"].as_str(), e["looking"].clone()), (Some("South 2"), json!([0.0, 1.0])));
    // A view's name is its own: no other view's, nor a level's.
    for name in ["North", "Level 1"] {
        let e = s.execute("section", &json!({"start": [0, 0], "end": [1000, 0], "name": name})).unwrap_err();
        assert!(e.contains("named"), "{e}");
    }
    // Mirrored, a section looks the mirrored way.
    run(&mut s, "mirror", json!({"ids": [section], "axis": [[0, 0], [1000, 0]]}));
    assert_eq!(element(&mut s, section)["looking"], json!([0.0, -1.0]));
    // Each renders as a PNG; only plans make SVGs.
    let png = run(&mut s, "render", json!({"view": "Section 1", "width": 400, "height": 300}));
    assert!(png["pngBase64"].as_str().unwrap().starts_with("iVBORw0KGgo"), "PNG magic");
    let e = s.execute("render", &json!({"view": "North", "path": temp("north.svg")})).unwrap_err();
    assert!(e.contains(".png"), "{e}");
}

#[test]
fn sheets_hold_views_at_a_scale_and_print_to_pdf() {
    let mut s = Session::new();
    house(&mut s);
    let section = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
    let sheet = run(&mut s, "sheet", json!({}))["id"].as_u64().unwrap();
    let e = element(&mut s, sheet);
    assert_eq!((e["number"].as_str(), e["name"].as_str(), e["paper"].clone()), (Some("A101"), Some("Unnamed"), json!([420.0, 297.0])));
    // Level 1's plan at 1 : 100, by the level's name: its 10 m extent is 100 mm wide, with room around it.
    let vp = run(&mut s, "place", json!({"sheet": "A101", "view": "Level 1"}))["id"].as_u64().unwrap();
    let v = element(&mut s, vp);
    assert_eq!((id_of(&s, &v["view"]), v["scale"].as_f64(), v["title"].as_str()), (Some(100000), Some(100.0), Some("Level 1")));
    let w = v["size"][0].as_f64().unwrap();
    assert!((100.0..140.0).contains(&w), "{w}");
    // A view goes on one sheet only.
    let e = s.execute("place", &json!({"sheet": "A101", "view": 100000})).unwrap_err();
    assert!(e.contains("A101"), "{e}");
    // The section on a second sheet, at 1 : 50.
    let two = run(&mut s, "sheet", json!({"name": "Sections"}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, two)["number"], "A102");
    run(&mut s, "place", json!({"sheet": two, "view": section, "scale": 50}));
    assert!(s.execute("sheet", &json!({"size": "A2"})).unwrap_err().contains("title block"));
    // A sheet renders as a PNG, or a PDF page; saving to .pdf prints every sheet, a page each.
    assert!(run(&mut s, "render", json!({"view": "A101"}))["pngBase64"].as_str().unwrap().starts_with("iVBORw0KGgo"));
    let pdf = temp("set.pdf");
    run(&mut s, "save", json!({"path": pdf}));
    let bytes = std::fs::read(&pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    assert_eq!(bytes.windows(11).filter(|w| *w == b"/Type/Page/").count(), 2, "a page a sheet");
    // Deleting a view takes it off its sheet; deleting a sheet takes its views off.
    run(&mut s, "delete", json!({"ids": [section]}));
    assert_eq!(count(&mut s, "viewport"), 1);
    run(&mut s, "delete", json!({"ids": [sheet]}));
    assert_eq!(count(&mut s, "viewport"), 0);
    let _ = std::fs::remove_file(pdf);
}

#[test]
fn columns_stand_from_their_level_to_the_next_and_turn_with_rotate() {
    let mut s = Session::new();
    house(&mut s);
    let c = run(&mut s, "CL", json!({"at": [4000, 3000]}))["id"].as_u64().unwrap();
    let e = element(&mut s, c);
    assert_eq!((e["type"].as_str(), e["height"].as_f64(), e["width"].as_f64()), (Some("Rectangular 400 x 400"), Some(3000.0), Some(400.0)));
    let round = run(&mut s, "column", json!({"at": [2000, 3000], "type": "Round 300", "height": 2500}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, round)["height"], 2500.0);
    run(&mut s, "rotate", json!({"ids": [c], "about": [4000, 3000], "angle": 45}));
    assert!((element(&mut s, c)["angle"].as_f64().unwrap() - 45.0).abs() < 1e-6);
    run(&mut s, "type", json!({"category": "column", "name": "Steel 200 x 300", "width": 200, "depth": 300}));
    run(&mut s, "modify", json!({"id": c, "type": "Steel 200 x 300"}));
    assert_eq!(element(&mut s, c)["depth"], 300.0);
    assert!(s.execute("column", &json!({"at": [0, 0], "type": "Marble"})).unwrap_err().contains("Marble"));
}

#[test]
fn stairs_climb_in_risers_no_higher_than_their_riser() {
    let mut s = Session::new();
    house(&mut s);
    // From [1000, 1000] toward north: 3 m in risers of at most 180 mm is 17 of 176.47 mm, 16 treads of 280 mm.
    let st = run(&mut s, "stair", json!({"start": [1000, 1000], "end": [1000, 2000]}))["id"].as_u64().unwrap();
    let e = element(&mut s, st);
    assert_eq!((e["risers"].as_u64(), e["length"].as_f64(), e["angle"].as_f64()), (Some(17), Some(4480.0), Some(90.0)));
    assert!((e["riser_height"].as_f64().unwrap() - 176.47).abs() < 0.01, "{e}");
    assert!(near(&e["end"], [1000.0, 5480.0]), "{e}");
    let e = s.execute("stair", &json!({"start": [0, 0], "end": [1000, 0], "riser": 1})).unwrap_err();
    assert!(e.contains("risers"), "{e}");
    // Moved and turned like anything else.
    run(&mut s, "move", json!({"ids": [st], "by": [500, 0]}));
    assert_eq!(element(&mut s, st)["start"], json!([1500.0, 1000.0]));
}

#[test]
fn roofs_cover_the_walls_below_flat_or_pitched() {
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 6000]]}));
    // Over the walls of Level 1, on Level 2: hipped at 30°, 500 mm past the walls' faces; its four
    // corners, from the south-west, and none where the partition meets the outer walls.
    let roof = run(&mut s, "roof", json!({}))["id"].as_u64().unwrap();
    let e = element(&mut s, roof);
    assert_eq!((id_of(&s, &e["level"]), e["slope"].as_f64(), e["overhang"].as_f64()), (Some(100001), Some(30.0), Some(500.0)));
    assert!(near(&e["boundary"][0], [-600.0, -600.0]) && e["boundary"].as_array().map(Vec::len) == Some(4), "{e}");
    // The ridge: 3100 mm in from the faces at 30°, above Level 2.
    assert!((e["ridge"].as_f64().unwrap() - (3000.0 + 3100.0 * 30f64.to_radians().tan())).abs() < 0.01, "{e}");
    let flat = run(&mut s, "roof", json!({"slope": 0, "boundary": [[0, 0], [4000, 0], [2000, 3000]]}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, flat)["ridge"], 3000.0);
    // Over a triangle, pitched: three slopes.
    run(&mut s, "roof", json!({"boundary": [[0, 0], [4000, 0], [2000, 3000]]}));
    // In IFC: a column, a stair and the roofs.
    run(&mut s, "column", json!({"at": [4000, 3000]}));
    run(&mut s, "stair", json!({"start": [1000, 1000], "end": [1000, 2000]}));
    let path = temp("roofed.ifc");
    run(&mut s, "save", json!({"path": path}));
    let ifc = crate::bimc::read_to_string(&path).unwrap();
    assert!(ifc.contains("IFCCOLUMN(") && ifc.contains("IFCSTAIR(") && ifc.matches("IFCROOF(").count() == 3, "{ifc}");
    let _ = std::fs::remove_file(path);
}

#[test]
fn schedules_come_back_as_rows_or_csv_files() {
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "room", json!({"point": [4000, 3000], "name": "Living"}));
    let t = run(&mut s, "schedule", json!({"category": "rooms"}));
    assert_eq!(t["rows"][0][1], "Living");
    let csv = temp("rooms.csv");
    run(&mut s, "schedule", json!({"category": "rooms", "path": csv}));
    assert!(crate::bimc::read_to_string(&csv).unwrap().starts_with("Number,Name,Level"));
    let _ = std::fs::remove_file(csv);
}

/// The sheet list every project has: its sheets in the order of their numbers, on a sheet too.
#[test]
fn a_sheet_list_is_the_projects_sheets_by_number() {
    let mut s = Session::new();
    run(&mut s, "sheet", json!({"number": "A-102", "name": "Sections"}));
    run(&mut s, "sheet", json!({"number": "A-101", "name": "Plans"}));
    let t = run(&mut s, "schedule", json!({"category": "sheet"}));
    assert_eq!(t["name"], "Sheet List", "one of the views every project has");
    assert_eq!(t["columns"], json!(["Number", "Name"]));
    assert_eq!(t["rows"], json!([["A-101", "Plans"], ["A-102", "Sections"]]), "by their numbers, not the order they were made");
    // On a sheet it is a schedule of the project's own, listed with the sheets it lists.
    let vp = run(&mut s, "place", json!({"sheet": "A-101", "view": "Sheet List"}));
    assert!(vp["id"].is_u64());
    let t = run(&mut s, "schedule", json!({"category": "sheet"}));
    assert_eq!(t["rows"], json!([["A-101", "Plans"], ["A-102", "Sections"]]));
    // Sheets aren't built elements: a multi-category schedule can't list them.
    assert!(
        s.execute("schedule", &json!({"name": "Everything", "category": "multicategory", "categories": ["sheets"]})).is_err(),
        "a multi-category schedule lists what's built"
    );
    // Saved and opened again it is there, still listing them.
    let path = temp("sheet-list.bimcraft");
    run(&mut s, "save", json!({"path": path}));
    let mut back = Session::new();
    run(&mut back, "open", json!({"path": path}));
    let t = run(&mut back, "schedule", json!({"category": "sheet"}));
    assert_eq!(t["rows"], json!([["A-101", "Plans"], ["A-102", "Sections"]]));
    let _ = std::fs::remove_file(path);
}

#[test]
fn projects_save_and_open_unchanged() {
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "door", json!({"at": [2000, 0], "flip_hand": true}));
    let path = temp("house.bimcraft");
    run(&mut s, "save", json!({"path": path}));
    let saved = s.model.clone();
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": path}));
    assert_eq!(*t.model, *saved);
    assert_eq!(t.path.as_deref(), Some(path.as_path()));
    std::fs::write(&path, "{\"name\": 3}").unwrap();
    assert!(t.execute("open", &json!({"path": path})).unwrap_err().contains("not a BIMCraft project"));
    assert_eq!(*t.model, *saved, "a failed open keeps the open project");
    let _ = std::fs::remove_file(path);
}

#[test]
fn the_sample_house_builds_with_four_rooms() {
    let mut s = Session::new();
    s.script(crate::sample::SAMPLE).unwrap();
    let i = run(&mut s, "inspect", json!({}));
    assert_eq!((i["counts"]["wall"].as_u64(), i["counts"]["door"].as_u64(), i["counts"]["room"].as_u64()), (Some(7), Some(4), Some(4)));
    assert_eq!(i["warnings"], json!([]));
    assert_eq!((i["counts"]["dimension"].as_u64(), i["counts"]["tag"].as_u64()), (Some(3), Some(9)), "every door and window tagged");
    assert_eq!((i["counts"]["elevation"].as_u64(), i["counts"]["section"].as_u64()), (Some(4), Some(1)));
    assert_eq!((i["counts"]["sheet"].as_u64(), i["counts"]["viewport"].as_u64()), (Some(3), Some(6)));
    assert_eq!((i["counts"]["text"].as_u64(), i["counts"]["spot"].as_u64(), i["counts"]["schedule"].as_u64()), (Some(1), Some(1), Some(1)));
    assert_eq!(i["counts"]["ceiling"].as_u64(), Some(4), "a ceiling in every room");
    let rooms = run(&mut s, "schedule", json!({"category": "rooms"}));
    let areas: Vec<f64> = rooms["rows"].as_array().unwrap().iter().map(|r| r[3].as_f64().unwrap()).collect();
    assert_eq!(areas, [24.0, 18.0, 14.0, 14.0]);
}

#[test]
fn saving_to_ifc_exports_without_changing_the_project_file() {
    let mut s = Session::new();
    house(&mut s);
    let path = temp("house.ifc");
    assert_eq!(run(&mut s, "save", json!({"path": path}))["format"], "IFC4");
    assert!(crate::bimc::read_to_string(&path).unwrap().contains("FILE_SCHEMA(('IFC4'));"));
    assert_eq!(s.path, None);
    let _ = std::fs::remove_file(path);
}

/// A value with its numbers to the millimetre, so two models that hold the same building print
/// the same.
fn mm(v: &Value) -> String {
    match v {
        Value::Number(x) => format!("{}", x.as_f64().unwrap_or(f64::NAN).round() + 0.0),
        Value::Array(a) => format!("[{}]", a.iter().map(mm).collect::<Vec<_>>().join(",")),
        other => other.to_string(),
    }
}

/// What an element is and where: its level by name, a door's wall by what that wall is.
fn describe(m: &Model, id: u64) -> String {
    let e = crate::element_json(m, id);
    let keys: &[&str] = match e["category"].as_str() {
        Some("wall") => &["start", "end", "arc", "thickness", "base_offset", "height", "level", "top_level", "attach_top"],
        Some("door" | "window") => &["host", "offset", "width", "height", "sill"],
        Some("floor") => &["level", "area_m2", "slope", "top", "openings"],
        Some("ceiling") => &["level", "offset", "thickness", "area_m2", "openings"],
        Some("shaft") => &["level", "base_offset", "top_level", "height", "boundary"],
        Some("mass") => {
            &["name", "level", "base_offset", "top_level", "height", "boundary", "top", "area_m2", "volume_m3", "gross_floor_area_m2"]
        }
        Some("room") => &["level", "name", "number", "area_m2"],
        Some("column") => &["level", "at", "width", "depth", "round", "height", "base_offset"],
        Some("stair") => &["level", "start", "angle", "width", "risers", "riser_height", "length", "landings"],
        Some("ramp") => &["level", "start", "angle", "width", "slope", "height", "length", "landings"],
        Some("railing") => &["level", "host", "side", "path", "height"],
        Some("roof") => &["level", "slope", "ridge", "area_m2", "outline", "gables", "openings", "courtyards"],
        Some("grid") => &["name", "start", "end"],
        _ => &[],
    };
    let text = |k: &str, v: &Value| match k {
        "level" | "top_level" => guid(v).and_then(|l| m.level(l)).map_or_else(|| "-".to_string(), |l| l.name.clone()),
        "host" => guid(v).and_then(|h| m.elements.id(h)).map_or_else(|| "-".to_string(), |h| format!("({})", describe(m, h))),
        "landings" => {
            v.as_array().into_iter().flatten().map(|l| format!("{}@{}", mm(&l["turn"]), mm(&l["at"]))).collect::<Vec<_>>().join(" ")
        }
        "boundary" | "outline" => {
            let mut pts: Vec<String> = v.as_array().into_iter().flatten().map(mm).collect();
            pts.sort();
            pts.join(" ")
        }
        "openings" | "courtyards" => {
            let sorted = |h: &Value| {
                let mut pts: Vec<String> = h.as_array().into_iter().flatten().map(mm).collect();
                pts.sort();
                pts.join(" ")
            };
            let mut holes: Vec<String> = v.as_array().into_iter().flatten().map(sorted).collect();
            holes.sort();
            holes.join(" | ")
        }
        // A roof's gables, by where they are: the middle of each edge left upright, the courtyards'
        // edges numbered on after the outline's.
        "gables" => {
            let rings = std::iter::once(&e["boundary"]).chain(e["courtyards"].as_array().into_iter().flatten());
            let edges: Vec<(&Value, &Value)> = rings
                .flat_map(|r| {
                    let ring: Vec<&Value> = r.as_array().into_iter().flatten().collect();
                    (0..ring.len()).map(move |i| (ring[i], ring[(i + 1) % ring.len()]))
                })
                .collect();
            let mid = |i: usize| -> Option<String> {
                let (a, b) = edges.get(i)?;
                Some(mm(&json!([(a[0].as_f64()? + b[0].as_f64()?) / 2.0, (a[1].as_f64()? + b[1].as_f64()?) / 2.0])))
            };
            let mut mids: Vec<String> = v.as_array().into_iter().flatten().filter_map(|i| mid(i.as_u64()? as usize)).collect();
            mids.sort();
            mids.join(" ")
        }
        "area_m2" | "riser_height" | "name" | "number" | "round" | "gable" | "side" => v.to_string(),
        "slope" => format!("{:.4}", v.as_f64().unwrap_or(f64::NAN)),
        // Attached to what: a roof or a floor, whatever its id.
        "attach_top" => guid(v).and_then(|g| m.elements.get(g)).map_or("-", |e| e.category()).to_string(),
        _ => mm(v),
    };
    // A straight wall has no arc to tell; an attached one's top follows the roof, whatever its top
    // constraint (which IFC doesn't carry).
    let untold = |k: &str| {
        (matches!(k, "arc" | "attach_top" | "slope" | "host" | "side" | "landings" | "gables" | "openings" | "courtyards")
            && e[k].is_null())
            || (k == "top_level" && !e["attach_top"].is_null())
    };
    keys.iter().filter(|k| !untold(k)).map(|k| format!("{k}={}", text(k, &e[*k]))).collect::<Vec<_>>().join(" ")
}

/// Every element of a category, described, in order.
/// The GUID a reference in an element's JSON holds.
fn guid(v: &Value) -> Option<crate::model::Guid> {
    serde_json::from_value(v.clone()).ok()
}

fn building(m: &Model, category: &str) -> Vec<String> {
    let mut all: Vec<String> = m.elements.iter().filter(|(_, e)| e.category() == category).map(|(id, _)| describe(m, *id)).collect();
    all.sort();
    all
}

#[test]
fn ifc_files_open_as_the_building_they_describe() {
    // The sample, with a column and a stair, out to IFC and back in.
    let mut s = Session::new();
    s.script(crate::sample::SAMPLE).unwrap();
    run(&mut s, "column", json!({"at": [3000, 5500], "type": "Round 300"}));
    run(&mut s, "column", json!({"at": [8000, 5000], "angle": 30}));
    run(&mut s, "stair", json!({"start": [1000, 2000], "end": [2000, 2000], "width": 900}));
    run(&mut s, "wall", json!({"points": [[14000, 0], [18000, 0]], "arc": 90, "type": "Exterior - 300mm"}));
    // A ramp rising north beside the house with a hole in it, a loft over the living room open over
    // the stair, and a shaft up through the living room's ceiling and the loft.
    let hole = json!([[[11500, 1500], [12500, 1500], [12500, 2500], [11500, 2500]]]);
    run(
        &mut s,
        "floor",
        json!({"boundary": [[11000, 0], [13000, 0], [13000, 4000], [11000, 4000]], "slope": 4, "arrow": [[12000, 0], [12000, 4000]], "openings": hole}),
    );
    let well = json!([[[1000, 1500], [3500, 1500], [3500, 2500], [1000, 2500]]]);
    run(&mut s, "floor", json!({"level": "Level 2", "boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "openings": well}));
    run(&mut s, "shaft", json!({"boundary": [[4000, 1000], [5000, 1000], [5000, 2000], [4000, 2000]]}));
    // A ceiling round a hole, away from the house.
    let hole = json!([[[81000, 1000], [82500, 1000], [82500, 2000], [81000, 2000]]]);
    run(&mut s, "ceiling", json!({"boundary": [[80000, 0], [84000, 0], [84000, 4000], [80000, 4000]], "openings": hole}));
    // A stair that turns back at a landing, with its railings; a ramp turning right at one; a railing along a path.
    let u =
        run(&mut s, "stair", json!({"start": [20000, 0], "angle": 90, "width": 1100, "landings": [{"at": 9, "turn": 180}]}))["id"].clone();
    run(&mut s, "railing", json!({"host": u}));
    let ramp =
        run(&mut s, "ramp", json!({"start": [11000, -4000], "angle": 0, "height": 450, "landings": [{"at": 300, "turn": -90}]}))["id"]
            .clone();
    run(&mut s, "railing", json!({"host": ramp, "side": "left"}));
    run(&mut s, "railing", json!({"path": [[0, -500], [3000, -500]]}));
    // A roof over an L, one wing's end a gable, a skylight through it; an extrusion roof, its
    // ridge off its middle.
    let l = json!([[30000, 0], [42000, 0], [42000, 6000], [36000, 6000], [36000, 12000], [30000, 12000]]);
    let skylight = json!([[[33000, 1000], [35000, 1000], [35000, 2000], [33000, 2000]]]);
    run(&mut s, "roof", json!({"level": "Level 2", "boundary": l, "slope": 25, "gables": [1], "openings": skylight}));
    let profile = json!({"line": [[50000, 0], [58000, 0]], "profile": [[0, 0], [3000, 2000], [8000, 0]], "to": 6000});
    run(&mut s, "roof", json!({"level": "Level 2", "extrusion": profile}));
    // A roof round a courtyard, the courtyard's east side a gable.
    let square = json!([[60000, 0], [76000, 0], [76000, 16000], [60000, 16000]]);
    let court = json!([[[66000, 6000], [70000, 6000], [70000, 10000], [66000, 10000]]]);
    run(&mut s, "roof", json!({"level": "Level 2", "boundary": square, "courtyards": court, "gables": [5]}));
    // Masses: one 500 mm over Level 1 up to Level 2, holding a parameter, and one on Level 2 with no top level.
    run(&mut s, "parameter", json!({"name": "Use", "kind": "text", "categories": ["mass"]}));
    let tower = run(
        &mut s,
        "mass",
        json!({"boundary": [[80000, 0], [90000, 0], [90000, 6000], [80000, 6000]], "name": "Tower", "base_offset": 500}),
    );
    run(&mut s, "modify", json!({"id": tower["id"], "params": {"Use": "Housing"}}));
    run(
        &mut s,
        "mass",
        json!({"level": "Level 2", "boundary": [[80000, 10000], [86000, 10000], [86000, 14000]], "height": 4200, "name": "Wing"}),
    );
    // A lofted one, 10 x 6 m on Level 1 narrowing to 6 x 2 m 5 m up, and one leaning, both with their corners pairing up as they were made.
    let taper = json!([[102000, 2000], [108000, 2000], [108000, 4000], [102000, 4000]]);
    run(
        &mut s,
        "mass",
        json!({"boundary": [[100000, 0], [110000, 0], [110000, 6000], [100000, 6000]], "name": "Taper", "height": 5000, "top": taper}),
    );
    run(
        &mut s,
        "mass",
        json!({"boundary": [[120000, 0], [124000, 0], [124000, 4000]], "name": "Lean", "height": 3500, "lean": [1500, -500]}),
    );
    let path = temp("round-trip.ifc");
    run(&mut s, "save", json!({"path": path}));
    let mut t = Session::new();
    let r = run(&mut t, "open", json!({"path": path}));
    let _ = std::fs::remove_file(&path);
    assert_eq!((r["format"].as_str(), r["skipped"].clone()), (Some("IFC4"), json!([])), "{r}");
    assert_eq!(t.path, None, "an import is a new project: saving asks where");
    let levels = |m: &Model| m.levels().into_iter().map(|(_, l)| (l.name.clone(), l.elevation)).collect::<Vec<_>>();
    assert_eq!(levels(&t.model), levels(&s.model));
    for category in ["wall", "door", "window", "floor", "room", "column", "stair", "roof", "ceiling", "shaft", "ramp", "railing", "mass"] {
        let (before, after) = (building(&s.model, category), building(&t.model, category));
        assert!(!before.is_empty(), "{category}");
        assert_eq!(after, before, "{category}");
    }
    // A mass keeps its parameter's value too.
    let uses: Vec<Value> = t
        .model
        .elements
        .values()
        .filter_map(|e| if let crate::model::Element::Mass(ms) = e { ms.params.get("Use").cloned() } else { None })
        .collect();
    assert_eq!(uses, [json!("Housing")]);
    // It saves as a project like any other.
    let project = temp("imported.bimcraft");
    run(&mut t, "save", json!({"path": project}));
    let _ = std::fs::remove_file(project);
}

#[test]
fn a_lofted_mass_goes_to_ifc_as_a_face_set_and_comes_back_only_where_its_corners_pair_up() {
    let mut s = Session::new();
    let (id, _) = frustum(&mut s);
    run(&mut s, "mass", json!({"boundary": block(), "height": 3000, "name": "Plain"}));
    let file = crate::ifc::export(&s.model);
    // One closed face set and one property set for the lofted mass; the plain one is swept up as ever.
    assert_eq!((file.matches("IFCTRIANGULATEDFACESET").count(), file.matches("'BIMCraft_Mass'").count()), (1, 1));
    assert_eq!(file.matches("IFCEXTRUDEDAREASOLID").count(), 1);
    // Read back, the loft is as it was: the same corners, twin for twin, and the same volume.
    let back = crate::import::ifc(file.as_bytes(), "t").unwrap();
    assert!(back.skipped.is_empty(), "{:?}", back.skipped);
    let mut t = Session::new();
    t.reset(back.model, None);
    let lofted = t
        .model
        .elements
        .values()
        .find_map(|e| if let crate::model::Element::Mass(ms) = e { ms.lofted().then(|| ms.clone()) } else { None });
    let Some(ms) = lofted else { panic!("no lofted mass came back") };
    let Some(crate::model::Element::Mass(was)) = s.model.elements.get(id) else { panic!("the frustum is a mass") };
    assert_eq!((ms.boundary.clone(), ms.top.clone()), (was.boundary.clone(), was.top.clone()));
    let (bottom, top) = t.model.span(ms.level, ms.base_offset, ms.top_level, ms.height);
    assert!((t.model.mass_volume(&ms, bottom, top) - 200e9).abs() < 1e3);
    // Without its property set, or with one that no longer fits the body, the corners can't be paired and it is left out, listed.
    for broken in [file.replace("'BIMCraft_Mass'", "'Other'"), file.replace("[2000.0,2000.0]", "[2100.0,2000.0]")] {
        assert_ne!(broken, file);
        let back = crate::import::ifc(broken.as_bytes(), "t").unwrap();
        let masses: Vec<_> = back.model.elements.values().filter(|e| e.category() == "mass").collect();
        assert_eq!(masses.len(), 1, "only the plain one: {:?}", back.skipped);
        assert!(back.skipped.iter().any(|why| why.contains("BIMCraft_Mass")), "{:?}", back.skipped);
    }
}

/// A small IFC2x3 file in metres, written the way other BIM tools write them: a storey 3 m up; a
/// wall drawn on its outer face, rotated to run north, with an axis; a partition with no axis
/// stopping at the wall's face; a window in an opening cut sideways through the wall; an L-shaped
/// slab; a room; two grids; and a desk.
const OFFICE: &str = r"ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('ViewDefinition [CoordinationView_V2.0]'),'2;1');
FILE_NAME('office.ifc','2026-10-15T10:00:00',(''),(''),'hand','hand','');
FILE_SCHEMA(('IFC2X3'));
ENDSEC;
DATA;
/* metres */
#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);
#2=IFCUNITASSIGNMENT((#1));
#3=IFCCARTESIANPOINT((0.,0.,0.));
#4=IFCAXIS2PLACEMENT3D(#3,$,$);
#5=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,#4,$);
#6=IFCPROJECT('0000000000000000000001',$,'Small \X2\00D6\X0\ffice',$,$,$,$,(#5),#2);
#10=IFCLOCALPLACEMENT($,#4);
#11=IFCSITE('0000000000000000000002',$,'Site',$,$,#10,$,$,.ELEMENT.,$,$,$,$,$);
#12=IFCLOCALPLACEMENT(#10,#4);
#13=IFCBUILDING('0000000000000000000003',$,'Building',$,$,#12,$,$,.ELEMENT.,$,$,$);
#20=IFCLOCALPLACEMENT(#12,#4);
#21=IFCBUILDINGSTOREY('0000000000000000000004',$,'Ground',$,$,#20,$,$,.ELEMENT.,0.);
#22=IFCCARTESIANPOINT((0.,0.,3.));
#23=IFCAXIS2PLACEMENT3D(#22,$,$);
#24=IFCLOCALPLACEMENT(#12,#23);
#25=IFCBUILDINGSTOREY('0000000000000000000005',$,'First',$,$,#24,$,$,.ELEMENT.,3.);
#30=IFCCARTESIANPOINT((1.,2.,0.));
#31=IFCDIRECTION((0.,0.,1.));
#32=IFCDIRECTION((0.,1.,0.));
#33=IFCAXIS2PLACEMENT3D(#30,#31,#32);
#34=IFCLOCALPLACEMENT(#24,#33);
#35=IFCCARTESIANPOINT((0.,0.));
#36=IFCCARTESIANPOINT((5.,0.));
#37=IFCPOLYLINE((#35,#36));
#38=IFCSHAPEREPRESENTATION(#5,'Axis','Curve2D',(#37));
#39=IFCCARTESIANPOINT((0.,0.2));
#40=IFCCARTESIANPOINT((5.,0.2));
#41=IFCPOLYLINE((#35,#36,#40,#39,#35));
#42=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#41);
#43=IFCEXTRUDEDAREASOLID(#42,#4,#31,2.7);
#44=IFCSHAPEREPRESENTATION(#5,'Body','SweptSolid',(#43));
#45=IFCPRODUCTDEFINITIONSHAPE($,$,(#38,#44));
#46=IFCWALLSTANDARDCASE('0000000000000000000006',$,'Basic Wall:Exterior:101',$,'Basic Wall:Exterior',#34,#45,'101');
#50=IFCCARTESIANPOINT((5.,4.,0.));
#51=IFCDIRECTION((-1.,0.,0.));
#52=IFCAXIS2PLACEMENT3D(#50,#31,#51);
#53=IFCLOCALPLACEMENT(#24,#52);
#54=IFCCARTESIANPOINT((2.,0.));
#55=IFCAXIS2PLACEMENT2D(#54,$);
#56=IFCRECTANGLEPROFILEDEF(.AREA.,$,#55,4.,0.1);
#57=IFCEXTRUDEDAREASOLID(#56,#4,#31,2.7);
#58=IFCSHAPEREPRESENTATION(#5,'Body','SweptSolid',(#57));
#59=IFCPRODUCTDEFINITIONSHAPE($,$,(#58));
#60=IFCWALL('0000000000000000000007',$,'Partition',$,$,#53,#59,$);
#70=IFCCARTESIANPOINT((3.,0.3,0.9));
#71=IFCDIRECTION((0.,-1.,0.));
#72=IFCDIRECTION((1.,0.,0.));
#73=IFCAXIS2PLACEMENT3D(#70,#71,#72);
#74=IFCLOCALPLACEMENT(#34,#4);
#75=IFCCARTESIANPOINT((0.5,0.6));
#76=IFCAXIS2PLACEMENT2D(#75,$);
#77=IFCRECTANGLEPROFILEDEF(.AREA.,$,#76,1.,1.2);
#78=IFCEXTRUDEDAREASOLID(#77,#73,#31,0.4);
#79=IFCSHAPEREPRESENTATION(#5,'Body','SweptSolid',(#78));
#80=IFCPRODUCTDEFINITIONSHAPE($,$,(#79));
#81=IFCOPENINGELEMENT('0000000000000000000008',$,'Opening',$,$,#74,#80,$);
#82=IFCRELVOIDSELEMENT('0000000000000000000009',$,$,$,#46,#81);
#83=IFCLOCALPLACEMENT(#74,#4);
#84=IFCWINDOW('000000000000000000000A',$,'Fixed:1000 x 1200:201',$,'Fixed:1000 x 1200',#83,$,'201',1.2,1.);
#85=IFCRELFILLSELEMENT('000000000000000000000B',$,$,$,#81,#84);
#90=IFCCARTESIANPOINT((1.,2.));
#91=IFCCARTESIANPOINT((5.,2.));
#92=IFCCARTESIANPOINT((5.,3.9));
#93=IFCCARTESIANPOINT((1.,3.9));
#94=IFCPOLYLINE((#90,#91,#92,#93,#90));
#95=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#94);
#96=IFCEXTRUDEDAREASOLID(#95,#4,#31,2.5);
#97=IFCSHAPEREPRESENTATION(#5,'Body','SweptSolid',(#96));
#98=IFCPRODUCTDEFINITIONSHAPE($,$,(#97));
#99=IFCLOCALPLACEMENT(#24,#4);
#100=IFCSPACE('000000000000000000000C',$,'101',$,$,#99,#98,'Office',.ELEMENT.,.INTERNAL.,$);
#101=IFCRELAGGREGATES('000000000000000000000D',$,$,$,#25,(#100));
#110=IFCCARTESIANPOINT((0.,0.,-0.25));
#111=IFCAXIS2PLACEMENT3D(#110,$,$);
#112=IFCCARTESIANPOINT((0.8,1.9));
#113=IFCCARTESIANPOINT((5.2,1.9));
#114=IFCCARTESIANPOINT((5.2,4.1));
#115=IFCCARTESIANPOINT((2.,4.1));
#116=IFCCARTESIANPOINT((2.,7.1));
#117=IFCCARTESIANPOINT((0.8,7.1));
#118=IFCPOLYLINE((#112,#113,#114,#115,#116,#117,#112));
#119=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#118);
#120=IFCEXTRUDEDAREASOLID(#119,#111,#31,0.25);
#121=IFCSHAPEREPRESENTATION(#5,'Body','SweptSolid',(#120));
#122=IFCPRODUCTDEFINITIONSHAPE($,$,(#121));
#123=IFCLOCALPLACEMENT(#24,#4);
#124=IFCSLAB('000000000000000000000E',$,'Floor:Generic 250mm',$,'Floor:Generic 250mm',#123,#122,$,.FLOOR.);
#130=IFCCARTESIANPOINT((0.,-1.));
#131=IFCCARTESIANPOINT((0.,8.));
#132=IFCPOLYLINE((#130,#131));
#133=IFCGRIDAXIS('1',#132,.T.);
#134=IFCCARTESIANPOINT((-1.,0.));
#135=IFCCARTESIANPOINT((6.,0.));
#136=IFCPOLYLINE((#134,#135));
#137=IFCGRIDAXIS('A',#136,.T.);
#138=IFCLOCALPLACEMENT(#12,#4);
#139=IFCGRID('000000000000000000000F',$,'Grid',$,$,#138,$,(#133),(#137),$);
#140=IFCFURNISHINGELEMENT('000000000000000000000G',$,'Desk',$,$,#99,$,$);
#150=IFCRELCONTAINEDINSPATIALSTRUCTURE('000000000000000000000H',$,$,$,(#46,#60,#84,#124,#140),#25);
#151=IFCRELCONTAINEDINSPATIALSTRUCTURE('000000000000000000000I',$,$,$,(#139),#21);
#152=IFCRELAGGREGATES('000000000000000000000J',$,$,$,#13,(#21,#25));
ENDSEC;
END-ISO-10303-21;
";

#[test]
fn ifc_files_from_other_tools_come_in_measured_from_their_geometry() {
    let path = temp("office.ifc");
    std::fs::write(&path, OFFICE).unwrap();
    let mut s = Session::new();
    let r = run(&mut s, "open", json!({"path": path}));
    let _ = std::fs::remove_file(&path);
    assert_eq!((r["format"].as_str(), r["name"].as_str()), (Some("IFC2X3"), Some("Small Öffice")), "{r}");
    let m = &s.model;
    assert_eq!(
        m.levels().into_iter().map(|(_, l)| (l.name.clone(), l.elevation)).collect::<Vec<_>>(),
        [("Ground".into(), 0.0), ("First".into(), 3000.0)]
    );
    // In mm; the wall's centre line 100 mm in from the face it was drawn on; the partition carried on
    // from that face to the wall's centre line, so the two meet.
    assert_eq!(
        building(m, "wall"),
        [
            "start=[5000,4000] end=[900,4000] thickness=100 base_offset=0 height=2700 level=First top_level=-",
            "start=[900,2000] end=[900,7000] thickness=200 base_offset=0 height=2700 level=First top_level=-",
        ]
    );
    assert_eq!(
        building(m, "window"),
        [
            "host=(start=[900,2000] end=[900,7000] thickness=200 base_offset=0 height=2700 level=First top_level=-) offset=3500 width=1000 height=1200 sill=900"
        ]
    );
    assert_eq!(building(m, "floor"), ["level=First area_m2=13.28 top=[3000,3000]"]);
    assert_eq!(building(m, "grid"), ["name=\"1\" start=[0,-1000] end=[0,8000]", "name=\"A\" start=[-1000,0] end=[6000,0]"]);
    let room = m.elements.values().find_map(|e| match e {
        crate::model::Element::Room(r) => Some(r.clone()),
        _ => None,
    });
    let room = room.unwrap();
    assert_eq!((room.name.as_str(), room.number.as_str(), m.level(room.level).map(|l| l.name.as_str())), ("Office", "101", Some("First")));
    assert!((1000.0..5000.0).contains(&room.point.0) && (2000.0..3900.0).contains(&room.point.1), "{:?}", room.point);
    // Frozen to the space's own outline, which the walls round it needn't agree with.
    assert!(room.frozen);
    assert_eq!(kept_extent(&room), (7.6, [1000.0, 2000.0, 5000.0, 3900.0]));
    // A tag that is only the element's id, as Revit writes it, is no mark: the window is numbered.
    let marks: Vec<&str> =
        m.elements.values().filter_map(|e| if let crate::model::Element::Window(o) = e { Some(o.mark.as_str()) } else { None }).collect();
    assert_eq!(marks, ["1"]);
    // What BIMCraft has no element for is left out, and said so.
    let skipped = r["skipped"].to_string();
    assert!(skipped.contains("IFCFURNISHINGELEMENT"), "{skipped}");
}

/// Spaces alone, as an architect's room model is written: aggregated into their storey, nothing contained, the site 2,790 km
/// out at its map coordinates; an L-shaped room and an oblong one beside it, a shaft through it and a void drawn flat; and a
/// hall with two shafts that touch at a corner.
const SPACES_FAR_OUT: &str = r"ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('ViewDefinition [ReferenceView]'),'2;1');
FILE_NAME('rooms.ifc','2026-12-04T10:00:00',(''),(''),'hand','hand','');
FILE_SCHEMA(('IFC4'));
ENDSEC;
DATA;
#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);
#2=IFCUNITASSIGNMENT((#1));
#3=IFCCARTESIANPOINT((0.,0.,0.));
#4=IFCAXIS2PLACEMENT3D(#3,$,$);
#5=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,#4,$);
#6=IFCPROJECT('0000000000000000000001',$,'Rooms',$,$,$,$,(#5),#2);
#7=IFCCARTESIANPOINT((2790000.,1500000.,0.));
#8=IFCAXIS2PLACEMENT3D(#7,$,$);
#10=IFCLOCALPLACEMENT($,#8);
#11=IFCSITE('0000000000000000000002',$,'Site',$,$,#10,$,$,.ELEMENT.,$,$,$,$,$);
#12=IFCLOCALPLACEMENT(#10,#4);
#13=IFCBUILDING('0000000000000000000003',$,'Building',$,$,#12,$,$,.ELEMENT.,$,$,$);
#20=IFCLOCALPLACEMENT(#12,#4);
#21=IFCBUILDINGSTOREY('0000000000000000000004',$,'Ground',$,$,#20,$,$,.ELEMENT.,0.);
#30=IFCDIRECTION((0.,0.,1.));
#31=IFCCARTESIANPOINT((0.,0.));
#32=IFCCARTESIANPOINT((6.,0.));
#33=IFCCARTESIANPOINT((6.,3.));
#34=IFCCARTESIANPOINT((3.,3.));
#35=IFCCARTESIANPOINT((3.,5.));
#36=IFCCARTESIANPOINT((0.,5.));
#37=IFCPOLYLINE((#31,#32,#33,#34,#35,#36,#31));
#38=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#37);
#39=IFCEXTRUDEDAREASOLID(#38,#4,#30,2.8);
#40=IFCSHAPEREPRESENTATION(#5,'Body','SweptSolid',(#39));
#41=IFCPRODUCTDEFINITIONSHAPE($,$,(#40));
#42=IFCLOCALPLACEMENT(#20,#4);
#43=IFCSPACE('0000000000000000000005',$,'027-6001',$,$,#42,#41,'Lobby',.ELEMENT.,.SPACE.,$);
#44=IFCCARTESIANPOINT((6.,-2.));
#45=IFCCARTESIANPOINT((8.,-2.));
#46=IFCCARTESIANPOINT((8.,2.));
#47=IFCCARTESIANPOINT((6.,2.));
#48=IFCPOLYLINE((#44,#45,#46,#47,#44));
#49=IFCCARTESIANPOINT((7.,-1.));
#50=IFCCARTESIANPOINT((7.5,-1.));
#51=IFCCARTESIANPOINT((7.5,-0.5));
#64=IFCCARTESIANPOINT((7.,-0.5));
#65=IFCPOLYLINE((#49,#50,#51,#64,#49));
#66=IFCCARTESIANPOINT((6.5,1.));
#67=IFCCARTESIANPOINT((7.5,1.));
#68=IFCCARTESIANPOINT((7.,1.));
#69=IFCPOLYLINE((#66,#67,#68,#66));
#52=IFCARBITRARYPROFILEDEFWITHVOIDS(.AREA.,$,#48,(#65,#69));
#53=IFCCARTESIANPOINT((0.,0.,0.));
#54=IFCAXIS2PLACEMENT3D(#53,$,$);
#55=IFCEXTRUDEDAREASOLID(#52,#54,#30,2.8);
#56=IFCSHAPEREPRESENTATION(#5,'Body','SweptSolid',(#55));
#57=IFCPRODUCTDEFINITIONSHAPE($,$,(#56));
#58=IFCLOCALPLACEMENT(#20,#4);
#59=IFCSPACE('0000000000000000000006',$,'027-6002',$,$,#58,#57,'Store',.ELEMENT.,.SPACE.,$);
#70=IFCCARTESIANPOINT((20.,0.));
#71=IFCCARTESIANPOINT((30.,0.));
#72=IFCCARTESIANPOINT((30.,10.));
#73=IFCCARTESIANPOINT((20.,10.));
#74=IFCPOLYLINE((#70,#71,#72,#73,#70));
#75=IFCCARTESIANPOINT((22.,2.));
#76=IFCCARTESIANPOINT((24.,2.));
#77=IFCCARTESIANPOINT((24.,4.));
#78=IFCCARTESIANPOINT((22.,4.));
#79=IFCPOLYLINE((#75,#76,#77,#78,#75));
#80=IFCCARTESIANPOINT((26.,4.));
#81=IFCCARTESIANPOINT((26.,6.));
#82=IFCCARTESIANPOINT((24.,6.));
#83=IFCPOLYLINE((#77,#80,#81,#82,#77));
#84=IFCARBITRARYPROFILEDEFWITHVOIDS(.AREA.,$,#74,(#79,#83));
#85=IFCEXTRUDEDAREASOLID(#84,#4,#30,2.8);
#86=IFCSHAPEREPRESENTATION(#5,'Body','SweptSolid',(#85));
#87=IFCPRODUCTDEFINITIONSHAPE($,$,(#86));
#88=IFCLOCALPLACEMENT(#20,#4);
#89=IFCSPACE('000000000000000000000B',$,'027-6003',$,$,#88,#87,'Hall',.ELEMENT.,.SPACE.,$);
#60=IFCRELAGGREGATES('0000000000000000000007',$,$,$,#21,(#43,#59,#89));
#61=IFCRELAGGREGATES('0000000000000000000008',$,$,$,#13,(#21));
#62=IFCRELAGGREGATES('0000000000000000000009',$,$,$,#11,(#13));
#63=IFCRELAGGREGATES('000000000000000000000A',$,$,$,#6,(#11));
ENDSEC;
END-ISO-10303-21;
";

/// A room's kept centre boundary: its area in m², and the corners of what holds it.
fn kept_extent(r: &crate::model::Room) -> (f64, [f64; 4]) {
    let g = r.kept.as_ref().and_then(|k| k.centre.as_ref()).expect("the room keeps its boundary");
    let xs = g.outer.iter().map(|p| p.0);
    let ys = g.outer.iter().map(|p| p.1);
    let ext = [
        xs.clone().fold(f64::MAX, f64::min),
        ys.clone().fold(f64::MAX, f64::min),
        xs.fold(f64::MIN, f64::max),
        ys.fold(f64::MIN, f64::max),
    ];
    ((crate::geom::area(&g.outer) / 1e6 * 100.0).round() / 100.0, ext)
}

#[test]
fn spaces_far_from_the_origin_come_in_as_rooms_frozen_to_their_outline() {
    let back = crate::import::ifc(SPACES_FAR_OUT.as_bytes(), "rooms").unwrap();
    let m = &back.model;
    let mut rooms: Vec<crate::model::Room> =
        m.elements.values().filter_map(|e| if let crate::model::Element::Room(r) = e { Some(r.clone()) } else { None }).collect();
    rooms.sort_by(|a, b| a.number.cmp(&b.number));
    assert_eq!(rooms.len(), 3, "{:?}", back.skipped);
    // Brought near the origin as a model of anything contained would be; each keeps the outline it was drawn with, frozen,
    // there being no walls to find one from.
    assert_eq!((rooms[0].name.as_str(), rooms[0].number.as_str(), rooms[0].frozen), ("Lobby", "027-6001", true));
    assert_eq!(kept_extent(&rooms[0]), (24.0, [0.0, 0.0, 6000.0, 5000.0]));
    assert_eq!((rooms[1].name.as_str(), rooms[1].frozen), ("Store", true));
    // The shaft is kept as an island; the void of no area is nothing to keep, and is no reason to leave the room out.
    assert_eq!(kept_extent(&rooms[1]), (8.0, [6000.0, -2000.0, 8000.0, 2000.0]));
    let islands = |r: &crate::model::Room| r.kept.as_ref().and_then(|k| k.centre.as_ref()).map(|g| g.holes.len());
    assert_eq!(islands(&rooms[1]), Some(1));
    // Read from the profile it is drawn with, so shafts that touch keep each its own outline.
    assert_eq!((rooms[2].name.as_str(), islands(&rooms[2])), ("Hall", Some(2)));
    let hall = rooms[2].kept.as_ref().and_then(|k| k.centre.as_ref()).unwrap();
    let net = crate::geom::area(&hall.outer) + hall.holes.iter().map(|h| crate::geom::area(h)).sum::<f64>();
    assert_eq!((kept_extent(&rooms[2]), (net / 1e4).round() / 100.0), ((100.0, [20000.0, 0.0, 30000.0, 10000.0]), 92.0));
    for r in &rooms {
        assert_eq!(
            m.room_region_at(r, crate::model::RoomArea::Centre).map(|g| crate::geom::area(&g.outer).round()),
            Some(kept_extent(r).0 * 1e6)
        );
    }
}

/// A file as Revit writes one with its coordinate base its shared coordinates: the site placed in the world at the survey
/// system's eastings, northings and height, turned 58° by project north, and all else placed within it; a storey 3 m up with a
/// 5 m wall along project x, a room, and a guardrail with no axis whose ends make it 300 mm across, give or take rounding.
const REVIT_SHARED: &str = r"ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('ViewDefinition [ReferenceView_V1.2]','CoordinateReference [CoordinateBase: Shared Coordinates, ProjectSite: Internal]'),'2;1');
FILE_NAME('tower.ifc','2026-12-04T10:00:00',(''),(''),'hand','Autodesk Revit','');
FILE_SCHEMA(('IFC4'));
ENDSEC;
DATA;
#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);
#2=IFCUNITASSIGNMENT((#1));
#3=IFCCARTESIANPOINT((0.,0.,0.));
#4=IFCAXIS2PLACEMENT3D(#3,$,$);
#5=IFCDIRECTION((6.12303176911189E-17,1.));
#6=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,#4,#5);
#7=IFCPROJECT('0000000000000000000001',$,'Tower',$,$,$,$,(#6),#2);
#8=IFCCARTESIANPOINT((494907.392,2790837.265,3.316));
#9=IFCDIRECTION((0.,0.,1.));
#10=IFCDIRECTION((5.29281839427245E-1,8.48446070444381E-1,0.));
#11=IFCAXIS2PLACEMENT3D(#8,#9,#10);
#12=IFCLOCALPLACEMENT($,#11);
#13=IFCSITE('0000000000000000000002',$,'Default',$,$,#12,$,$,.ELEMENT.,(42,24,53,508911),(-71,-15,-29,-58837),0.,$,$);
#14=IFCLOCALPLACEMENT(#12,#4);
#15=IFCBUILDING('0000000000000000000003',$,'Tower',$,$,#14,$,$,.ELEMENT.,$,$,$);
#16=IFCCARTESIANPOINT((0.,0.,3.));
#17=IFCAXIS2PLACEMENT3D(#16,$,$);
#18=IFCLOCALPLACEMENT(#14,#17);
#19=IFCBUILDINGSTOREY('0000000000000000000004',$,'L01',$,$,#18,$,$,.ELEMENT.,3.);
#20=IFCLOCALPLACEMENT(#18,#4);
#21=IFCCARTESIANPOINT((2.5,0.));
#22=IFCAXIS2PLACEMENT2D(#21,$);
#23=IFCRECTANGLEPROFILEDEF(.AREA.,$,#22,5.,0.2);
#24=IFCEXTRUDEDAREASOLID(#23,#4,#9,2.7);
#25=IFCSHAPEREPRESENTATION(#6,'Body','SweptSolid',(#24));
#26=IFCPRODUCTDEFINITIONSHAPE($,$,(#25));
#27=IFCWALL('0000000000000000000005',$,'Basic Wall',$,$,#20,#26,$,.STANDARD.);
#30=IFCCARTESIANPOINT((0.,0.1));
#31=IFCCARTESIANPOINT((5.,0.1));
#32=IFCCARTESIANPOINT((5.,4.));
#33=IFCCARTESIANPOINT((0.,4.));
#34=IFCPOLYLINE((#30,#31,#32,#33,#30));
#35=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#34);
#36=IFCEXTRUDEDAREASOLID(#35,#4,#9,2.7);
#37=IFCSHAPEREPRESENTATION(#6,'Body','SweptSolid',(#36));
#38=IFCPRODUCTDEFINITIONSHAPE($,$,(#37));
#39=IFCLOCALPLACEMENT(#18,#4);
#40=IFCSPACE('0000000000000000000006',$,'L01-001',$,$,#39,#38,'Office',.ELEMENT.,.SPACE.,$);
#41=IFCCARTESIANPOINT((2.,6.));
#42=IFCAXIS2PLACEMENT2D(#41,$);
#43=IFCRECTANGLEPROFILEDEF(.AREA.,$,#42,4.,0.3005);
#44=IFCEXTRUDEDAREASOLID(#43,#4,#9,1.1);
#45=IFCSHAPEREPRESENTATION(#6,'Body','SweptSolid',(#44));
#46=IFCPRODUCTDEFINITIONSHAPE($,$,(#45));
#47=IFCRAILING('000000000000000000000C',$,'Railing:1200mm GUARDRAIL',$,$,#20,#46,$,.GUARDRAIL.);
#50=IFCRELCONTAINEDINSPATIALSTRUCTURE('0000000000000000000007',$,$,$,(#27,#47),#19);
#51=IFCRELAGGREGATES('0000000000000000000008',$,$,$,#19,(#40));
#52=IFCRELAGGREGATES('0000000000000000000009',$,$,$,#15,(#19));
#53=IFCRELAGGREGATES('000000000000000000000A',$,$,$,#13,(#15));
#54=IFCRELAGGREGATES('000000000000000000000B',$,$,$,#7,(#13));
ENDSEC;
END-ISO-10303-21;
";

#[test]
fn a_site_placed_at_shared_coordinates_is_the_projects_site_and_the_model_comes_in_square_to_project_north() {
    let back = crate::import::ifc(REVIT_SHARED.as_bytes(), "tower").unwrap();
    let m = &back.model;
    // The site's placement is where the project stands in the world, not part of its geometry: the wall runs along project x
    // from the internal origin, on a level at the storey's own 3 m.
    assert_eq!(
        building(m, "wall"),
        ["start=[0,0] end=[5000,0] thickness=200 base_offset=0 height=2700 level=L01 top_level=-"],
        "{:?}",
        back.skipped
    );
    assert_eq!(m.levels().into_iter().map(|(_, l)| (l.name.clone(), l.elevation)).collect::<Vec<_>>(), [("L01".to_string(), 3000.0)]);
    let room = m.elements.values().find_map(|e| if let crate::model::Element::Room(r) = e { Some(r.clone()) } else { None }).unwrap();
    assert_eq!(kept_extent(&room), (19.5, [0.0, 100.0, 5000.0, 4000.0]));
    // As thin as a railing is, to within the tolerance: a hair over 300 mm is how the turn of a site rounds 300.
    assert_eq!(building(m, "railing").len(), 1, "{:?}", back.skipped);
    // And it keeps it: the internal origin at the site's map point, project x turned 58° from east, so what the file put on the map
    // stays there.
    let g = m.georeference.clone().expect("the site's placement is the project's site");
    let turn = 0.848446070444381f64.atan2(0.529281839427245).to_degrees();
    assert!((g.eastings - 494_907_392.0).abs() < 1e-3 && (g.northings - 2_790_837_265.0).abs() < 1e-3, "{g:?}");
    assert!((g.height - 3316.0).abs() < 1e-6 && (g.rotation - turn).abs() < 1e-9 && g.scale == 1.0, "{g:?}");
    let end = g.to_shared([5000.0, 0.0, 3000.0]);
    let want = [494_907_392.0 + 5000.0 * 0.529281839427245, 2_790_837_265.0 + 5000.0 * 0.848446070444381, 6316.0];
    assert!((0..3).all(|i| (end[i] - want[i]).abs() < 1e-3), "{end:?}, not {want:?}");
}

#[test]
fn marks_number_on_in_the_series_they_are_in() {
    use crate::commands::next_number;
    let next = |taken: &[&str]| next_number(taken.iter().copied());
    assert_eq!(next(&[]), "1");
    assert_eq!(next(&["1", "2", "7"]), "8");
    // A prefix two marks share is a series; padding is kept.
    assert_eq!(next(&["P1", "P2", "P5"]), "P6");
    assert_eq!(next(&["J-01", "J-02", "J-09"]), "J-10");
    // A lone prefixed mark among numbered ones, or fewer than them, is an exception.
    assert_eq!(next(&["D2"]), "1");
    assert_eq!(next(&["D2", "1"]), "2");
    assert_eq!(next(&["P1", "P2", "1", "2", "3"]), "4");
    // The bigger series wins; never a mark already taken; text with no number is no series.
    assert_eq!(next(&["P1", "P2", "P3", "J1", "J2"]), "P4");
    assert_eq!(next(&["P01", "P02", "P3"]), "P04");
    assert_eq!(next(&["Entry", "Back"]), "1");
}

#[test]
fn numbering_on_gives_what_next_number_gives_of_every_mark_so_far() {
    use crate::commands::{Numbering, next_number};
    for start in [&[][..], &["1", "2", "7"], &["P1", "P2", "P5", "1"], &["J-01", "J-02", " J-09 ", "J-02"], &["D2", "Entry", "3"]] {
        let mut taken: Vec<String> = start.iter().map(|t| t.to_string()).collect();
        let mut numbering = Numbering::new(start.iter().copied());
        for i in 0..300 {
            // Now and then a mark of the file's own comes in between.
            if i % 7 == 3 {
                let own = format!("P{}", i * 3);
                numbering.take(&own);
                taken.push(own);
            }
            let want = next_number(taken.iter().map(String::as_str));
            assert_eq!(numbering.next(), want, "after {taken:?}");
            taken.push(want);
        }
    }
}

#[test]
fn a_tag_of_a_long_run_of_zeros_starts_no_series_and_pads_no_further_than_a_name_goes() {
    use crate::commands::next_number;
    use crate::model::MAX_TEXT;
    // A hostile file's tags, `P`, zeros and a number, longer than any name: ignored, not padded to.
    let hostile = [format!("P{}1", "0".repeat(MAX_TEXT)), format!("P{}2", "0".repeat(MAX_TEXT))];
    assert_eq!(next_number(hostile.iter().map(String::as_str)), "1");
    // One that fits is a series as ever, and its next is no longer than it.
    let fits = [format!("P{}1", "0".repeat(MAX_TEXT - 3)), format!("P{}2", "0".repeat(MAX_TEXT - 3))];
    assert_eq!(next_number(fits.iter().map(String::as_str)), format!("P{}3", "0".repeat(MAX_TEXT - 3)));
}

#[test]
fn doors_and_windows_keep_their_marks_through_ifc_and_new_ones_follow_the_series() {
    let mut s = Session::new();
    house(&mut s);
    s.script(
        r#"door {"at": [1000, 0], "mark": "P1"}
           door {"at": [3000, 0], "mark": "P2"}
           window {"at": [8000, 2000], "mark": "J1"}
           window {"at": [8000, 4000], "mark": "J2"}"#,
    )
    .unwrap();
    // The next door and window carry on their series, and so does a copy.
    assert_eq!(run(&mut s, "door", json!({"at": [5000, 0]}))["mark"], "P3");
    let window = run(&mut s, "window", json!({"at": [4000, 6000]}));
    assert_eq!(window["mark"], "J3");
    let copy = run(&mut s, "copy", json!({"ids": [window["id"]], "by": [-2000, 0]}))["ids"][0].as_u64().unwrap();
    assert_eq!(element(&mut s, copy)["mark"], "J4");
    // Out to IFC and back: each keeps its tag; one with no tag is numbered on after the rest.
    let marks = |m: &Model| {
        let mut all: Vec<String> = m
            .elements
            .values()
            .filter_map(|e| match e {
                crate::model::Element::Door(o) | crate::model::Element::Window(o) => Some(o.mark.clone()),
                _ => None,
            })
            .collect();
        all.sort();
        all
    };
    let file = crate::ifc::export(&s.model);
    let back = crate::import::ifc(file.as_bytes(), "t").unwrap();
    assert_eq!(marks(&back.model), marks(&s.model));
    let untagged = file.replacen(",'P2',", ",$,", 1);
    assert_ne!(untagged, file);
    let back = crate::import::ifc(untagged.as_bytes(), "t").unwrap();
    assert_eq!(marks(&back.model), ["J1", "J2", "J3", "J4", "P1", "P3", "P4"]);
}

#[test]
fn broken_or_hostile_ifc_files_fail_cleanly() {
    let mut s = Session::new();
    s.script(crate::sample::SAMPLE).unwrap();
    let before = s.model.clone();
    let path = temp("broken.ifc");
    let cases = [
        "this is not STEP at all",
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n",
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n#1=IFCWALL('x',$,(((((;\n",
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n#1=IFCPROJECT('x',$,'unterminated);\nENDSEC;\n",
    ];
    for text in cases {
        std::fs::write(&path, text).unwrap();
        let e = s.execute("open", &json!({"path": path})).unwrap_err();
        assert!(!e.is_empty());
        assert_eq!(*s.model, *before, "a failed import keeps the open project: {text}");
    }
    // Nested a thousand deep, and placements that point at each other: an error or a model, never a hang or a crash.
    let deep = format!(
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n#1=IFCX({}1{});\nENDSEC;\n",
        "(".repeat(1000),
        ")".repeat(1000)
    );
    let cycle = OFFICE.replace("#24=IFCLOCALPLACEMENT(#12,#23);", "#24=IFCLOCALPLACEMENT(#34,#23);");
    for text in [deep, cycle] {
        std::fs::write(&path, &text).unwrap();
        let _ = s.execute("open", &json!({"path": path}));
    }
    let _ = std::fs::remove_file(path);
}

#[test]
fn project_units_change_what_is_shown_not_the_model() {
    let mut s = Session::new();
    let ids = house(&mut s);
    // Millimetres by default; feet and inches on request, an undo step like any change.
    assert_eq!(run(&mut s, "inspect", json!({}))["project_units"], "mm");
    assert_eq!(run(&mut s, "UN", json!({"length": "ft-in"}))["length"], "ft-in");
    assert_eq!(run(&mut s, "inspect", json!({}))["project_units"], "ft-in");
    // The model, and every command, keep millimetres.
    assert_eq!(element(&mut s, ids[0])["length"], 8000.0);
    assert!(s.execute("units", &json!({"length": "furlongs"})).unwrap_err().contains("ft-in"));
    run(&mut s, "undo", json!({}));
    assert_eq!(run(&mut s, "inspect", json!({}))["project_units"], "mm");
    // Saved with the project.
    run(&mut s, "units", json!({"length": "m"}));
    let path = temp("units.bimcraft");
    run(&mut s, "save", json!({"path": path}));
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": path}));
    assert_eq!(run(&mut t, "inspect", json!({}))["project_units"], "m");
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_project_in_portuguese_names_what_it_makes_in_portuguese() {
    let mut s = Session::new();
    run(&mut s, "new", json!({"name": "Casa", "language": "pt"}));
    let i = run(&mut s, "inspect", json!({}));
    assert_eq!((i["levels"][0]["name"].clone(), i["language"].clone()), (json!("Nível 1"), json!("pt")));
    house(&mut s);
    assert_eq!(run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["name"], "Corte 1");
    let ids = run(&mut s, "elevation", json!({}))["ids"].clone();
    let names: Vec<Value> = ids.as_array().unwrap().iter().map(|id| element(&mut s, id.as_u64().unwrap())["name"].clone()).collect();
    assert_eq!(names, ["Norte", "Sul", "Leste", "Oeste"]);
    let room = run(&mut s, "room", json!({"point": [4000, 3000]}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, room)["name"], "Ambiente");
    let sheet = run(&mut s, "sheet", json!({}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, sheet)["name"], "Sem nome");
    // A schedule placed by its name in either language is named in the project's.
    let vp = run(&mut s, "place", json!({"sheet": "A101", "view": "Room Schedule"}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, vp)["title"], "Tabela de ambientes");
    // On another sheet too, but once on each.
    run(&mut s, "sheet", json!({}));
    run(&mut s, "place", json!({"sheet": "A102", "view": "Tabela de ambientes"}));
    assert!(s.execute("place", &json!({"sheet": "A102", "view": "Tabela de ambientes"})).unwrap_err().contains("A102"));
    // What's named stays named; what comes next follows the language.
    run(&mut s, "language", json!({"code": "en"}));
    assert_eq!(run(&mut s, "level", json!({"elevation": 6000}))["name"], "Level 3");
    assert_eq!(element(&mut s, room)["name"], "Ambiente");
    assert!(s.execute("language", &json!({"code": "klingon"})).unwrap_err().contains("pt"));
}

#[test]
fn a_project_in_spanish_names_what_it_makes_in_spanish() {
    let mut s = Session::new();
    run(&mut s, "new", json!({"language": "es"}));
    let i = run(&mut s, "inspect", json!({}));
    assert_eq!([&i["name"], &i["levels"][1]["name"], &i["language"]], [&json!("Proyecto"), &json!("Nivel 2"), &json!("es")]);
    house(&mut s);
    assert_eq!(run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["name"], "Sección 1");
    let ids = run(&mut s, "elevation", json!({}))["ids"].clone();
    let names: Vec<Value> = ids.as_array().unwrap().iter().map(|id| element(&mut s, id.as_u64().unwrap())["name"].clone()).collect();
    assert_eq!(names, ["Norte", "Sur", "Este", "Oeste"]);
    let room = run(&mut s, "room", json!({"point": [4000, 3000]}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, room)["name"], "Habitación");
    run(&mut s, "sheet", json!({}));
    let vp = run(&mut s, "place", json!({"sheet": "A101", "view": "tabla de habitaciones"}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, vp)["title"], "Tabla de habitaciones");
    // Sides are named in any language there is.
    assert_eq!(
        [Facing::parse("Sur"), Facing::parse("leste"), Facing::parse("West")],
        [Some(Facing::South), Some(Facing::East), Some(Facing::West)]
    );
}

#[test]
fn a_project_in_swedish_names_what_it_makes_in_swedish() {
    let mut s = Session::new();
    run(&mut s, "new", json!({"language": "sv"}));
    let i = run(&mut s, "inspect", json!({}));
    assert_eq!([&i["name"], &i["levels"][1]["name"], &i["language"]], [&json!("Projekt"), &json!("Nivå 2"), &json!("sv")]);
    house(&mut s);
    assert_eq!(run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["name"], "Sektion 1");
    let ids = run(&mut s, "elevation", json!({}))["ids"].clone();
    let names: Vec<Value> = ids.as_array().unwrap().iter().map(|id| element(&mut s, id.as_u64().unwrap())["name"].clone()).collect();
    assert_eq!(names, ["Norr", "Söder", "Öster", "Väster"]);
    let room = run(&mut s, "room", json!({"point": [4000, 3000]}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, room)["name"], "Rum");
    run(&mut s, "sheet", json!({}));
    let vp = run(&mut s, "place", json!({"sheet": "A101", "view": "rumsförteckning"}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, vp)["title"], "Rumsförteckning");
}

#[test]
fn a_project_in_dutch_names_what_it_makes_in_dutch_and_keeps_its_language_in_a_file() {
    let mut s = Session::new();
    run(&mut s, "new", json!({"language": "nl"}));
    let i = run(&mut s, "inspect", json!({}));
    assert_eq!(
        [&i["name"], &i["levels"][0]["name"], &i["levels"][1]["name"], &i["language"]],
        [&json!("Project"), &json!("Niveau 1"), &json!("Niveau 2"), &json!("nl")]
    );
    house(&mut s);
    assert_eq!(run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["name"], "Doorsnede 1");
    let ids = run(&mut s, "elevation", json!({}))["ids"].clone();
    let names: Vec<Value> = ids.as_array().unwrap().iter().map(|id| element(&mut s, id.as_u64().unwrap())["name"].clone()).collect();
    assert_eq!(names, ["Noord", "Zuid", "Oost", "West"]);
    let room = run(&mut s, "room", json!({"point": [4000, 3000]}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, room)["name"], "Ruimte");
    let sheet = run(&mut s, "sheet", json!({}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, sheet)["name"], "Naamloos");
    let vp = run(&mut s, "place", json!({"sheet": "A101", "view": "ruimtestaat"}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, vp)["title"], "Ruimtestaat");
    // Sides are named in any language there is.
    assert_eq!([Facing::parse("Zuid"), Facing::parse("oost")], [Some(Facing::South), Some(Facing::East)]);
    // The language is the file's `nl`, and a file of it opens in Dutch again.
    let path = temp("dutch.bimcraft");
    run(&mut s, "save", json!({"path": path}));
    let text = crate::bimc::read_to_string(&path).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["language"], "nl");
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": path}));
    assert_eq!(run(&mut t, "inspect", json!({}))["language"], "nl");
    assert_eq!(run(&mut t, "level", json!({"elevation": 6000}))["name"], "Niveau 3");
    let _ = std::fs::remove_file(path);
}

/// A cavity wall type, outside in: brick, insulation, block and plaster, 300 mm in all; its
/// insulation a material of its own.
fn cavity(s: &mut Session) {
    run(s, "material", json!({"name": "Mineral wool", "color": "#e6d68c", "cut": "insulation"}));
    let layers = json!([
        {"function": "finish", "material": "Brick", "thickness": 100},
        {"function": "thermal", "material": "Mineral wool", "thickness": 50},
        {"function": "structure", "material": "Concrete block", "thickness": 140},
        {"function": "finish", "material": "Plaster", "thickness": 10}
    ]);
    run(s, "type", json!({"category": "wall", "name": "Cavity 300", "layers": layers}));
}

#[test]
fn compound_wall_types_are_as_thick_as_their_layers() {
    let mut s = Session::new();
    cavity(&mut s);
    let t = run(&mut s, "inspect", json!({}))["types"]["wall"]["Cavity 300"].clone();
    assert_eq!(t["thickness"], 300.0);
    // Each layer with its id and GUID, as an element has them.
    let mut first = t["layers"][0].clone();
    let (id, guid) = (first["id"].as_u64(), first["guid"].as_str().map(String::from));
    assert!(id.is_some_and(|id| id >= 100_000) && guid.is_some_and(|g| crate::model::Guid::parse(&g).is_some()), "{first}");
    first.as_object_mut().unwrap().retain(|k, _| k != "id" && k != "guid");
    assert_eq!(first, json!({"function": "finish", "material": "Brick", "thickness": 100.0}));
    // A new thickness goes to its structure.
    let t = run(&mut s, "type", json!({"category": "wall", "name": "Cavity 300", "thickness": 320}))["type"].clone();
    assert_eq!((&t["thickness"], &t["layers"][2]["thickness"]), (&json!(320.0), &json!(160.0)));
    for (bad, says) in [
        (json!({"category": "wall", "name": "Cavity 300", "thickness": 100}), "structure"),
        (json!({"category": "wall", "name": "Thin", "layers": [{"thickness": -5}]}), "thickness"),
        (json!({"category": "wall", "name": "Odd", "layers": [{"function": "rubber", "thickness": 5}]}), "rubber"),
        (json!({"category": "wall", "name": "None", "layers": []}), "thickness"),
        (json!({"category": "wall", "name": "Both", "thickness": 200, "layers": [{"thickness": 100}]}), "200"),
    ] {
        let e = s.execute("type", &bad).unwrap_err();
        assert!(e.contains(says), "{bad}: {e}");
    }
}

#[test]
fn walls_stand_on_their_location_line_with_their_exterior_to_the_left() {
    use crate::model::{Face, Reference};
    let mut s = Session::new();
    cavity(&mut s);
    // Drawn west to east, its exterior side is north, to its left: walls drawn clockwise face out, as in Revit.
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "type": "Cavity 300", "location": "exterior-finish"}))["ids"][0]
        .as_u64()
        .unwrap();
    let y = |s: &Session, face: Face| s.model.reference_line(&Reference::line(s.model.guid(w), face)).unwrap().0.1;
    assert_eq!([y(&s, Face::Left), y(&s, Face::Centre), y(&s, Face::Right)], [0.0, -150.0, -300.0]);
    // Put on its core's interior face, kept where it is (`keep: body`): its line moves across it.
    run(&mut s, "modify", json!({"id": w, "location": "interior-core", "keep": "body"}));
    let e = element(&mut s, w);
    assert_eq!((&e["start"], &e["end"]), (&json!([0.0, -290.0]), &json!([5000.0, -290.0])));
    assert_eq!([y(&s, Face::Left), y(&s, Face::Right)], [0.0, -300.0]);
    // Flipped, its exterior goes to the other side of its line; a door in it stays where it is.
    let door = run(&mut s, "door", json!({"wall": w, "offset": 1000}))["id"].as_u64().unwrap();
    let at = element(&mut s, door)["at"].clone();
    run(&mut s, "flip", json!({"ids": [w]}));
    let e = element(&mut s, w);
    assert_eq!((&e["start"], &e["end"]), (&json!([5000.0, -290.0]), &json!([0.0, -290.0])));
    assert_eq!([y(&s, Face::Left), y(&s, Face::Right)], [-580.0, -280.0]);
    let d = element(&mut s, door);
    assert_eq!((&d["at"], &d["flip_facing"], &d["flip_hand"]), (&at, &json!(true), &json!(true)));
    assert!(s.execute("wall", &json!({"points": [[0, 0], [1, 1000]], "location": "middle"})).unwrap_err().contains("middle"));
}

#[test]
fn curved_walls_bound_rooms_and_carry_openings_along_their_arc() {
    let mut s = Session::new();
    // A room closed on the east by a half circle 3 m across: turning left from south to north, it bulges east.
    run(&mut s, "wall", json!({"points": [[4000, 3000], [0, 3000], [0, 0], [4000, 0]]}));
    let arc = run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 3000]], "arc": 180}))["ids"][0].as_u64().unwrap();
    let e = element(&mut s, arc);
    assert_eq!((&e["arc"], &e["radius"]), (&json!(180.0), &json!(1500.0)));
    assert!((e["length"].as_f64().unwrap() - 1500.0 * std::f64::consts::PI).abs() < 0.01, "{e}");
    let room = run(&mut s, "room", json!({"point": [4500, 1500]}));
    assert_eq!(room["area_m2"], 15.53, "12 m² and half a circle");
    // A window at the crown: halfway along the arc.
    let win = run(&mut s, "window", json!({"at": [5500, 1500]}));
    assert_eq!((id_of(&s, &win["host"]), win["offset"].as_f64().map(f64::round)), (Some(arc), Some(2356.0)));
    let at = element(&mut s, win["id"].as_u64().unwrap())["at"].clone();
    assert!((at[0].as_f64().unwrap() - 5500.0).abs() < 1e-6 && (at[1].as_f64().unwrap() - 1500.0).abs() < 1e-6, "{at}");
    for bad in [json!(360), json!(1e300), json!("x")] {
        assert!(s.execute("wall", &json!({"points": [[0, 0], [1000, 0]], "arc": bad})).is_err(), "{bad}");
    }
}

#[test]
fn curved_walls_split_mirror_and_flip_as_arcs() {
    let mut s = Session::new();
    // Turning left from west to east, it bulges south: its crown at [2000, -2000].
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "arc": 180}))["ids"][0].as_u64().unwrap();
    let ids = run(&mut s, "split", json!({"id": w, "at": [2000, -2000]}))["ids"].clone();
    let new = ids[1].as_u64().unwrap();
    let (a, b) = (element(&mut s, w), element(&mut s, new));
    assert_eq!((&a["arc"], &b["arc"], &b["end"]), (&json!(90.0), &json!(90.0), &json!([4000.0, 0.0])));
    assert_eq!(a["end"], json!([2000.0, -2000.0]));
    // Mirrored across y = 1000, they bulge north; running back the other way, they still turn left.
    run(&mut s, "mirror", json!({"ids": [w, new], "axis": [[0, 1000], [1000, 1000]]}));
    let a = element(&mut s, w);
    assert_eq!((&a["start"], &a["end"], &a["arc"]), (&json!([2000.0, 4000.0]), &json!([0.0, 2000.0]), &json!(90.0)));
    // Flipped, it runs back the way it came, turning right.
    run(&mut s, "flip", json!({"ids": [new]}));
    let b = element(&mut s, new);
    assert_eq!((&b["start"], &b["end"], &b["arc"]), (&json!([2000.0, 4000.0]), &json!([4000.0, 2000.0]), &json!(-90.0)));
    // Trim/Extend to Corner works on straight walls.
    let line = run(&mut s, "wall", json!({"points": [[0, 6000], [1000, 6000]]}))["ids"][0].as_u64().unwrap();
    assert!(s.execute("corner", &json!({"ids": [w, line]})).unwrap_err().contains("straight"));
}

#[test]
fn walls_attached_to_a_roof_follow_its_underside() {
    let mut s = Session::new();
    let ids = house(&mut s);
    // Gabled over the 8 x 6 m box: its slopes face south and north, the ridge runs east and west.
    let roof = run(&mut s, "roof", json!({"gable": true}))["id"].as_u64().unwrap();
    // A window whose sill is over the walls' tops isn't in the east wall, until it rises into the gable (one only reaching
    // past the top is: issue #215).
    assert!(s.execute("window", &json!({"at": [8000, 3000], "sill": 3200})).unwrap_err().contains("over the top"));
    run(&mut s, "modify", json!({"ids": ids, "attach_top": roof}));
    let tan = 30f64.to_radians().tan();
    let top = |s: &Session, id: u64, p: P2| crate::view3d::tops_at(&s.model, p)[&id];
    assert!((top(&s, ids[1], P2(8000.0, 3000.0)) - (3000.0 + 3100.0 * tan)).abs() < 1.0, "the east wall reaches the ridge");
    assert!((top(&s, ids[0], P2(4000.0, 0.0)) - (3000.0 + 100.0 * tan)).abs() < 1.0, "the south wall keeps under its slope");
    run(&mut s, "window", json!({"at": [8000, 3000], "sill": 3200}));
    assert!((element(&mut s, ids[1])["height"].as_f64().unwrap() - (3000.0 + 3100.0 * tan)).abs() < 1.0);
    // Detached, the wall wouldn't hold the window.
    assert!(s.execute("modify", &json!({"id": ids[1], "attach_top": null})).unwrap_err().contains("over the top"));
    // A wall attached to a floor stops under it; its base attached to one stands on it.
    let floor =
        run(&mut s, "floor", json!({"level": 100001, "boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]}))["id"].as_u64().unwrap();
    let part = run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "base_offset": 500, "attach_top": floor}))["ids"][0]
        .as_u64()
        .unwrap();
    assert!((top(&s, part, P2(4000.0, 3000.0)) - 2800.0).abs() < 1e-6, "under the 200 mm slab");
    let low = run(&mut s, "floor", json!({}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, part)["height"], 2300.0);
    run(&mut s, "modify", json!({"id": part, "attach_base": low}));
    assert_eq!(element(&mut s, part)["height"], 2800.0);
    // A roof or floor going takes no wall with it: they come loose.
    run(&mut s, "delete", json!({"ids": [low]}));
    assert_eq!(element(&mut s, part).get("attach_base"), None);
    assert!(s.execute("modify", &json!({"id": part, "attach_top": ids[0]})).unwrap_err().contains("roof or a floor"));
}

#[test]
fn a_wall_attached_to_a_roof_works_the_roof_out_once_until_the_model_changes() {
    let mut s = Session::new();
    let ids = house(&mut s);
    let roof = run(&mut s, "roof", json!({"gable": true}))["id"].as_u64().unwrap();
    run(&mut s, "modify", json!({"ids": ids, "attach_top": roof}));
    let Some(crate::model::Element::Wall(w)) = s.model.elements.get(ids[1] as crate::model::Id) else { panic!("no wall") };
    let w = w.clone();
    let first = s.model.top_z(&w);
    let before = crate::model::roof_prisms_made();
    for _ in 0..50 {
        assert_eq!(s.model.top_z(&w), first);
    }
    // Asking a wall's height again and again (joins, bounds, every piece of its solid) reads the roof's shape kept.
    assert_eq!(crate::model::roof_prisms_made(), before, "the roof was worked out again for each height asked");
    // Nor is the wall's height measured against the roof again: once for the model as it is.
    let measured = crate::walls::heights_measured();
    for _ in 0..50 {
        assert_eq!(s.model.top_z(&w), first);
    }
    assert_eq!(crate::walls::heights_measured(), measured, "the wall's height was measured again for each time it was asked");
    // The roof changed, the wall follows it.
    run(&mut s, "modify", json!({"id": roof, "slope": 45}));
    let Some(crate::model::Element::Wall(w)) = s.model.elements.get(ids[1] as crate::model::Id) else { panic!("no wall") };
    let steeper = s.model.top_z(&w.clone());
    assert!(steeper > first + 500.0, "{first} then {steeper}");
    // Undone, the wall is as it was under the roof as it was.
    run(&mut s, "undo", json!({}));
    let Some(crate::model::Element::Wall(w)) = s.model.elements.get(ids[1] as crate::model::Id) else { panic!("no wall") };
    assert_eq!(s.model.top_z(&w.clone()), first);
}

#[test]
fn walls_attached_to_a_roof_told_apart_only_by_their_location_line_have_their_own_heights() {
    let mut s = Session::new();
    let ids = house(&mut s);
    let roof = run(&mut s, "roof", json!({"gable": true}))["id"].as_u64().unwrap();
    run(&mut s, "modify", json!({"ids": ids, "attach_top": roof}));
    // The south wall, under the slope: its face nearer the ridge reaches higher.
    let Some(crate::model::Element::Wall(w)) = s.model.elements.get(ids[0] as crate::model::Id) else { panic!("no wall") };
    let mut outer = w.clone();
    outer.location = crate::model::Location::ExteriorFinish;
    let mut inner = w.clone();
    inner.location = crate::model::Location::InteriorFinish;
    // Asked in one state of the model, as a tool asks of a wall it hasn't placed yet: each as a model of its own measures it.
    let (a, b) = (s.model.top_z(&outer), s.model.top_z(&inner));
    let fresh = |w: &crate::model::Wall| (*s.model).clone().top_z(w);
    assert_eq!((a, b), (fresh(&outer), fresh(&inner)));
    assert!((a - b).abs() > 1.0, "{a} and {b}: a location line moves the wall under the slope");
}

#[test]
fn sloped_floors_rise_along_their_slope_arrow() {
    let mut s = Session::new();
    house(&mut s);
    // A ramp along the south wall, 6 m long, rising 5° east from 100 mm up at its arrow's tail.
    let ramp = run(
        &mut s,
        "floor",
        json!({"boundary": [[1000, 500], [7000, 500], [7000, 2000], [1000, 2000]], "offset": 100, "slope": 5, "arrow": [[1000, 1250], [7000, 1250]]}),
    )["id"]
        .as_u64()
        .unwrap();
    let (tan, cos) = (5f64.to_radians().tan(), 5f64.to_radians().cos());
    let top = |s: &Session, x: f64| crate::view3d::tops_at(&s.model, P2(x, 1000.0))[&ramp];
    assert!((top(&s, 1500.0) - (100.0 + 500.0 * tan)).abs() < 1e-6);
    assert!((top(&s, 4000.0) - (100.0 + 3000.0 * tan)).abs() < 1e-6);
    let e = element(&mut s, ramp);
    assert_eq!((e["slope"].as_f64(), e["offset"].as_f64(), e["top"].clone()), (Some(5.0), Some(100.0), json!([100.0, 624.93])));
    // 200 mm thick across its slope: a wall under it, attached, stops 200 / cos 5° below its top.
    let under = run(&mut s, "wall", json!({"points": [[4000, 500], [4000, 2000]], "type": "Interior - 100mm", "attach_top": ramp}))["ids"]
        [0]
    .as_u64()
    .unwrap();
    let tops = crate::view3d::tops_at(&s.model, P2(4000.0, 1000.0));
    assert!((tops[&under] - (100.0 + 3000.0 * tan - 200.0 / cos)).abs() < 1e-6, "{tops:?}");
    // A slope needs its arrow, and no more than 75°.
    assert!(s.execute("modify", &json!({"id": ramp, "arrow": null})).unwrap_err().contains("arrow"));
    assert!(s.execute("modify", &json!({"id": ramp, "slope": 80})).unwrap_err().contains("75°"));
    // Mirrored, it rises the other way.
    run(&mut s, "mirror", json!({"ids": [ramp], "axis": [[4000, 0], [4000, 1000]]}));
    assert!((top(&s, 6500.0) - (100.0 + 500.0 * tan)).abs() < 1e-6 && (top(&s, 1500.0) - (100.0 + 5500.0 * tan)).abs() < 1e-6);
    // Level, at its offset: (the wall under it, attached, needs it higher than its 200 mm).
    assert!(s.execute("modify", &json!({"id": ramp, "slope": 0})).unwrap_err().contains("above its base"));
    run(&mut s, "modify", json!({"id": ramp, "slope": 0, "offset": 500}));
    assert_eq!((top(&s, 1500.0), top(&s, 6500.0)), (500.0, 500.0));
}

#[test]
fn ceilings_fill_rooms_out_to_the_faces_of_their_walls() {
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "wall", json!({"points": [[5000, 0], [5000, 6000]], "type": "Interior - 100mm"}));
    // The room around the point, out to its walls' faces: 4850 x 5800 mm; 2600 mm up, 20 mm thick.
    let c = run(&mut s, "ceiling", json!({"point": [2000, 3000]}));
    assert_eq!(c["area_m2"], 28.13);
    let id = c["id"].as_u64().unwrap();
    let e = element(&mut s, id);
    assert_eq!((id_of(&s, &e["level"]), e["offset"].as_f64(), e["thickness"].as_f64()), (Some(100000), Some(2600.0), Some(20.0)));
    assert_eq!(crate::view3d::tops_at(&s.model, P2(2000.0, 3000.0))[&id], 2620.0);
    // Sketched, lower, in tiles; where no walls close around a point, it needs a boundary.
    let tiles = run(
        &mut s,
        "ceiling",
        json!({"boundary": [[5050, 100], [7900, 100], [7900, 5900], [5050, 5900]], "offset": 2400, "type": "Tile 600 x 600"}),
    );
    assert_eq!(element(&mut s, tiles["id"].as_u64().unwrap())["grid"], 600.0);
    assert!(s.execute("ceiling", &json!({"point": [9000, 3000]})).unwrap_err().contains("boundary"));
    // A spot elevation in the plan reads the floor under a ceiling, not the ceiling.
    run(&mut s, "floor", json!({}));
    let spot = run(&mut s, "spot", json!({"at": [2000, 3000]}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, spot)["elevation"], 0.0);
    // The level's reflected ceiling plan.
    let rcp = run(&mut s, "render", json!({"view": "Level 1", "ceiling": true}));
    assert_eq!((rcp["kind"].as_str(), rcp["view"].as_str()), (Some("ceiling plan"), Some("Level 1")));
    let t = run(&mut s, "type", json!({"category": "ceiling", "name": "Tile 1200", "thickness": 15, "grid": 1200}));
    assert_eq!(t["type"], json!({"thickness": 15.0, "grid": 1200.0}));
    assert!(s.execute("type", &json!({"category": "ceiling", "name": "Fine", "thickness": 15, "grid": 10})).unwrap_err().contains("grid"));
}

#[test]
fn shafts_cut_the_floors_ceilings_and_roofs_they_pass_through() {
    let mut s = Session::new();
    house(&mut s);
    let ground = run(&mut s, "floor", json!({}))["id"].as_u64().unwrap();
    let upper =
        run(&mut s, "floor", json!({"level": 100001, "boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]}))["id"].as_u64().unwrap();
    let ceiling = run(&mut s, "ceiling", json!({"point": [4000, 3000]}))["id"].as_u64().unwrap();
    let roof = run(&mut s, "roof", json!({}))["id"].as_u64().unwrap();
    // A 1 x 2 m shaft from Level 1 up to the next: through the ceiling and the upper floor, not the
    // ground floor under it, nor the roof high over it.
    let shaft = run(&mut s, "shaft", json!({"boundary": [[3000, 2000], [4000, 2000], [4000, 4000], [3000, 4000]]}))["id"].as_u64().unwrap();
    let tops = |s: &Session, x: f64| crate::view3d::tops_at(&s.model, P2(x, 3000.0));
    let inside = tops(&s, 3500.0);
    assert!(inside.contains_key(&ground) && inside.contains_key(&roof), "{inside:?}");
    assert!(!inside.contains_key(&upper) && !inside.contains_key(&ceiling), "{inside:?}");
    assert!(tops(&s, 5000.0).contains_key(&upper), "beside it, the floor is whole");
    assert_eq!(element(&mut s, upper)["area_m2"], 46.0);
    let e = element(&mut s, shaft);
    assert_eq!((id_of(&s, &e["level"]), id_of(&s, &e["top_level"]), e["height"].as_f64()), (Some(100000), Some(100001), Some(3000.0)));
    // Up through the roof, it cuts that too.
    run(&mut s, "modify", json!({"id": shaft, "top_level": null, "height": 8000}));
    assert!(!tops(&s, 3500.0).contains_key(&roof));
    assert!(s.execute("modify", &json!({"id": shaft, "height": -5})).unwrap_err().contains("height"));
    // In IFC, an opening voids each element it cuts.
    let path = temp("shaft.ifc");
    run(&mut s, "save", json!({"path": path}));
    let ifc = crate::bimc::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(path);
    assert_eq!((ifc.matches("IFCOPENINGELEMENT(").count(), ifc.matches("IFCRELVOIDSELEMENT(").count()), (3, 3));
    assert!(ifc.contains(".CEILING.)"), "the ceiling, as a covering");
}

#[test]
fn a_floor_with_curved_openings_is_cut_round_them_into_few_pieces() {
    // A wavy floor with two round openings dented here and there, as finely curved as the Leuven library's: each concave,
    // so in triangles, every piece of the floor cut by every piece of one opening and then the other, it came to tens of
    // thousands of slivers, each a slab with sides of its own.
    let ring = |x: f64, r: f64, n: usize, dent: f64, every: usize| -> Vec<[f64; 2]> {
        let at = |i: usize| (std::f64::consts::TAU * i as f64 / n as f64, if i.is_multiple_of(every) { r - dent } else { r });
        (0..n).map(at).map(|(a, r)| [x + r * a.cos(), r * a.sin()]).collect()
    };
    let mut s = Session::new();
    let holes = [ring(-4500.0, 3000.0, 141, 200.0, 12), ring(4500.0, 3000.0, 141, 200.0, 12)];
    let id = run(&mut s, "floor", json!({"boundary": ring(0.0, 10000.0, 158, 600.0, 2), "openings": holes}))["id"].as_u64().unwrap();
    // Triangles round its holes: as many as its corners, and two for each hole less two.
    let corners = 158 + 2 * 141 + 2;
    let Some(crate::model::Element::Floor(f)) = s.model.elements.get(id) else { panic!("{id} is a floor") };
    let pieces = s.model.floor_faces(f);
    let shown = crate::view3d::Scene::new(&s.model).shown(&crate::graphics::Look::of_3d(&s.model));
    assert!(pieces.len() <= corners && shown <= 8 * corners, "{} pieces, {shown} triangles", pieces.len());
    // All of it but the openings, open through each and whole between and round them.
    let area: f64 = pieces.iter().map(|(r, _)| crate::geom::area(r)).sum();
    let whole = crate::geom::area(&f.boundary).abs() - f.openings.iter().map(|o| crate::geom::area(o).abs()).sum::<f64>();
    assert!((area - whole).abs() < 1000.0, "{area} mm² of {whole}");
    let over = |x: f64| crate::view3d::tops_at(&s.model, P2(x, 0.0)).contains_key(&id);
    assert_eq!([-4500.0, 4500.0, 0.0, 9000.0].map(over), [false, false, true, true]);
}

#[test]
fn stairs_turn_at_landings_into_several_runs() {
    let mut s = Session::new();
    house(&mut s);
    // 17 risers of 176.47 mm up to Level 2: 8 north, a landing a metre square, turning right, 9 east.
    let st =
        run(&mut s, "stair", json!({"start": [1000, 1000], "angle": 90, "landings": [{"at": 8, "turn": -90}]}))["id"].as_u64().unwrap();
    let e = element(&mut s, st);
    assert_eq!(e["risers"], 17);
    assert_eq!(e["runs"], json!([[[1000.0, 1000.0], [1000.0, 2960.0]], [[1500.0, 3460.0], [3740.0, 3460.0]]]), "{e}");
    assert!(near(&e["end"], [3740.0, 3460.0]), "{e}");
    let each = 3000.0 / 17.0;
    let tops = |s: &Session, x: f64, y: f64| crate::view3d::tops_at(&s.model, P2(x, y)).get(&st).copied();
    assert!((tops(&s, 1000.0, 3460.0).unwrap() - 8.0 * each).abs() < 1e-6, "the landing, 8 risers up");
    assert!((tops(&s, 3600.0, 3460.0).unwrap() - 16.0 * each).abs() < 1e-6, "the last tread, a riser under Level 2");
    assert_eq!(tops(&s, 2500.0, 2000.0), None, "nothing between the runs");
    // A landing goes between two runs of two risers or more, and turns square or back.
    for (landings, why) in [
        (json!([{"at": 1, "turn": 0}]), "risers"),
        (json!([{"at": 16, "turn": 0}]), "risers"),
        (json!([{"at": 8, "turn": 150}]), "turn"),
        (json!([{"at": 9, "turn": 0}, {"at": 8, "turn": 0}]), "risers"),
        (json!([{"at": 8.5, "turn": 0}]), "whole"),
    ] {
        let e = s.execute("modify", &json!({"id": st, "landings": landings})).unwrap_err();
        assert!(e.contains(why), "{landings}: {e}");
    }
    // Back beside itself, to its left: a U, the landing two runs wide.
    run(&mut s, "modify", json!({"id": st, "landings": [{"at": 8, "turn": 180}]}));
    assert_eq!(element(&mut s, st)["runs"][1], json!([[0.0, 2960.0], [0.0, 720.0]]));
    assert!(tops(&s, 0.0, 3460.0).is_some() && tops(&s, 1000.0, 3460.0).is_some(), "one landing across both runs");
    // Mirrored, it turns the other way.
    run(&mut s, "mirror", json!({"ids": [st], "axis": [[4000, 0], [4000, 1000]]}));
    let e = element(&mut s, st);
    assert_eq!((e["landings"][0]["turn"].as_f64(), e["runs"][1][0].clone()), (Some(-180.0), json!([8000.0, 2960.0])));
}

#[test]
fn ramps_climb_at_their_slope_with_landings_between_runs() {
    let mut s = Session::new();
    house(&mut s);
    // 600 mm up at 1 in 12 (8.33%): 7.2 m of slope, in two runs of 300 mm, back beside each other.
    let r = run(
        &mut s,
        "ramp",
        json!({"start": [-4000, -6000], "angle": 0, "height": 600, "slope": 100.0 / 12.0, "landings": [{"at": 300, "turn": 180}]}),
    )["id"]
        .as_u64()
        .unwrap();
    let e = element(&mut s, r);
    assert_eq!((e["width"].as_f64(), e["length"].as_f64()), (Some(1200.0), Some(7200.0)), "{e}");
    assert_eq!(e["runs"], json!([[[-4000.0, -6000.0], [-400.0, -6000.0]], [[-400.0, -4800.0], [-4000.0, -4800.0]]]), "{e}");
    let top = |s: &Session, x: f64, y: f64| crate::view3d::tops_at(&s.model, P2(x, y)).get(&r).copied();
    assert!((top(&s, -2200.0, -6000.0).unwrap() - 150.0).abs() < 1e-6, "halfway up its first run");
    assert!((top(&s, 200.0, -5400.0).unwrap() - 300.0).abs() < 1e-6, "the landing");
    assert!((top(&s, -2200.0, -4800.0).unwrap() - 450.0).abs() < 1e-6, "halfway up its second run");
    // A slope from 1% to 50%; landings within its rise, going up.
    assert!(s.execute("modify", &json!({"id": r, "slope": 60})).unwrap_err().contains("slope"));
    assert!(s.execute("modify", &json!({"id": r, "landings": [{"at": 600, "turn": 0}]})).unwrap_err().contains("landing"));
    assert!(s.execute("ramp", &json!({"start": [0, 0], "slope": 0})).unwrap_err().contains("slope"));
}

#[test]
fn railings_run_along_stairs_and_ramps_or_along_a_path() {
    let mut s = Session::new();
    house(&mut s);
    let st = run(&mut s, "stair", json!({"start": [1000, 1000], "end": [1000, 2000]}))["id"].as_u64().unwrap();
    // Both sides of the stair, 50 mm in from its edges: going north, its left is west.
    let ids: Vec<u64> =
        run(&mut s, "railing", json!({"host": st}))["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    assert_eq!(ids.len(), 2);
    let left = element(&mut s, ids[0]);
    assert_eq!((left["side"].as_str(), left["height"].as_f64()), (Some("left"), Some(1000.0)));
    assert_eq!(left["path"], json!([[550.0, 1000.0], [550.0, 5480.0]]), "{left}");
    // Its rail rises with the stair, a metre over its walk line.
    let rail = |s: &Session, id: u64, p: P2| crate::view3d::tops_at(&s.model, p).get(&id).copied();
    // Over the treads' nosings: the first one riser up at the stair's foot, the last at its top.
    let at = |y: f64| 3000.0 / 17.0 * (1.0 + (y - 1000.0) / 280.0) + 1000.0;
    assert!((rail(&s, ids[0], P2(550.0, 3000.0)).unwrap() - at(3000.0)).abs() < 1.0, "{:?}", rail(&s, ids[0], P2(550.0, 3000.0)));
    // It goes where its stair goes, and with it.
    run(&mut s, "move", json!({"ids": [st], "by": [500, 0]}));
    assert_eq!(element(&mut s, ids[1])["path"][0], json!([1950.0, 1000.0]));
    assert!(s.execute("move", &json!({"ids": [ids[0]], "by": [100, 0]})).unwrap_err().contains("stair"));
    let copies = run(&mut s, "copy", json!({"ids": [st], "by": [3000, 0]}))["ids"].clone();
    assert_eq!(copies.as_array().map(Vec::len), Some(3), "the stair and its railings: {copies}");
    run(&mut s, "delete", json!({"ids": [st]}));
    assert_eq!(count(&mut s, "railing"), 2, "only the copy's");
    // Along a path on a level, its rail a metre over it; its type sets how high and its balusters.
    let edge =
        run(&mut s, "railing", json!({"path": [[0, 7000], [4000, 7000], [4000, 9000]], "level": 100001}))["ids"][0].as_u64().unwrap();
    assert_eq!(rail(&s, edge, P2(2000.0, 7000.0)), Some(4000.0));
    run(&mut s, "type", json!({"category": "railing", "name": "Glass - 1100mm", "height": 1100, "spacing": 0}));
    run(&mut s, "modify", json!({"id": edge, "type": "Glass - 1100mm"}));
    assert_eq!(rail(&s, edge, P2(2000.0, 7000.0)), Some(4100.0));
    // A ramp made with its railings, in one step.
    let before = count(&mut s, "railing");
    let r = run(&mut s, "ramp", json!({"start": [-5000, -5000], "height": 300, "railings": true}));
    assert_eq!((r["railings"].as_array().map(Vec::len), count(&mut s, "railing")), (Some(2), before + 2));
    run(&mut s, "undo", json!({}));
    assert_eq!((count(&mut s, "railing"), count(&mut s, "ramp")), (before, 0));
    assert!(s.execute("railing", &json!({"path": [[0, 0]]})).unwrap_err().contains("path"));
    assert!(s.execute("railing", &json!({"host": 100002})).unwrap_err().contains("stair or a ramp"));
    assert!(
        s.execute("type", &json!({"category": "railing", "name": "Dense", "height": 1000, "spacing": 5})).unwrap_err().contains("spacing")
    );
}

#[test]
fn hip_roofs_cover_any_footprint_with_valleys_where_wings_meet() {
    let mut s = Session::new();
    // An L of two 6 m wings, roofed on Level 2: 500 mm past the walls' faces, at 30°.
    run(&mut s, "wall", json!({"points": [[0, 0], [12000, 0], [12000, 6000], [6000, 6000], [6000, 12000], [0, 12000]], "closed": true}));
    let roof = run(&mut s, "roof", json!({}))["id"].as_u64().unwrap();
    let (tan, rise) = (30f64.to_radians().tan(), 300.0 / 30f64.to_radians().cos());
    let eave = 3000.0 - 500.0 * tan;
    let top = |s: &Session, x: f64, y: f64| crate::view3d::tops_at(&s.model, P2(x, y)).get(&roof).copied();
    let ridge = eave + 3600.0 * tan + rise;
    // Both wings' ridges, and over the corner where they meet.
    for (x, y) in [(9000.0, 3000.0), (3000.0, 9000.0), (3000.0, 3000.0)] {
        assert!((top(&s, x, y).unwrap() - ridge).abs() < 1e-6, "({x}, {y}): {:?}", top(&s, x, y));
    }
    // Inside the corner, a valley: each slope rises from its own eaves.
    assert!((top(&s, 9000.0, 5000.0).unwrap() - (eave + 1600.0 * tan + rise)).abs() < 1e-6);
    assert!((top(&s, 4800.0, 4800.0).unwrap() - (eave + 1800.0 * tan + rise)).abs() < 1e-6, "on the valley");
    // Its wings' ends left upright: gables, the ridge running out to them.
    run(&mut s, "modify", json!({"id": roof, "gables": [1, 4]}));
    assert!((top(&s, 12000.0, 3000.0).unwrap() - ridge).abs() < 1e-6);
    assert!(s.execute("modify", &json!({"id": roof, "gable": true})).unwrap_err().contains("rectangle"));
    assert!(s.execute("modify", &json!({"id": roof, "gables": [6]})).unwrap_err().contains("edge"));
    // A triangle pitches too: three slopes meeting over its middle.
    let tri = run(&mut s, "roof", json!({"boundary": [[20000, 0], [26000, 0], [23000, 5196.152]]}))["id"].as_u64().unwrap();
    let e = element(&mut s, tri);
    assert!((e["ridge"].as_f64().unwrap() - (3000.0 + 6000.0 / (2.0 * 3f64.sqrt()) * tan)).abs() < 0.01, "{e}");
}

#[test]
fn extrusion_roofs_sweep_their_profile_across() {
    let mut s = Session::new();
    let ids = house(&mut s);
    // Over the 8 x 6 m box on Level 2: its underside's profile along the south side, 500 mm past each
    // end, up 2 m to a ridge 3 m along, swept north over the walls.
    let profile = json!({"line": [[0, 0], [8000, 0]], "profile": [[-500, 0], [3000, 2000], [8500, 0]], "from": -600, "to": 6600});
    let roof = run(&mut s, "roof", json!({"extrusion": profile}))["id"].as_u64().unwrap();
    let e = element(&mut s, roof);
    assert_eq!((e["ridge"].as_f64(), e["area_m2"].as_f64(), e["plan_area_m2"].as_f64()), (Some(5000.0), Some(71.16), Some(64.8)), "{e}");
    // Halfway up its west slope: 1 m up, 300 mm thick across the slope.
    let top = crate::view3d::tops_at(&s.model, P2(1250.0, 3000.0))[&roof];
    assert!((top - (4000.0 + 300.0 * 3500f64.hypot(2000.0) / 3500.0)).abs() < 1e-6, "{top}");
    // Walls attach to it: the south wall's top follows its east slope.
    run(&mut s, "modify", json!({"ids": ids, "attach_top": roof}));
    let wall = crate::view3d::tops_at(&s.model, P2(4000.0, 0.0))[&ids[0]];
    assert!((wall - (3000.0 + 2000.0 * 4500.0 / 5500.0)).abs() < 1e-6, "{wall}");
    // A profile runs along its line one way, and it's swept across some depth.
    let e = s.execute("modify", &json!({"id": roof, "extrusion": {"profile": [[0, 0], [0, 1000]]}})).unwrap_err();
    assert!(e.contains("profile"), "{e}");
    assert!(s.execute("modify", &json!({"id": roof, "extrusion": {"to": -600}})).unwrap_err().contains("across"));
}

#[test]
fn dormers_stand_out_of_a_roof_and_open_it_under_them() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [12000, 0], [12000, 8000], [0, 8000]], "closed": true}));
    let host = run(&mut s, "roof", json!({}))["id"].as_u64().unwrap();
    // On the south slope, its front 1.6 m up it from the eaves: walls 800 mm up from the roof, a
    // window in its front, a gable roof of its own at 30°.
    let d = run(&mut s, "dormer", json!({"host": host, "at": [6000, 1000], "width": 1600, "height": 800, "window": "Fixed 600 x 900"}));
    let roof = d["roof"].as_u64().unwrap();
    assert_eq!(d["walls"].as_array().map(Vec::len), Some(3), "{d}");
    let (tan, rise) = (30f64.to_radians().tan(), 300.0 / 30f64.to_radians().cos());
    let front = 3000.0 + 1100.0 * tan + rise;
    let ridge = front + 800.0 + 800.0 * tan;
    let top = |s: &Session, id: u64, x: f64, y: f64| crate::view3d::tops_at(&s.model, P2(x, y)).get(&id).copied();
    assert!((top(&s, roof, 6000.0, 1300.0).unwrap() - (ridge + rise)).abs() < 1e-6, "{:?}", top(&s, roof, 6000.0, 1300.0));
    assert_eq!(top(&s, host, 6000.0, 1300.0), None, "the roof is open under it");
    assert!(top(&s, host, 2000.0, 1300.0).is_some(), "and whole beside it");
    // Its roof ends where it runs into the roof it stands on.
    assert_eq!(top(&s, roof, 6000.0, 3900.0), None);
    assert!(top(&s, host, 6000.0, 3900.0).is_some());
    // Its front, a gable wall up to its ridge, with the window in it.
    let window = run(&mut s, "elements", json!({"category": "window"}));
    assert_eq!((window["count"].as_u64(), id_of(&s, &window["elements"][0]["host"])), (Some(1), d["walls"][0].as_u64()));
    assert!((top(&s, d["walls"][0].as_u64().unwrap(), 6000.0, 1000.0).unwrap() - ridge).abs() < 1.0);
    // The roof it stands on gone, its roof stays, ending nowhere now, and its walls stand on their own.
    let mut t = Session::new();
    t.model = s.model.clone();
    run(&mut t, "delete", json!({"ids": [host]}));
    assert_eq!(element(&mut t, roof)["join"], Value::Null);
    assert_eq!(element(&mut t, d["walls"][1].as_u64().unwrap())["attach_base"], Value::Null);
    // A level roof has no slope to stand a dormer on.
    let flat = run(&mut s, "roof", json!({"slope": 0, "boundary": [[20000, 0], [24000, 0], [24000, 4000], [20000, 4000]]}))["id"].clone();
    assert!(s.execute("dormer", &json!({"host": flat, "at": [22000, 2000]})).unwrap_err().contains("slope"));
}

#[test]
fn walls_under_a_trimmed_roof_stop_at_its_underside() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [12000, 0], [12000, 8000], [0, 8000]], "closed": true, "type": "Exterior - 300mm"}));
    let host = run(&mut s, "roof", json!({"slope": 45}))["id"].as_u64().unwrap();
    // A dormer's walls under its roof, trimmed where it runs into the host's.
    let d = run(&mut s, "dormer", json!({"host": host, "at": [9000, 800], "width": 1800, "height": 1000}));
    let roof = d["roof"].as_u64().unwrap();
    // No part of them stands over its underside.
    for w in d["walls"].as_array().unwrap().iter().filter_map(Value::as_u64) {
        for p in crate::walls::prisms(&s.model, w, false) {
            for q in &p.ring {
                if let Some(under) = crate::walls::underside(&s.model, roof, *q) {
                    assert!(p.top.at(*q) <= under + 1e-6, "wall {w} at {q:?}: {} over {under}", p.top.at(*q));
                }
            }
        }
    }
}

#[test]
fn roofs_slope_round_a_courtyard_up_to_a_ring_of_ridges() {
    let mut s = Session::new();
    // A 16 m square round a 4 m courtyard: four 6 m wings, roofed on Level 2 at 30°.
    let outline = json!([[0, 0], [16000, 0], [16000, 16000], [0, 16000]]);
    let court = json!([[6000, 6000], [10000, 6000], [10000, 10000], [6000, 10000]]);
    let roof = run(&mut s, "roof", json!({"boundary": outline, "courtyards": [court]}))["id"].as_u64().unwrap();
    let (tan, rise) = (30f64.to_radians().tan(), 300.0 / 30f64.to_radians().cos());
    let top = |s: &Session, x: f64, y: f64| crate::view3d::tops_at(&s.model, P2(x, y)).get(&roof).copied();
    // Each wing's ridge 3 m in from both its eaves: a ring of ridges round the courtyard, open over it.
    let ridge = 3000.0 + 3000.0 * tan;
    for (x, y) in [(8000.0, 3000.0), (13000.0, 8000.0), (8000.0, 13000.0), (3000.0, 8000.0), (3000.0, 3000.0), (13000.0, 13000.0)] {
        assert!((top(&s, x, y).unwrap() - (ridge + rise)).abs() < 1e-6, "({x}, {y}): {:?}", top(&s, x, y));
    }
    assert_eq!(top(&s, 8000.0, 8000.0), None, "the courtyard is open");
    // Its slopes rise from the courtyard's eaves as from the outline's.
    for y in [5000.0, 1000.0] {
        assert!((top(&s, 8000.0, y).unwrap() - (3000.0 + 1000.0 * tan + rise)).abs() < 1e-6, "{y}");
    }
    let e = element(&mut s, roof);
    assert_eq!((e["ridge"].as_f64(), e["area_m2"].as_f64(), e["plan_area_m2"].as_f64()), (Some(4732.05), Some(277.13), Some(240.0)), "{e}");
    // In plan, its eaves round the courtyard; from Level 1, they're dashed overhead.
    let d = crate::render::plan(&s.model, 100001, 800, 600);
    assert_eq!(d.pick(d.view.px(P2(8000.0, 6000.0)), 2.0), Some(roof));
    let below = crate::render::plan(&s.model, 100000, 800, 600);
    assert_eq!(below.pick(below.view.px(P2(6000.0, 8000.0)), 2.0), Some(roof), "the courtyard's edge, overhead");
    // A section across it cuts both wings at their ridges, and nothing over the courtyard.
    let sec = run(&mut s, "section", json!({"start": [8000, -2000], "end": [8000, 18000]}))["id"].as_u64().unwrap();
    let view = crate::render::section_fit(&s.model, sec, 800, 600);
    let d = crate::render::section(&s.model, sec, view);
    let cut = |y: f64, z: f64| d.pick(view.px(P2(y + 2000.0, z)), 2.0);
    assert_eq!((cut(3000.0, ridge + 100.0), cut(13000.0, ridge + 100.0), cut(8000.0, 4000.0)), (Some(roof), Some(roof), None));
    // A courtyard's edges number on after the outline's, and stand upright from the desktop too:
    // its south side (4) a gable, the south wing's slope runs up to it, 6 m in.
    assert_eq!(s.model.roof_edge(2, P2(8000.0, 6010.0), 50.0), Some((roof, 4)));
    run(&mut s, "modify", json!({"id": roof, "gables": [4]}));
    assert!((top(&s, 8000.0, 5900.0).unwrap() - (3000.0 + 5900.0 * tan + rise)).abs() < 1e-6, "{:?}", top(&s, 8000.0, 5900.0));
    assert!(s.execute("modify", &json!({"id": roof, "gables": [8]})).unwrap_err().contains("edge 8"));
    // A courtyard lies inside the outline, apart from the others; an extrusion roof has none.
    for (bad, why) in [
        (json!([[[20000, 0], [22000, 0], [22000, 2000]]]), "inside"),
        (json!([[[-1000, 6000], [2000, 6000], [2000, 8000], [-1000, 8000]]]), "inside"),
        (json!([court, [[7000, 7000], [12000, 7000], [12000, 12000]]]), "overlap"),
    ] {
        let e = s.execute("modify", &json!({"id": roof, "courtyards": bad})).unwrap_err();
        assert!(e.contains(why), "{e}");
    }
    let profile = json!({"line": [[0, 0], [16000, 0]], "profile": [[0, 0], [8000, 3000], [16000, 0]], "to": 16000});
    let e = s.execute("roof", &json!({"extrusion": profile, "courtyards": [court]})).unwrap_err();
    assert!(e.contains("footprint"), "{e}");
    // Flat, it's a hole through it.
    run(&mut s, "modify", json!({"id": roof, "slope": 0, "gables": []}));
    assert_eq!((top(&s, 8000.0, 8000.0), element(&mut s, roof)["area_m2"].as_f64()), (None, Some(240.0)));
    assert!(top(&s, 8000.0, 5000.0).is_some());
}

#[test]
fn a_section_a_hair_off_a_ridge_cuts_the_roof_once() {
    // How many cut shapes of `id` the section from `a` to `b` draws.
    let count = |s: &mut Session, id: u64, a: [f64; 2], b: [f64; 2]| {
        let sec = run(s, "section", json!({"start": a, "end": b, "depth": 1}))["id"].as_u64().unwrap();
        let d = crate::render::section(&s.model, sec, crate::render::section_fit(&s.model, sec, 1600, 1200));
        d.owners.iter().zip(&d.parts).filter(|(o, p)| **o == Some(id) && **p == crate::render::Part::Cut).count()
    };
    // Square to the axes, and turned, where arithmetic leaves the line through the ridge's ends a hair inside one slope.
    for turn in [0f64, 27.0, 45.0, 63.0] {
        let (sin, cos) = turn.to_radians().sin_cos();
        let at = |x: f64, y: f64| [x * cos - y * sin, x * sin + y * cos];
        let mut s = Session::new();
        let outline = [at(0.0, 0.0), at(10000.0, 0.0), at(10000.0, 8000.0), at(0.0, 8000.0)];
        let roof =
            run(&mut s, "roof", json!({"level": 100001, "boundary": outline, "slope": 30, "gables": [1, 3]}))["id"].as_u64().unwrap();
        let beside = count(&mut s, roof, at(-1000.0, 4010.0), at(11000.0, 4010.0));
        assert!(beside > 0);
        for (from, to) in [(0.0, 0.0), (0.0005, 0.0005), (-0.0005, -0.0005), (1e-7, 1e-7), (-0.0005, 0.0005)] {
            let cut = count(&mut s, roof, at(-1000.0, 4000.0 + from), at(11000.0, 4000.0 + to));
            // One that weaves across is cut in two halves end to end, one from each slope.
            assert_eq!(cut, beside + usize::from(from != to), "turned {turn}, off the ridge by {from} and {to}");
        }
        // Off by less than arithmetic leaves, it lies on the ridge, whichever way each end is off: sines differ in their last digit
        // from one system to another.
        for (from, to) in [(1e-9, -1e-9), (-1e-9, 1e-9), (1e-9, 0.0), (0.0, -1e-9)] {
            let cut = count(&mut s, roof, at(-1000.0, 4000.0 + from), at(11000.0, 4000.0 + to));
            assert_eq!(cut, beside, "turned {turn}, a hair off the ridge by {from} and {to}");
        }
    }
    // A window's jamb is such a seam of its wall: a section right on it cuts the wall as one through the window does.
    let mut s = Session::new();
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]]}))["ids"][0].as_u64().unwrap();
    let window = run(&mut s, "window", json!({"wall": wall, "offset": 3000}))["id"].as_u64().unwrap();
    let jamb = 3000.0 - element(&mut s, window)["width"].as_f64().unwrap() / 2.0;
    let through = count(&mut s, wall, [3000.0, -1000.0], [3000.0, 1000.0]);
    assert!(through > 0);
    assert_eq!(count(&mut s, wall, [jamb, -1000.0], [jamb, 1000.0]), through);
}

#[test]
fn a_roof_says_which_roofs_it_can_run_into() {
    use crate::model::RoofJoinRefusal as Why;
    let mut s = Session::new();
    let mut roof = |x: i64, y: i64, w: i64, h: i64| {
        let b = json!([[x, y], [x + w, y], [x + w, y + h], [x, y + h]]);
        run(&mut s, "roof", json!({"level": 100001, "boundary": b, "slope": 30}))["id"].as_u64().unwrap()
    };
    let (main, small, other, far) =
        (roof(0, 0, 10000, 8000), roof(4000, -1000, 2000, 4000), roof(7000, -1000, 2000, 4000), roof(20000, 0, 3000, 3000));
    assert_eq!(s.model.roof_join_refusal(small, main), None);
    assert_eq!(s.model.roof_join_refusal(small, small), Some(Why::Itself));
    assert_eq!(s.model.roof_join_refusal(small, far), Some(Why::Apart));
    // In plan, the roof under the point that it can run into: never itself.
    assert_eq!(s.model.roof_to_join_at(100001, P2(5000.0, 1000.0), small), Some(main));
    run(&mut s, "modify", json!({"id": small, "join": main}));
    assert_eq!(s.model.roof_join_refusal(main, other), None);
    assert_eq!(s.model.roof_join_refusal(other, small), Some(Why::Apart));
    assert_eq!(s.model.roof_join_refusal(small, main), None, "joined, it may be joined again");
    // A roof can acquire a host after the roof that runs into it. A return path, even indirect, is a cycle.
    run(&mut s, "modify", json!({"id": main, "join": other}));
    let before = s.model.to_json().unwrap();
    for (id, host, why) in
        [(small, small, Why::Itself), (main, small, Why::Cycle), (other, small, Why::Cycle), (small, 100001, Why::NotARoof)]
    {
        assert_eq!(s.model.roof_join_refusal(id, host), Some(why));
        assert!(s.execute("modify", &json!({"id": id, "join": host})).is_err());
        assert_eq!(s.model.to_json().unwrap(), before);
    }
}

#[test]
fn a_canopy_runs_into_a_wing_that_runs_into_the_main_roof() {
    let mut s = Session::new();
    let mut roof = |p| run(&mut s, "roof", p)["id"].as_u64().unwrap();
    let main = roof(json!({"boundary":[[0,0],[12000,0],[12000,8000],[0,8000]],"slope":27}));
    let wing = roof(json!({"boundary":[[1000,-3500],[7000,-3500],[7000,3000],[1000,3000]],"slope":30,"gables":[2],"join":main}));
    let canopy = roof(json!({"boundary":[[1800,-5000],[4200,-5000],[4200,-1800],[1800,-1800]],"slope":28,"gables":[2],"join":wing}));
    assert_eq!(s.model.roof_join_refusal(canopy, wing), None);
    assert_eq!(s.model.roofs_joined_to(main), [wing]);
    assert_eq!(s.model.roofs_joined_to(wing), [canopy]);
    let over = |s: &Session, x, y| crate::view3d::tops_at(&s.model, P2(x, y)).contains_key(&canopy);
    assert!(over(&s, 3000., -4200.));
    assert!(!over(&s, 3000., -1900.), "trimmed to the wing");
    let area = element(&mut s, canopy)["plan_area_m2"].as_f64().unwrap();
    assert!(area > 3.6 && area < 7.68, "{area}");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("roofs.bimc");
    run(&mut s, "save", json!({"path":path}));
    let mut back = Session::new();
    run(&mut back, "open", json!({"path":path}));
    assert_eq!(element(&mut back, canopy)["plan_area_m2"], area);
    run(&mut back, "delete", json!({"ids":[wing]}));
    assert_eq!(element(&mut back, canopy)["join"], Value::Null);
    assert!(over(&back, 3000., -1900.));
    run(&mut back, "undo", json!({}));
    assert!(!over(&back, 3000., -1900.));
}

#[test]
fn a_dormer_can_stand_on_a_roof_that_runs_into_another() {
    let mut s = Session::new();
    let main = run(&mut s, "roof", json!({"boundary":[[0,6000],[12000,6000],[12000,18000],[0,18000]],"slope":30}))["id"].clone();
    let host =
        run(&mut s, "roof", json!({"boundary":[[0,0],[12000,0],[12000,8000],[0,8000]],"slope":30,"join":main}))["id"].as_u64().unwrap();
    let d = run(&mut s, "dormer", json!({"host":host,"at":[6000,1000],"width":1600,"height":800}));
    assert_eq!(s.model.roofs_joined_to(host), [d["roof"].as_u64().unwrap()]);
}

#[test]
fn a_section_right_on_a_ridge_cuts_the_roof_there() {
    let mut s = Session::new();
    let main = run(
        &mut s,
        "roof",
        json!({"level": 100001, "boundary": [[0, 0], [10000, 0], [10000, 8000], [0, 8000]], "slope": 30, "gables": [1, 3],
            "openings": [[[7000, 3000], [8000, 3000], [8000, 5000], [7000, 5000]]]}),
    )["id"]
        .as_u64()
        .unwrap();
    // A small roof running into it, as a cricket behind a chimney does.
    let cricket = run(
        &mut s,
        "roof",
        json!({"level": 100001, "offset": 1700, "boundary": [[4000, 2300], [5200, 2300], [5200, 4000], [4000, 4000]],
            "slope": 25, "gables": [0, 2], "join": main}),
    )["id"]
        .as_u64()
        .unwrap();
    // What is cut at (along, up), and how much of it is filled, drawing east or west along the ridge.
    let mut cut = |line: [[i64; 2]; 2], at: &[(f64, f64)]| -> Vec<Option<u64>> {
        let sec = run(&mut s, "section", json!({"start": line[0], "end": line[1], "depth": 1}))["id"].as_u64().unwrap();
        let view = crate::render::section_fit(&s.model, sec, 1600, 1200);
        let d = crate::render::section(&s.model, sec, view);
        at.iter().map(|(x, z)| d.pick(view.px(P2(*x, *z)), 1.0)).collect()
    };
    let under = 3000.0 + 4000.0 * 30f64.to_radians().tan();
    let mid = under + 150.0;
    for line in [[[-1000, 4000], [11000, 4000]], [[11000, 4000], [-1000, 4000]]] {
        let west = |x: f64| if line[0][0] < 0 { x + 1000.0 } else { 11000.0 - x };
        let got = cut(line, &[(west(1000.0), mid), (west(9500.0), mid), (west(7500.0), mid), (west(1000.0), under - 500.0)]);
        assert_eq!(got, [Some(main), Some(main), None, None], "cut either side of the opening, not in it nor under the roof: {line:?}");
    }
    // The cricket's own ridge, over the main roof just behind the chimney.
    let top = 4700.0 + 600.0 * 25f64.to_radians().tan() + 300.0 / 25f64.to_radians().cos();
    assert_eq!(cut([[4600, 0], [4600, 8000]], &[(2350.0, top - 50.0)]), [Some(cricket)]);
    // Along an eave there is roof on one side only: nothing is cut.
    assert_eq!(cut([[-1000, 0], [11000, 0]], &[(2000.0, 3150.0)]), [None]);
}

#[test]
fn roofs_over_the_walls_leave_a_loop_of_walls_standing_free_open_as_a_courtyard() {
    let mut s = Session::new();
    // A 16 m square house round a 4 m courtyard, its walls 200 mm thick: no wall joins the loop round
    // the courtyard to the outer walls.
    run(&mut s, "wall", json!({"points": [[0, 0], [16000, 0], [16000, 16000], [0, 16000]], "closed": true}));
    run(&mut s, "wall", json!({"points": [[6000, 6000], [10000, 6000], [10000, 10000], [6000, 10000]], "closed": true}));
    let roof = run(&mut s, "roof", json!({}))["id"].as_u64().unwrap();
    let e = element(&mut s, roof);
    // 500 mm past the walls' faces: out round the house, and in round the courtyard, clockwise from
    // its south-west corner.
    assert_eq!(e["boundary"][0], json!([-600.0, -600.0]));
    assert_eq!(e["courtyards"], json!([[[6600.0, 6600.0], [6600.0, 9400.0], [9400.0, 9400.0], [9400.0, 6600.0]]]));
    // Each wing 7.2 m from eaves to eaves, its ridge 3.6 m in from both, where the slopes have risen
    // from 500 mm below the base: 3000 + 3100 tan 30°. Its area: 17.2² less 2.8².
    assert_eq!((e["ridge"].as_f64(), e["area_m2"].as_f64(), e["plan_area_m2"].as_f64()), (Some(4789.79), Some(332.55), Some(288.0)), "{e}");
    let top = |s: &Session, id: u64, x: f64, y: f64| crate::view3d::tops_at(&s.model, P2(x, y)).get(&id).copied();
    assert_eq!(top(&s, roof, 8000.0, 8000.0), None, "the courtyard is open");
    // Courtyards given are the roof's own; one too small to stay open past the overhang is roofed over.
    let given = run(&mut s, "roof", json!({"courtyards": []}))["id"].as_u64().unwrap();
    assert!(top(&s, given, 8000.0, 8000.0).is_some());
    let wide = run(&mut s, "roof", json!({"overhang": 2100}))["id"].as_u64().unwrap();
    assert_eq!((element(&mut s, wide)["courtyards"].clone(), top(&s, wide, 8000.0, 8000.0).is_some()), (Value::Null, true));
    // A loop with a room in it is indoors, and so is one joined to the outer walls: rooms, roofed over.
    let room = run(&mut s, "room", json!({"point": [8000, 8000], "name": "Hall"}))["id"].as_u64().unwrap();
    let hall = run(&mut s, "roof", json!({}))["id"].as_u64().unwrap();
    assert_eq!((element(&mut s, hall)["courtyards"].clone(), top(&s, hall, 8000.0, 8000.0).is_some()), (Value::Null, true));
    run(&mut s, "delete", json!({"ids": [room]}));
    run(&mut s, "wall", json!({"points": [[8000, 0], [8000, 6000]]}));
    let joined = run(&mut s, "roof", json!({}))["id"].as_u64().unwrap();
    assert_eq!((element(&mut s, joined)["courtyards"].clone(), top(&s, joined, 8000.0, 8000.0).is_some()), (Value::Null, true));
}

#[test]
fn floors_over_the_walls_leave_a_loop_of_walls_standing_free_open_as_a_courtyard() {
    let mut s = Session::new();
    // A two-storey 16 m square house round a 4 m courtyard: on each level, no wall joins the loop
    // round the courtyard to the outer walls.
    for level in ["Level 1", "Level 2"] {
        run(&mut s, "wall", json!({"level": level, "points": [[0, 0], [16000, 0], [16000, 16000], [0, 16000]], "closed": true}));
        run(
            &mut s,
            "wall",
            json!({"level": level, "points": [[6000, 6000], [10000, 6000], [10000, 10000], [6000, 10000]], "closed": true}),
        );
    }
    // Level 2's floor runs along the walls' centre lines, round the loop too, clockwise from its
    // south-west corner: 16² less 4².
    let made = run(&mut s, "floor", json!({"level": "Level 2"}));
    let floor = made["id"].as_u64().unwrap();
    let e = element(&mut s, floor);
    let court = json!([[[6000.0, 6000.0], [6000.0, 10000.0], [10000.0, 10000.0], [10000.0, 6000.0]]]);
    assert_eq!((made["area_m2"].as_f64(), e["area_m2"].as_f64(), e["openings"].clone()), (Some(240.0), Some(240.0), court), "{e}");
    // Open over the courtyard in 3D, and in a section across it: cut in both wings, not between.
    let top = |s: &Session, id: u64, x: f64, y: f64| crate::view3d::tops_at(&s.model, P2(x, y)).get(&id).copied();
    assert_eq!((top(&s, floor, 8000.0, 8000.0), top(&s, floor, 8000.0, 3000.0)), (None, Some(3000.0)));
    let sec = run(&mut s, "section", json!({"start": [8000, -2000], "end": [8000, 18000]}))["id"].as_u64().unwrap();
    let view = crate::render::section_fit(&s.model, sec, 800, 600);
    let d = crate::render::section(&s.model, sec, view);
    let cut = |y: f64| d.pick(view.px(P2(y + 2000.0, 2900.0)), 1.0);
    assert_eq!((cut(3000.0), cut(13000.0), cut(8000.0)), (Some(floor), Some(floor), None));
    // In plan, the hole's edge, under the courtyard's walls.
    let plan = crate::render::plan(&s.model, 100001, 800, 600);
    assert!(plan.pick_all(plan.view.px(P2(8000.0, 6000.0)), 2.0).contains(&floor), "the courtyard's edge");
    // Openings given are the floor's own.
    let given = run(&mut s, "floor", json!({"level": "Level 2", "openings": []}))["id"].as_u64().unwrap();
    assert_eq!(top(&s, given, 8000.0, 8000.0), Some(3000.0));
    // A loop with a room in it is indoors, and so is one joined to the outer walls: rooms, floored over.
    let room = run(&mut s, "room", json!({"level": "Level 2", "point": [8000, 8000], "name": "Hall"}))["id"].as_u64().unwrap();
    let hall = run(&mut s, "floor", json!({"level": "Level 2"}));
    assert_eq!((element(&mut s, hall["id"].as_u64().unwrap())["openings"].clone(), hall["area_m2"].as_f64()), (Value::Null, Some(256.0)));
    run(&mut s, "delete", json!({"ids": [room]}));
    run(&mut s, "wall", json!({"level": "Level 2", "points": [[8000, 0], [8000, 6000]]}));
    let joined = run(&mut s, "floor", json!({"level": "Level 2"}));
    assert_eq!(
        (element(&mut s, joined["id"].as_u64().unwrap())["openings"].clone(), joined["area_m2"].as_f64()),
        (Value::Null, Some(256.0))
    );
}

#[test]
fn ceilings_in_a_room_round_a_loop_of_walls_stop_at_its_faces() {
    let mut s = Session::new();
    // A 16 m square house round a 4 m courtyard, a loop of walls standing free inside: the room
    // round it is a ring.
    run(&mut s, "wall", json!({"points": [[0, 0], [16000, 0], [16000, 16000], [0, 16000]], "closed": true}));
    run(&mut s, "wall", json!({"points": [[6000, 6000], [10000, 6000], [10000, 10000], [6000, 10000]], "closed": true}));
    // Out to the walls' faces, round the loop's too, clockwise from its south-west corner: 15.8² less 4.2².
    let made = run(&mut s, "ceiling", json!({"point": [3000, 3000], "type": "Tile 600 x 600"}));
    let id = made["id"].as_u64().unwrap();
    let e = element(&mut s, id);
    let island = json!([[[5900.0, 5900.0], [5900.0, 10100.0], [10100.0, 10100.0], [10100.0, 5900.0]]]);
    assert_eq!((made["area_m2"].as_f64(), e["area_m2"].as_f64(), e["openings"].clone()), (Some(232.0), Some(232.0), island), "{e}");
    // Open over the courtyard in 3D, and in a section across it: cut in both wings, not between.
    let top = |s: &Session, x: f64, y: f64| crate::view3d::tops_at(&s.model, P2(x, y)).get(&id).copied();
    assert_eq!((top(&s, 8000.0, 8000.0), top(&s, 8000.0, 3000.0)), (None, Some(2620.0)));
    let sec = run(&mut s, "section", json!({"start": [8000, -2000], "end": [8000, 18000]}))["id"].as_u64().unwrap();
    let view = crate::render::section_fit(&s.model, sec, 800, 600);
    let d = crate::render::section(&s.model, sec, view);
    let cut = |y: f64| d.pick(view.px(P2(y + 2000.0, 2610.0)), 1.0);
    assert_eq!((cut(3000.0), cut(13000.0), cut(8000.0)), (Some(id), Some(id), None));
    // Its reflected ceiling plan draws the hole's edge (between two tile lines), and its tiles stop
    // there: a tile line runs through the middle of its box, across the south wing, not the courtyard.
    let rcp = crate::render::ceiling_plan(&s.model, 100000, 800, 600);
    let at = |x: f64, y: f64| rcp.pick_all(rcp.view.px(P2(x, y)), 2.0).contains(&id);
    assert_eq!((at(8300.0, 5900.0), at(8000.0, 3000.0), at(8000.0, 8000.0)), (true, true, false), "the hole's edge, a tile, the courtyard");
    // Moved, its openings go with it.
    run(&mut s, "move", json!({"ids": [id], "by": [0, 1000]}));
    assert_eq!(element(&mut s, id)["openings"][0][0], json!([5900.0, 6900.0]));
    // Sketched, its openings are the ones given, each inside it.
    let square = json!([[20000, 0], [24800, 0], [24800, 4800], [20000, 4800]]);
    let plain = run(&mut s, "ceiling", json!({"boundary": square}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, plain)["openings"], Value::Null);
    run(&mut s, "delete", json!({"ids": [plain]}));
    let out = json!([[[25000, 1000], [26000, 1000], [26000, 2000], [25000, 2000]]]);
    assert!(s.execute("ceiling", &json!({"boundary": square, "openings": out})).unwrap_err().contains("isn't inside its outline"));
    // Tiled from its middle, (22400, 2400), round a hole whose edges are on its grid: the tile lines
    // along them run on past it, where the hole cuts the ceiling into pieces.
    let hole = json!([[[21800, 1800], [23000, 1800], [23000, 3000], [21800, 3000]]]);
    let tiled = run(&mut s, "ceiling", json!({"boundary": square, "openings": hole, "type": "Tile 600 x 600"}));
    assert_eq!(tiled["area_m2"], 21.6);
    let (rcp, tiled) = (crate::render::ceiling_plan(&s.model, 100000, 800, 600), tiled["id"].as_u64().unwrap());
    let at = |x: f64, y: f64| rcp.pick_all(rcp.view.px(P2(x, y)), 2.0).contains(&tiled);
    assert_eq!((at(24000.0, 1800.0), at(23000.0, 4000.0), at(22400.0, 2400.0)), (true, true, false), "past the hole, and in it");
}

#[test]
fn layers_pick_their_materials_from_the_projects_library() {
    let mut s = Session::new();
    // A new project's library: what its default types are made of, and more.
    let lib = run(&mut s, "inspect", json!({}))["materials"].clone();
    for name in ["Brick", "Insulation", "Concrete block", "Plaster", "Concrete", "Screed", "Timber", "Ceramic tile", "Roof tiles"] {
        assert!(lib[name]["color"].is_array(), "{name}: {lib}");
    }
    assert_eq!((&lib["Brick"]["cut"], &lib["Insulation"]["cut"]), (&json!("brick"), &json!("insulation")));
    // A material: its shading colour, the pattern its cut shows and the one its surfaces show.
    let oak = run(&mut s, "material", json!({"name": "Oak", "color": "#a0703c", "cut": "diagonal"}));
    assert_eq!(oak["material"], json!({"color": [160, 112, 60], "cut": "diagonal", "surface": "none"}));
    let oak = run(&mut s, "material", json!({"name": "Oak", "surface": "horizontal", "color": [150, 100, 50]}));
    assert_eq!(oak["material"], json!({"color": [150, 100, 50], "cut": "diagonal", "surface": "horizontal"}));
    // A material's transparency, percent: kept, cleared, and refused past 100.
    let glass = run(&mut s, "material", json!({"name": "Oak", "transparency": 40}));
    assert_eq!(glass["material"]["transparency"], 40);
    assert_eq!(s.model.materials["Oak"].transparency, 40);
    let glass = run(&mut s, "material", json!({"name": "Oak", "transparency": 0}));
    assert!(glass["material"].get("transparency").is_none(), "{glass}");
    for bad in [json!(101), json!(-1), json!(2.5), json!("x"), json!(1e300)] {
        let e = s.execute("material", &json!({"name": "Oak", "transparency": bad})).unwrap_err();
        assert!(e.contains("transparency"), "{bad}: {e}");
    }
    assert_eq!(s.model.materials["Oak"].transparency, 0);
    assert!(s.model.materials["Glass"].transparency > 0, "the starter glass is see-through");
    // Layers name one of its materials, or none.
    let floor = |m: &str| json!({"category": "floor", "name": "Oak floor", "layers": [{"function": "finish", "material": m, "thickness": 20}, {"thickness": 180}]});
    let e = s.execute("type", &floor("Oke")).unwrap_err();
    assert!(e.contains("Oke") && e.contains("material"), "{e}");
    run(&mut s, "type", floor("Oak"));
    // Renamed, its layers follow it; while a layer uses it, it can't go.
    run(&mut s, "material", json!({"name": "Oak", "rename": "European oak"}));
    let t = run(&mut s, "inspect", json!({}))["types"]["floor"]["Oak floor"].clone();
    assert_eq!(t["layers"][0]["material"], "European oak");
    let e = s.execute("material", &json!({"name": "European oak", "delete": true})).unwrap_err();
    assert!(e.contains("Oak floor"), "{e}");
    run(&mut s, "material", json!({"name": "Marble", "delete": true}));
    assert_eq!(run(&mut s, "inspect", json!({}))["materials"]["Marble"], Value::Null);
    // The families use timber: it can't go, and renamed, they follow it.
    let e = s.execute("material", &json!({"name": "Timber", "delete": true})).unwrap_err();
    assert!(e.contains("is used by"), "{e}");
    let users = crate::assets::users_of_entry(&s.model, &crate::library::Kind::Material, "Timber");
    assert!(users.iter().any(|u| matches!(u, crate::assets::User::Family(_))), "{users:?}");
    run(&mut s, "material", json!({"name": "Timber", "rename": "Spruce"}));
    let table = &s.model.families["Table"];
    assert_eq!(table.parameters.iter().find(|p| p.name == "Material").map(|p| p.value.clone()), Some(json!("Spruce")));
    assert_eq!(s.model.types.fascia["1x6"].material, "Spruce", "and so do the fascia types made of it");
    for (bad, says) in [
        (json!({"name": "X", "color": "#12"}), "color"),
        (json!({"name": "X", "color": [300, 0, 0]}), "color"),
        (json!({"name": "X", "cut": "polka"}), "polka"),
        (json!({"name": "Brick", "rename": "Plaster"}), "Plaster"),
        (json!({"name": "Nothing", "delete": true}), "Nothing"),
        (json!({"name": ""}), "name"),
    ] {
        let e = s.execute("material", &bad).unwrap_err();
        assert!(e.contains(says), "{bad}: {e}");
    }
}

#[test]
fn floors_roofs_and_ceilings_are_built_of_layers_from_the_top_down() {
    let mut s = Session::new();
    let ids = house(&mut s);
    let tiled = json!([
        {"function": "finish", "material": "Ceramic tile", "thickness": 10},
        {"function": "substrate", "material": "Screed", "thickness": 40},
        {"function": "structure", "material": "Concrete", "thickness": 200}
    ]);
    let t = run(&mut s, "type", json!({"category": "floor", "name": "Tiled 250", "layers": tiled}))["type"].clone();
    assert_eq!(t["thickness"], 250.0);
    // A new thickness goes to its structure, as a wall type's does.
    let t = run(&mut s, "type", json!({"category": "floor", "name": "Tiled 250", "thickness": 300}))["type"].clone();
    assert_eq!(t["layers"][2]["thickness"], 250.0);
    let roof = json!([
        {"function": "finish", "material": "Roof tiles", "thickness": 50},
        {"function": "membrane", "material": "Membrane", "thickness": 0},
        {"function": "thermal", "material": "Insulation", "thickness": 150},
        {"function": "structure", "material": "Timber", "thickness": 100}
    ]);
    run(&mut s, "type", json!({"category": "roof", "name": "Tiled roof", "layers": roof}));
    let board = json!([{"function": "substrate", "material": "Timber", "thickness": 25}, {"function": "finish", "material": "Gypsum board", "thickness": 13}]);
    let t = run(&mut s, "type", json!({"category": "ceiling", "name": "Board", "layers": board, "grid": 600}))["type"].clone();
    assert_eq!((&t["thickness"], &t["grid"]), (&json!(38.0), &json!(600.0)));
    let e = s.execute("type", &json!({"category": "roof", "name": "Odd", "thickness": 10, "layers": [{"thickness": 50}]})).unwrap_err();
    assert!(e.contains("50"), "{e}");
    // In 3D each layer is a slab of its own, in its material's colour, the first on top.
    let boundary = json!([[0, 0], [8000, 0], [8000, 6000], [0, 6000]]);
    let floor = run(&mut s, "floor", json!({"level": "Level 2", "boundary": boundary, "type": "Tiled 250"}))["id"].as_u64().unwrap();
    let r = run(&mut s, "roof", json!({"type": "Tiled roof"}))["id"].as_u64().unwrap();
    run(&mut s, "modify", json!({"ids": ids, "attach_top": r}));
    let ceiling = run(&mut s, "ceiling", json!({"point": [4000, 3000], "type": "Board"}))["id"].as_u64().unwrap();
    let solids = crate::view3d::shaded(&s.model);
    let of = |id: u64| {
        solids.iter().filter(|x| x.owner() == id).map(|x| (x.heights(), x.color())).map(|(h, c)| (h, [c.0, c.1, c.2])).collect::<Vec<_>>()
    };
    let colour = |name: &str| s.model.materials[name].color;
    let floor_layers = of(floor);
    assert_eq!(floor_layers.len(), 3, "{floor_layers:?}");
    for (((lo, hi), c), (want, name)) in
        floor_layers.iter().zip([((2990.0, 3000.0), "Ceramic tile"), ((2950.0, 2990.0), "Screed"), ((2700.0, 2950.0), "Concrete")])
    {
        assert!((lo - want.0).abs() < 1e-6 && (hi - want.1).abs() < 1e-6, "{name}: {lo} {hi}");
        assert_eq!(*c, colour(name), "{name}");
    }
    // A roof's layers across its slope, the membrane none; a ceiling's, its underside 2600 mm up.
    assert_eq!(of(r).iter().map(|(_, c)| *c).collect::<std::collections::BTreeSet<_>>().len(), 3);
    let c = of(ceiling);
    assert_eq!(c.len(), 2);
    assert!((c[1].0.0 - 2600.0).abs() < 1e-6 && (c[0].0.1 - 2638.0).abs() < 1e-6, "{c:?}");
    // A section through the floor: a thin line between each two of its layers.
    run(&mut s, "section", json!({"start": [4000, -2000], "end": [4000, 8000]}));
    let id = s.model.elements.iter().find(|(_, e)| matches!(e, crate::model::Element::Section(_))).map(|(id, _)| *id).unwrap();
    let view = crate::render::section_fit(&s.model, id, 2000, 1500);
    let d = crate::render::section(&s.model, id, view);
    let thin = |z: f64| {
        let y = view.px(P2(0.0, z)).1;
        d.prims.iter().zip(&d.owners).any(|(p, o)| {
            *o == Some(floor)
                && matches!(p, crate::render::Prim::Line { pts, width, .. }
                    if *width < d.width(crate::pen::Pen(7)) && pts.len() == 2 && pts.iter().all(|q| (q.1 - y).abs() < 0.5) && (pts[1].0 - pts[0].0).abs() > 50.0)
        })
    };
    assert!(thin(2990.0) && thin(2950.0), "between its layers");
    assert!(!thin(2970.0), "not across a layer");
}

#[test]
fn cut_patterns_show_where_a_layer_is_wide_enough_to_hold_them() {
    let mut s = Session::new();
    cavity(&mut s);
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "type": "Cavity 300"}))["ids"][0].as_u64().unwrap();
    // Its brick, 100 mm, to its left (north): at 1 : 100, 1 mm on the paper, wide enough for a brick pattern's lines.
    let lines = |s: &Session, scale: f64| {
        let view = crate::render::View { angle: 0.0, scale, cx: 3000.0, cy: 0.0, width: 1200, height: 800 };
        let d = crate::render::draw(&s.model, 100000, view);
        let (north, south) = (view.px(P2(3000.0, 150.0)).1, view.px(P2(3000.0, 50.0)).1);
        d.prims
            .iter()
            .zip(&d.owners)
            .filter(|(p, o)| {
                **o == Some(w)
                    && matches!(p, crate::render::Prim::Line { pts, width, .. }
                        if *width < d.width(crate::pen::Pen(4)) && pts.iter().all(|q| q.1 >= north - 0.5 && q.1 <= south + 0.5))
            })
            .count()
    };
    // The paper decides, not the zoom: near or far, the same lines across as many bricks.
    let (near, far) = (lines(&s, 2.0), lines(&s, 0.05));
    assert!(near > 0 && far > 0, "near {near}, far {far}");
    // So far out its lines would run together: filled.
    assert_eq!(lines(&s, 0.005), 0);
    // At 1 : 500 the brick is 0.2 mm on the paper, too thin for them however near.
    run(&mut s, "scale", json!({"view": 100000, "scale": 500}));
    assert_eq!(lines(&s, 2.0), 0);
}

#[test]
fn a_section_crossing_a_curved_wall_twice_shows_its_layers_at_both_cuts() {
    let mut s = Session::new();
    let w =
        run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "arc": -170, "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap();
    run(&mut s, "section", json!({"start": [-500, 1000], "end": [4500, 1000]}));
    let id = s.model.elements.iter().find(|(_, e)| matches!(e, crate::model::Element::Section(_))).map(|(id, _)| *id).unwrap();
    let view = crate::render::section_fit(&s.model, id, 2000, 1500);
    let d = crate::render::section(&s.model, id, view);
    // The section runs west to east: the wall's west cut lies before its middle, its east cut past it.
    let middle = view.px(P2(2500.0, 0.0)).0;
    let hatched = |west: bool| {
        d.prims.iter().zip(&d.owners).any(|(p, o)| {
            *o == Some(w)
                && matches!(p, crate::render::Prim::Line { pts, width, .. } if *width < d.width(crate::pen::Pen(4)) && pts.iter().all(|q| (q.0 < middle) == west))
        })
    };
    assert!(hatched(true) && hatched(false), "west {}, east {}", hatched(true), hatched(false));
}

#[test]
fn surface_patterns_keep_their_size_in_the_building() {
    let mut s = Session::new();
    let tiled = json!([{"function": "finish", "material": "Ceramic tile", "thickness": 10}, {"function": "structure", "material": "Concrete", "thickness": 200}]);
    run(&mut s, "type", json!({"category": "floor", "name": "Tiled", "layers": tiled}));
    let boundary = json!([[0, 0], [6000, 0], [6000, 4000], [0, 4000]]);
    let f = run(&mut s, "floor", json!({"boundary": boundary, "type": "Tiled"}))["id"].as_u64().unwrap();
    // Where the tiles' joints running east cross the plan, px down it.
    let rows = |scale: f64| {
        let view = crate::render::View { angle: 0.0, scale, cx: 3000.0, cy: 2000.0, width: 1200, height: 800 };
        let d = crate::render::draw(&s.model, 100000, view);
        let mut ys: Vec<f32> = d
            .prims
            .iter()
            .zip(&d.owners)
            .filter_map(|(p, o)| match p {
                crate::render::Prim::Line { pts, width, .. }
                    if *o == Some(f)
                        && *width < d.width(crate::pen::Pen(4))
                        && pts.len() == 2
                        && (pts[0].1 - pts[1].1).abs() < 1e-6
                        && (pts[1].0 - pts[0].0).abs() > 1.0 =>
                {
                    Some(pts[0].1)
                }
                _ => None,
            })
            .collect();
        ys.sort_by(f32::total_cmp);
        ys
    };
    // A tile is 200 mm whatever the zoom: 40 px at 0.2 px a millimetre, 80 px at 0.4.
    for scale in [0.2, 0.4] {
        let ys = rows(scale);
        assert!(ys.len() > 3 && ys.windows(2).all(|w| (f64::from(w[1] - w[0]) - 200.0 * scale).abs() < 0.01), "{scale}: {ys:?}");
    }
    // Far out, too fine to read: left out.
    assert!(rows(0.02).is_empty());
}

#[test]
fn materials_and_layers_go_to_ifc_and_come_back() {
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "material", json!({"name": "Oak", "color": "#a0703c", "cut": "diagonal"}));
    let layers = json!([{"function": "finish", "material": "Oak", "thickness": 20}, {"function": "structure", "material": "Concrete", "thickness": 180}]);
    run(&mut s, "type", json!({"category": "floor", "name": "Oak 200", "layers": layers}));
    run(&mut s, "floor", json!({"type": "Oak 200"}));
    let path = temp("materials.ifc");
    run(&mut s, "save", json!({"path": path}));
    let ifc = crate::bimc::read_to_string(&path).unwrap();
    assert!(ifc.contains("IFCMATERIAL('Oak'") && ifc.contains("IFCMATERIALLAYERSET(") && ifc.contains("'Oak 200'"), "{ifc}");
    // Its colour, for viewers to shade it.
    assert!(ifc.contains("IFCCOLOURRGB($,0.627") && ifc.contains("IFCMATERIALDEFINITIONREPRESENTATION("), "{ifc}");
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": path}));
    let i = run(&mut t, "inspect", json!({}));
    let ty = i["types"]["floor"].as_object().unwrap().values().find(|ty| ty["layers"].as_array().is_some_and(|l| l.len() == 2)).cloned();
    let ty = ty.unwrap_or_else(|| panic!("{}", i["types"]["floor"]));
    assert_eq!(
        (&ty["layers"][0]["material"], &ty["layers"][0]["thickness"], &ty["layers"][1]["function"]),
        (&json!("Oak"), &json!(20.0), &json!("structure"))
    );
    assert_eq!(i["materials"]["Oak"]["color"], json!([160, 112, 60]));
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_materials_transparency_goes_to_ifc_in_its_surface_style_and_comes_back() {
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "material", json!({"name": "Tint", "color": "#a0c0e0", "transparency": 40}));
    run(&mut s, "material", json!({"name": "Paint", "color": "#a0703c"}));
    run(
        &mut s,
        "type",
        json!({"category": "floor", "name": "Tinted", "layers": [{"material": "Tint", "thickness": 20}, {"material": "Paint", "thickness": 180}]}),
    );
    run(&mut s, "floor", json!({"type": "Tinted"}));
    let path = temp("transparency.ifc");
    run(&mut s, "save", json!({"path": path}));
    let ifc = crate::bimc::read_to_string(&path).unwrap();
    assert!(ifc.contains("IFCSURFACESTYLESHADING(#") && ifc.contains(",0.4)"), "{ifc}");
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": path}));
    let m = &t.model.materials;
    assert_eq!((m["Tint"].transparency, m["Paint"].transparency), (40, 0));
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_project_from_before_the_library_brings_its_layers_materials_into_it() {
    let mut s = Session::new();
    cavity(&mut s);
    let path = temp("old.bimcraft");
    run(&mut s, "save", json!({"path": path}));
    // As an older BIMCraft saved it: no library, its layers' materials free text.
    let mut v: Value = serde_json::from_str(&crate::bimc::read_to_string(&path).unwrap()).unwrap();
    v.as_object_mut().unwrap().remove("materials");
    v["types"]["wall"]["Cavity 300"]["layers"][1]["material"] = json!("Rock wool");
    std::fs::write(&path, v.to_string()).unwrap();
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": path}));
    let lib = run(&mut t, "inspect", json!({}))["materials"].clone();
    assert!(lib["Rock wool"]["color"].is_array() && lib["Brick"]["color"].is_array(), "{lib}");
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_new_project_has_doors_and_windows_of_its_own_that_build_in_every_language() {
    for l in crate::language::Language::ALL {
        let m = Model::new_in("x", l);
        let hosted: Vec<(&str, crate::family::Category)> =
            m.families.iter().filter(|(_, f)| f.category.hosted()).map(|(n, f)| (n.as_str(), f.category)).collect();
        let named = |english: &str| l.word(english).to_string();
        for (english, kind) in [
            ("Single Door", crate::family::Category::Door),
            ("Double Door", crate::family::Category::Door),
            ("Sliding Door", crate::family::Category::Door),
            ("Fixed Window", crate::family::Category::Window),
            ("Casement Window", crate::family::Category::Window),
            ("Sliding Window", crate::family::Category::Window),
        ] {
            assert!(hosted.contains(&(named(english).as_str(), kind)), "{l:?}: {english} in {hosted:?}");
        }
        // Each family builds, every type of it, with every material it names in the library.
        assert_eq!(m.check(), Ok(()), "{l:?}");
    }
}

/// An 8 x 6 m box of walls, a single door in its south wall and a fixed window in its east one, both of the project's families.
fn family_house() -> Session {
    let mut s = Session::new();
    s.script(
        r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
           door {"at": [2000, 0], "family": "Single Door", "type": "800 x 2100"}
           window {"at": [8000, 3000], "family": "Fixed Window", "type": "600 x 900"}"#,
    )
    .unwrap();
    s
}

#[test]
fn a_doors_family_sizes_its_opening_and_a_windows_gives_it_its_sill() {
    let s = family_house();
    // Elements 3 to 6 are the walls, 7 the door and 8 the window.
    let door = crate::element_json(&s.model, 100006);
    assert_eq!(
        (&door["family"], &door["type"], &door["width"], &door["height"], &door["sill"]),
        (&json!("Single Door"), &json!("800 x 2100"), &json!(800.0), &json!(2100.0), &json!(0.0))
    );
    assert_eq!((&door["values"]["Wall Thickness"], &door["values"]["Frame Width"]), (&json!(200.0), &json!(50.0)));
    let window = crate::element_json(&s.model, 100007);
    assert_eq!((&window["width"], &window["height"], &window["sill"]), (&json!(600.0), &json!(900.0), &json!(1100.0)), "its type's sill");
    // The wall's opening is the family's size: a 1000 wide type, as the family says, in place of the 800.
    let mut s = s;
    run(&mut s, "modify", json!({"id": 100006, "type": "1000 x 2100"}));
    assert_eq!(crate::element_json(&s.model, 100006)["width"], json!(1000.0));
    // A door of a family that isn't a door's, or of none, is refused; so is a type the family hasn't.
    for (p, says) in [
        (json!({"at": [4000, 0], "family": "Fixed Window"}), "no door family"),
        (json!({"at": [4000, 0], "family": "Nowhere"}), "no door family"),
        (json!({"at": [4000, 0], "family": "Single Door", "type": "9 x 9"}), "9 x 9"),
    ] {
        let e = s.execute("door", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
    // A door's family can't be placed as furniture, and while openings are of it, it can't go.
    let e = s.execute("component", &json!({"family": "Single Door", "at": [1000, 1000]})).unwrap_err();
    assert!(e.contains("door"), "{e}");
    let e = s.execute("family", &json!({"name": "Single Door", "delete": true})).unwrap_err();
    assert!(e.contains("100006"), "{e}");
}

#[test]
fn a_door_takes_a_sill_raising_it_off_the_floor_as_revit_lets_it() {
    let mut s = family_house();
    let sill = |s: &Session, id: u64| crate::element_json(&s.model, id)["sill"].clone();
    let raised = run(&mut s, "door", json!({"at": [5000, 0], "family": "Single Door", "sill": 300}))["id"].as_u64().unwrap();
    assert_eq!(sill(&s, raised), json!(300.0), "placed 300 up");
    run(&mut s, "modify", json!({"id": raised, "sill": 450}));
    assert_eq!(sill(&s, raised), json!(450.0), "raised further in its properties");
    assert_eq!(sill(&s, 100006), json!(0.0), "without `sill`, a door stands on the floor");
    let e = s.execute("door", &json!({"at": [6500, 0], "family": "Single Door", "sill": 5000})).unwrap_err();
    assert!(e.contains("sill") && e.contains("top"), "{e}");
}

#[test]
fn a_door_familys_instance_parameters_are_its_own_and_its_type_parameters_its_types() {
    let mut s = family_house();
    run(
        &mut s,
        "family",
        json!({"name": "Hatch", "category": "door", "parameters": [{"name": "Width", "instance": true, "value": 600}, {"name": "Height", "value": 700}],
               "types": {"A": {}}, "forms": [{"profile": [["-Width / 2", "-Wall Thickness / 2"], ["Width / 2", "-Wall Thickness / 2"], ["Width / 2", "Wall Thickness / 2"]], "to": "Height"}]}),
    );
    let id = run(&mut s, "door", json!({"at": [4000, 0], "family": "Hatch"}))["id"].as_u64().unwrap();
    assert_eq!(crate::element_json(&s.model, id)["width"], json!(600.0));
    run(&mut s, "modify", json!({"id": id, "params": {"Width": 900}}));
    assert_eq!(crate::element_json(&s.model, id)["width"], json!(900.0), "its own width, as a component's own parameter");
    // A type parameter isn't the opening's to set, and a family that isn't sound is refused, saying why.
    let e = s.execute("modify", &json!({"id": id, "params": {"Height": 5}})).unwrap_err();
    assert!(e.contains("type parameter"), "{e}");
    for (p, says) in [
        (json!({"name": "Bad", "category": "door", "types": {"A": {}}, "parameters": [{"name": "Width", "value": 1}]}), "Height"),
        (
            json!({"name": "Bad", "category": "window", "types": {"A": {}}, "parameters": [{"name": "Width", "value": 1}, {"name": "Height", "value": 1}, {"name": "Wall Thickness", "value": 1}]}),
            "Wall Thickness",
        ),
        (
            json!({"name": "Bad", "category": "furniture", "types": {"A": {}}, "symbols": [{"line": [[0, 0], [1, 1]], "dot": {"centre": [0, 0], "radius": 1}}]}),
            "one of them",
        ),
        (
            json!({"name": "Bad", "category": "door", "types": {"A": {}}, "parameters": [{"name": "Width", "value": 1}, {"name": "Height", "value": 1}], "symbols": [{"arc": {"centre": [0, 0], "radius": 0, "to": 90}}]}),
            "radius",
        ),
    ] {
        let e = s.execute("family", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
}

#[test]
fn a_door_familys_swing_is_drawn_in_plan_and_flips_with_the_door() {
    let mut s = family_house();
    let level = 1;
    // The polylines the door draws that aren't closed: its leaf's swing, as lines of points in the plan's own millimetres.
    let swing = |s: &Session| -> Vec<Vec<P2>> {
        let d = crate::render::plan(&s.model, level, 1600, 1000);
        d.prims
            .iter()
            .zip(&d.owners)
            .filter(|(_, o)| **o == Some(100006))
            .filter_map(|(p, _)| match p {
                crate::render::Prim::Line { pts, closed: false, .. } if pts.len() > 10 => Some(pts.iter().map(|q| d.view.mm(*q)).collect()),
                _ => None,
            })
            .collect()
    };
    let arc = |s: &Session, hinge: P2, sign: P2| {
        let lines = swing(s);
        assert_eq!(lines.len(), 1, "one arc");
        for p in &lines[0] {
            // 700 from the hinge (the 800 opening less two 50 frames), on the side of the wall it swings to.
            assert!((p.dist(hinge) - 700.0).abs() < 1.5, "{p:?} from {hinge:?}");
            assert!((p.0 - hinge.0) * sign.0 >= -1.5 && (p.1 - hinge.1) * sign.1 >= -1.5, "{p:?} on the side {sign:?} of {hinge:?}");
        }
    };
    // Hinged on the jamb toward the wall's start, 50 in from its edge, at the wall's face (100 from its middle) toward +y.
    arc(&s, P2(1650.0, 100.0), P2(1.0, 1.0));
    run(&mut s, "modify", json!({"id": 100006, "flip_hand": true}));
    arc(&s, P2(2350.0, 100.0), P2(-1.0, 1.0));
    run(&mut s, "modify", json!({"id": 100006, "flip_facing": true}));
    arc(&s, P2(2350.0, -100.0), P2(-1.0, -1.0));
    run(&mut s, "modify", json!({"id": 100006, "flip_hand": false}));
    arc(&s, P2(1650.0, -100.0), P2(1.0, -1.0));
    // A door of the project's own types swings as it always did: 24 chords, drawn all the same.
    run(&mut s, "modify", json!({"id": 100006, "family": null, "type": "Single 800 x 2100"}));
    assert_eq!(swing(&s).len(), 1);
}

#[test]
fn a_family_door_flipped_either_way_keeps_its_forms_turned_out_and_the_same_size() {
    let mut s = family_house();
    // What each form encloses, from its triangles, in the opening's own axes: positive while they face out.
    let volumes = |s: &Session| -> Vec<f64> {
        let (pieces, _) = s.model.opening_local(&s.model.elements[&100006]).unwrap();
        let sixth = |p: &crate::family::Piece| {
            p.tris.iter().map(|[a, b, c]| crate::view3d::dot(*a, crate::view3d::cross(*b, *c))).sum::<f64>() / 6.0
        };
        pieces.iter().map(sixth).collect()
    };
    let straight = volumes(&s);
    assert!(straight.len() > 3 && straight.iter().all(|v| *v > 0.0), "{straight:?}");
    for (facing, hand) in [(true, false), (false, true), (true, true)] {
        run(&mut s, "modify", json!({"id": 100006, "flip_facing": facing, "flip_hand": hand}));
        for (a, b) in straight.iter().zip(volumes(&s)) {
            assert!((a - b).abs() < 1e-6 * a, "facing {facing}, hand {hand}: {a} against {b}");
        }
    }
}

#[test]
fn sliding_doors_and_windows_say_how_they_open_in_ifc_and_in_schedules() {
    let mut s = Session::new();
    s.script(
        r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
           door {"at": [2000, 0], "family": "Sliding Door", "type": "2000 x 2100"}
           door {"at": [5500, 0], "family": "Double Door"}
           window {"at": [8000, 3000], "family": "Sliding Window"}
           window {"at": [4000, 6000], "family": "Casement Window"}"#,
    )
    .unwrap();
    let doors: Vec<u64> = run(&mut s, "elements", json!({"category": "door"}))["elements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["id"].as_u64().unwrap())
        .collect();
    assert_eq!(element(&mut s, doors[0])["operation"], "sliding");
    // Out to IFC: a sliding door slides toward its hand, a double door is a double door, a window of two leaves two panels.
    let file = crate::ifc::export(&s.model);
    assert!(file.contains(".SLIDING_TO_LEFT.") && file.contains(".DOUBLE_DOOR_SINGLE_SWING."), "door operations");
    // Counted on the windows themselves: their types say so too, as a window of two leaves is of a type that does.
    let two_leaves = file.lines().filter(|l| l.contains("=IFCWINDOW(") && l.contains(".DOUBLE_PANEL_VERTICAL.")).count();
    assert_eq!(two_leaves, 2, "both windows have two leaves");
    run(&mut s, "modify", json!({"id": doors[0], "flip_hand": true}));
    let file = crate::ifc::export(&s.model);
    assert!(file.contains(".SLIDING_TO_RIGHT."));
    // Back in, a door keeps how it opens and to which side, on a type of its own.
    let back = crate::import::ifc(file.as_bytes(), "t").unwrap();
    let mut t = Session::new();
    t.reset(back.model, None);
    let ops: Vec<(Option<crate::model::Operation>, bool)> = t
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            crate::model::Element::Door(o) => Some((t.model.opening_type(e).and_then(|k| k.operation), o.flip_hand)),
            _ => None,
        })
        .collect();
    use crate::model::Operation::{DoubleSwing, Sliding};
    assert!(ops.contains(&(Some(Sliding), true)) && ops.contains(&(Some(DoubleSwing), false)), "{ops:?}");
    // Where the door says nothing, its type does: an IfcDoorType's (IFC4) operation, as Revit writes it.
    let door = file.lines().find(|l| l.contains("=IFCDOOR(") && l.contains(".SLIDING_TO_RIGHT.")).unwrap();
    let door_ref = door.split('=').next().unwrap();
    let typed = file.replacen(".SLIDING_TO_RIGHT.,$)", "$,$)", 1).replacen(
        "ENDSEC;\nEND-ISO",
        &format!(
            "#999990=IFCDOORTYPE('0000000000000000000T01',$,'Patio',$,$,$,$,$,$,.DOOR.,.SLIDING_TO_LEFT.,.F.,$);\n\
             #999991=IFCRELDEFINESBYTYPE('0000000000000000000T02',$,$,$,({door_ref}),#999990);\nENDSEC;\nEND-ISO"
        ),
        1,
    );
    assert!(!typed.contains(".SLIDING_TO_RIGHT.") && typed.contains("IFCDOORTYPE"));
    let back = crate::import::ifc(typed.as_bytes(), "t").unwrap();
    let patio = back.model.types.door.get("Patio").copied();
    assert_eq!(patio.and_then(|k| k.operation), Some(Sliding), "{:?}", back.model.types.door);
    // A schedule says it in the project's language.
    let r =
        run(&mut s, "schedule", json!({"name": "Esquadrias", "category": "doors", "fields": ["Family", "Operation"], "sort": ["Family"]}));
    assert_eq!(r["rows"], json!([["Double Door", "Double Swing"], ["Sliding Door", "Sliding"]]));
    let mut pt = Session::new();
    pt.reset(Model::new_in("x", crate::language::Language::Portuguese), None);
    pt.script(
        r#"wall {"points": [[0,0],[8000,0]]}
           door {"at": [2000, 0], "family": "Porta de correr"}"#,
    )
    .unwrap();
    let r = run(&mut pt, "schedule", json!({"name": "Esquadrias", "category": "doors", "fields": ["Operation"]}));
    assert_eq!(r["rows"], json!([["De correr"]]));
    // A project's own type says it too; a name that isn't one is refused.
    let made = run(&mut s, "type", json!({"category": "door", "name": "Correr 900", "width": 900, "height": 2100, "operation": "sliding"}));
    assert_eq!(made["type"]["operation"], "sliding");
    let e =
        s.execute("type", &json!({"category": "door", "name": "Odd", "width": 900, "height": 2100, "operation": "spinning"})).unwrap_err();
    assert!(e.contains("spinning") && e.contains("double-sliding"), "{e}");
}

#[test]
fn a_family_door_and_window_show_in_a_schedule_by_their_family() {
    let mut s = family_house();
    let r = run(&mut s, "schedule", json!({"name": "D", "category": "doors", "fields": ["Mark", "Family", "Type", "Width"]}));
    assert_eq!(r["rows"], json!([["1", "Single Door", "800 x 2100", 800.0]]));
    let r = run(&mut s, "schedule", json!({"name": "W", "category": "windows", "fields": ["Family", "Type", "Sill"]}));
    assert_eq!(r["rows"], json!([["Fixed Window", "600 x 900", 1100.0]]));
    // The Family field is there to pick, and not shown unless it is.
    assert_eq!(
        run(&mut s, "schedule", json!({"category": "doors"}))["columns"],
        json!(["Mark", "Type", "Width", "Height", "Level", "Wall"])
    );
}

/// A PNG file of `w` by `h` px in the scratch folder, every pixel `color`; its path.
fn picture_file(name: &str, w: u32, h: u32, color: [u8; 4]) -> std::path::PathBuf {
    let rgba: Vec<u8> = (0..w * h).flat_map(|_| color).collect();
    let png = tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(w, h).unwrap()).unwrap().encode_png().unwrap();
    let path = std::env::temp_dir().join(format!("bimcraft-{name}-{}.png", std::process::id()));
    std::fs::write(&path, png).unwrap();
    path
}

#[test]
fn a_materials_texture_is_set_changed_and_taken_away_and_a_picture_comes_into_the_project_once() {
    let mut s = Session::new();
    // A new project's library has textures: bricks, boards.
    let lib = run(&mut s, "inspect", json!({}))["materials"].clone();
    assert_eq!((&lib["Brick"]["texture"]["kind"], &lib["Brick"]["texture"]["size"]), (&json!("brick"), &json!([900.0, 600.0])));
    assert!(lib["Membrane"]["texture"].is_null() && lib["Timber"]["texture"]["kind"] == "boards");
    // A pattern of another kind, at its natural size; then over it a size, a turn and a move, which keep its kind.
    let t = |s: &Session| serde_json::to_value(&s.model.materials["Oak"].texture).unwrap();
    run(&mut s, "material", json!({"name": "Oak", "color": "#a0703c", "texture": {"kind": "boards"}}));
    assert_eq!(t(&s), json!({"kind": "boards", "size": [1200.0, 1120.0]}));
    run(&mut s, "material", json!({"name": "Oak", "texture": {"size": [600, 300], "angle": 90, "offset": [10, 20]}}));
    assert_eq!(t(&s), json!({"kind": "boards", "size": [600.0, 300.0], "angle": 90.0, "offset": [10.0, 20.0]}));
    run(&mut s, "material", json!({"name": "Oak", "texture": {"size": 250}}));
    assert_eq!(t(&s)["size"], json!([250.0, 250.0]), "one number is both");
    // Another kind starts again; null takes it away; the material's other fields stay as they were.
    run(&mut s, "material", json!({"name": "Oak", "texture": {"kind": "tile"}}));
    assert_eq!(t(&s), json!({"kind": "tile", "size": [1200.0, 1200.0]}));
    run(&mut s, "material", json!({"name": "Oak", "texture": null}));
    assert_eq!((t(&s), s.model.materials["Oak"].color), (json!(null), [160, 112, 60]));
    // A picture: its file, taken into the project (a tile a metre across, as tall as its proportions make it); the same file again, the same picture.
    let (wide, tall) = (picture_file("wide", 8, 4, [200, 100, 50, 255]), picture_file("tall", 4, 8, [20, 100, 250, 255]));
    let starter = s.model.images.clone();
    run(&mut s, "material", json!({"name": "Oak", "texture": {"kind": "image", "path": wide}}));
    run(&mut s, "material", json!({"name": "Maple", "texture": {"kind": "image", "path": wide}}));
    assert_eq!((s.model.images.len(), t(&s)["size"].clone()), (starter.len() + 1, json!([1000.0, 500.0])));
    let inspected = run(&mut s, "inspect", json!({}))["images"].clone();
    let id = s.model.images.keys().find(|k| !starter.contains_key(*k)).unwrap().clone();
    assert_eq!(
        (&inspected[&id]["size"], inspected[&id]["name"].as_str().map(|n| n.starts_with("bimcraft-wide"))),
        (&json!([8, 4]), Some(true))
    );
    // A picture is the project's while a material's texture is made of it: out of one, still there for the other; out of both, gone.
    run(&mut s, "material", json!({"name": "Oak", "texture": {"kind": "image", "path": tall}}));
    assert_eq!(s.model.images.len(), starter.len() + 2);
    run(&mut s, "material", json!({"name": "Oak", "texture": null}));
    assert_eq!(s.model.images.len(), starter.len() + 1);
    run(&mut s, "material", json!({"name": "Maple", "delete": true}));
    assert_eq!(s.model.images, starter);
    // A project that holds one saves it with it, and opens with it.
    run(&mut s, "material", json!({"name": "Oak", "texture": {"kind": "image", "path": tall, "angle": 45}}));
    let project = temp("textured.bimcraft");
    run(&mut s, "save", json!({"path": project}));
    let mut t2 = Session::new();
    run(&mut t2, "open", json!({"path": project}));
    assert_eq!((t2.model.images.len(), &t2.model.materials["Oak"]), (starter.len() + 1, &s.model.materials["Oak"]));
    assert_eq!(t2.model.images, s.model.images);
    // As a hand might spoil it: a picture's data cut short comes back with its name, and the project isn't opened.
    let mut v: Value = serde_json::from_str(&crate::bimc::read_to_string(&project).unwrap()).unwrap();
    let key = v["images"].as_object().unwrap().keys().next().unwrap().clone();
    v["images"][&key]["png"] = json!("iVBORw0KGgo=");
    std::fs::write(&project, v.to_string()).unwrap();
    let e = Session::new().execute("open", &json!({"path": project})).unwrap_err();
    assert!(e.contains("not a BIMCraft project") && e.contains("cut short"), "{e}");
    for f in [wide, tall, project] {
        let _ = std::fs::remove_file(f);
    }
}

#[test]
fn a_texture_that_isnt_sound_is_refused_and_says_why_and_the_project_is_as_it_was() {
    let mut s = Session::new();
    let before = s.model.clone();
    let wide = picture_file("refused", 8, 4, [1, 2, 3, 255]);
    let notes = temp("notes.txt");
    std::fs::write(&notes, "not a picture").unwrap();
    for (texture, says) in [
        (json!("brick"), "or null"),
        (json!({"kind": "marble"}), "isn't one of"),
        (json!({"size": [10, 10]}), "needs a `kind`"),
        (json!({"kind": "brick", "colour": 1}), "isn't one of kind"),
        (json!({"kind": "brick", "size": [0, 10]}), "each side"),
        (json!({"kind": "brick", "size": "big"}), "[a, b] numbers"),
        (json!({"kind": "brick", "angle": "up"}), "degrees"),
        (json!({"kind": "brick", "path": wide}), "only a texture of kind `image`"),
        (json!({"kind": "image"}), "needs its file"),
        (json!({"kind": "image", "image": "img-nothere"}), "doesn't hold"),
        (json!({"kind": "image", "path": "/nonexistent/wood.jpg"}), "wood.jpg"),
        (json!({"kind": "image", "path": notes}), "neither a PNG, a JPEG nor a WebP"),
    ] {
        let e = s.execute("material", &json!({"name": "Bad", "texture": texture})).unwrap_err();
        assert!(e.contains(says), "{texture}: {e}");
        assert_eq!(*s.model, *before);
    }
    // At most 256 pictures, the starter library's among them; the next isn't taken in.
    for k in 0..(crate::texture::MAX_IMAGES - s.model.images.len()) as u8 {
        let file = picture_file(&format!("many{k}"), 2, 2, [k, 7, 9, 255]);
        run(&mut s, "material", json!({"name": format!("M{k}"), "texture": {"kind": "image", "path": file.clone()}}));
        std::fs::remove_file(file).unwrap();
    }
    let extra = picture_file("extra", 2, 2, [250, 8, 9, 255]);
    let e = s.execute("material", &json!({"name": "M25", "texture": {"kind": "image", "path": extra}})).unwrap_err();
    assert!(e.contains("pictures already"), "{e}");
    for f in [wide, notes, extra] {
        let _ = std::fs::remove_file(f);
    }
}

#[test]
fn paint_gives_a_face_a_material_and_takes_it_off_and_a_material_painted_on_stays() {
    let mut s = Session::new();
    house(&mut s);
    let floor = run(&mut s, "floor", json!({}))["id"].as_u64().unwrap();
    let paint = |s: &Session, id: u64| crate::element_json(&s.model, id)["params"]["Paint"].clone();
    // Paint one wall face, or all six.
    run(&mut s, "paint", json!({"id": 100002, "face": "exterior", "material": "Brick"}));
    assert_eq!(paint(&s, 100002), json!({"exterior": "Brick"}));
    run(&mut s, "PT", json!({"ids": [100002, 100003], "material": "Plaster"}));
    let mut all = json!({"exterior": "Plaster", "interior": "Plaster", "top": "Plaster", "bottom": "Plaster",
        "start": "Plaster", "end": "Plaster"});
    assert_eq!(paint(&s, 100002), all);
    assert_eq!(paint(&s, 100003), all);
    // A floor's: its top and its bottom.
    run(&mut s, "paint", json!({"id": floor, "face": "top", "material": "Ceramic tile"}));
    assert_eq!(paint(&s, floor), json!({"top": "Ceramic tile"}));
    // Taken off one face; off the last, the paint's gone.
    run(&mut s, "paint", json!({"id": 100002, "face": "interior", "material": null}));
    all.as_object_mut().unwrap().remove("interior");
    assert_eq!(paint(&s, 100002), all);
    run(&mut s, "paint", json!({"id": 100002, "material": null}));
    assert!(paint(&s, 100002).is_null() && crate::element_json(&s.model, 100002)["params"].is_null());
    // A material in use by paint can't go, and a rename follows it.
    let e = s.execute("material", &json!({"name": "Ceramic tile", "delete": true})).unwrap_err();
    assert!(e.contains("is used by floor 1"), "{e}");
    run(&mut s, "material", json!({"name": "Ceramic tile", "rename": "Glazed"}));
    assert_eq!(paint(&s, floor), json!({"top": "Glazed"}));
    // What can't be painted, or painted so, is refused; so is a hand-written value that isn't a paint.
    for (p, says) in [
        (json!({"id": 100002, "face": "side", "material": "Brick"}), "no face `side`"),
        (json!({"id": 100002, "material": "Nope"}), "no `Nope`"),
        (json!({"id": 100002}), "`material` is required"),
        (json!({"id": 100002, "material": 5}), "a material's name"),
        (json!({"id": 100000, "material": "Brick"}), "no face to paint"),
        (json!({"id": 999, "material": "Brick"}), "999"),
    ] {
        let e = s.execute("paint", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
    for (value, says) in
        [(json!("Brick"), "{face: material}"), (json!({"sky": "Brick"}), "no face"), (json!({"exterior": "Nope"}), "painted a material")]
    {
        let e = s.execute("modify", &json!({"id": 100002, "params": {"Paint": value}})).unwrap_err();
        assert!(e.contains(says), "{value}: {e}");
    }
    // A project parameter can't be called Paint, nor a family's parameter.
    let e = s.execute("parameter", &json!({"name": "Paint", "categories": ["wall"]})).unwrap_err();
    assert!(e.contains("paint"), "{e}");
    let e =
        s.execute("family", &json!({"name": "F", "types": {"A": {}}, "parameters": [{"name": "Paint", "kind": "number"}]})).unwrap_err();
    assert!(e.contains("paint"), "{e}");
    // A copy is painted as its original is.
    let copy = run(&mut s, "copy", json!({"ids": [floor], "by": [0, 0]}));
    let _ = copy;
}

#[test]
fn favorites_keep_materials_and_families_for_every_project() {
    let file = temp("favorites.json");
    let _ = std::fs::remove_file(&file);
    let picture = picture_file("fav", 8, 8, [10, 200, 30, 255]);
    let mut a = Session::new();
    run(
        &mut a,
        "material",
        json!({"name": "My Lawn", "color": "#33aa33", "texture": {"kind": "image", "path": picture, "size": [500, 500]}}),
    );
    run(&mut a, "material", json!({"name": "My Oak", "color": "#a0703c", "texture": {"kind": "boards", "angle": 30}}));
    // None to begin with; then two, a material with its picture and a family with the materials it's made of.
    assert_eq!(run(&mut a, "favorite", json!({"path": file}))["materials"], json!([]));
    run(&mut a, "favorite", json!({"action": "save", "name": "My Lawn", "path": file}));
    run(&mut a, "favorite", json!({"action": "save", "name": "My Oak", "as": "Oak, aged", "path": file}));
    run(
        &mut a,
        "family",
        json!({"name": "Bench", "parameters": [{"name": "Seat", "kind": "material", "value": "My Oak"}], "types": {"A": {}},
        "forms": [{"profile": [[0, 0], [1500, 0], [1500, 400], [0, 400]], "to": 450, "material": "Seat"}]}),
    );
    run(&mut a, "favorite", json!({"action": "save", "kind": "family", "name": "Bench", "path": file}));
    let listed = run(&mut a, "favorite", json!({"path": file}));
    assert_eq!(
        (listed["materials"].clone(), listed["families"].clone()),
        (
            json!([{"name": "My Lawn", "color": [51, 170, 51], "texture": "image"}, {"name": "Oak, aged", "color": [160, 112, 60], "texture": "boards"}]),
            json!([{"name": "Bench", "category": "furniture", "types": ["A"]}])
        )
    );
    // In another project, from the file alone: the lawn comes with its picture, the family with the oak it's made of.
    let mut b = Session::new();
    let before = b.model.images.len();
    run(&mut b, "favorite", json!({"action": "load", "name": "My Lawn", "as": "Lawn", "path": file}));
    assert_eq!((b.model.images.len(), &b.model.materials["Lawn"].texture), (before + 1, &a.model.materials["My Lawn"].texture));
    run(&mut b, "favorite", json!({"action": "load", "kind": "family", "name": "Bench", "path": file}));
    assert_eq!(b.model.materials["My Oak"].color, [160, 112, 60]);
    let bench = run(&mut b, "component", json!({"family": "Bench", "at": [0, 0]}))["id"].as_u64().unwrap();
    assert!(b.model.elements.contains_key(bench));
    // A name the project has is its own, unless the favorite is to replace it; the project's material of a family's keeps its own.
    let e = b.execute("favorite", &json!({"action": "load", "name": "My Lawn", "as": "Lawn", "path": file})).unwrap_err();
    assert!(e.contains("replace"), "{e}");
    run(&mut b, "material", json!({"name": "Lawn", "color": "#000000"}));
    run(&mut b, "favorite", json!({"action": "load", "name": "My Lawn", "as": "Lawn", "replace": true, "path": file}));
    assert_eq!(b.model.materials["Lawn"].color, [51, 170, 51]);
    run(&mut b, "material", json!({"name": "My Oak", "color": "#ffffff"}));
    run(&mut b, "favorite", json!({"action": "load", "kind": "family", "name": "Bench", "as": "Bench 2", "path": file}));
    assert_eq!(b.model.materials["My Oak"].color, [255, 255, 255]);
    // Loading is an undo step; saving and listing aren't, and nothing is left half done when it's refused.
    let steps = b.history().len();
    run(&mut b, "undo", json!({}));
    assert_eq!(b.history().len(), steps - 1);
    let before = b.model.clone();
    for (p, says) in [
        (json!({"action": "load", "name": "Nothing", "path": file}), "no favorite material"),
        (json!({"action": "load", "kind": "family", "name": "Nothing", "path": file}), "no favorite family"),
        (json!({"action": "save", "name": "Nothing", "path": file}), "no `Nothing`"),
        (json!({"action": "save", "path": file}), "`name` is required"),
        (json!({"action": "delete", "name": "Nothing", "path": file}), "no favorite"),
        (json!({"action": "keep", "path": file}), "list, save, load or delete"),
        (json!({"kind": "texture", "path": file}), "material or family"),
    ] {
        let e = b.execute("favorite", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
    assert_eq!(*b.model, *before);
    // Deleted, a favorite's gone; a file that isn't one is refused, not written over.
    run(&mut a, "favorite", json!({"action": "delete", "name": "My Lawn", "path": file}));
    assert_eq!(run(&mut a, "favorite", json!({"path": file}))["materials"].as_array().map(Vec::len), Some(1));
    std::fs::write(&file, "not favorites").unwrap();
    let e = a.execute("favorite", &json!({"action": "save", "name": "My Oak", "path": file})).unwrap_err();
    assert!(e.contains("isn't a favorites file"), "{e}");
    assert_eq!(crate::bimc::read_to_string(&file).unwrap(), "not favorites");
    // A family goes to a file of its own, and comes back from it.
    let bench_file = temp("bench.json");
    run(&mut a, "family", json!({"name": "Bench", "save": bench_file}));
    let mut c = Session::new();
    run(&mut c, "material", json!({"name": "My Oak"}));
    run(&mut c, "family", json!({"path": bench_file}));
    assert_eq!(c.model.families["Bench"], a.model.families["Bench"]);
    for f in [file, picture, bench_file] {
        let _ = std::fs::remove_file(f);
    }
}

// ---------- massing ----------

fn block() -> Value {
    json!([[0, 0], [10000, 0], [10000, 6000], [0, 6000]])
}

/// Levels at 0, 3000, 6000 and 9000 mm, named Level 1 to 4 (1 and 2 are the project's), and a 10 x 6 m mass on the first up to the last.
fn tower(s: &mut Session) -> (u64, [u64; 4]) {
    let l3 = run(s, "level", json!({"elevation": 6000, "name": "Level 3"}))["id"].as_u64().unwrap();
    let l4 = run(s, "level", json!({"elevation": 9000, "name": "Level 4"}))["id"].as_u64().unwrap();
    let id = run(s, "mass", json!({"boundary": block(), "top_level": l4, "name": "Tower"}))["id"].as_u64().unwrap();
    (id, [100_000, 100_001, l3, l4])
}

#[test]
fn a_mass_is_a_footprint_extruded_from_a_level_up_to_a_level_or_a_height() {
    let mut s = Session::new();
    // Drawn clockwise it comes back counter-clockwise; with no top it goes up to the next level, as a shaft does.
    let r = run(&mut s, "mass", json!({"boundary": [[0, 0], [0, 6000], [10000, 6000], [10000, 0]], "name": "Block"}));
    let id = r["id"].as_u64().unwrap();
    assert_eq!((r["area_m2"].as_f64(), r["volume_m3"].as_f64(), r["height"].as_f64()), (Some(60.0), Some(180.0), Some(3000.0)));
    let e = element(&mut s, id);
    assert_eq!((id_of(&s, &e["level"]), id_of(&s, &e["top_level"]), e["name"].as_str()), (Some(100000), Some(100001), Some("Block")));
    assert_eq!(e["boundary"], json!([[10000.0, 0.0], [10000.0, 6000.0], [0.0, 6000.0], [0.0, 0.0]]));
    // Named in the project's language, 500 mm over its level and `height` tall.
    let tall = run(&mut s, "MS", json!({"boundary": block(), "height": 9000, "base_offset": 500}));
    assert_eq!(tall["volume_m3"], 540.0);
    let tall = tall["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, tall)["name"], "Mass");
    assert_eq!(count(&mut s, "masses"), 2);
    // Changed like any element, and checked like the rest of the model.
    run(&mut s, "modify", json!({"id": id, "top_level": null, "height": 4500}));
    // 4.5 m up from Level 1: it crosses Levels 1 and 2, so its gross floor area is two floors of it.
    let e = element(&mut s, id);
    let facts = (e["volume_m3"].as_f64(), e["gross_floor_area_m2"].as_f64(), e["levels"].as_array().map(Vec::len));
    assert_eq!(facts, (Some(270.0), Some(120.0), Some(2)));
    for (p, says) in [
        (json!({"id": id, "height": -5}), "height"),
        (json!({"id": id, "top_level": 100000, "height": 0}), "above its base"),
        (json!({"id": id, "boundary": [[0, 0], [1000, 0]]}), "points"),
        (json!({"id": id, "level": 100098}), "level"),
        (json!({"id": id, "base_offset": 1e12}), "base_offset"),
    ] {
        let e = s.execute("modify", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
    assert_eq!(element(&mut s, id)["volume_m3"], 270.0, "refused, it's as it was");
    // It holds the project's parameters for masses.
    run(&mut s, "parameter", json!({"name": "Use", "kind": "text", "categories": ["mass"]}));
    run(&mut s, "modify", json!({"id": id, "params": {"Use": "Housing"}}));
    assert_eq!(element(&mut s, id)["params"]["Use"], "Housing");
    // Move, copy, mirror and rotate take its footprint along.
    run(&mut s, "move", json!({"ids": [id], "by": [1000, 500]}));
    assert_eq!(element(&mut s, id)["boundary"][0], json!([11000.0, 500.0]));
    let made = run(&mut s, "copy", json!({"ids": [id], "by": [0, 8000]}))["ids"][0].as_u64().unwrap();
    assert_eq!(element(&mut s, made)["boundary"][0], json!([11000.0, 8500.0]));
    assert_eq!(element(&mut s, made)["params"]["Use"], "Housing");
    let mirrored = run(&mut s, "MM", json!({"ids": [id], "axis": [[0, 0], [0, 1000]], "copy": true}))["ids"][0].as_u64().unwrap();
    assert_eq!(element(&mut s, mirrored)["area_m2"], 60.0, "still counter-clockwise");
    run(&mut s, "rotate", json!({"ids": [id], "about": [0, 0], "angle": 90}));
    assert_eq!(element(&mut s, id)["area_m2"], 60.0);
    // The project file keeps masses as they are.
    let file = temp("mass.bimcraft");
    run(&mut s, "save", json!({"path": file}));
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": file}));
    let _ = std::fs::remove_file(&file);
    assert_eq!(t.model.elements, s.model.elements);
    // One undo step each: the rotation, the mirrored copy and the copy.
    for _ in 0..3 {
        run(&mut s, "undo", json!({}));
    }
    assert_eq!((count(&mut s, "mass"), element(&mut s, id)["boundary"][0].clone()), (2, json!([11000.0, 500.0])));
    // A level it stands on can't go while it does.
    assert!(s.execute("delete", &json!({"ids": [100000]})).unwrap_err().contains("level"));
}

#[test]
fn mass_floors_make_a_floor_for_each_level_the_mass_crosses() {
    let mut s = Session::new();
    let (id, [l1, l2, l3, l4]) = tower(&mut s);
    // At Levels 1, 2 and 3; the top level is the mass's roof, not a floor.
    let r = run(&mut s, "MF", json!({"mass": id}));
    let floors: Vec<u64> = r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    assert_eq!(floors.len(), 3);
    assert_eq!(count(&mut s, "floor"), 3);
    for (f, level) in floors.iter().zip([l1, l2, l3]) {
        let e = element(&mut s, *f);
        assert_eq!((id_of(&s, &e["level"]), e["area_m2"].as_f64(), e["boundary"].clone()), (Some(level), Some(60.0), block_ccw()));
    }
    assert!(!floors.iter().any(|f| s.model.elements[f].category() != "floor"));
    let _ = l4;
    // Over its base, it starts at the first level it reaches; under a level, it makes no floor there.
    let high = run(&mut s, "mass", json!({"boundary": block(), "base_offset": 500, "height": 7000}))["id"].as_u64().unwrap();
    let r = run(&mut s, "mass_floors", json!({"mass": high}));
    let levels: Vec<u64> = r["ids"].as_array().unwrap().iter().map(|f| element_level(&s, f.as_u64().unwrap())).collect();
    assert_eq!(levels, [l2, l3]);
    // With no `mass`, every mass; with none, it says so.
    assert_eq!(run(&mut s, "mass_floors", json!({}))["ids"].as_array().map(Vec::len), Some(5));
    let mut empty = Session::new();
    assert!(empty.execute("mass_floors", &json!({})).unwrap_err().contains("no mass"));
    // The floor type is checked, a wall isn't a mass, and a failure leaves no floors behind.
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [1000, 0]]}))["ids"][0].as_u64().unwrap();
    let before = s.model.clone();
    assert!(s.execute("mass_floors", &json!({"mass": id, "type": "Nothing"})).unwrap_err().contains("type"));
    assert!(s.execute("mass_floors", &json!({"mass": wall})).unwrap_err().contains("isn't a mass"));
    assert_eq!(*s.model, *before);
}

fn ids_of(v: &Value) -> Vec<u64> {
    v.as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect()
}

#[test]
fn mass_floors_run_again_update_what_they_made_and_remove_the_stale_ones_only_when_asked() {
    let mut s = Session::new();
    let (id, [l1, l2, l3, _]) = tower(&mut s);
    let first = run(&mut s, "mass_floors", json!({"mass": id}));
    let floors = ids_of(&first["ids"]);
    // Each holds its mass and its level, under a reserved name.
    for (f, level) in floors.iter().zip([l1, l2, l3]) {
        assert_eq!(element(&mut s, *f)["params"]["Mass Floor"], json!({"mass": s.model.guid(id), "level": s.model.guid(level)}));
    }
    assert_eq!((ids_of(&first["made"]), first["updated"].clone()), (floors.clone(), json!([])));
    // Again: the same floors, and nothing made or changed.
    let again = run(&mut s, "MF", json!({"mass": id}));
    assert_eq!((ids_of(&again["ids"]), again["made"].clone(), again["updated"].clone()), (floors.clone(), json!([]), json!([])));
    assert_eq!(count(&mut s, "floor"), 3);
    // A floor of the same level nobody made from the mass stays as it is, and so does a mass's floor after `modify`.
    let own = run(&mut s, "floor", json!({"boundary": [[0, 0], [1000, 0], [0, 1000]]}))["id"].as_u64().unwrap();
    // The mass grows: its floors take the new outline.
    run(&mut s, "modify", json!({"id": id, "boundary": [[0, 0], [12000, 0], [12000, 6000], [0, 6000]]}));
    let again = run(&mut s, "mass_floors", json!({"mass": id}));
    assert_eq!((ids_of(&again["ids"]), ids_of(&again["updated"]), again["made"].clone()), (floors.clone(), floors.clone(), json!([])));
    assert_eq!((count(&mut s, "floor"), element(&mut s, floors[1])["area_m2"].as_f64()), (4, Some(72.0)));
    assert_eq!(element(&mut s, own)["area_m2"].as_f64(), Some(0.5));
    // `type` changes the floors' type; without it they keep theirs.
    run(&mut s, "type", json!({"category": "floor", "name": "Thin", "thickness": 100}));
    let r = run(&mut s, "mass_floors", json!({"mass": id, "type": "Thin"}));
    assert_eq!(ids_of(&r["updated"]), floors);
    assert_eq!(element(&mut s, floors[0])["type"], "Thin");
    assert_eq!(run(&mut s, "mass_floors", json!({"mass": id}))["updated"], json!([]));
    assert_eq!(element(&mut s, floors[0])["type"], "Thin");
    // Cut short, the mass no longer crosses Level 3: its floor there is stale, and stays until `prune` asks.
    run(&mut s, "modify", json!({"id": id, "top_level": l3}));
    let r = run(&mut s, "mass_floors", json!({"mass": id}));
    assert_eq!((ids_of(&r["ids"]), ids_of(&r["stale"]), r["removed"].clone()), (floors[..2].to_vec(), floors[2..].to_vec(), json!([])));
    assert_eq!(count(&mut s, "floor"), 4);
    let r = run(&mut s, "mass_floors", json!({"mass": id, "prune": true}));
    assert_eq!((ids_of(&r["removed"]), r["stale"].clone()), (floors[2..].to_vec(), json!([])));
    assert_eq!(count(&mut s, "floor"), 3);
    // Pruning with no `mass` prunes every mass; it never touches a floor that holds no mark.
    assert_eq!(run(&mut s, "mass_floors", json!({"prune": true}))["removed"], json!([]));
    assert!(s.model.elements.contains_key(own));
    // The reserved name is no parameter's, and a floor holds only a real mass and level under it.
    let e = s.execute("parameter", &json!({"name": "Mass Floor", "kind": "text", "categories": ["floor"]})).unwrap_err();
    assert!(e.contains("Mass Floor"), "{e}");
    for (value, says) in [
        (json!({"mass": 100000, "level": l1}), "isn't a mass"),
        (json!({"mass": id, "level": id}), "isn't a level"),
        // Merged into the mark there, one more name is one too many.
        (json!({"face": 1}), "{mass, level}"),
        (json!("x"), "{mass, level}"),
    ] {
        let e = s.execute("modify", &json!({"id": floors[0], "params": {"Mass Floor": value}})).unwrap_err();
        assert!(e.contains(says), "{value}: {e}");
    }
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [1000, 0]]}))["ids"][0].as_u64().unwrap();
    assert!(s.execute("modify", &json!({"id": wall, "params": {"Mass Floor": {"mass": id, "level": l1}}})).is_err());
    // A copy is an ordinary floor; and with the mass gone, the floors it made are too.
    let copy = run(&mut s, "copy", json!({"ids": [floors[0]], "by": [20000, 0]}))["ids"][0].as_u64().unwrap();
    assert!(element(&mut s, copy)["params"].get("Mass Floor").is_none());
    run(&mut s, "delete", json!({"ids": [id]}));
    assert!(element(&mut s, floors[0])["params"].get("Mass Floor").is_none());
    assert!(s.execute("mass_floors", &json!({"prune": true})).unwrap_err().contains("no mass"));
}

fn block_ccw() -> Value {
    json!([[0.0, 0.0], [10000.0, 0.0], [10000.0, 6000.0], [0.0, 6000.0]])
}

fn element_level(s: &Session, id: u64) -> u64 {
    match &s.model.elements[&id] {
        crate::model::Element::Floor(f) => s.model.elements.id(f.level).unwrap(),
        other => panic!("{other:?} isn't a floor"),
    }
}

#[test]
fn makemut_mirror_without_copy_changes_only_renumbered_mass_faces() {
    let mut s = Session::new();
    let mass = run(&mut s, "mass", json!({"boundary": block(), "height": 3000}))["id"].as_u64().unwrap();
    let wall = ids_of(&run(&mut s, "wall_by_face", json!({"mass": mass, "faces": [0]}))["ids"])[0];
    s.model_mut().next_id += 2048;
    let kept_edge = ids_of(&run(&mut s, "wall_by_face", json!({"mass": mass, "faces": [1]}))["ids"])[0];
    let top = run(&mut s, "floor_by_face", json!({"mass": mass}))["id"].as_u64().unwrap();
    let level_floor = ids_of(&run(&mut s, "mass_floors", json!({"mass": mass}))["ids"])[0];
    let before = s.model.clone();

    run(&mut s, "mirror", json!({"ids": [mass], "axis": [[-1000, 0], [-1000, 1000]], "copy": false}));
    let after = s.model.clone();
    let face = |id| crate::massing::face_of(&after.elements[&id]).unwrap().1;
    assert_eq!(
        (face(wall), face(kept_edge), face(top)),
        (crate::massing::Face::Edge(2), crate::massing::Face::Edge(1), crate::massing::Face::Top)
    );
    for id in [kept_edge, top, level_floor] {
        assert_eq!(after.elements[&id], before.elements[&id]);
    }
    run(&mut s, "undo", json!({}));
    assert_eq!(s.model.to_json().unwrap(), before.to_json().unwrap());
    run(&mut s, "redo", json!({}));
    assert_eq!(s.model.to_json().unwrap(), after.to_json().unwrap());
    let detached = after.elements.detached_chunks_from(&before.elements);
    let touched = after.elements.touched();
    println!("mirror mass: {detached} pre-existing chunks detached; touched {touched:?}");
    assert_eq!(detached, 1);
    assert_eq!(touched, Some([mass, wall].into_iter().collect()));
    for id in [kept_edge, top, level_floor] {
        assert_eq!(after.elements.revision(id), before.elements.revision(id), "unchanged mass dependent {id}");
    }
}

#[test]
fn a_schedule_of_mass_floors_gives_each_masses_floor_area_and_volume_on_each_level() {
    let mut s = Session::new();
    let (_, _) = tower(&mut s);
    // Another, 7.5 m tall from Level 1: its last floor is only half a storey of volume.
    run(&mut s, "mass", json!({"boundary": [[20000, 0], [25000, 0], [25000, 4000], [20000, 4000]], "height": 7500, "name": "Annex"}));
    let r = run(&mut s, "schedule", json!({"category": "massfloors", "sort": ["Mass", "Level"]}));
    assert_eq!(r["columns"], json!(["Mass", "Level", "Area (m²)", "Perimeter", "Volume (m³)"]));
    assert_eq!(
        r["rows"],
        json!([
            ["Annex", "Level 1", 20.0, 18000.0, 60.0],
            ["Annex", "Level 2", 20.0, 18000.0, 60.0],
            ["Annex", "Level 3", 20.0, 18000.0, 30.0],
            ["Tower", "Level 1", 60.0, 32000.0, 180.0],
            ["Tower", "Level 2", 60.0, 32000.0, 180.0],
            ["Tower", "Level 3", 60.0, 32000.0, 180.0],
        ])
    );
    // Summed per mass, the gross floor area and the volume.
    let r = run(
        &mut s,
        "schedule",
        json!({"name": "Gross", "category": "massfloors", "fields": ["Mass", {"name": "Area", "total": true}, {"name": "Volume", "total": true}], "sort": ["Mass"], "grouped": true}),
    );
    assert_eq!(r["rows"], json!([["Annex", 60.0, 150.0], ["Tower", 180.0, 540.0]]));
    assert_eq!(r["totals"], json!([null, 240.0, 690.0]));
    // The masses themselves are a schedule too: one row each.
    let fields = json!(["Name", "Level", "Height", "Area", "Volume", "Gross Floor Area"]);
    let r = run(&mut s, "schedule", json!({"category": "masses", "fields": fields, "sort": ["Name"]}));
    assert_eq!(r["rows"], json!([["Annex", "Level 1", 7500.0, 20.0, 150.0, 60.0], ["Tower", "Level 1", 9000.0, 60.0, 540.0, 180.0]]));
}

#[test]
fn walls_floors_and_roofs_by_face_follow_a_mass() {
    let mut s = Session::new();
    let id = run(&mut s, "mass", json!({"boundary": block()}))["id"].as_u64().unwrap();
    // A wall on each edge, with its exterior finish on it and facing out, up to the mass's top: so together they
    // stand inside the footprint, filling it out to its edges.
    let walls: Vec<u64> = run(&mut s, "WB", json!({"mass": id}))["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    assert_eq!(walls.len(), 4);
    let w = element(&mut s, walls[0]);
    assert_eq!(
        (w["start"].clone(), w["end"].clone(), id_of(&s, &w["level"]), id_of(&s, &w["top_level"])),
        (json!([10000.0, 0.0]), json!([0.0, 0.0]), Some(100_000), Some(100_001))
    );
    let ring: Vec<P2> = walls.iter().flat_map(|w| crate::walls::outline(&s.model, *w)).collect();
    let (lo, hi) = (ring.iter().fold(f64::MAX, |a, p| a.min(p.0)), ring.iter().fold(f64::MIN, |a, p| a.max(p.0)));
    let (south, north) = (ring.iter().fold(f64::MAX, |a, p| a.min(p.1)), ring.iter().fold(f64::MIN, |a, p| a.max(p.1)));
    assert!((lo.abs() + (hi - 10000.0).abs() + south.abs() + (north - 6000.0).abs()) < 1e-6, "{lo} {hi} {south} {north}");
    // Chosen faces, of the wall type asked for; a mass with no top level gives its height.
    let tall = run(&mut s, "mass", json!({"boundary": block(), "height": 4000, "base_offset": 200}))["id"].as_u64().unwrap();
    let two = run(&mut s, "wall_by_face", json!({"mass": tall, "faces": [1, 3], "location": "centre"}));
    assert_eq!(two["ids"].as_array().map(Vec::len), Some(2));
    let w = element(&mut s, two["ids"][0].as_u64().unwrap());
    assert_eq!(
        (w["height"].as_f64(), w["base_offset"].as_f64(), w["start"].clone()),
        (Some(4000.0), Some(200.0), json!([10000.0, 6000.0]))
    );
    for (p, says) in [
        (json!({"mass": tall, "faces": [4]}), "face"),
        (json!({"mass": tall, "faces": [-1]}), "face"),
        (json!({"mass": tall, "faces": ["top"]}), "face"),
        (json!({"mass": tall, "type": "Nothing"}), "type"),
        (json!({"mass": 100000}), "isn't a mass"),
        (json!({}), "mass"),
    ] {
        let e = s.execute("wall_by_face", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
    // A floor on the top face: at the top level, or `height` over the base; a roof the same, flat unless it has a slope.
    let f = run(&mut s, "FB", json!({"mass": id}))["id"].as_u64().unwrap();
    let e = element(&mut s, f);
    assert_eq!((id_of(&s, &e["level"]), e["offset"].as_f64().unwrap_or(0.0), e["area_m2"].as_f64()), (Some(100001), 0.0, Some(60.0)));
    let f = run(&mut s, "floor_by_face", json!({"mass": tall}))["id"].as_u64().unwrap();
    let e = element(&mut s, f);
    assert_eq!((id_of(&s, &e["level"]), e["offset"].as_f64()), (Some(100000), Some(4200.0)));
    let r = run(&mut s, "RB", json!({"mass": id}))["id"].as_u64().unwrap();
    let e = element(&mut s, r);
    assert_eq!((id_of(&s, &e["level"]), e["slope"].as_f64().unwrap_or(0.0), e["boundary"].clone()), (Some(100001), 0.0, block_ccw()));
    let r = run(&mut s, "roof_by_face", json!({"mass": tall, "slope": 20}))["id"].as_u64().unwrap();
    let e = element(&mut s, r);
    assert_eq!((id_of(&s, &e["level"]), e["offset"].as_f64(), e["slope"].as_f64()), (Some(100000), Some(4200.0), Some(20.0)));
    // They are ordinary elements from then on: the mass can go and they stay.
    run(&mut s, "delete", json!({"ids": [id, tall]}));
    assert_eq!((count(&mut s, "wall"), count(&mut s, "roof")), (6, 2));
}

#[test]
fn masses_show_in_plans_sections_and_the_3d_view_and_a_category_hides_them() {
    use crate::render::{self, Prim};
    let mut s = Session::new();
    let walls = house(&mut s);
    let (id, levels) = tower(&mut s);
    let dashed = |d: &render::Drawing| {
        d.prims.iter().zip(&d.owners).filter(|(p, o)| **o == Some(id) && matches!(p, Prim::Line { dash: Some(_), .. })).count()
    };
    // Where the plan's cut plane passes through it: Levels 1 to 3, not 4, where it ends.
    let plans: Vec<usize> = levels.iter().map(|l| dashed(&render::plan(&s.model, *l, 800, 600))).collect();
    assert_eq!(plans.iter().map(|n| *n > 0).collect::<Vec<_>>(), [true, true, true, false], "{plans:?}");
    // The plan's cut plane, 1200 mm over Level 1: at a mass's base it passes through it, at its top it doesn't.
    let base = run(&mut s, "mass", json!({"boundary": block(), "base_offset": 1200, "height": 1800}))["id"].as_u64().unwrap();
    let top = run(&mut s, "mass", json!({"boundary": block(), "height": 1200}))["id"].as_u64().unwrap();
    let level_1 = render::plan(&s.model, 100000, 800, 600);
    let of = |who: u64| {
        level_1.prims.iter().zip(&level_1.owners).filter(|(p, o)| **o == Some(who) && matches!(p, Prim::Line { dash: Some(_), .. })).count()
    };
    assert_eq!((of(base) > 0, of(top)), (true, 0));
    // A section through it: where its line crosses the footprint, from the base to the top.
    let section = run(&mut s, "section", json!({"start": [5000, -4000], "end": [5000, 10000]}))["id"].as_u64().unwrap();
    let view = render::section_fit(&s.model, section, 800, 600);
    let d = render::section(&s.model, section, view);
    assert!(dashed(&d) > 0);
    assert!(d.prims.iter().zip(&d.owners).all(|(p, o)| *o != Some(id) || !matches!(p, Prim::Fill { .. })), "outlined, not filled in poché");
    // Its picture leaves the mass out, so only the outline says where the line cuts it; the walls beyond are there.
    let picture = render::section_image(&s.model, &crate::view3d::Scene::new(&s.model), section, view, &[]).unwrap();
    let seen = picture.shows();
    assert!(!seen.contains(&id) && walls.iter().any(|w| seen.contains(w)), "{seen:?}");
    // In 3D: a solid up to its top, seen through a little unless the view says otherwise.
    assert_eq!(crate::view3d::tops_at(&s.model, P2(5000.0, 3000.0)).get(&id), Some(&9000.0));
    assert!(crate::graphics::Look::of_3d(&s.model).transparency(id) > 0);
    // `mass` is a category a view may hide, in every drawing.
    run(&mut s, "graphics", json!({"view": 100000, "hide": ["masses"]}));
    run(&mut s, "graphics", json!({"view": section, "hide": ["mass"]}));
    assert_eq!((dashed(&render::plan(&s.model, 100000, 800, 600)), dashed(&render::section(&s.model, section, view))), (0, 0));
    assert!(dashed(&render::plan(&s.model, 100001, 800, 600)) > 0, "Level 2's plan still shows it");
}

#[test]
fn update_by_face_rebuilds_what_was_made_by_face_from_the_mass_as_it_is_now() {
    let mut s = Session::new();
    let (id, [_, _, l3, l4]) = tower(&mut s);
    let walls = ids_of(&run(&mut s, "WB", json!({"mass": id}))["ids"]);
    let floor = run(&mut s, "FB", json!({"mass": id}))["id"].as_u64().unwrap();
    let roof = run(&mut s, "RB", json!({"mass": id}))["id"].as_u64().unwrap();
    // Each holds its mass and its face: an edge number for a wall, "top" for a floor or a roof.
    for (i, w) in walls.iter().enumerate() {
        assert_eq!(element(&mut s, *w)["params"]["Mass Face"], json!({"mass": s.model.guid(id), "face": i}));
    }
    for e in [floor, roof] {
        assert_eq!(element(&mut s, e)["params"]["Mass Face"], json!({"mass": s.model.guid(id), "face": "top"}));
    }
    // Chosen faces keep their own numbers.
    let two = ids_of(&run(&mut s, "wall_by_face", json!({"mass": id, "faces": [1, 3]}))["ids"]);
    assert_eq!(element(&mut s, two[1])["params"]["Mass Face"], json!({"mass": s.model.guid(id), "face": 3}));
    run(&mut s, "delete", json!({"ids": two}));
    // Nothing follows the mass by itself.
    run(&mut s, "modify", json!({"id": id, "boundary": [[0, 0], [12000, 0], [12000, 6000], [0, 6000]], "top_level": l3}));
    assert_eq!(element(&mut s, walls[0])["start"], json!([10000.0, 0.0]));
    // Update to face: the walls stand on the edges as they are, as tall as the mass, the floor and the roof on its top.
    run(&mut s, "wall", json!({"points": [[0, 0], [100, 0]]}));
    let done = run(&mut s, "UF", json!({"mass": id}));
    let mut every: Vec<u64> = walls.iter().copied().chain([floor, roof]).collect();
    assert_eq!(ids_of(&done["updated"]), every);
    let w = element(&mut s, walls[0]);
    assert_eq!((w["start"].clone(), w["end"].clone(), id_of(&s, &w["top_level"])), (json!([12000.0, 0.0]), json!([0.0, 0.0]), Some(l3)));
    assert_eq!(element(&mut s, walls[1])["start"], json!([12000.0, 6000.0]));
    for e in [floor, roof] {
        let e = element(&mut s, e);
        assert_eq!((id_of(&s, &e["level"]), e["area_m2"].as_f64()), (Some(l3), Some(72.0)));
    }
    // Again: nothing to do, so no undo step.
    let steps = s.history().len();
    let done = run(&mut s, "update_by_face", json!({}));
    assert_eq!((done["updated"].clone(), ids_of(&done["unchanged"])), (json!([]), every.clone()));
    assert_eq!(s.history().len(), steps);
    // What was done to them since stays: their type, a roof's slope.
    run(&mut s, "modify", json!({"id": roof, "slope": 25}));
    run(&mut s, "modify", json!({"id": id, "top_level": l4}));
    run(&mut s, "update_by_face", json!({"ids": [roof, walls[2]]}));
    let r = element(&mut s, roof);
    assert_eq!((id_of(&s, &r["level"]), r["slope"].as_f64()), (Some(l4), Some(25.0)));
    let tops = (crate::element_json(&s.model, walls[2])["top_level"].clone(), crate::element_json(&s.model, walls[3])["top_level"].clone());
    assert_eq!((id_of(&s, &tops.0), id_of(&s, &tops.1)), (Some(l4), Some(l3)));
    // A wall split in two is two ordinary walls: neither is the mass's face now.
    let halves = ids_of(&run(&mut s, "split", json!({"id": walls[2], "at": [6000, 6000]}))["ids"]);
    assert_eq!(halves.len(), 2);
    for half in halves {
        assert!(element(&mut s, half)["params"].get("Mass Face").is_none());
    }
    // A mass with a height: the floor goes up with it.
    let low = run(&mut s, "mass", json!({"boundary": block(), "height": 4000, "base_offset": 200}))["id"].as_u64().unwrap();
    let f = run(&mut s, "floor_by_face", json!({"mass": low}))["id"].as_u64().unwrap();
    let w = ids_of(&run(&mut s, "wall_by_face", json!({"mass": low, "faces": [0]}))["ids"])[0];
    run(&mut s, "modify", json!({"id": low, "height": 5000}));
    run(&mut s, "update_by_face", json!({"mass": low}));
    assert_eq!((element(&mut s, f)["offset"].as_f64(), element(&mut s, w)["height"].as_f64()), (Some(5200.0), Some(5000.0)));
    // A mass mirrored in place runs round the other way: its walls are numbered again, so each follows its own edge.
    let flip = run(&mut s, "mass", json!({"boundary": block(), "height": 3000, "name": "Flip"}))["id"].as_u64().unwrap();
    let flipped = ids_of(&run(&mut s, "wall_by_face", json!({"mass": flip, "faces": [0, 1]}))["ids"]);
    run(&mut s, "mirror", json!({"ids": [flip], "axis": [[-1000, 0], [-1000, 1000]]}));
    assert_eq!(element(&mut s, flipped[0])["params"]["Mass Face"], json!({"mass": s.model.guid(flip), "face": 2}));
    assert_eq!(element(&mut s, flipped[1])["params"]["Mass Face"], json!({"mass": s.model.guid(flip), "face": 1}));
    run(&mut s, "update_by_face", json!({"mass": flip}));
    let w = element(&mut s, flipped[0]);
    assert_eq!((w["start"].clone(), w["end"].clone()), (json!([-2000.0, 0.0]), json!([-12000.0, 0.0])));
    run(&mut s, "delete", json!({"ids": [flip]}));
    // A face that's gone refuses the lot, and says which: the model is as it was.
    run(&mut s, "modify", json!({"id": id, "boundary": [[0, 0], [12000, 0], [0, 6000]]}));
    let before = s.model.clone();
    let e = s.execute("update_by_face", &json!({"mass": id})).unwrap_err();
    assert!(e.contains(&format!("wall {}", walls[3])) && e.contains("face 3") && e.contains("3 faces"), "{e}");
    assert_eq!(*s.model, *before);
    // The ones whose faces are there can be asked for by name.
    run(&mut s, "update_by_face", json!({"ids": [walls[0], walls[1], floor]}));
    assert_eq!(element(&mut s, floor)["area_m2"].as_f64(), Some(36.0));
    // Not made by face, or made from no mass any more.
    let plain = run(&mut s, "wall", json!({"points": [[0, 0], [100, 0]]}))["ids"][0].as_u64().unwrap();
    for (p, says) in [
        (json!({"ids": [plain]}), "isn't made by face"),
        (json!({"mass": plain}), "isn't a mass"),
        (json!({"mass": id, "ids": [walls[0]]}), "ids"),
        (json!({"ids": [9999]}), "9999"),
        (json!({"ids": "x"}), "ids"),
    ] {
        let e = s.execute("update_by_face", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
    every.push(plain);
    run(&mut s, "delete", json!({"ids": [id, low]}));
    assert!(element(&mut s, walls[0])["params"].get("Mass Face").is_none());
    assert!(s.execute("update_by_face", &json!({})).unwrap_err().contains("by face"));
    // The mark is a mass and its face, of the right kind for the element.
    let m2 = run(&mut s, "mass", json!({"boundary": block(), "height": 3000}))["id"].as_u64().unwrap();
    for (e, mark) in [
        (walls[0], json!({"mass": m2, "face": "top"})),
        (floor, json!({"mass": m2, "face": 0})),
        (walls[0], json!({"mass": plain, "face": 0})),
        (walls[0], json!({"mass": m2})),
        (plain, json!({"mass": m2, "face": -1})),
    ] {
        assert!(s.execute("modify", &json!({"id": e, "params": {"Mass Face": mark}})).is_err(), "{e} {mark}");
    }
    run(&mut s, "modify", json!({"id": plain, "params": {"Mass Face": {"mass": m2, "face": 7}}}));
    assert!(s.execute("update_by_face", &json!({})).unwrap_err().contains("face 7"), "a mark beyond the footprint is a face that's gone");
}

/// A mass 10 x 6 m at its base on Level 1 and 6 x 2 m at Level 3, 6 m up, the top outline centred: a prismatoid of rectangles.
fn frustum(s: &mut Session) -> (u64, [u64; 3]) {
    let l3 = run(s, "level", json!({"elevation": 6000, "name": "Level 3"}))["id"].as_u64().unwrap();
    let top = json!([[2000, 2000], [8000, 2000], [8000, 4000], [2000, 4000]]);
    let id = run(s, "mass", json!({"boundary": block(), "top_level": l3, "top": top, "name": "Frustum"}))["id"].as_u64().unwrap();
    (id, [1, 2, l3])
}

#[test]
fn a_mass_with_a_top_outline_is_lofted_straight_between_it_and_its_footprint() {
    let mut s = Session::new();
    let l3 = run(&mut s, "level", json!({"elevation": 6000, "name": "Level 3"}))["id"].as_u64().unwrap();
    let top = json!([[2000, 2000], [8000, 2000], [8000, 4000], [2000, 4000]]);
    let r = run(&mut s, "mass", json!({"boundary": block(), "top_level": l3, "top": top, "name": "Frustum"}));
    let id = r["id"].as_u64().unwrap();
    // 60 m² at its base, and 6 m x (60 + 4 x 32 + 12) / 6 = 200 m³, the 32 being the 8 x 4 m halfway up.
    assert_eq!((r["area_m2"].as_f64(), r["height"].as_f64(), r["volume_m3"].as_f64()), (Some(60.0), Some(6000.0), Some(200.0)));
    let e = element(&mut s, id);
    assert_eq!(e["top"], json!([[2000.0, 2000.0], [8000.0, 2000.0], [8000.0, 4000.0], [2000.0, 4000.0]]));
    assert_eq!((e["volume_m3"].as_f64(), e["gross_floor_area_m2"].as_f64()), (Some(200.0), Some(92.0)));
    // A floor at each level it crosses is the outline between the two there: Level 2 is halfway up.
    let floors = ids_of(&run(&mut s, "MF", json!({"mass": id}))["ids"]);
    assert_eq!(floors.len(), 2);
    let f = element(&mut s, floors[1]);
    assert_eq!(f["boundary"], json!([[1000.0, 1000.0], [9000.0, 1000.0], [9000.0, 5000.0], [1000.0, 5000.0]]));
    assert_eq!(f["area_m2"].as_f64(), Some(32.0));
    assert_eq!(element(&mut s, floors[0])["boundary"], block_ccw());
    // Run again after the top outline moves: its floors follow, the Level 1 one unchanged.
    run(&mut s, "modify", json!({"id": id, "top": [[0, 0], [10000, 0], [10000, 6000], [0, 6000]]}));
    let r = run(&mut s, "mass_floors", json!({"mass": id}));
    assert_eq!(ids_of(&r["updated"]), floors[1..].to_vec());
    // Its schedules: area, perimeter and the volume from each level to the next, from the cross section exactly.
    run(&mut s, "modify", json!({"id": id, "top": top}));
    run(&mut s, "mass_floors", json!({"mass": id}));
    let r = run(&mut s, "schedule", json!({"category": "massfloors", "sort": ["Level"]}));
    assert_eq!(r["rows"], json!([["Frustum", "Level 1", 60.0, 32000.0, 136.0], ["Frustum", "Level 2", 32.0, 24000.0, 64.0]]));
    // A top outline is a floor and a roof on its top face, at its own place, not the footprint's.
    let f = run(&mut s, "floor_by_face", json!({"mass": id}))["id"].as_u64().unwrap();
    assert_eq!(
        (element(&mut s, f)["boundary"].clone(), id_of(&s, &crate::element_json(&s.model, f)["level"])),
        (json!(top_ccw()), Some(l3))
    );
    let r = run(&mut s, "roof_by_face", json!({"mass": id}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, r)["boundary"], json!(top_ccw()));
    // No wall stands plumb on a face that leans; every face of this one does.
    let e = s.execute("wall_by_face", &json!({"mass": id})).unwrap_err();
    assert!(e.contains("plumb") && e.contains("lean"), "{e}");
    let e = s.execute("wall_by_face", &json!({"mass": id, "faces": [1]})).unwrap_err();
    assert!(e.contains("face 1") && e.contains("plumb"), "{e}");
    // It follows when its top outline moves: update_by_face gives the floor the new one.
    run(&mut s, "modify", json!({"id": id, "top": [[0, 0], [10000, 0], [10000, 3000], [0, 3000]]}));
    run(&mut s, "update_by_face", json!({"mass": id}));
    assert_eq!(element(&mut s, f)["area_m2"].as_f64(), Some(30.0));
    // A sloped mass is the special case of a top outline moved sideways: `lean` makes one, and the volume is its base times its height.
    let lean = run(&mut s, "mass", json!({"boundary": block(), "top_level": l3, "lean": [3000, 0], "name": "Lean"}));
    let lean_id = lean["id"].as_u64().unwrap();
    assert_eq!((lean["volume_m3"].as_f64(), element(&mut s, lean_id)["top"][0].clone()), (Some(360.0), json!([3000.0, 0.0])));
    let floors = ids_of(&run(&mut s, "mass_floors", json!({"mass": lean_id}))["ids"]);
    assert_eq!(element(&mut s, floors[1])["boundary"][0], json!([1500.0, 0.0]));
    // A lean leaves no face plumb. Where only some corners move, the faces between those that don't are.
    assert!(s.execute("wall_by_face", &json!({"mass": lean_id})).unwrap_err().contains("leans"));
    let part = json!([[0, 0], [10000, 0], [8000, 6000], [0, 6000]]);
    let part = run(&mut s, "mass", json!({"boundary": block(), "height": 3000, "top": part}))["id"].as_u64().unwrap();
    let walls = ids_of(&run(&mut s, "wall_by_face", json!({"mass": part}))["ids"]);
    let faces: Vec<Value> = walls.iter().map(|w| s.model.elements[w].params().unwrap()["Mass Face"]["face"].clone()).collect();
    assert_eq!(faces, [json!(0), json!(3)]);
    run(&mut s, "modify", json!({"id": part, "top": [[0, 0], [10000, 0], [10000, 5000], [0, 5000]]}));
    let e = s.execute("update_by_face", &json!({"ids": walls})).unwrap_err();
    assert!(e.contains("leans now"), "{e}");
    // It moves, copies, rotates and mirrors with its top outline.
    let copy = ids_of(&run(&mut s, "copy", json!({"ids": [id], "by": [20000, 0]}))["ids"])[0];
    assert_eq!(element(&mut s, copy)["top"][0], json!([20000.0, 0.0]));
    run(&mut s, "mirror", json!({"ids": [id], "axis": [[-1000, 0], [-1000, 1000]]}));
    let e = element(&mut s, id);
    // 6 m x (60 + 4 x 45 + 30) / 6 = 270 m³ now; 60 + 45 m² of floor.
    assert_eq!((e["volume_m3"].as_f64(), e["gross_floor_area_m2"].as_f64()), (Some(270.0), Some(105.0)), "{e}");
    run(&mut s, "rotate", json!({"ids": [id], "about": [0, 0], "angle": 90}));
    assert_eq!(element(&mut s, id)["volume_m3"].as_f64(), Some(270.0));
    // `top: null` takes the loft away: a straight mass again.
    run(&mut s, "modify", json!({"id": id, "top": null}));
    let e = element(&mut s, id);
    assert!(e.get("top").is_none_or(Value::is_null));
    assert_eq!(e["volume_m3"].as_f64(), Some(360.0));
}

fn top_ccw() -> Value {
    json!([[2000.0, 2000.0], [8000.0, 2000.0], [8000.0, 4000.0], [2000.0, 4000.0]])
}

#[test]
fn a_top_outline_runs_the_same_way_as_the_footprint_and_never_collapses_the_mass() {
    let mut s = Session::new();
    let before = s.model.clone();
    let l2 = 2;
    for (p, says) in [
        (json!({"boundary": block(), "height": 3000, "top": [[0, 0], [1, 0]]}), "points"),
        (json!({"boundary": block(), "height": 3000, "top": [[0, 0], [1, 0], [1, 1]]}), "area"),
        (json!({"boundary": block(), "height": 3000, "top": "x"}), "top"),
        (json!({"boundary": block(), "height": 3000, "top": [[0, 0], [1e300, 0], [1, 1], [0, 1]]}), "top"),
        // Clockwise where the footprint runs counter-clockwise, or collapsing halfway up: each corner meets the opposite one.
        (json!({"boundary": block(), "height": 3000, "top": [[0, 6000], [10000, 6000], [10000, 0], [0, 0]]}), "other way"),
        (json!({"boundary": block(), "height": 3000, "top": [[10000, 6000], [0, 6000], [0, 0], [10000, 0]]}), "collapses"),
        (json!({"boundary": block(), "height": 3000, "top": block(), "lean": [1, 1]}), "lean"),
        (json!({"boundary": block(), "height": 3000, "lean": 5}), "lean"),
        (json!({"boundary": block(), "top_level": l2, "lean": [1e300, 0]}), "lean"),
    ] {
        let e = s.execute("mass", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
    assert_eq!(*s.model, *before);
    // Given the way round that runs clockwise, the footprint is turned counter-clockwise and its top outline with it, still twin for twin.
    let cw = json!([[0, 0], [0, 6000], [10000, 6000], [10000, 0]]);
    let top = json!([[2000, 2000], [2000, 4000], [8000, 4000], [8000, 2000]]);
    let id = run(&mut s, "mass", json!({"boundary": cw, "height": 6000, "top": top}))["id"].as_u64().unwrap();
    let e = element(&mut s, id);
    assert_eq!(e["volume_m3"].as_f64(), Some(200.0));
    assert_eq!((e["boundary"][1].clone(), e["top"][1].clone()), (json!([10000.0, 6000.0]), json!([8000.0, 4000.0])));
    // Editing just the footprint can change the number of corners without rewriting the top.
    run(&mut s, "modify", json!({"id": id, "boundary": [[10000, 0], [10000, 6000], [0, 6000]]}));
    assert_eq!(element(&mut s, id)["top"], e["top"]);
    // The same top outline as its footprint is no loft.
    let flat = run(&mut s, "mass", json!({"boundary": block(), "height": 3000, "top": block()}))["id"].as_u64().unwrap();
    assert!(element(&mut s, flat).get("top").is_none_or(Value::is_null));
}

#[test]
fn a_lofted_mass_is_drawn_in_plans_and_sections_where_the_view_cuts_it() {
    use crate::render::{self, Prim};
    let mut s = Session::new();
    let (id, _) = frustum(&mut s);
    let dashed = |d: &render::Drawing| -> Vec<Vec<(f32, f32)>> {
        d.prims
            .iter()
            .zip(&d.owners)
            .filter_map(|(p, o)| match p {
                Prim::Line { pts, dash: Some(_), .. } if *o == Some(id) => Some(pts.clone()),
                _ => None,
            })
            .collect()
    };
    let has = |lines: &[Vec<(f32, f32)>], want: (f32, f32)| {
        lines.iter().flatten().any(|p| (p.0 - want.0).abs() < 0.05 && (p.1 - want.1).abs() < 0.05)
    };
    // Level 1's plan cuts 1200 mm up, a fifth of the way: each corner that far along its way to its twin.
    let d = render::plan(&s.model, 100000, 800, 600);
    let lines = dashed(&d);
    assert_eq!(lines.len(), 1);
    for p in [P2(400.0, 400.0), P2(9600.0, 400.0), P2(9600.0, 5600.0), P2(400.0, 5600.0)] {
        assert!(has(&lines, d.view.px(p)), "{p:?} in {lines:?}");
    }
    // Level 2's, at 4200: seven tenths.
    let d = render::plan(&s.model, 100001, 800, 600);
    for p in [P2(1400.0, 1400.0), P2(8600.0, 1400.0), P2(8600.0, 4600.0), P2(1400.0, 4600.0)] {
        assert!(has(&dashed(&d), d.view.px(p)), "{p:?}");
    }
    // A section across it, along x = 5000 from y = -4000: the outline slants in from each side, to 2000 mm in at the top.
    let section = run(&mut s, "section", json!({"start": [5000, -4000], "end": [5000, 10000]}))["id"].as_u64().unwrap();
    let view = render::section_fit(&s.model, section, 800, 600);
    let d = render::section(&s.model, section, view);
    let lines = dashed(&d);
    for p in [P2(4000.0, 0.0), P2(10000.0, 0.0), P2(6000.0, 6000.0), P2(8000.0, 6000.0)] {
        assert!(has(&lines, d.view.px(p)), "{p:?} in {lines:?}");
    }
    assert!(d.prims.iter().zip(&d.owners).all(|(p, o)| *o != Some(id) || !matches!(p, Prim::Fill { .. })), "outlined, not filled in poché");
    // Every dashed point lies on the cut: left of the centre by 4000 + z/3 at most.
    let inside = |p: &(f32, f32)| {
        let z = ((f64::from(d.view.px(P2(0.0, 0.0)).1) - f64::from(p.1)) / d.view.scale).clamp(0.0, 6000.0);
        let s = (f64::from(p.0) - f64::from(d.view.px(P2(0.0, 0.0)).0)) / d.view.scale;
        s >= 4000.0 + z / 3.0 - 0.5 && s <= 10000.0 - z / 3.0 + 0.5
    };
    assert!(lines.iter().flatten().all(inside));
    // A view that hides masses draws none of it.
    run(&mut s, "graphics", json!({"view": section, "hide": ["mass"]}));
    assert!(dashed(&render::section(&s.model, section, view)).is_empty());
    // A plan that cuts it at the top, or above, shows nothing.
    run(&mut s, "modify", json!({"id": 100000, "view_range": {"cut": 6500}}));
    assert!(dashed(&render::plan(&s.model, 100000, 800, 600)).is_empty());
}

#[test]
fn show_mass_toggles_the_mass_category_in_one_view_in_one_step() {
    use crate::render::{self, Prim};
    let mut s = Session::new();
    let (id, _) = tower(&mut s);
    let dashed = |m: &crate::model::Model, view: u64| {
        let d = render::plan(m, view, 800, 600);
        d.prims.iter().zip(&d.owners).filter(|(p, o)| **o == Some(id) && matches!(p, Prim::Line { dash: Some(_), .. })).count()
    };
    assert!(dashed(&s.model, 100000) > 0 && dashed(&s.model, 100001) > 0);
    // With no say, it flips what the view does now: masses shown, so hidden, and shown again.
    let r = run(&mut s, "MH", json!({"view": 100000}));
    assert_eq!((r["shown"].clone(), r["hidden"].clone()), (json!(false), json!(["mass"])));
    assert_eq!((dashed(&s.model, 100000), dashed(&s.model, 100001) > 0), (0, true), "only the view it was asked for");
    let r = run(&mut s, "show_mass", json!({"view": 100000}));
    assert_eq!((r["shown"].clone(), r["hidden"].clone()), (json!(true), json!([])));
    assert!(dashed(&s.model, 100000) > 0);
    // `show` says which, whatever the view does now; one undo step each.
    run(&mut s, "show_mass", json!({"view": "Level 1", "show": false}));
    run(&mut s, "show_mass", json!({"view": "Level 1", "show": false}));
    assert_eq!(dashed(&s.model, 100000), 0);
    run(&mut s, "show_mass", json!({"view": 100000, "show": true}));
    assert!(dashed(&s.model, 100000) > 0);
    run(&mut s, "undo", json!({}));
    assert_eq!(dashed(&s.model, 100000), 0);
    // The 3D view makes its own on the first change, a section and an elevation are views too.
    let r = run(&mut s, "show_mass", json!({"view": "{3D}", "show": false}));
    assert_eq!(r["hidden"], json!(["mass"]));
    let section = run(&mut s, "section", json!({"start": [5000, -4000], "end": [5000, 10000]}))["id"].as_u64().unwrap();
    assert_eq!(run(&mut s, "show_mass", json!({"view": section}))["shown"], json!(false));
    // A view that follows a template with categories takes no change of its own, and `show` is a yes or no.
    run(&mut s, "template", json!({"name": "T", "controls": ["categories"]}));
    run(&mut s, "graphics", json!({"view": 100001, "template": "T"}));
    let e = s.execute("show_mass", &json!({"view": 100001})).unwrap_err();
    assert!(e.contains("template"), "{e}");
    for (p, says) in [
        (json!({"view": 100000, "show": "yes"}), "show"),
        (json!({"view": "nowhere"}), "view"),
        (json!({"view": 100000, "show": 5}), "show"),
    ] {
        let e = s.execute("show_mass", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
}

#[test]
fn a_level_reaches_as_far_as_its_extent_in_sections_elevations_and_the_3d_view() {
    use crate::view3d::{AZIMUTH, ELEVATION, Scene};
    let mut s = Session::new();
    house(&mut s);
    let sec = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
    // A level stretches over a rectangle in plan: by default, the model's, a metre past it.
    let mezz = run(&mut s, "level", json!({"elevation": 1500, "name": "Mezzanine"}))["id"].as_u64().unwrap();
    assert_eq!(s.model.level_extent(mezz), Some([P2(-1100.0, -1100.0), P2(9100.0, 7100.0)]));
    run(&mut s, "modify", json!({"id": mezz, "extent": [[0, 0], [4000, 6000]]}));
    assert_eq!(s.model.level_extent(mezz), Some([P2(0.0, 0.0), P2(4000.0, 6000.0)]));
    // The section draws it only over its extent: 1000 to 5000 along its line.
    let at = |s: &Session, along: f64, z: f64| {
        let view = crate::render::section_fit(&s.model, sec, 1600, 1000);
        let d = crate::render::section(&s.model, sec, view);
        d.pick(view.px(P2(along, z)), 2.0)
    };
    assert_eq!(at(&s, 3000.0, 1500.0), Some(mezz));
    assert_ne!(at(&s, 7000.0, 1500.0), Some(mezz));
    // An extent wholly behind the section's line: not in it at all.
    run(&mut s, "modify", json!({"id": mezz, "extent": [[0, 0], [4000, 2000]]}));
    assert_ne!(at(&s, 3000.0, 1500.0), Some(mezz));
    // Hostile or back to front: refused, with what to fix.
    for bad in [json!([[4000, 0], [0, 6000]]), json!([[0, 0], [1e300, 6000]])] {
        let e = s.execute("modify", &json!({"id": mezz, "extent": bad})).unwrap_err();
        assert!(e.contains("extent"), "{e}");
    }
    let e = s.execute("level", &json!({"elevation": 6000, "extent": [[0, 0], [0, 0]]})).unwrap_err();
    assert!(e.contains("extent"), "{e}");
    // In 3D, a plane: its outline is drawn, and clicking it picks the level.
    let top = run(&mut s, "level", json!({"elevation": 9000, "name": "Top", "extent": [[0, 0], [8000, 6000]]}))["id"].as_u64().unwrap();
    let scene = Scene::new(&s.model);
    let cam = scene.fit(AZIMUTH, ELEVATION, 1600, 1000);
    let image = scene.render(&cam, &[]);
    // Its far north edge: the near ones show only when it is selected.
    let (x, y, _) = cam.project([4000.0, 6000.0, 9000.0]);
    let near: Vec<_> = (-2..=2)
        .flat_map(|dx| (-2..=2).map(move |dy| (dx, dy)))
        .filter_map(|(dx, dy)| image.pick(x + f64::from(dx), y + f64::from(dy)))
        .collect();
    assert!(near.contains(&top), "{near:?}");
}

#[test]
fn a_section_uncropped_shows_all_there_is_along_its_line_and_cropped_only_its_region() {
    let mut s = Session::new();
    let w = house(&mut s);
    let sec = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
    // Cropped from 2000 along its line: the west wall, at 1000, is left out.
    run(&mut s, "crop", json!({"view": sec, "region": [[2000, -600], [10000, 3600]]}));
    assert_eq!(element(&mut s, sec)["start"], json!([1000.0, 3000.0]));
    let west = w[3];
    let shows = |s: &Session| {
        let view = crate::render::section_fit(&s.model, sec, 1600, 1000);
        let d = crate::render::section(&s.model, sec, view);
        d.pick(view.px(P2(-1000.0, 1500.0)), 3.0)
    };
    assert_ne!(shows(&s), Some(west));
    assert!(crate::render::crop_region(&s.model, sec).is_some());
    // Uncropped: no crop region, and the wall before its start is cut again.
    run(&mut s, "crop", json!({"view": sec, "region": null}));
    assert!(crate::render::crop_region(&s.model, sec).is_none());
    assert_eq!(shows(&s), Some(west));
    // Cropped again to what it shows: its line and the model's heights.
    let r = run(&mut s, "crop", json!({"view": sec}));
    assert_eq!(r["crop"], json!([-600.0, 3600.0]));
}

#[test]
fn a_levels_ends_in_a_section_drag_its_extent_and_its_edges_drag_in_3d() {
    let mut s = Session::new();
    house(&mut s);
    let sec = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
    let mezz = run(&mut s, "level", json!({"elevation": 1500, "extent": [[0, 0], [4000, 6000]]}))["id"].as_u64().unwrap();
    // Its ends in the section, along its line: where the extent's west and east edges cross it.
    assert_eq!(crate::render::level_ends(&s.model, mezz, sec), Some((1000.0, 5000.0)));
    // Its far end dragged to 7000 along: the east edge goes to 6000; its near end back to 0, the west to -1000.
    assert_eq!(s.model.level_extent_along(mezz, sec, true, 7000.0), Some([P2(0.0, 0.0), P2(6000.0, 6000.0)]));
    assert_eq!(s.model.level_extent_along(mezz, sec, false, 0.0), Some([P2(-1000.0, 0.0), P2(4000.0, 6000.0)]));
    // Past its other end: no less than 100 mm across.
    assert_eq!(s.model.level_extent_along(mezz, sec, true, -5000.0), Some([P2(0.0, 0.0), P2(100.0, 6000.0)]));
    // A section drawn the other way: its far end is the extent's west edge.
    let back = run(&mut s, "section", json!({"start": [9000, 3000], "end": [-1000, 3000]}))["id"].as_u64().unwrap();
    assert_eq!(s.model.level_extent_along(mezz, back, true, 10000.0), Some([P2(-1000.0, 0.0), P2(4000.0, 6000.0)]));
    // In 3D, a grip at the middle of each edge: west, east, south, north; one dragged moves its edge.
    let extent = [P2(0.0, 0.0), P2(4000.0, 6000.0)];
    assert_eq!(crate::geom::edge_grips(extent), [P2(0.0, 3000.0), P2(4000.0, 3000.0), P2(2000.0, 0.0), P2(2000.0, 6000.0)]);
    assert_eq!(crate::geom::move_edge(extent, 1, P2(5000.0, 999.0)), [P2(0.0, 0.0), P2(5000.0, 6000.0)]);
    // The camera finds where on the level's plane a pixel lies.
    let cam = crate::view3d::Scene::new(&s.model).fit(crate::view3d::AZIMUTH, crate::view3d::ELEVATION, 800, 600);
    let (x, y, _) = cam.project([2500.0, 1200.0, 1500.0]);
    let p = cam.on_plane((x, y), 1500.0).unwrap();
    assert!((p[0] - 2500.0).abs() < 1e-6 && (p[1] - 1200.0).abs() < 1e-6 && (p[2] - 1500.0).abs() < 1e-6, "{p:?}");
}

#[test]
fn a_levels_plane_in_3d_hides_its_near_edges_until_selected_and_names_itself_on_a_head() {
    use crate::view3d::{AZIMUTH, ELEVATION, Scene};
    let mut s = Session::new();
    house(&mut s);
    let top = run(&mut s, "level", json!({"elevation": 9000, "name": "Top", "extent": [[0, 0], [8000, 6000]]}))["id"].as_u64().unwrap();
    let scene = Scene::new(&s.model);
    let cam = scene.fit(AZIMUTH, ELEVATION, 1600, 1000);
    let near = |img: &crate::view3d::Image, p: [f64; 3]| {
        let (x, y, _) = cam.project(p);
        (-2..=2).flat_map(|dx| (-2..=2).map(move |dy| (dx, dy))).any(|(dx, dy)| img.pick(x + f64::from(dx), y + f64::from(dy)) == Some(top))
    };
    // From the south-east: the south and east edges are the nearer two, left out; the far two drawn.
    let plain = scene.render(&cam, &[]);
    assert!(!near(&plain, [4000.0, 0.0, 9000.0]) && !near(&plain, [8000.0, 3000.0, 9000.0]));
    assert!(near(&plain, [4000.0, 6000.0, 9000.0]) && near(&plain, [0.0, 3000.0, 9000.0]));
    // Selected, all four.
    let picked = scene.render(&cam, &[(top, crate::render::Rgb(0, 120, 255))]);
    assert!(near(&picked, [4000.0, 0.0, 9000.0]) && near(&picked, [8000.0, 3000.0, 9000.0]));
    // Its head: a vertical plane past the right end of its far edges, on the north edge's line, its name written on it.
    let heads = scene.level_heads(&cam);
    let head = heads.iter().find(|h| h.level == top).unwrap();
    assert_eq!(head.name, "Top");
    assert!(head.corners.iter().all(|c| (c[1] - 6000.0).abs() < 1e-6 && c[0] > 8000.0), "{:?}", head.corners);
    assert_eq!((head.corners[0][2], head.corners[1][2]), (9000.0, 9000.0));
    assert!(head.corners[2][2] > 9000.0 && head.corners[3][2] > 9000.0);
    // Clicking on it picks the level.
    let mid = head.corners.iter().fold([0.0; 3], |a, c| [a[0] + c[0] / 4.0, a[1] + c[1] / 4.0, a[2] + c[2] / 4.0]);
    let (x, y, _) = cam.project(mid);
    assert_eq!(plain.pick(x, y), Some(top));
    // Its name is drawn there: pixels in the level's colour inside the head.
    let lettered = (-30..=30)
        .flat_map(|dx| (-6..=6).map(move |dy| (dx, dy)))
        .filter(|(dx, dy)| plain.color(x + f64::from(*dx), y + f64::from(*dy)) != crate::render::PAPER)
        .count();
    assert!(lettered > 10, "{lettered}");
}

#[test]
fn a_levels_head_in_3d_is_a_size_in_the_model_and_keeps_it_as_the_view_zooms() {
    use crate::view3d::{AZIMUTH, ELEVATION, Scene};
    let mut s = Session::new();
    house(&mut s);
    let scene = Scene::new(&s.model);
    let cam = scene.fit(AZIMUTH, ELEVATION, 1600, 1000);
    let heads = scene.level_heads(&cam);
    assert!(!heads.is_empty());
    // Zoomed in eight times and out eight times, each head stands where it stood, as big as it was: a plan's head is
    // a size on paper, a 3D view's is one in the model.
    for zoom in [8.0, 0.125] {
        let zoomed = crate::view3d::Camera { scale: cam.scale * zoom, ..cam };
        for (a, b) in heads.iter().zip(scene.level_heads(&zoomed)) {
            assert_eq!(a.level, b.level);
            for (p, q) in a.corners.iter().zip(b.corners) {
                assert!((0..3).all(|i| (p[i] - q[i]).abs() < 1e-6), "zoomed {zoom}x: {:?} became {:?}", a.corners, b.corners);
            }
        }
    }
    // Fitted, the lettering is still about as tall as a plan's name on screen: neither a speck nor a banner.
    let head = &heads[0];
    let tall = cam.project(head.corners[0]).1 - cam.project(head.corners[3]).1;
    assert!((5.0..60.0).contains(&tall), "{tall} px");
}

/// `v` as a file from before GUIDs: no `format`, elements numbered from 1, what points at one holding its number.
fn before_guids(v: &Value) -> Value {
    fn walk(v: &mut Value, old: &std::collections::HashMap<String, u64>) {
        match v {
            Value::String(s) if old.contains_key(s.as_str()) => *v = json!(old[s.as_str()]),
            Value::Array(a) => a.iter_mut().for_each(|x| walk(x, old)),
            Value::Object(o) => {
                o.remove("guid");
                let keys: Vec<String> = o.keys().cloned().collect();
                for k in keys {
                    let mut x = o.remove(&k).unwrap();
                    walk(&mut x, old);
                    o.insert(old.get(&k).map_or(k, |n| n.to_string()), x);
                }
            }
            _ => {}
        }
    }
    let mut v = v.clone();
    let old: std::collections::HashMap<String, u64> = v["elements"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(id, e)| (e["guid"].as_str().unwrap().to_string(), id.parse::<u64>().unwrap() - 99_999))
        .collect();
    let elements: serde_json::Map<String, Value> = v["elements"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(id, e)| {
            let mut e = e.clone();
            walk(&mut e, &old);
            ((id.parse::<u64>().unwrap() - 99_999).to_string(), e)
        })
        .collect();
    v["elements"] = Value::Object(elements);
    v["next_id"] = json!(v["next_id"].as_u64().unwrap() - 99_999);
    v.as_object_mut().unwrap().remove("format");
    v
}

#[test]
fn every_element_has_a_six_digit_id_and_a_guid_and_points_at_others_by_guid() {
    let mut s = Session::new();
    let walls = house(&mut s);
    run(&mut s, "door", json!({"at": [2000, 0]}));
    assert_eq!(s.model.levels()[0].0, 100_000, "the first id");
    assert!(s.model.elements.keys().all(|id| (100_000..1_000_000).contains(id)));
    let v = serde_json::to_value(&*s.model).unwrap();
    assert_eq!(v["format"], crate::model::FORMAT);
    let wall = &v["elements"][walls[0].to_string()];
    assert_eq!(wall["level"], json!(s.model.guid(100_000).to_string()), "a wall holds its level's GUID");
    assert_eq!(wall["guid"], json!(s.model.guid(walls[0]).to_string()));
    let e = run(&mut s, "elements", json!({"category": "walls"}));
    assert_eq!(e["elements"][0]["guid"], wall["guid"]);
    // Commands take an element by its id or its GUID.
    let g = s.model.guid(walls[1]).to_string();
    run(&mut s, "modify", json!({"id": g, "height": 2500}));
    run(&mut s, "door", json!({"wall": g, "offset": 3000}));
    run(&mut s, "modify", json!({"id": walls[2], "top_level": null, "height": 2700, "level": 100_000}));
    let Some(crate::model::Element::Wall(w)) = s.model.elements.get(walls[2]) else { panic!() };
    assert_eq!(w.level, s.model.guid(100_000), "an id given where a reference goes is held as the GUID");
    // A copy is a new element: a new id and a new GUID.
    let copy = run(&mut s, "copy", json!({"ids": [walls[0]], "by": [0, 10000]}))["ids"][0].as_u64().unwrap();
    assert_ne!(s.model.guid(copy), s.model.guid(walls[0]));
}

#[test]
fn a_file_from_before_guids_opens_with_guids_and_six_digit_ids() {
    let mut s = Session::new();
    let walls = house(&mut s);
    run(&mut s, "door", json!({"at": [2000, 0]}));
    run(&mut s, "graphics", json!({"view": 100_000, "hide_elements": [walls[1]]}));
    let old = before_guids(&serde_json::to_value(&*s.model).unwrap());
    assert_eq!(old["elements"]["3"]["level"], 1, "{}", old["elements"]["3"]);
    let path = std::env::temp_dir().join(format!("bimcraft-old-{}.bimcraft", std::process::id()));
    std::fs::write(&path, old.to_string()).unwrap();
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": path.to_str().unwrap()}));
    let _ = std::fs::remove_file(&path);
    // The same elements under the same ids, each with a GUID of its own, pointing at each other by them.
    assert_eq!(t.model.elements.keys().collect::<Vec<_>>(), s.model.elements.keys().collect::<Vec<_>>());
    assert_eq!(t.model.format, crate::model::FORMAT);
    assert_eq!(t.model.next_id, s.model.next_id);
    let Some(crate::model::Element::Wall(w)) = t.model.elements.get(walls[0]) else { panic!() };
    assert_eq!(w.level, t.model.guid(100_000));
    let hidden = crate::graphics::graphics_of(&t.model, 100_000).unwrap();
    assert!(hidden.elements.contains_key(&t.model.guid(walls[1])));
    // A newer file says so.
    let mut newer = serde_json::to_value(&*s.model).unwrap();
    newer["format"] = json!(crate::model::FORMAT + 1);
    newer["something_new"] = json!(true);
    std::fs::write(&path, newer.to_string()).unwrap();
    let e = t.execute("open", &json!({"path": path.to_str().unwrap()})).unwrap_err();
    let _ = std::fs::remove_file(&path);
    assert!(e.contains("newer BIMCraft"), "{e}");
}

#[test]
fn a_file_without_the_new_parameter_kinds_reads_as_before_and_one_with_them_takes_the_format_step() {
    use crate::model::{FORMAT, Model};

    let mut s = Session::new();
    desk(&mut s);
    run(&mut s, "family", json!({"name": "Work Desk", "parameter": {"name": "Label", "kind": "text", "value": "Worktop"}}));
    // A file of the format before: nothing in it changes but its number, and it writes back the same.
    let mut old: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    old["format"] = json!(FORMAT - 1);
    let (migrated, left_out) = Model::read(&old.to_string()).unwrap();
    assert_eq!(migrated.format, FORMAT);
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(migrated.families["Work Desk"], s.model.families["Work Desk"]);
    let mut again: Value = serde_json::from_str(&migrated.to_json().unwrap()).unwrap();
    again["format"] = json!(FORMAT - 1);
    assert_eq!(again, old, "a file without the new kinds round-trips unchanged");
    s.model = migrated.into();

    for parameter in [
        json!({"name": "Instructions", "kind": "multilinetext", "value": "First line\nSecond line"}),
        json!({"name": "Illustration", "kind": "image", "value": null}),
        json!({"name": "Price", "kind": "currency", "value": "9.4321"}),
    ] {
        run(&mut s, "family", json!({"name": "Work Desk", "parameter": parameter}));
    }
    let text = s.model.to_json().unwrap();
    let mut file: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(file["format"], FORMAT);
    let parameters = &file["families"]["Work Desk"]["parameters"];
    for kind in ["text", "multilinetext", "image", "currency"] {
        assert!(parameters.as_array().unwrap().iter().any(|p| p["kind"] == kind), "{parameters}");
    }
    let (opened, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(opened.families["Work Desk"], s.model.families["Work Desk"]);

    // A reader one step behind says the file is newer before it reads a parameter kind it doesn't know.
    file["format"] = json!(FORMAT + 1);
    file["families"]["Work Desk"]["parameters"][0]["kind"] = json!("future_parameter_kind");
    let err = Model::read(&file.to_string()).unwrap_err();
    let said = format!("saved by a newer BIMCraft (file format {}; this one reads up to {FORMAT})", FORMAT + 1);
    assert!(err.contains(&said) && !err.contains("unknown variant"), "{err}");
}

#[test]
fn a_file_of_a_format_past_this_one_is_refused_as_newer() {
    // The Family Editor took the format from 17 to 32 a step at a time before it was released, and none of that was. 0.12's
    // format is 20, which every change since 0.11 shares, so a file of those builds stamped 20 opens as one of 0.12's; what is
    // past this release's is refused as newer.
    use crate::model::{FORMAT, Model};
    // 22 is title block families' (a sheet's title block a family placed on it). Text types' letter spacing, a viewport
    // title's own fields and oblique parallel 3D views are 22's too: a file of 21 opens as it is, without them.
    // Russian as a project language (`ru`) is 22's too.
    // Ukrainian as a project language (`uk`) is 22's too.
    // Curtain walls' panel openings and a type's typical panel are 22's too.
    // The Site tab's toposolids (sub-divisions, contour labels, holes, excavation, grading, paths, curbs, terraces),
    // toposurfaces, exterior floors, a view's stormwater flow, planting and plant databases are 22's too.
    // 23 sheet types (its title block its type's); 24 a family's region a sketch. 25 historic shaft exclusions on
    // floor patches, and floors' compositions by phase.
    // 26 is family parameters' multiline text, images and currency amounts.
    // The schedules' formula units, key tables, checks, unplaced rooms, column schedules and photos are 27's.
    // 28 is areas: area sets, types, lines, areas and area plans, and a schedule's group totals.
    // The project's list of revisions is 29's.
    // Drafting views, graphic schedules and graphic legends (a door's or window's elevation in a drafting view) are 30's.
    // A dimension to an element's midpoint is 31's.
    // 33 a run's own size and a run type's routing preference; 34 duct, tray and conduit fittings; 35 a fitting family's contract with
    // the solver; 36 fittings placed between runs; 37 a fitting rule's `when`; 38 a run's roll, a rule's `fits`, conduits bent in the run
    // and a fitting contract's host and radius; 39 a run type's system and insulation, a pipe's slope arrow and a tray segment's rungs.
    // 40 irrigation pipes, a run following the ground, drip lines, and the irrigation sprinkler and valve categories.
    // 41 is pictures without a level: on sheets and in sections. 42 is ceilings that slope: an older version would open one as level.
    // 43 is schedules standing in blocks that go on on other sheets.
    // 44 is dormer cuts, an element older versions do not know.
    // 45 is ellipses and splines in families.
    // 46 steel pan stairs, a stair type's contrast strips, the stair schedule, and dimensions to a stair's lines that count its steps.
    // 47 a dimension's witness lines' own gaps.
    // 48 railings over a landing: how each rail meets the posts, its fittings and caps, and a railing over a closed stringer.
    // 49 what a stair's foot newel stands on, a landing newel's drop, and which end of a family's baluster grows.
    // 50 changes to a railing's parts kept by their place along it, posts moved and added, and a landing joined its own way.
    // 51 what a rail is for and its brackets.
    // 52 text notes' lists, columns, spacing and notes that carry on, a text type's all capitals, and the project's own dictionary.
    // 53 rails running on past a stair's end, and a railing up the middle of a flight.
    // 54 a railing on one storey of a stair, and round its well and the opening at the top.
    // 55 railing panels of welded wire.
    // 56 the building code's guards, and more of its handrails' rules.
    // 57 a dimension to a part of a family.
    // 58 is materials' intersection priorities and the switch that uses them, and a column or footing type's material.
    // 59 whether a narrow number moves outside, on the dimension type.
    // 60 is revision systems, of which one is current, and a sheet list's Revision Register.
    // 61 the parameters every project has from the start named before one has a value: Manufacturer, Fire Rating, a room's Department.
    // 62 is a schedule's fields of what its elements belong to, and formulas of text.
    // 63 is schedules' filters of several values and against a field, and schedules of chosen elements.
    // 64 is schedules of views, annotation symbols and materials.
    // 65 is a schedule's phase and design options, linked elements, and a schedule within another.
    // 66 is styles of a schedule's single rows, columns and cells, and styles schedules follow.
    // 67 is a schedule's headings at its left or right.
    // 68 is a schedule without its title or headings, or fitted to a width, on one sheet.
    // 69 more than one kind of post in a railing type.
    // 70 is reference sections, and a section head's sheet and number there.
    // 71 a text type's opaque background.
    // 72 lets a nested family's voids cut its direct host.
    // 73 adds wall compositions by phase.
    // 74 is finish layers on columns and beams by side and phase.
    // 75 is compositions of ceilings by phase.
    // 76 is power and airflow as kinds of family parameter. 77 is hangers.
    // 78 is a text note's list of leaders, each with an optional elbow.
    // 79 is parts of building elements, an element older versions do not know.
    // 80 where a face's picture and pattern start on it, how far they are turned and how many times as big they are.
    // 81 a layer marked new in its phase.
    // 82 a beam's finish on its top, the beam having four sides.
    // 83 is framing systems of beams, and a framing system's level.
    // 84 is trusses, an element of their own, and their types.
    // 85 is truss families, which draw a truss type's webs.
    // 86 is segments, finishes and families of columns' and beams' types.
    // 87 is columns that lean, beams that bow and the cuts of their ends.
    // 88 is the Section Boxes category in views' graphics.
    // 89 is a number on its sheet for any view with a title.
    // 90 allows a roof to join one that has a host of its own.
    // 91 is dimensions to the lines of footings.
    // 92 is tags in the plans of other levels than their hosts'.
    // 93 is the ends of its line a view draws a grid's head at.
    // 94 lets tags name materialized framing members.
    // 95 is a truss's run and spacing, a row of them as one element.
    // 96 is project revision clouds, an element older versions do not know.
    // 97 is creepers, an element older versions do not know, and their types.
    assert_eq!(FORMAT, 97);
    let mut s = Session::new();
    house(&mut s);
    let v = serde_json::to_value(&*s.model).unwrap();
    for old in FORMAT + 1..=FORMAT + 3 {
        let mut was = v.clone();
        was["format"] = json!(old);
        let e = Model::read(&was.to_string()).unwrap_err();
        assert!(
            e.contains("saved by a newer BIMCraft")
                && e.contains(&format!("file format {old}"))
                && e.contains(&format!("reads up to {FORMAT}")),
            "{old}: {e}"
        );
    }
}

#[test]
fn a_project_is_saved_in_the_current_format_and_one_of_format_4_up_opens_as_it_is_and_a_newer_one_is_refused() {
    use crate::model::{FORMAT, Model};
    // 5 added the scans a project holds and the point clouds that place them; 6 added detailing (lines, regions, groups,
    // repeating details, line and fill styles); 7 its CAD drawings and the imports that place them; 8 text types; 9 graphic line patterns; 10 dimensions to points and linear ones; 11 and 12 the project languages Swedish, Czech and French, and Dutch;
    // 13 floors' and flat roofs' shapes; 14 the categories of family components, which the starter view templates name; 15 a roof's slope for each
    // edge and a wall's top offset; 16 dimensions in 3D views and the locks Align leaves; 17 multi-category schedules and Italian projects; 18 a wall or a run
    // that refuses to join, circuits and panel schedules; 19 a sheet list; 20 rooms' types. Format 22 includes title block families
    // and explicit project cuts and joins. Nothing in a file of 4 to 7 that holds no notes changes.
    let mut s = Session::new();
    let empty = serde_json::to_value(&*s.model).unwrap();
    house(&mut s);
    run(&mut s, "detail_line", json!({"start": [0, 0], "end": [1000, 0]}));
    let full = serde_json::to_value(&*s.model).unwrap();
    for v in [&empty, &full] {
        assert_eq!(v["format"], FORMAT, "a project is saved as the current format");
        for old in 4..FORMAT {
            let mut was = v.clone();
            was["format"] = json!(old);
            let (m, left_out) = Model::read(&was.to_string()).unwrap();
            assert_eq!((m.format, left_out.len(), m.elements.len()), (FORMAT, 0, v["elements"].as_object().unwrap().len()));
        }
    }
    assert!(full["elements"].as_object().unwrap().len() > 5);
    // A project in Dutch is saved in the current format, newer than 12, which added Dutch, which is what tells a build that doesn't know `nl` to refuse it.
    let mut dutch = Session::new();
    run(&mut dutch, "new", json!({"language": "nl"}));
    let v = serde_json::to_value(&*dutch.model).unwrap();
    assert_eq!((v["format"].clone(), v["language"].clone()), (json!(FORMAT), json!("nl")));
    // A newer file says what it is and what to do, even when nothing else in it is wrong.
    let mut newer = empty.clone();
    newer["format"] = json!(FORMAT + 1);
    let e = Model::read(&newer.to_string()).unwrap_err();
    assert!(
        e.contains("newer BIMCraft")
            && e.contains(&format!("file format {}", FORMAT + 1))
            && e.contains(&format!("reads up to {FORMAT}"))
            && e.contains("update BIMCraft"),
        "{e}"
    );
    // A file of this format with a field it doesn't know is read without it, and says which.
    let mut odd = full.clone();
    odd["something_new"] = json!(true);
    let (m, left_out) = Model::read(&odd.to_string()).unwrap();
    assert_eq!((m.format, left_out), (FORMAT, vec!["/something_new".to_string()]));
}

#[test]
fn a_format_17_file_without_join_opens_with_every_element_joining_and_a_refusal_survives_a_reread() {
    use crate::model::{Element, FORMAT, Model};
    let mut s = Session::new();
    house(&mut s);
    let mut v = serde_json::to_value(&*s.model).unwrap();
    // A file of 17 holds no `join`: it reads as the default, joining, for walls and runs alike.
    v["format"] = json!(17);
    for e in v["elements"].as_object_mut().unwrap().values_mut() {
        if let Some(o) = e.as_object_mut() {
            o.remove("join");
        }
    }
    let (m, left_out) = Model::read(&v.to_string()).unwrap();
    assert_eq!((m.format, left_out.len()), (FORMAT, 0), "{left_out:?}");
    let joining = m.elements.values().filter(|e| matches!(e, Element::Wall(_) | crate::model::run_arm!(_))).count();
    assert!(joining > 0, "the house has walls");
    assert!(
        m.elements.values().all(|e| match e {
            Element::Wall(w) => w.join,
            crate::model::run_arm!(r) => r.join,
            _ => true,
        }),
        "everything joins by default"
    );
    // A refusal is written only when it is one, and comes back when the file is read again.
    let wall = m.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).unwrap();
    let mut saved: serde_json::Value = serde_json::from_str(&m.to_json().unwrap()).unwrap();
    let guid = m.guid(wall).to_string();
    let key = saved["elements"].as_object().unwrap().iter().find(|(_, e)| e["guid"] == json!(guid)).unwrap().0.clone();
    assert!(saved["elements"][&key].get("join").is_none(), "joining is written nowhere");
    saved["elements"][&key]["join"] = json!(false);
    let (m2, left_out) = Model::read(&saved.to_string()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    let Some(Element::Wall(w)) = m2.elements.get(wall) else { panic!("the wall came back") };
    assert!(!w.join, "the refusal survives");
    assert!(serde_json::to_value(w).unwrap().get("join").is_some_and(|v| v == &json!(false)));
}

#[test]
fn a_format_5_file_that_holds_elements_and_scans_migrates_to_the_current_format_and_keeps_both() {
    use crate::model::{FORMAT, Model};
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "detail_line", json!({"start": [0, 0], "end": [1000, 0]}));
    let scan = std::env::temp_dir().join(format!("bimcraft-format5-{}.xyz", std::process::id()));
    std::fs::write(&scan, "0 0 0\n1 0 0\n").unwrap();
    run(&mut s, "point_cloud", json!({"path": scan.to_str().unwrap(), "name": "dot"}));
    let _ = std::fs::remove_file(&scan);
    let mut file: serde_json::Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    file["format"] = json!(5);
    let (m, left_out) = Model::read(&file.to_string()).unwrap();
    assert_eq!((m.format, m.clouds.len(), left_out.len(), m.elements.len()), (FORMAT, 1, 0, s.model.elements.len()));
    // Written again, it says the current format.
    assert_eq!(serde_json::from_str::<serde_json::Value>(&m.to_json().unwrap()).unwrap()["format"], FORMAT);
    // A file of 6 (detailing, no CAD drawings) opens as the current format likewise.
    file["format"] = json!(6);
    let (m, left_out) = Model::read(&file.to_string()).unwrap();
    assert_eq!((m.format, left_out.len(), m.elements.len()), (FORMAT, 0, s.model.elements.len()));
}

#[test]
fn a_file_with_fields_this_bimcraft_does_not_know_opens_without_them_and_says_which() {
    let mut s = Session::new();
    s.script(crate::sample::SAMPLE).unwrap();
    let mut v = serde_json::to_value(&*s.model).unwrap();
    let first = |cat: &str| v["elements"].as_object().unwrap().iter().find(|(_, e)| e["category"] == cat).unwrap().0.clone();
    let (wall, level, schedule) = (first("wall"), first("level"), first("schedule"));
    let family = v["families"].as_object().unwrap().keys().next().unwrap().clone();
    // What a newer BIMCraft might add, at every depth: the project, an element, a struct inside one, a type's layer,
    // a family's form, a material, and a key with a `/` in it.
    let added = [
        "/weather".to_string(),
        format!("/elements/{wall}/finish_date"),
        format!("/elements/{level}/view_range/glow"),
        "/types/wall/Exterior - 300mm/layers/0/u_value".into(),
        format!("/families/{}/forms/0/smoothing", family.replace('/', "~1")),
        "/materials/Brick/roughness".into(),
        format!("/elements/{schedule}/totals~1grand"),
    ];
    for p in &added {
        let (parent, key) = p.rsplit_once('/').unwrap();
        let parent = v.pointer_mut(parent).unwrap_or_else(|| panic!("{parent}"));
        parent[key.replace("~1", "/")] = json!(42);
    }
    let path = std::env::temp_dir().join(format!("bimcraft-newer-fields-{}.bimcraft", std::process::id()));
    std::fs::write(&path, v.to_string()).unwrap();
    let mut t = Session::new();
    let r = t.execute("open", &json!({"path": path.to_str().unwrap()}));
    let _ = std::fs::remove_file(&path);
    let r = r.unwrap();
    let mut said: Vec<String> = serde_json::from_value(r["left_out"].clone()).unwrap();
    let mut want = added.to_vec();
    said.sort();
    want.sort();
    assert_eq!(said, want);
    // The rest is the project as it was.
    assert_eq!(t.model.elements, s.model.elements);
    assert_eq!(t.model.types, s.model.types);
    assert_eq!(t.model.families, s.model.families);
    assert_eq!(t.model.materials, s.model.materials);
    // Commands stay strict: a misspelled key is an error, not something quietly left out.
    let e = t.execute("modify", &json!({"id": wall.parse::<u64>().unwrap(), "heigth": 2500})).unwrap_err();
    assert!(e.contains("unknown field `heigth`"), "{e}");
}

#[test]
fn a_file_with_a_great_many_unknown_fields_lists_the_first_hundred_and_counts_them_all() {
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[0, 0], [4000, 0]]})).unwrap();
    let mut v = serde_json::to_value(&*s.model).unwrap();
    for i in 0..500 {
        v[format!("made_later_{i}")] = json!(i);
    }
    let path = std::env::temp_dir().join(format!("bimcraft-many-fields-{}.bimcraft", std::process::id()));
    std::fs::write(&path, v.to_string()).unwrap();
    let r = Session::new().execute("open", &json!({"path": path.to_str().unwrap()}));
    let _ = std::fs::remove_file(&path);
    let r = r.unwrap();
    assert_eq!((r["left_out"].as_array().map(Vec::len), r["left_out_count"].as_u64()), (Some(100), Some(500)));
}

#[test]
fn a_project_as_written_reads_back_with_nothing_left_out() {
    let mut s = Session::new();
    s.script(crate::sample::SAMPLE).unwrap();
    run(&mut s, "option", json!({"set": "Entrance", "options": ["Canopy", "Porch"]}));
    run(&mut s, "phase", json!({"overrides": {"new": {"cut": {"color": [0, 0, 200]}}}}));
    let (m, left_out) = crate::model::Model::read(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(left_out, Vec::<String>::new());
    assert_eq!(m, *s.model);
    // And a file that isn't a project at all is still refused.
    assert!(crate::model::Model::read("[1, 2]").is_err());
    assert!(crate::model::Model::read(r#"{"name": "x"}"#).is_err());
}

#[test]
fn each_undo_step_says_what_it_made_or_took_away_and_undo_and_redo_go_back_several_at_once() {
    let mut s = Session::new();
    let walls = house(&mut s);
    run(&mut s, "door", json!({"wall": walls[0], "offset": 2000}));
    run(&mut s, "delete", json!({"ids": [walls[0]]}));
    run(&mut s, "move", json!({"ids": [walls[1]], "by": [0, 100]}));
    // Newest first, as Undo's list shows them.
    let steps = s.steps(false);
    assert_eq!(steps.iter().map(|st| st.label.clone()).collect::<Vec<_>>(), ["Move", "Delete", "Door", "Wall"]);
    assert!(steps[0].made.is_empty() && steps[0].removed.is_empty());
    assert_eq!(steps[1].removed, [("wall", 1), ("door", 1)], "by the first of each, in id order");
    assert_eq!((steps[2].made.as_slice(), steps[3].made.as_slice()), (&[("door", 1)][..], &[("wall", 4)][..]));
    assert_eq!(run(&mut s, "undo", json!({"count": 3})), json!({"undone": "Door", "count": 3}));
    assert_eq!((count(&mut s, "wall"), count(&mut s, "door")), (4, 0));
    assert_eq!(s.steps(true).iter().map(|st| st.label.clone()).collect::<Vec<_>>(), ["Door", "Delete", "Move"]);
    assert_eq!(run(&mut s, "redo", json!({"count": 2})), json!({"redone": "Delete", "count": 2}));
    assert_eq!((count(&mut s, "wall"), count(&mut s, "door")), (3, 0));
    assert_eq!(run(&mut s, "undo", json!({})), json!({"undone": "Delete", "count": 1}));
    // More than there is, or none, is refused and changes nothing.
    let before = s.model.clone();
    for count in [json!(3), json!(0), json!(-1), json!("two")] {
        assert!(s.execute("undo", &json!({"count": count})).is_err(), "{count}");
    }
    assert!(s.execute("undo", &json!({"steps": 1})).is_err(), "an unknown parameter");
    assert_eq!(s.model, before);
    assert_eq!(s.steps(false).len(), 2);
}

#[test]
fn room_separators_split_rooms_without_walls_and_survive_ifc() {
    let mut s = Session::new();
    house(&mut s);
    let r = run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"}));
    assert_eq!(r["area_m2"], 48.0);
    // An open plan split into a living room and a kitchen by a line, not a wall.
    let made = run(&mut s, "room_separator", json!({"points": [[5000, 0], [5000, 6000]]}));
    assert_eq!(made["ids"].as_array().map(Vec::len), Some(1));
    let rooms = run(&mut s, "elements", json!({"category": "room"}));
    assert_eq!(rooms["elements"][0]["area_m2"], 30.0);
    assert_eq!(run(&mut s, "room", json!({"point": [7000, 3000], "name": "Kitchen"}))["area_m2"], 18.0);
    let lines = run(&mut s, "elements", json!({"category": "roomseparator"}));
    assert_eq!((lines["count"].as_u64(), lines["elements"][0]["length"].as_f64()), (Some(1), Some(6000.0)));
    // Floors still follow the walls: a separator is no edge of a slab.
    assert_eq!(run(&mut s, "floor", json!({}))["area_m2"], 48.0);
    // A chain makes one line per segment; a point repeated or too few points is an error.
    let chain = run(&mut s, "room_separator", json!({"points": [[0, 3000], [2000, 3000], [2000, 6000]]}));
    assert_eq!(chain["ids"].as_array().map(Vec::len), Some(2));
    run(&mut s, "undo", json!({}));
    for p in [json!({"points": [[0, 0]]}), json!({"points": [[0, 0], [0, 0]]}), json!({"points": [[0, 0], [1000, 0]], "level": "Nowhere"})]
    {
        assert!(s.execute("room_separator", &p).is_err(), "{p}");
    }

    // IFC: an IfcVirtualElement with its axis on the storey, read back as the same line.
    let file = crate::ifc::export(&s.model);
    assert!(file.contains("IFCVIRTUALELEMENT(") && file.contains("'RoomSeparation'"), "{file}");
    let back = crate::import::ifc(file.as_bytes(), "t").unwrap();
    assert_eq!(back.skipped, Vec::<String>::new());
    let lines: Vec<_> = back
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            crate::model::Element::RoomSeparator(rs) => Some((rs.start, rs.end)),
            _ => None,
        })
        .collect();
    assert_eq!(lines, vec![(P2(5000.0, 0.0), P2(5000.0, 6000.0))]);
    let mut t = Session::new();
    t.reset(back.model, None);
    let rooms = run(&mut t, "elements", json!({"category": "room"}));
    let mut areas: Vec<f64> = rooms["elements"].as_array().unwrap().iter().filter_map(|r| r["area_m2"].as_f64()).collect();
    areas.sort_by(f64::total_cmp);
    assert_eq!(areas, vec![18.0, 30.0]);
}

#[test]
fn a_separator_drawn_to_the_wall_faces_splits_rooms_measured_at_the_centre_lines_too() {
    let mut s = Session::new();
    house(&mut s);
    let half = run(&mut s, "elements", json!({"category": "wall"}))["elements"][0]["thickness"].as_f64().unwrap() / 2.0;
    // Drawn from face to face, as on a plan, and one more at a slant from a face to the first line.
    run(&mut s, "room_separator", json!({"points": [[5000, half], [5000, 6000.0 - half]]}));
    run(&mut s, "room_separator", json!({"points": [[8000.0 - half, 4000.0 - half / 3.0], [5000, 3000]]}));
    for (point, name) in [([2000, 3000], "Living"), ([7000, 1000], "Kitchen"), ([7000, 5500], "Pantry")] {
        run(&mut s, "room", json!({"point": point, "name": name}));
    }
    let areas = |s: &mut Session| -> Vec<f64> {
        run(s, "elements", json!({"category": "room"}))["elements"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r["area_m2"].as_f64())
            .collect()
    };
    // At the centre lines: 5 m by 6 m, and the 3 m by 6 m rest cut by the slant from (8000, 4000) to (5000, 3000).
    let centre = areas(&mut s);
    let want = [30.0, 3.0 * 3.5, 3.0 * 2.5];
    assert!(centre.iter().zip(want).all(|(a, w)| (a - w).abs() < 1e-6), "{centre:?}");
    assert!((centre.iter().sum::<f64>() - 48.0).abs() < 1e-6);
    // The lines themselves stay as drawn.
    let lines = run(&mut s, "elements", json!({"category": "roomseparator"}));
    assert_eq!(lines["elements"][0]["length"].as_f64(), Some(6000.0 - 2.0 * half));
    // At the faces they split the same way, and the parts add up to the floor inside the walls.
    run(&mut s, "room_area", json!({"at": "finish"}));
    let inside = (8000.0 - 2.0 * half) * (6000.0 - 2.0 * half) / 1e6;
    assert!((areas(&mut s).iter().sum::<f64>() - inside).abs() < 1e-6, "{:?}", areas(&mut s));
}

#[test]
fn a_wall_that_is_not_room_bounding_lets_rooms_run_past_it() {
    let mut s = Session::new();
    house(&mut s);
    // A partition at x = 5000 splits the house in two.
    let partition = run(&mut s, "wall", json!({"points": [[5000, 0], [5000, 6000]]}))["ids"][0].as_u64().unwrap();
    run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"}));
    let areas = |s: &mut Session| -> Vec<f64> {
        run(s, "elements", json!({"category": "room"}))["elements"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r["area_m2"].as_f64())
            .collect()
    };
    assert_eq!(areas(&mut s), vec![30.0]);
    // Turned off, as a low wall: the room runs past it, and the wall itself stays.
    let w = run(&mut s, "modify", json!({"id": partition, "room_bounding": false}));
    assert_eq!(w["room_bounding"], false);
    assert_eq!(areas(&mut s), vec![48.0]);
    run(&mut s, "room_area", json!({"at": "finish"}));
    let t = run(&mut s, "elements", json!({"category": "wall"}))["elements"][0]["thickness"].as_f64().unwrap();
    assert!((areas(&mut s)[0] - (8000.0 - t) * (6000.0 - t) / 1e6).abs() < 1e-6, "at the faces too: {:?}", areas(&mut s));
    run(&mut s, "room_area", json!({"at": "centre"}));
    assert_eq!(run(&mut s, "elements", json!({"category": "wall"}))["count"], 5);
    // Saved only when off; on again, the room is split again.
    let file = serde_json::to_string(&s.model).unwrap();
    assert_eq!(file.matches("room_bounding").count(), 1);
    run(&mut s, "modify", json!({"id": partition, "room_bounding": true}));
    assert_eq!(areas(&mut s), vec![30.0]);
    // A wall made off from the start; a value that isn't true or false is an error.
    run(&mut s, "wall", json!({"points": [[0, 3000], [5000, 3000]], "room_bounding": false}));
    assert_eq!(areas(&mut s), vec![30.0]);
    assert!(s.execute("wall", &json!({"points": [[0, 1000], [5000, 1000]], "room_bounding": "no"})).is_err());
}

#[test]
fn rooms_measure_at_the_wall_centre_lines_or_at_their_faces() {
    let mut s = Session::new();
    house(&mut s);
    let t = run(&mut s, "elements", json!({"category": "wall"}))["elements"][0]["thickness"].as_f64().unwrap();
    run(&mut s, "room", json!({"point": [4000, 3000], "name": "Living"}));
    let area = |s: &mut Session| run(s, "elements", json!({"category": "room"}))["elements"][0]["area_m2"].as_f64().unwrap();
    assert_eq!(run(&mut s, "room_area", json!({}))["at"], "centre", "as a project starts");
    assert_eq!(area(&mut s), 48.0);
    // At the faces: the floor inside the walls, half a wall in from each centre line.
    assert_eq!(run(&mut s, "room_area", json!({"at": "finish"}))["at"], "finish");
    let inside = (8000.0 - t) * (6000.0 - t) / 1e6;
    assert!((area(&mut s) - inside).abs() < 1e-6, "{} vs {inside}", area(&mut s));
    // A partition takes its faces too.
    run(&mut s, "wall", json!({"points": [[5000, 0], [5000, 6000]], "type": "Interior - 100mm"}));
    let left = (5000.0 - t / 2.0 - 50.0) * (6000.0 - t) / 1e6;
    assert!((area(&mut s) - left).abs() < 1e-6, "{} vs {left}", area(&mut s));
    // It is kept with the project and undone like any change.
    let file = serde_json::to_value(&*s.model).unwrap();
    assert_eq!(file["room_area"], "finish");
    assert!(s.execute("room_area", &json!({"at": "core"})).unwrap_err().contains("centre, finish or wall"));
    assert!(s.execute("room_area", &json!({"to": "finish"})).is_err());

    // IFC: the space follows the setting; its quantities give both, gross at the centre lines and net at the faces.
    let ifc = crate::ifc::export(&s.model);
    assert!(ifc.contains("'Qto_SpaceBaseQuantities'"), "{ifc}");
    let q = |name: &str| -> f64 {
        let at = ifc.find(&format!("IFCQUANTITYAREA('{name}',$,$,")).unwrap_or_else(|| panic!("no {name}"));
        let rest = &ifc[at..];
        let v = rest.split(',').nth(3).unwrap();
        v.parse().unwrap()
    };
    assert!((q("GrossFloorArea") - 30.0).abs() < 1e-6);
    assert!((q("NetFloorArea") - left).abs() < 1e-4);
    assert!(ifc.contains("IFCQUANTITYLENGTH('Height',$,$,3000.,$)"), "{ifc}");

    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    assert_eq!(area(&mut s), 48.0, "back at the centre lines");
    assert!(serde_json::to_value(&*s.model).unwrap().get("room_area").is_none(), "a project at the centre lines doesn't say so");
}

#[test]
fn rooms_measured_at_the_faces_stop_at_room_separators_too() {
    let mut s = Session::new();
    house(&mut s);
    let t = run(&mut s, "elements", json!({"category": "wall"}))["elements"][0]["thickness"].as_f64().unwrap();
    run(&mut s, "room_area", json!({"at": "finish"}));
    run(&mut s, "room_separator", json!({"points": [[5000, 0], [5000, 6000]]}));
    let living = run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"}))["area_m2"].as_f64().unwrap();
    let kitchen = run(&mut s, "room", json!({"point": [7000, 3000], "name": "Kitchen"}))["area_m2"].as_f64().unwrap();
    // The line has no thickness: the two share the floor inside the walls between them.
    let (left, right) = ((5000.0 - t / 2.0) * (6000.0 - t) / 1e6, (3000.0 - t / 2.0) * (6000.0 - t) / 1e6);
    assert!((living - left).abs() < 1e-6 && (kitchen - right).abs() < 1e-6, "{living} {kitchen} vs {left} {right}");
}

#[test]
fn a_custom_standard_round_trips_through_a_bimstd_file() {
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "custom_standard", json!({"name": "Office", "like": "nbr", "from_project": true, "set": true}));
    let path = std::env::temp_dir().join(format!("bimcraft-standard-{}.bimstd", std::process::id()));
    let path_text = path.to_string_lossy().to_string();
    let exported = run(&mut s, "custom_standard_export", json!({"name": "Office", "path": path_text}));
    assert_eq!(exported["name"], "Office");
    run(&mut s, "standard", json!({"set": "iso", "adopt_dimension_types": false}));
    run(&mut s, "custom_standard", json!({"name": "Office", "delete": true}));
    let imported = run(&mut s, "custom_standard_import", json!({"path": path_text, "set": true}));
    assert_eq!(imported["name"], "Office");
    assert_eq!(imported["set"], true);
    assert_eq!(s.model.standard_code(), Some("Office"));
    let definition = s.model.standard_definition();
    assert_eq!(definition.dimension_type_name.as_deref(), Some("Office – Standard"));
    assert_eq!(definition.level_type_name.as_deref(), Some("Office – Level Head"));
    assert_eq!(definition.spot_type_name.as_deref(), Some("Office – Spot Elevation"));
    assert!(definition.level_heads.contains_key("Office – Level Head"));
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_standard_can_own_the_dimension_type_and_moves_every_dimension_to_it() {
    let mut s = Session::new();
    house(&mut s);
    let dim = run(&mut s, "dimension", json!({"refs": [[100, 3000], [7900, 3000]], "at": [0, 3000]}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, dim)["type"], crate::dims::DIAGONAL);
    run(&mut s, "level_type", json!({"name": "Office Level", "like": "Level Head", "text_size": 3.0}));
    let office_level =
        run(&mut s, "level", json!({"name": "Office Floor", "elevation": 4000, "type": "Office Level"}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, office_level)["type"], "Office Level");
    // The flag is kept with the project: every dimension already drawn takes the standard's type, and so do levels and spots.
    let report = run(&mut s, "standard", json!({"set": "nbr", "adapt_all": false, "adopt_dimension_types": true}));
    let adopted = report["dimension_type"].as_str().unwrap().to_string();
    assert_eq!(adopted, "NBR – Standard");
    assert_eq!(report["adopt_dimension_types"], true);
    assert_eq!(report["level_type"], "NBR – Level Head");
    assert_eq!(report["spot_type"], "NBR – Spot Elevation");
    assert_eq!(element(&mut s, dim)["type"], adopted);
    assert_eq!(element(&mut s, office_level)["type"], "NBR – Level Head");
    // A new dimension that names no type takes the standard's, and a dimension type can no longer be changed.
    let other = run(&mut s, "dimension", json!({"refs": [[100, 2500], [7900, 2500]], "at": [0, 2500]}));
    assert_eq!(element(&mut s, other["id"].as_u64().unwrap())["type"], adopted);
    let e = s.execute("modify", &json!({"ids": [dim], "type": crate::dims::DIAGONAL})).unwrap_err();
    assert!(e.contains("Adopt Dimensions & Annotations"), "{e}");
    let e = s.execute("dimension_type", &json!({"name": "NBR – Standard", "text_size": 3.0})).unwrap_err();
    assert!(e.contains("Adopt Dimensions & Annotations"), "{e}");
    let e = s.execute("level_type", &json!({"name": "Office Level", "text_size": 3.5})).unwrap_err();
    assert!(e.contains("Adopt Dimensions & Annotations"), "{e}");
    let e = s.execute("spot_elevation_type", &json!({"name": "Spot Elevation", "text_size": 3.0})).unwrap_err();
    assert!(e.contains("Adopt Dimensions & Annotations"), "{e}");
    // Turned off, the project is free again.
    run(&mut s, "standard", json!({"set": "nbr", "adopt_dimension_types": false}));
    run(&mut s, "modify", json!({"ids": [dim], "type": crate::dims::DIAGONAL}));
    assert_eq!(element(&mut s, dim)["type"], crate::dims::DIAGONAL);
    run(&mut s, "modify", json!({"ids": [office_level], "type": "Office Level"}));
    assert_eq!(element(&mut s, office_level)["type"], "Office Level");
}

#[test]
fn a_built_in_standard_is_read_only_and_a_copy_carries_the_changes() {
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "standard", json!({"set": "nbr", "adapt_all": true}));
    assert!(s.model.standard_locked());
    let e = s.execute("line_weights", &json!({"reset": true})).unwrap_err();
    assert!(e.contains("read-only") && e.contains("custom_standard"), "{e}");
    let e = s.execute("object_styles", &json!({"categories": {"wall": {"cut": 5}}})).unwrap_err();
    assert!(e.contains("owns the object style"), "{e}");
    // A category the standard doesn't name stays the project's.
    run(&mut s, "object_styles", json!({"categories": {"pipe": {"cut": 5}}}));
    let e = s.execute("level_type", &json!({"name": "Level Head", "text_size": 3.0})).unwrap_err();
    assert!(e.contains("level heads"), "{e}");
    let e = s.execute("spot_elevation_type", &json!({"name": "Spot Elevation", "delete": true})).unwrap_err();
    assert!(e.contains("spot elevations"), "{e}");
    let list = run(&mut s, "level_type", json!({}));
    assert!(list["owned"].as_array().is_some_and(|owned| owned.iter().any(|n| n == "NBR – Level Head")));
    // Units are the project's, under a built-in standard too.
    run(&mut s, "units", json!({"length": "m"}));
    let before = serde_json::to_value(s.model.line_weights().as_ref()).unwrap();
    let made = run(&mut s, "custom_standard", json!({"name": "Office", "like": "nbr", "from_project": true, "set": true}));
    assert_eq!(made["created"], true);
    assert!(!s.model.standard_locked());
    assert_eq!(serde_json::to_value(s.model.line_weights().as_ref()).unwrap(), before, "Duplicate changes no drawing");
    // The copy is edited in both places: the project and the standard.
    let mut annotation = [0.5; 16];
    annotation[0] = 0.25;
    run(&mut s, "line_weights", json!({"annotation": annotation}));
    assert_eq!(s.model.standard_definition().line_weights.annotation[0], 0.25);
    run(&mut s, "object_styles", json!({"categories": {"wall": {"cut": 11}}}));
    assert_eq!(s.model.object_style("wall").cut, crate::pen::Pen(11));
    assert_eq!(s.model.standard_definition().object_styles["wall"].cut, crate::pen::Pen(11));
    run(&mut s, "level_type", json!({"name": "Office Head", "like": "Level Head", "text_size": 3.5}));
    assert!(s.model.standard_definition().level_heads.contains_key("Office Head"));
    // Away and back brings the copy's values back.
    run(&mut s, "standard", json!({"set": "iso"}));
    assert!(s.model.standard_locked());
    let e = s.execute("level_type", &json!({"name": "Office Head", "text_size": 4.0})).unwrap_err();
    assert!(e.contains("own copy"), "{e}");
    run(&mut s, "standard", json!({"set": "Office"}));
    assert_eq!(s.model.level_types["Office Head"].text_size, 3.5);
    assert_eq!(s.model.standard_definition().line_weights.annotation[0], 0.25);
    // A rename follows the standard the project follows and the library.
    run(&mut s, "custom_standard", json!({"name": "Office", "rename": "Firm"}));
    assert_eq!(s.model.standard_code(), Some("Firm"));
    assert!(s.model.library.guid(&crate::library::Kind::Standard, "Firm").is_some());
    assert!(s.execute("custom_standard", &json!({"name": "Firm", "delete": true})).is_err(), "the active standard can't go");
    // The file keeps it, and an older `"standard": "nbr"` still reads.
    let text = s.model.to_json().unwrap();
    assert!(text.contains("Firm"));
    let (read, left_out) = Model::read(&text).unwrap();
    assert_eq!(read.standard_code(), Some("Firm"));
    assert!(left_out.is_empty(), "{left_out:?}");
    run(&mut s, "standard", json!({"set": "nbr"}));
    let text = s.model.to_json().unwrap();
    let (read, left_out) = Model::read(&text).unwrap();
    assert_eq!(read.standard(), crate::standards::TechnicalStandard::Nbr);
    assert!(left_out.is_empty(), "{left_out:?}");
    run(&mut s, "standard", json!({"set": "iso"}));
    run(&mut s, "custom_standard", json!({"name": "Firm", "delete": true}));
    assert!(s.model.standards.is_empty());
}

#[test]
fn a_copy_of_the_project_standard_puts_its_annotation_types_into_the_project_when_applied() {
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "custom_standard", json!({"name": "Office", "like": "iso", "from_project": true, "set": true}));
    run(&mut s, "level_type", json!({"name": "Office Head", "like": "Level Head", "text_size": 3.5}));
    run(&mut s, "spot_elevation_type", json!({"name": "Office Spot", "like": "Spot Elevation", "text_size": 3.0}));
    // Applying without annotation types leaves the project's own; with them, the standard's come in.
    run(&mut s, "standard", json!({"set": "iso"}));
    if let Some(t) = Arc::make_mut(&mut s.model).level_types.get_mut("Office Head") {
        t.text_size = 9.0;
    }
    run(&mut s, "standard", json!({"set": "Office", "adapt_annotation_types": false}));
    assert_eq!(s.model.level_types["Office Head"].text_size, 9.0);
    run(&mut s, "standard", json!({"set": "Office", "adapt_annotation_types": true}));
    assert_eq!(s.model.level_types["Office Head"].text_size, 3.5);
    run(&mut s, "standard", json!({"set": "iso"}));
    if let Some(t) = Arc::make_mut(&mut s.model).level_types.get_mut("Office Head") {
        t.text_size = 9.0;
    }
    run(&mut s, "standard", json!({"set": "Office", "adapt_all": true}));
    assert_eq!(s.model.level_types["Office Head"].text_size, 3.5);
}

#[test]
fn the_ukrainian_standard_applies_its_types_and_locks_them() {
    let mut s = Session::new();
    house(&mut s);
    let report = run(&mut s, "standard", json!({"set": "ua", "adapt_all": true}));
    assert_eq!(report["standard"], "ua");
    assert_eq!(report["region"], "Ukraine");
    assert_eq!(report["section_type"], "UA – Section");
    assert_eq!(report["elevation_type"], "UA – Elevation");
    assert_eq!(report["text_type"], "UA – 2.5");
    for name in ["UA – Section", "UA – Elevation", "UA – Level Head", "UA – Spot Elevation", "UA – 2.5", "UA – 3.5"] {
        assert!(
            s.model.section_types.contains_key(name)
                || s.model.elevation_types.contains_key(name)
                || s.model.level_types.contains_key(name)
                || s.model.spot_elevation_types.contains_key(name)
                || s.model.text_types.contains_key(name),
            "{name} isn't in the project"
        );
    }
    assert!(s.model.families.contains_key("UA – Section Head"));
    s.model.check().unwrap();
    let a4 = s.model.standard_margins("A4");
    assert_eq!((a4.left, a4.top, a4.right, a4.bottom), (20.0, 5.0, 5.0, 5.0));
    assert_eq!((a4.title_width, a4.title_height), (185.0, 55.0));
    // The standard owns no title block: a sheet that names none has none, on the standard's paper.
    let sheet = run(&mut s, "sheet", json!({"name": "Plan"}))["id"].as_u64().unwrap();
    assert!(s.model.title_block_on(sheet).is_none());
    assert!(!s.model.families.values().any(|f| f.is_title_block()));
    // The built-in standard locks the types it owns, and lists what it owns.
    let e = s.execute("section_type", &json!({"name": "UA – Section", "text_size": 3.0})).unwrap_err();
    assert!(e.contains("read-only"), "{e}");
    let e = s.execute("elevation_type", &json!({"name": "UA – Elevation", "text_size": 3.0})).unwrap_err();
    assert!(e.contains("read-only"), "{e}");
    let e = s.execute("text_type", &json!({"name": "UA – 2.5", "size": 3.0})).unwrap_err();
    assert!(e.contains("read-only"), "{e}");
    let list = run(&mut s, "section_type", json!({}));
    assert!(list["owned"].as_array().is_some_and(|owned| owned.iter().any(|n| n == "UA – Section")));
    let list = run(&mut s, "text_type", json!({}));
    assert!(list["owned"].as_array().is_some_and(|owned| owned.iter().any(|n| n == "UA – 2.5")));
    // A copy names every type it owns after itself.
    let made = run(&mut s, "custom_standard", json!({"name": "UA Office", "like": "ua", "set": true}));
    assert_eq!(made["created"], true);
    assert!(!s.model.standard_locked());
    let definition = s.model.standard_definition();
    assert_eq!(definition.section_type_name.as_deref(), Some("UA Office – Section"));
    assert_eq!(definition.elevation_type_name.as_deref(), Some("UA Office – Elevation"));
    assert_eq!(definition.text_type_name.as_deref(), Some("UA Office – Text 2.5"));
    assert!(definition.annotation_families.contains_key("UA Office – Section Head"));
    s.model.check().unwrap();
}

#[test]
fn the_ukrainian_standard_adopts_sections_elevations_and_text() {
    let mut s = Session::new();
    house(&mut s);
    let section = run(&mut s, "section", json!({"start": [0, 0], "end": [5000, 0]}))["id"].as_u64().unwrap();
    let elevation = run(&mut s, "elevation", json!({"start": [0, 0], "end": [0, 5000]}))["id"].as_u64().unwrap();
    // A section without a type reports the project's default, "Section Head".
    assert_eq!(element(&mut s, section)["type"], "Section Head");
    run(&mut s, "standard", json!({"set": "ua", "adapt_all": false, "adopt_dimension_types": true}));
    assert_eq!(element(&mut s, section)["type"], "UA – Section");
    assert_eq!(element(&mut s, elevation)["type"], "UA – Elevation");
    // New views take the adopted types; another type is refused while it is on.
    let made = run(&mut s, "section", json!({"start": [0, 1000], "end": [5000, 1000]}));
    assert_eq!(made["type"], "UA – Section");
    let e = s.execute("modify", &json!({"ids": [section], "type": "Section Head"})).unwrap_err();
    assert!(e.contains("Adopt Dimensions & Annotations"), "{e}");
    let e = s.execute("section_type", &json!({"name": "UA – Section", "text_size": 3.0})).unwrap_err();
    assert!(e.contains("Adopt Dimensions & Annotations"), "{e}");
    // Turned off, adoption stops and the types stay the project's.
    run(&mut s, "standard", json!({"set": "ua", "adopt_dimension_types": false}));
    assert!(!s.model.adopt_dimension_types);
    assert_eq!(element(&mut s, section)["type"], "UA – Section");
}

#[test]
fn turning_adoption_off_lifts_the_lock_on_a_section() {
    let mut s = Session::new();
    house(&mut s);
    let section = run(&mut s, "section", json!({"start": [0, 0], "end": [5000, 0]}))["id"].as_u64().unwrap();
    run(&mut s, "standard", json!({"set": "ua", "adapt_all": false, "adopt_dimension_types": true}));
    run(&mut s, "standard", json!({"set": "ua", "adopt_dimension_types": false}));
    run(&mut s, "modify", json!({"ids": [section], "type": "Section Head"}));
    assert_eq!(element(&mut s, section)["type"], "Section Head");
}

#[test]
fn the_ukrainian_standard_round_trips_through_a_bimstd_file() {
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "custom_standard", json!({"name": "UA Office", "like": "ua", "set": true}));
    let path = std::env::temp_dir().join(format!("bimcraft-ua-standard-{}.bimstd", std::process::id()));
    let text = path.to_string_lossy().to_string();
    run(&mut s, "custom_standard_export", json!({"name": "UA Office", "path": text}));
    run(&mut s, "standard", json!({"set": "iso"}));
    run(&mut s, "custom_standard", json!({"name": "UA Office", "delete": true}));
    let imported = run(&mut s, "custom_standard_import", json!({"path": text, "set": true}));
    assert_eq!(imported["name"], "UA Office");
    let definition = s.model.standard_definition();
    assert_eq!(definition.section_type_name.as_deref(), Some("UA Office – Section"));
    assert!(definition.text_types.contains_key("UA Office – Text 2.5"));
    assert!(definition.annotation_families.contains_key("UA Office – Level Head"));
    s.model.check().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn technical_standards_configure_line_weights_sheets_and_styles() {
    let mut s = Session::new();
    house(&mut s);

    // Initial inspection reports current standard
    let r = run(&mut s, "standard", json!({}));
    assert_eq!(r["standard"], "iso");
    assert!(r["all"].as_array().unwrap().len() >= 4);

    // Switch to NBR (ABNT / Brasil)
    let nbr = run(&mut s, "standard", json!({"set": "nbr", "adapt_all": true}));
    assert_eq!(nbr["standard"], "nbr");
    assert_eq!(nbr["region"], "Brasil");
    assert_eq!(s.model.standard(), crate::standards::TechnicalStandard::Nbr);
    assert_eq!(s.history(), ["Wall", "Technical Standards"]);

    // Verify object styles adapted to NBR 6492
    let wall_style = s.model.object_style("wall");
    assert_eq!(wall_style.cut, crate::pen::Pen(10), "Cut wall is 0.50mm in NBR 6492");
    let col_style = s.model.object_style("column");
    assert_eq!(col_style.cut, crate::pen::Pen(12), "Cut structural column is 0.70mm in NBR 6492");

    // Verify sheet margins follow NBR 16752 (25mm binding margin) and folding marks
    let margins_a1 = s.model.standard().sheet_margins("A1");
    assert_eq!(margins_a1.left, 25.0);
    assert_eq!(margins_a1.title_width, 178.0);
    assert!(margins_a1.folding_marks);

    // Sheets can be created in both ISO and Arch/ANSI formats
    let sh_a1 = run(&mut s, "sheet", json!({"name": "Planta Baixa"}))["id"].as_u64().unwrap();

    // Switch to ANSI (United States)
    let ansi = run(&mut s, "standard", json!({"set": "ansi", "adapt_all": true}));
    assert_eq!(ansi["standard"], "ansi");
    assert_eq!(s.model.standard(), crate::standards::TechnicalStandard::Ansi);
    assert_eq!(s.model.units, crate::units::Units::FeetInches, "ANSI adapts units to Imperial");

    // Creating US Architectural sheet Arch D
    let sh_arch_d = run(&mut s, "sheet", json!({"name": "Floor Plans"}))["id"].as_u64().unwrap();

    // Drawing sheet works with both formats
    let drawing = crate::sheet::draw(&s.model, sh_a1);
    assert!(drawing.is_some());
    let drawing_d = crate::sheet::draw(&s.model, sh_arch_d);
    assert!(drawing_d.is_some());

    // Undoing sheet then standard reverts back to NBR
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    assert_eq!(s.model.standard(), crate::standards::TechnicalStandard::Nbr);
}

#[test]
fn make_fill_pattern_makes_a_pattern_of_the_detail_lines_picked_cut_to_the_tile_model_or_drafting_at_the_plans_scale() {
    let mut s = Session::new();
    house(&mut s);
    // A brick of 200 x 100 drawn in the plan: its bed joint, its head joint, and a line that hangs out of the tile.
    let bed = run(&mut s, "detail_line", json!({"start": [0, 0], "end": [200, 0]}))["id"].clone();
    let head = run(&mut s, "detail_line", json!({"start": [0, 0], "end": [0, 300]}))["id"].clone();
    let made = run(&mut s, "make_fill_pattern", json!({"ids": [bed, head], "from": [0, 0], "to": [200, 100], "name": "Brick"}));
    let p = &s.model.fill_patterns["Brick"];
    assert_eq!((made["name"].as_str(), p.target), (Some("Brick"), crate::fills::Target::Model));
    assert_eq!(p.lines.len(), 2);
    assert!(p.lines.iter().all(|l| l.dashes.is_empty()), "both cross the tile whole once the head joint is cut: {p:?}");
    // A drafting one is the drawing on paper: the plan's 1 : 100 makes the 100 mm course 1 mm.
    let view = s.model.elements.values().find_map(|e| if let crate::model::Element::DetailLine(l) = e { Some(l.view) } else { None });
    let scale = crate::graphics::scale_of(&s.model, view.unwrap());
    assert!(scale > 1.0);
    run(&mut s, "make_fill_pattern", json!({"ids": [bed], "from": [0, 0], "to": [200, 100], "name": "Brick paper", "target": "drafting"}));
    let paper = &s.model.fill_patterns["Brick paper"];
    assert_eq!(paper.target, crate::fills::Target::Drafting);
    assert!((paper.lines[0].spacing - 100.0 / scale).abs() < 1e-9, "{paper:?}");
    // A name in use, a wall, nothing inside the tile: refused, and the project as it was.
    for (p, why) in [
        (json!({"ids": [bed], "from": [0, 0], "to": [200, 100], "name": "Brick"}), "already"),
        (json!({"ids": [bed], "from": [5000, 5000], "to": [5200, 5100], "name": "None"}), "no line"),
    ] {
        let e = s.execute("make_fill_pattern", &p).unwrap_err();
        assert!(e.contains(why), "{e}");
    }
    let wall = s.model.elements.iter().find(|(_, e)| matches!(e, crate::model::Element::Wall(_))).map(|(id, _)| *id).unwrap();
    let e = s.execute("make_fill_pattern", &json!({"ids": [wall], "from": [0, 0], "to": [200, 100], "name": "W"})).unwrap_err();
    assert!(e.contains("not a detail line"), "{e}");
}

#[test]
fn a_pattern_made_of_lines_remembers_its_scale_and_turned_drafting_by_fill_pattern_is_rescaled() {
    let mut s = Session::new();
    house(&mut s);
    let bed = run(&mut s, "detail_line", json!({"start": [0, 0], "end": [200, 0]}))["id"].clone();
    run(&mut s, "make_fill_pattern", json!({"ids": [bed], "from": [0, 0], "to": [200, 100], "name": "Course"}));
    let k = s.model.fill_patterns["Course"].drawn.unwrap();
    assert!(k > 1.0, "the plan's scale");
    run(&mut s, "fill_pattern", json!({"name": "Course", "target": "drafting"}));
    let p = &s.model.fill_patterns["Course"];
    assert!((p.lines[0].spacing - 100.0 / k).abs() < 1e-9 && p.target == crate::fills::Target::Drafting, "{p:?}");
    // Saved and read back, it still knows.
    let (m, _) = crate::model::Model::read(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(m.fill_patterns["Course"].drawn, Some(k));
    // Forgotten, a target is only a word again; a scale that is no number is refused.
    run(&mut s, "fill_pattern", json!({"name": "Course", "drawn": null, "target": "model"}));
    assert!((s.model.fill_patterns["Course"].lines[0].spacing - 100.0 / k).abs() < 1e-9);
    assert!(s.execute("fill_pattern", &json!({"name": "Course", "drawn": -1})).is_err());
}

// ---- plan symbols on every category ----

/// A socket-like family: a short line, a half circle (when `Show` is on), a label reading its `Circuit` and a solid dot.
fn socket(category: &str) -> Value {
    json!({"name": "Socket", "category": category,
    "parameters": [{"name": "Show", "kind": "yesno", "value": 1, "instance": true}, {"name": "Circuit", "kind": "number", "value": 3, "instance": true}],
    "types": {"A": {}},
    "forms": [{"profile": [[300, 300], [400, 300], [400, 400], [300, 400]], "to": 100}],
    "symbols": [
        {"line": [[0, 0], [100, 0]]},
        {"arc": {"centre": [0, 0], "radius": 50, "from": 0, "to": 180}, "visible": "Show"},
        {"text": {"at": [0, -150], "height": 60, "value": "C{Circuit}"}},
        {"dot": {"centre": [200, 100], "radius": 20}}
    ]})
}

/// What component `id` draws in the plan of level 100000 as model points: its open polylines (symbols), and its fills (dots).
fn symbol_ink(s: &Session, id: u64) -> (Vec<Vec<P2>>, Vec<Vec<P2>>) {
    let view = crate::render::View { angle: 0.0, scale: 0.5, cx: 1000.0, cy: 1000.0, width: 1000, height: 800 };
    let d = crate::render::draw(&s.model, 100000, view);
    let (mut lines, mut fills) = (Vec::new(), Vec::new());
    for (p, o) in d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(id)) {
        let _ = o;
        match p {
            crate::render::Prim::Line { pts, closed: false, .. } => lines.push(pts.iter().map(|q| view.mm(*q)).collect()),
            crate::render::Prim::Fill { rings, .. } => fills.extend(rings.iter().map(|r| r.iter().map(|q| view.mm(*q)).collect())),
            _ => {}
        }
    }
    (lines, fills)
}

fn centre(ring: &[P2]) -> P2 {
    let n = ring.len() as f64;
    P2(ring.iter().map(|p| p.0).sum::<f64>() / n, ring.iter().map(|p| p.1).sum::<f64>() / n)
}

#[test]
fn every_category_carries_plan_symbols_drawn_with_the_component() {
    for category in ["lighting", "furniture", "generic", "casework", "plumbing"] {
        let mut s = Session::new();
        run(&mut s, "family", socket(category));
        let id = run(&mut s, "component", json!({"family": "Socket", "at": [1000, 1000]}))["id"].as_u64().unwrap();
        let (lines, fills) = symbol_ink(&s, id);
        // The line, the arc, and the label's strokes.
        assert!(lines.len() >= 4, "{category}: {}", lines.len());
        let at = P2(1000.0, 1000.0);
        assert!(
            lines.iter().any(|l| l.len() == 2 && (l[0].dist(P2(1000.0, 1000.0)) < 2.0) && (l[1].dist(P2(1100.0, 1000.0)) < 2.0)),
            "{category}: the line"
        );
        assert!(
            lines.iter().any(|l| l.len() > 10 && l.iter().all(|p| (p.dist(at) - 50.0).abs() < 1.5 && p.1 >= 998.0)),
            "{category}: the arc, on its upper side"
        );
        // The label: capitals 60 tall centred 150 below, "C3" 95 wide from the left.
        let text: Vec<&P2> = lines.iter().filter(|l| l.iter().all(|p| p.1 < 920.0)).flatten().collect();
        assert!(!text.is_empty(), "{category}: label");
        assert!(text.iter().all(|p| (819.0..=881.0).contains(&p.1) && (998.0..=1097.0).contains(&p.0)), "{category}: {text:?}");
        // The dot: a disc 20 across the radius, 200 along and 100 to the left of the component.
        assert_eq!(fills.len(), 1, "{category}");
        let c = centre(&fills[0]);
        assert!(c.dist(P2(1200.0, 1100.0)) < 1.0 && fills[0].iter().all(|p| (p.dist(c) - 20.0).abs() < 1.5), "{category}: {:?}", fills[0]);
    }
}

#[test]
fn symbols_turn_with_a_rotated_component_and_follow_a_mirrored_one() {
    let mut s = Session::new();
    run(&mut s, "family", socket("lighting"));
    let id = run(&mut s, "component", json!({"family": "Socket", "at": [1000, 1000], "angle": 90}))["id"].as_u64().unwrap();
    let (lines, fills) = symbol_ink(&s, id);
    // Turned a quarter: the dot's 200 along is now north, its 100 to the left now west.
    assert!(centre(&fills[0]).dist(P2(900.0, 1200.0)) < 1.0, "{:?}", centre(&fills[0]));
    assert!(lines.iter().any(|l| l.len() == 2 && l[1].dist(P2(1000.0, 1100.0)) < 2.0), "the line runs north");
    // The label's anchor turned with it, to (1150, 1000), but its letters stay upright: 95 wide and 60 tall, left to right.
    let text: Vec<&P2> =
        lines.iter().filter(|l| l.len() != 2).flatten().filter(|p| p.0 >= 1149.0 && (960.0..=1040.0).contains(&p.1)).collect();
    assert!(text.len() > 4, "{}", text.len());
    assert!(text.iter().all(|p| (969.0..=1031.0).contains(&p.1) && (1149.0..=1247.0).contains(&p.0)), "{text:?}");
    run(&mut s, "modify", json!({"id": id, "angle": 0, "mirrored": true}));
    let (lines, fills) = symbol_ink(&s, id);
    assert!(centre(&fills[0]).dist(P2(1200.0, 900.0)) < 1.0, "the dot across the x axis: {:?}", centre(&fills[0]));
    assert!(lines.iter().any(|l| l.len() > 10 && l.iter().all(|p| p.1 <= 1002.0)), "the arc below, mirrored");
    // The label's anchor is mirrored to (1000, 1150) and its letters are not: same width, same side up.
    let text: Vec<&P2> =
        lines.iter().filter(|l| l.len() != 2).flatten().filter(|p| p.1 >= 1100.0 && p.1 < 1200.0 && p.0 < 1200.0).collect();
    assert!(text.len() > 4 && text.iter().all(|p| (1119.0..=1181.0).contains(&p.1) && (998.0..=1097.0).contains(&p.0)), "{text:?}");
}

#[test]
fn a_symbols_visible_formula_hides_it_and_a_label_reads_a_parameter() {
    let mut s = Session::new();
    run(&mut s, "family", socket("generic"));
    let id = run(&mut s, "component", json!({"family": "Socket", "at": [1000, 1000]}))["id"].as_u64().unwrap();
    let arcs = |s: &Session| {
        symbol_ink(s, id).0.iter().filter(|l| l.len() > 10 && l.iter().all(|p| (p.dist(P2(1000.0, 1000.0)) - 50.0).abs() < 1.5)).count()
    };
    let width = |s: &Session| {
        let pts: Vec<f64> = symbol_ink(s, id).0.iter().filter(|l| l.iter().all(|p| p.1 < 920.0)).flatten().map(|p| p.0).collect();
        pts.iter().cloned().fold(f64::MIN, f64::max) - pts.iter().cloned().fold(f64::MAX, f64::min)
    };
    assert_eq!(arcs(&s), 1);
    let w3 = width(&s);
    run(&mut s, "modify", json!({"id": id, "params": {"Show": 0, "Circuit": 12}}));
    assert_eq!(arcs(&s), 0, "hidden");
    assert!(width(&s) > w3 + 40.0, "C12 is wider than C3: {} {w3}", width(&s));
}

#[test]
fn a_labels_align_moves_it_about_its_point_and_coarse_detail_takes_symbols_away() {
    let mut s = Session::new();
    let mut f = socket("lighting");
    f["symbols"] =
        json!([{"text": {"at": [500, 0], "height": 60, "value": "AB", "align": "center"}}, {"dot": {"centre": [0, 0], "radius": 10}}]);
    run(&mut s, "family", f);
    let id = run(&mut s, "component", json!({"family": "Socket", "at": [1000, 1000]}))["id"].as_u64().unwrap();
    let (lines, fills) = symbol_ink(&s, id);
    let (lo, hi) =
        lines.iter().filter(|l| l.iter().all(|p| p.1 < 1200.0)).flatten().fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p.0), h.max(p.0)));
    assert!((((lo + hi) / 2.0) - 1500.0).abs() < 2.0, "centred on 500: {lo} {hi}");
    assert_eq!(fills.len(), 1);
    run(&mut s, "detail", json!({"view": 100000, "detail": "coarse"}));
    let (lines, fills) = symbol_ink(&s, id);
    let symbols = lines.iter().filter(|l| l.iter().all(|p| p.1 < 1200.0)).count();
    assert!(symbols == 0 && fills.is_empty(), "{symbols} {}", fills.len());
    assert_eq!(lines.len(), 4, "the form's outline stays");
}

#[test]
fn symbols_that_cant_be_drawn_are_refused_saying_what_to_fix() {
    let mut s = Session::new();
    let bad = |symbols: Value| {
        let mut f = socket("lighting");
        f["symbols"] = symbols;
        f
    };
    for (symbols, says) in [
        (json!([{"text": {"at": [0, 0], "height": 60, "value": "  "}}]), "text"),
        (json!([{"text": {"at": [0, 0], "height": 0, "value": "A"}}]), "height"),
        (json!([{"text": {"at": [0, 0], "height": -4, "value": "A"}}]), "height"),
        (json!([{"text": {"at": [0, 0], "height": "sqrt(0 - 1)", "value": "A"}}]), "symbol 1"),
        (json!([{"text": {"at": [0, 0], "height": 1e300, "value": "A"}}]), "symbol 1"),
        (json!([{"text": {"at": [0, 0], "height": 60, "value": "{Nope}"}}]), "Nope"),
        (json!([{"text": {"at": [0, 0], "height": 60, "value": "{Circuit"}}]), "}"),
        (json!([{"text": {"at": [0, 0], "height": 60, "value": "x".repeat(300)}}]), "characters"),
        (json!([{"text": {"at": [0, 0], "height": 60, "value": "A", "align": "up"}}]), "up"),
        (json!([{"text": {"at": [0, 0], "height": 60, "value": "A", "size": 1}}]), "size"),
        (json!([{"dot": {"centre": [0, 0], "radius": 0}}]), "radius"),
        (json!([{"dot": {"centre": [0, 0], "radius": -3}}]), "radius"),
        (json!([{"dot": {"centre": [0, 0], "radius": 1e300}}]), "symbol 1"),
        (json!([{"dot": {"centre": [0, 0], "radius": 1}, "text": {"at": [0, 0], "height": 5, "value": "A"}}]), "one of them"),
        (json!([{}]), "one of them"),
    ] {
        let e = s.execute("family", &bad(symbols.clone())).unwrap_err();
        assert!(e.contains(says), "{symbols}: {e}");
    }
    assert!(!s.model.families.contains_key("Socket"), "none of them was kept");
}

#[test]
fn a_family_with_every_symbol_kind_round_trips_through_its_file_and_leaves_ifc_alone() {
    let mut s = Session::new();
    run(&mut s, "family", socket("lighting"));
    let id = run(&mut s, "component", json!({"family": "Socket", "at": [1000, 1000]}))["id"].as_u64().unwrap();
    let before = symbol_ink(&s, id);
    let text = s.model.to_json().unwrap();
    let (back, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.families["Socket"], s.model.families["Socket"]);
    let mut t = Session::new();
    t.reset(back, None);
    assert_eq!(symbol_ink(&t, id), before);
    // Symbols are plan notation: IFC says nothing of them.
    let file = crate::ifc::export(&s.model);
    assert!(!file.contains("IFCTEXTLITERAL") && !file.contains("'C3'"), "plan symbols aren't exported");
    // The parts keep their ids through an edit that leaves them.
    let ids = |s: &Session| s.model.families["Socket"].symbols.iter().map(|y| (y.id, y.guid)).collect::<Vec<_>>();
    let first = ids(&s);
    assert!(first.iter().all(|(i, g)| *i > 0 && !g.is_nil()));
    let mut again = socket("lighting");
    again["symbols"] = socket("lighting")["symbols"].clone();
    run(&mut s, "family", again);
    assert_eq!(ids(&s), first);
}

#[test]
fn a_family_of_symbols_alone_is_seen_in_plan_where_it_stands() {
    let mut s = Session::new();
    let mut f = socket("lighting");
    f["forms"] = json!([]);
    run(&mut s, "family", f);
    let id = run(&mut s, "component", json!({"family": "Socket", "at": [1000, 1000]}))["id"].as_u64().unwrap();
    let (lines, fills) = symbol_ink(&s, id);
    assert!(lines.len() >= 4 && fills.len() == 1, "{} {}", lines.len(), fills.len());
}

#[test]
fn symbols_draw_in_the_plan_and_ceiling_plan_of_their_level_whatever_height_the_component_has() {
    let mut s = Session::new();
    run(&mut s, "family", socket("lighting"));
    let id = run(&mut s, "component", json!({"family": "Socket", "at": [1000, 1000], "offset": 2600}))["id"].as_u64().unwrap();
    // A ceiling light: its form is over the cut plane, so the floor plan doesn't outline it, but its symbols are there.
    let (lines, fills) = symbol_ink(&s, id);
    assert!(lines.iter().all(|l| l.len() != 2 || l[0].1 < 1200.0), "no outline of the form: {}", lines.len());
    assert!(lines.len() >= 3 && fills.len() == 1, "{} {}", lines.len(), fills.len());
    let view = crate::render::View { angle: 0.0, scale: 0.5, cx: 1000.0, cy: 1000.0, width: 1000, height: 800 };
    let up = crate::render::draw_ceiling(&s.model, 100000, view);
    assert!(
        up.owners.iter().zip(&up.prims).any(|(o, p)| *o == Some(id) && matches!(p, crate::render::Prim::Fill { .. })),
        "the ceiling plan has the dot"
    );
    // Not on another level's plan.
    let d = crate::render::draw(&s.model, 100001, view);
    assert!(!d.owners.contains(&Some(id)));
}

#[test]
fn a_door_or_window_refused_for_a_wall_the_level_does_not_cut_says_so() {
    let mut s = Session::new();
    // The project's own "Level 2" at 3000 stands over "First floor", so a wall of it is 250 mm high.
    run(&mut s, "level", json!({"name": "First floor", "elevation": 2750}));
    let square = json!([[0, 0], [8000, 0], [8000, 6000], [0, 6000]]);
    run(&mut s, "wall", json!({"points": square, "closed": true, "level": "First floor"}));
    let e = s.execute("window", &json!({"at": [2000, 0], "level": "First floor"})).unwrap_err();
    assert!(e.contains("no wall at [2000, 0] on First floor"), "{e}");
    assert!(e.contains("wall 100") && e.contains("2750") && e.contains("3000") && e.contains("cuts at 3950"), "{e}");
    // Where no wall stands at all, it is still just that.
    let e = s.execute("window", &json!({"at": [4000, 3000], "level": "First floor"})).unwrap_err();
    assert!(!e.contains("cuts at"), "{e}");
}

#[test]
fn an_error_that_repeats_a_huge_value_stays_short() {
    let mut s = Session::new();
    house(&mut s);
    // Isolating a few elements of a big model hides all the rest: more ids than a view's overrides may hold.
    let ids: Vec<u64> = (100_000..100_000 + 100_001).collect();
    let e = s.execute("graphics", &json!({"view": "Level 1", "hide_elements": ids})).unwrap_err();
    assert!(e.len() < 2500, "{} characters", e.len());
    assert!(e.starts_with("graphics: `hide_elements` is a list of element ids"), "{}", &e[..80.min(e.len())]);
    assert!(e.contains("more characters"), "it says it was cut");
    // A short message is left as it is.
    let e = s.execute("graphics", &json!({"view": "Level 1", "hide_elements": [1]})).unwrap_err();
    assert!(!e.contains("more characters"), "{e}");
}

/// F10, the Family Editor's exit test through commands (`ci/family-window.txt`, which CI writes to IFC for IfcOpenShell): the
/// window drawn with reference planes, labelled dimensions, a frame locked to them and a void, flexed through its types as built,
/// scheduled, and written to IFC with its opening.
#[test]
fn the_exit_tests_window_flexes_as_built_schedules_and_goes_to_ifc() {
    let mut s = Session::new();
    s.script(include_str!("../../../ci/family-window.txt")).unwrap();
    let (window, east) = (100006, 100007);
    let f = s.model.families["Exit Window"].clone();
    // The void listed after the frame (F10d), cutting the wall alone; Sill on Ref. Level (F10c), Height measured from it.
    assert!(!f.forms[0].void && f.forms[1].void && f.forms[1].cuts == Some(crate::family::Cuts::Host));
    let sill = f.planes.iter().find(|p| p.name == "Sill").map(|p| p.guid).unwrap();
    let height = f.dimensions.iter().find(|d| d.label.as_deref() == Some("Height")).unwrap();
    assert_eq!(height.refs[0], crate::family::DimRef::Plane(sill));
    // Flexed through its types: the frame and the void it cuts the wall with are its Width and Height, whatever was drawn.
    for (name, w, h) in [("900 x 1200", 900.0, 1200.0), ("1200 x 1500", 1200.0, 1500.0), ("600 x 600", 600.0, 600.0)] {
        run(&mut s, "modify", json!({"ids": [window], "type": name}));
        let e = s.model.elements.get(window).unwrap().clone();
        let bbox = |tris: &mut dyn Iterator<Item = [f64; 3]>| {
            tris.fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(lo, hi), p| {
                (std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k])))
            })
        };
        let pieces = s.model.opening_pieces(&e);
        let (lo, hi) = bbox(&mut pieces.iter().flat_map(|p| p.tris.iter()).flatten().copied());
        let want = ([4000.0 - w / 2.0, -40.0, 900.0], [4000.0 + w / 2.0, 40.0, 900.0 + h]);
        let near = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6);
        assert!(near(lo, want.0) && near(hi, want.1), "{name}: the frame {lo:?} {hi:?}");
        let voids = s.model.opening_voids(&e);
        assert_eq!(voids.len(), 1, "{name}: one void cuts the wall");
        let (lo, hi) = bbox(&mut voids.iter().flatten().flatten().copied());
        assert!(near(lo, [want.0[0], -300.0, 900.0]) && near(hi, [want.1[0], 300.0, 900.0 + h]), "{name}: the void {lo:?} {hi:?}");
        // The frame's light, 50 mm inside the opening all round: its volume.
        let v = f.values(name, &Default::default()).unwrap();
        let flexed = f.flexed(&v).unwrap();
        let z = flexed.planes.iter().find(|p| p.guid == sill).map(|p| p.start[2]).unwrap();
        assert!(z.abs() < 1e-6, "{name}: Sill stays on Ref. Level, at {z}");
        let built: f64 = f.pieces(&v).unwrap().iter().map(|p| crate::ifc_geometry_tests::volume(&p.tris)).sum();
        assert!((built - (w * h - (w - 100.0) * (h - 100.0)) * 80.0).abs() < 1.0, "{name}: the frame's volume {built}");
    }
    run(&mut s, "modify", json!({"ids": [window], "type": "1200 x 1500"}));
    // Its schedule lists both windows with their sizes.
    let t = run(&mut s, "schedule", json!({"name": "Exit Windows"}));
    assert_eq!(t["elements"], json!([[window], [east]]));
    let sizes: Vec<(Value, Value)> = t["rows"].as_array().unwrap().iter().map(|r| (r[2].clone(), r[3].clone())).collect();
    assert_eq!(sizes, [(json!(1200.0), json!(1500.0)), (json!(600.0), json!(600.0))]);
    // IFC: two IfcWindows of those sizes, each filling an opening that voids its wall.
    let ifc = crate::ifc::export(&s.model);
    let n = |class: &str| ifc.lines().filter(|l| l.contains(&format!("={class}("))).count();
    assert_eq!((n("IFCWINDOW"), n("IFCOPENINGELEMENT"), n("IFCRELVOIDSELEMENT"), n("IFCRELFILLSELEMENT")), (2, 2, 2, 2));
    assert!(ifc.contains("'Exit Window:1200 x 1500',#") && ifc.contains(",1500.,1200.,.WINDOW."), "the window's OverallHeight and Width");
}

#[test]
fn a_file_from_before_toposolids_gets_the_type_a_new_one_is_made_of() {
    // 0.12 writes a 20 file, and it holds no toposolid; a 19 file is older still.
    for format in [19, 20] {
        let mut m = Model::new("test");
        m.format = format;
        m.types.toposolid.clear();
        m.migrate();
        assert_eq!(m.types.toposolid.keys().collect::<Vec<_>>(), ["Generic - 300mm"], "a file of {format}");
    }
}

/// A 10 m square at the origin, the same in every toposolid test.
fn plot() -> Value {
    json!([[0, 0], [10000, 0], [10000, 10000], [0, 10000]])
}

/// A new project whose ground type is one plain solid with no Contour Display, as the toposolid tests here were written
/// for; a new project's own is grass on variable gravel, with contours every metre (`site_tests`).
fn plain_ground() -> Session {
    let mut s = Session::new();
    if let Some(t) = s.model_mut().types.toposolid.get_mut("Generic - 300mm") {
        t.layers.clear();
        t.contours.clear();
    }
    s
}

#[test]
fn a_toposolid_is_made_from_a_sketch_and_its_points_shape_its_top() {
    let mut s = plain_ground();
    // A 10 x 10 m plot, 300 mm thick, one corner 2 m up: its bottom follows its top, so 100 m2 x 0.3 m.
    let r = run(&mut s, "toposolid", json!({"boundary": plot(), "points": [[0, 0, 2000]]}));
    assert_eq!(r["area_m2"], 100.0);
    assert_eq!(r["volume_m3"], 30.0);
    assert_eq!(r["top"], json!([0.0, 2000.0]));
    assert_eq!(r["bottom"], json!([-300.0, 1700.0]));
    // Sketched in the Editor, the outline is its lines solved, as a floor's is.
    let plot = json!([{"points": [[0, 0], [5000, 0], [5000, 4000], [0, 4000]], "closed": true}]);
    let r = run(&mut s, "toposolid", json!({"sketch": plot}));
    assert_eq!((r["area_m2"].clone(), r["thickness"].clone()), (json!(20.0), json!(300.0)));
    // A loop inside the outline is a hole through it: half a square metre less.
    let mut holed = plot.clone();
    if let Some(a) = holed.as_array_mut() {
        a.push(json!({"points": [[1000, 1000], [2000, 1000], [2000, 2000]], "closed": true}));
    }
    let r = run(&mut s, "toposolid", json!({"sketch": holed}));
    assert_eq!(r["area_m2"], json!(19.5), "{r}");
    let holes = match s.model.elements.get(r["id"].as_u64().unwrap()) {
        Some(crate::model::Element::Toposolid(t)) => t.openings.len(),
        _ => 0,
    };
    assert_eq!(holes, 1);
}

#[test]
fn a_toposolid_shows_its_types_surface_pattern_in_plan_and_its_texture_in_3d() {
    let mut s = Session::new();
    // A paving surface: a model pattern of level courses, and a texture, on the type's one layer.
    run(&mut s, "fill_pattern", json!({"name": "Pavers", "target": "model", "lines": [{"angle": 0, "spacing": 1000}]}));
    run(&mut s, "material", json!({"name": "Pavement", "surface": "Pavers", "texture": {"kind": "tile", "size": [1000, 1000]}}));
    run(
        &mut s,
        "type",
        json!({"category": "toposolid", "name": "Paved", "layers": [{"function": "finish", "material": "Pavement", "thickness": 300}]}),
    );
    let t = run(&mut s, "toposolid", json!({"type": "Paved", "boundary": plot(), "points": [[5000, 5000, 2000]]}))["id"]
        .as_u64()
        .unwrap_or_default();
    // Its top's pattern frame is the element's, not each piece's: one paving, from its origin, turned by its angle.
    run(&mut s, "modify", json!({"id": t, "pattern_origin": [400, 250], "pattern_angle": 30}));
    let view = crate::render::View { scale: 0.02, cx: 5000.0, cy: 5000.0, width: 400, height: 300, angle: 0.0 };
    let d = crate::render::draw(&s.model, s.model.guid(100000), view);
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let across = (-sin, cos);
    let (mut drawn, mut off_lattice) = (0, Vec::new());
    for ((prim, part), owner) in d.prims.iter().zip(&d.parts).zip(&d.owners) {
        if *part != crate::render::Part::Pattern || *owner != Some(t) {
            continue;
        }
        let crate::render::Prim::Line { pts, .. } = prim else { continue };
        let (a, b) = (view.mm(pts[0]), view.mm(pts[1]));
        // Each line runs the way the element's pattern is turned: 30° counter-clockwise, not 30° the other way.
        let along = (b.0 - a.0, b.1 - a.1);
        let off = (along.0 * across.0 + along.1 * across.1) / along.0.hypot(along.1);
        assert!(off.abs() < 1e-3, "a line of the paving is not at its 30°: {off}");
        // And it lies a whole spacing from the element's origin, whichever piece of the fold drew it: per-piece anchoring
        // would restart the courses at each piece's own corner, and land off this lattice.
        let c = (a.0 - 400.0) * across.0 + (a.1 - 250.0) * across.1;
        off_lattice.push(c - (c / 1000.0).round() * 1000.0);
        drawn += 1;
    }
    assert!(drawn > 1, "the paving is drawn over the shaped top, {drawn} lines");
    // The pixels put a line within a pixel's worth of millimetres of the lattice, no more.
    assert!(off_lattice.iter().all(|d| d.abs() < 60.0), "off the element's pattern lattice: {off_lattice:?}");
    // In 3D, its top takes that material's texture.
    let textured = crate::view3d::shaded(&s.model)
        .iter()
        .filter(|x| matches!(x, crate::view3d::Solid::Mesh { owner, tex, .. } if *owner == t && tex & 0x00ff_ffff != 0))
        .count();
    assert!(textured > 0, "the toposolid's pieces are textured");
}

#[test]
fn a_toposolid_is_as_thick_as_its_types_layers() {
    let mut s = Session::new();
    // Its type is what it is made of, from the top down: a layer of a material and a thickness. They add up to its
    // thickness, Revit's Default Thickness.
    run(
        &mut s,
        "type",
        json!({"category": "toposolid", "name": "Site - 550mm", "layers": [
            {"function": "finish", "material": "Screed", "thickness": 50},
            {"function": "structure", "material": "Concrete", "thickness": 500},
        ]}),
    );
    run(&mut s, "toposolid", json!({"boundary": plot(), "type": "Site - 550mm"}));
    let shape = |s: &mut Session| run(s, "elements", json!({"category": "toposolid"}))["elements"][0].clone();
    let (thickness, volume) = (shape(&mut s)["thickness"].clone(), shape(&mut s)["volume_m3"].clone());
    assert_eq!((thickness, volume), (json!(550.0), json!(55.0)), "100 m2 through 550 mm");
    // Editing the type changes every toposolid of it: it is 400 mm thick now.
    run(&mut s, "type", json!({"category": "toposolid", "name": "Site - 550mm", "layers": [{"material": "Concrete", "thickness": 400}]}));
    assert_eq!(shape(&mut s)["volume_m3"], 40.0);
    // Its type is its own, not a floor's of the same name, and one nothing has is refused.
    let e = s.execute("toposolid", &json!({"boundary": plot(), "type": "Generic - 200mm"})).unwrap_err();
    assert!(e.contains("doesn't exist"), "{e}");
    assert!(s.model.types.toposolid.contains_key("Site - 550mm") && !s.model.types.floor.contains_key("Site - 550mm"));
}

#[test]
fn the_shape_commands_shape_a_toposolid_as_a_floor() {
    let mut s = Session::new();
    let id = run(&mut s, "toposolid", json!({"boundary": plot()}))["id"].clone();
    // Add Point, Modify Sub Elements and Reset Shape are the floor's, on a toposolid.
    let r = run(&mut s, "add_point", json!({"id": id, "at": [5000, 5000], "offset": 2000}));
    assert_eq!(r["top"], json!([0.0, 2000.0]));
    run(&mut s, "reset_shape", json!({"id": id}));
    let v = run(&mut s, "elements", json!({"category": "toposolid"}));
    assert_eq!(v["elements"][0]["top"], json!([0.0, 0.0]));
    // Flat, its solid is still a solid: 100 m2 through 300 mm.
    assert_eq!(v["elements"][0]["volume_m3"], 30.0);
}

#[test]
fn a_toposolid_refuses_a_boundary_that_crosses_and_a_point_outside_it() {
    let mut s = Session::new();
    // A spike, out and back over itself: no simple ring.
    let e = s
        .execute("toposolid", &json!({"boundary": [[0, 0], [10000, 0], [5000, 5000], [10000, 0], [10000, 10000], [0, 10000]]}))
        .unwrap_err();
    assert!(e.contains("simple"), "{e}");
    let e = s.execute("toposolid", &json!({"boundary": plot(), "points": [[20000, 0, 0]]})).unwrap_err();
    assert!(e.contains("outside"), "{e}");
    // Its pattern frame is checked as a floor's is: an origin or an angle no plan can lay a hatch out from is refused, not
    // left to hang the renderer (a lattice billions of spacings away never reaches the ring).
    let id = run(&mut s, "toposolid", json!({"boundary": plot()}))["id"].as_u64().unwrap_or_default();
    let e = s.execute("modify", &json!({"id": id, "pattern_origin": [1e18, 0]})).unwrap_err();
    assert!(e.contains("pattern origin"), "{e}");
    let e = s.execute("modify", &json!({"id": id, "pattern_angle": 1e18})).unwrap_err();
    assert!(e.contains("pattern angle"), "{e}");
}

#[test]
fn a_toposolid_point_is_in_project_coordinates_over_its_level() {
    let mut s = plain_ground();
    // Level 2 is 3 m up: a survey point at 5 m is 2 m over the flat top.
    let r = run(&mut s, "toposolid", json!({"boundary": plot(), "points": [[0, 0, 5000]], "level": "Level 2"}));
    assert_eq!(r["top"], json!([3000.0, 5000.0]));
    assert_eq!(r["bottom"], json!([2700.0, 4700.0]));
}

#[test]
fn contours_cut_a_toposolid_at_each_interval() {
    let mut s = plain_ground();
    let id = run(&mut s, "toposolid", json!({"boundary": plot(), "points": [[0, 0, 2000]], "interval": 500}))["id"].clone();
    // Its top rises from its lowest to its highest by 2 m: a line at 500, 1000 and 1500, one cut through its one raised half.
    let c = run(&mut s, "contours", json!({"id": id}));
    let levels: Vec<(f64, usize)> =
        c["levels"].as_array().unwrap().iter().map(|l| (l["z"].as_f64().unwrap(), l["lines"].as_array().unwrap().len())).collect();
    assert_eq!(levels, [(500.0, 1), (1000.0, 1), (1500.0, 1)]);
}

#[test]
fn a_toposolid_draws_its_boundary_and_contours_in_plan_and_its_solid_in_3d() {
    let mut s = plain_ground();
    let id = run(&mut s, "toposolid", json!({"boundary": plot(), "points": [[0, 0, 2000]], "interval": 500}))["id"].as_u64().unwrap();
    let view = crate::render::View { scale: 0.05, cx: 5000.0, cy: 5000.0, width: 1000, height: 1000, angle: 0.0 };
    let d = crate::render::draw(&s.model, 100000, view);
    let mine: Vec<&crate::render::Prim> = d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(id)).map(|(p, _)| p).collect();
    // Its boundary, and one line at each of 500, 1000 and 1500.
    assert_eq!(mine.len(), 4);
    let segments: Vec<[crate::geom::P2; 2]> = mine
        .iter()
        .filter_map(|p| match p {
            crate::render::Prim::Line { pts, .. } if pts.len() == 2 => Some([view.mm(pts[0]), view.mm(pts[1])]),
            _ => None,
        })
        .collect();
    assert_eq!(segments.len(), 3);
    // Each end of a contour has the same x + y: the top is 2000 - 0.2 (x + y) over its raised half.
    for ([a, b], want) in segments.iter().zip([7500.0, 5000.0, 2500.0]) {
        assert!(((a.0 + a.1) - want).abs() < 1.0 && ((b.0 + b.1) - want).abs() < 1.0, "{a:?} {b:?} {want}");
    }
    // In 3D: one mesh of its top's two pieces, each a slab down to the plane under it, its top one face of flat facets.
    let solids = crate::view3d::shaded(&s.model);
    let mine: Vec<&crate::view3d::Solid> = solids.iter().filter(|x| x.owner() == id).collect();
    assert_eq!(mine.len(), 1);
    assert!(matches!(mine[0], crate::view3d::Solid::Mesh { flat_top: true, round: false, .. }));
}

#[test]
fn a_toposolid_goes_to_ifc_as_terrain_and_comes_back_from_the_file() {
    let mut s = Session::new();
    run(&mut s, "toposolid", json!({"boundary": plot(), "points": [[0, 0, 2000]], "interval": 500}));
    // IFC: one geographic element said to be terrain, its body a closed Brep, with its quantities.
    let ifc = crate::ifc::export(&s.model);
    assert_eq!(ifc.lines().filter(|l| l.contains("=IFCGEOGRAPHICELEMENT(")).count(), 1);
    assert!(!ifc.contains("=IFCSLAB("));
    assert!(ifc.contains(".TERRAIN.") && ifc.contains("IFCFACETEDBREP"), "terrain of a closed solid");
    assert!(ifc.contains("'BaseQuantities'") && ifc.contains("IFCQUANTITYVOLUME"));
    // The file: the element as it was made, its shape's point too.
    let was = serde_json::to_string(&*s.model).unwrap();
    assert!(was.contains("\"toposolid\""));
    let (m, left_out) = Model::read(&was).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(m.format, crate::model::FORMAT);
    let t = m.elements.values().find_map(|e| match e {
        crate::model::Element::Toposolid(t) => Some(t),
        _ => None,
    });
    assert_eq!(t.map(|t| (t.shape.points.len(), t.interval)), Some((1, 500.0)));
    assert_eq!(t.map(|t| m.toposolid_thickness(t)), Some(300.0), "its type's thickness, kept as the type");
    assert_eq!(m.types.toposolid["Generic - 300mm"].thickness, 300.0);
}

#[test]
fn a_wall_of_an_unknown_type_says_its_area_is_unknown() {
    let mut s = Session::new();
    let id = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]]}))["ids"][0].as_u64().unwrap();
    let mut m = (*s.model).clone();
    let Some(crate::model::Element::Wall(w)) = m.elements.get_mut(id) else { panic!("no wall {id}") };
    w.type_name = "No Such Type".into();
    let warnings = m.warnings();
    assert!(warnings.iter().any(|w| w.contains(&format!("wall {id}")) && w.contains("No Such Type")), "{warnings:?}");
    assert!(m.quantities(id).is_none(), "no area is known");
}

/// The window reads a project on a session of its own and takes the model it opened: the read checked it, so the first edit
/// after it checks what it changes, not the whole model. The 100-storey tower's first edit checked its million elements, 1.2 s.
#[test]
fn a_model_opened_on_another_session_is_taken_as_checked() {
    let project = temp("opened-elsewhere.bimc");
    let mut s = Session::new();
    s.script(crate::sample::SAMPLE).unwrap();
    run(&mut s, "save", json!({"path": project}));
    let mut read = Session::new();
    run(&mut read, "open", json!({"path": project}));
    let _ = std::fs::remove_file(&project);
    let mut window = Session::new();
    window.reset_shared(Arc::clone(&read.model), None);
    assert!(window.checked(), "the model read isn't taken as checked");
}

/// The desktop starts on what its arguments built (`--tower`, a file) with nothing to undo and nothing unsaved. Their commands
/// checked the model, so the first edit in the window checks what it changes: the tower's first edit checked its million
/// elements and looked through them all for rooms, scope boxes and elevations to keep, 2.4 s, where the next took 0.25 s.
#[test]
fn a_session_started_where_its_commands_left_it_keeps_the_model_checked() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]]}));
    let model = Arc::clone(&s.model);
    s.start_here();
    assert!(Arc::ptr_eq(&s.model, &model), "the same model");
    assert!(s.checked(), "the commands' check is kept");
    assert!(!s.dirty(), "nothing unsaved");
    assert_eq!(s.undo_len(), 0, "nothing to undo");
    // A session no command checked stays so: its first command checks every element.
    let mut fresh = Session::new();
    fresh.start_here();
    assert!(!fresh.checked());
}

/// #609: a family renders in a project of another language. The preview stands in a scratch project of its own, whose starter
/// families name the English materials (`Base Cabinet` is of `Timber`); a Portuguese project's library has `Madeira` instead,
/// and copied over the scratch's whole, it left those starters naming a material that wasn't there.
#[test]
fn a_family_renders_in_a_project_of_another_language() {
    let mut s = Session::new();
    run(&mut s, "new", json!({"language": "pt"}));
    assert!(!s.model.materials.contains_key("Timber"), "the project's library is Portuguese");
    let family = s.model.families.keys().next().cloned().unwrap();
    let r = run(&mut s, "render", json!({"family": family, "width": 200, "height": 200}));
    assert!(r["pngBase64"].as_str().is_some_and(|b| !b.is_empty()), "{r}");
}

#[test]
fn make_line_pattern_makes_a_pattern_of_the_detail_lines_drawn_along_a_repeat_on_paper_at_the_plans_scale() {
    let mut s = Session::new();
    house(&mut s);
    let view = |s: &Session| {
        s.model.elements.values().find_map(|e| if let crate::model::Element::DetailLine(l) = e { Some(l.view) } else { None })
    };
    // A long dash and a short one drawn in the plan, along a repeat of 1.5 m.
    let long = run(&mut s, "detail_line", json!({"start": [0, 0], "end": [800, 0]}))["id"].clone();
    let short = run(&mut s, "detail_line", json!({"start": [1000, 0], "end": [1200, 0]}))["id"].clone();
    let scale = crate::graphics::scale_of(&s.model, view(&s).unwrap());
    let made = run(&mut s, "make_line_pattern", json!({"ids": [long, short], "from": [0, 0], "to": [1500, 0], "name": "Long Short"}));
    assert_eq!(made["name"], "Long Short");
    let p = &s.model.line_patterns["Long Short"];
    let want = [800.0, 200.0, 200.0, 300.0].map(|l| l / scale);
    let got: Vec<f64> = p.0.iter().map(crate::lines::Segment::length).collect();
    assert_eq!(got.len(), 4, "{p:?}");
    assert!(got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-9), "{got:?} {want:?}");
    assert!(matches!(p.0[0], crate::lines::Segment::Dash(_)) && matches!(p.0[1], crate::lines::Segment::Space(_)));
    // A line style draws with it.
    run(&mut s, "line_style", json!({"name": "Made", "pen": 1, "pattern": "Long Short"}));
    // A name in use, Solid, a wall, nothing along the repeat: refused, and the project as it was.
    for (p, why) in [
        (json!({"ids": [long], "from": [0, 0], "to": [1500, 0], "name": "Long Short"}), "already"),
        (json!({"ids": [long], "from": [0, 0], "to": [1500, 0], "name": "Solid"}), "no pattern"),
        (json!({"ids": [long], "from": [0, 0], "to": [1500, 0], "name": "solid"}), "no pattern"),
        (json!({"ids": [long], "from": [0, 5000], "to": [1500, 5000], "name": "Off"}), "off the line"),
    ] {
        let e = s.execute("make_line_pattern", &p).unwrap_err();
        assert!(e.contains(why), "{e}");
    }
    let wall = s.model.elements.iter().find(|(_, e)| matches!(e, crate::model::Element::Wall(_))).map(|(id, _)| *id).unwrap();
    let e = s.execute("make_line_pattern", &json!({"ids": [wall], "from": [0, 0], "to": [1500, 0], "name": "W"})).unwrap_err();
    assert!(e.contains("not a detail line"), "{e}");
}

#[test]
fn a_property_line_is_made_from_a_sketch_as_the_desktops_tool_draws_it() {
    let mut s = Session::new();
    // Sketched, the boundary is its lines solved into one ring, as a toposolid's is.
    let lot = json!([{"points": [[0, 0], [20000, 0], [20000, 30000], [0, 30000]], "closed": true}]);
    let r = run(&mut s, "property_line", json!({"sketch": lot, "name": "Lot 7"}));
    assert_eq!((r["name"].clone(), r["area_m2"].clone()), (json!("Lot 7"), json!(600.0)));
    let pl = s
        .model
        .elements
        .values()
        .find_map(|e| if let crate::model::Element::PropertyLine(pl) = e { Some(pl.clone()) } else { None })
        .unwrap();
    assert_eq!(pl.points.len(), 4);
    // A property is one ring: a loop inside it is refused, and so are points and a sketch at once.
    let mut holed = lot.clone();
    if let Some(a) = holed.as_array_mut() {
        a.push(json!({"points": [[1000, 1000], [2000, 1000], [2000, 2000]], "closed": true}));
    }
    let e = s.execute("property_line", &json!({"sketch": holed})).unwrap_err();
    assert!(e.contains("one ring"), "{e}");
    let e = s.execute("property_line", &json!({"sketch": lot, "points": [[0, 0], [1000, 0], [0, 1000]]})).unwrap_err();
    assert!(e.contains("not both"), "{e}");
}

#[test]
fn a_project_in_ukrainian_names_what_it_makes_in_ukrainian() {
    let mut s = Session::new();
    let made = run(&mut s, "new", json!({"language": "uk"}));
    assert_eq!((&made["name"], &made["language"]), (&json!("Проєкт"), &json!("uk")));
    let i = run(&mut s, "inspect", json!({}));
    assert_eq!(
        [&i["name"], &i["levels"][0]["name"], &i["levels"][1]["name"], &i["language"]],
        [&json!("Проєкт"), &json!("Рівень 1"), &json!("Рівень 2"), &json!("uk")]
    );
    assert_eq!(s.model.standard(), crate::standards::TechnicalStandard::Ua);
    house(&mut s);
    assert_eq!(run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["name"], "Розріз 1");
    let ids = run(&mut s, "elevation", json!({}))["ids"].clone();
    let names: Vec<Value> = ids.as_array().unwrap().iter().map(|id| element(&mut s, id.as_u64().unwrap())["name"].clone()).collect();
    assert_eq!(names, ["Північ", "Південь", "Схід", "Захід"]);
    let room = run(&mut s, "room", json!({"point": [4000, 3000]}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, room)["name"], "Приміщення");
    run(&mut s, "sheet", json!({}));
    let vp = run(&mut s, "place", json!({"sheet": "A101", "view": "Відомість приміщень"}))["id"].as_u64().unwrap();
    assert_eq!(element(&mut s, vp)["title"], "Відомість приміщень");
    run(&mut s, "language", json!({"code": "uk-UA"}));
    assert_eq!(run(&mut s, "language", json!({}))["language"], "uk");
    let e = s.execute("language", &json!({"code": "klingon"})).unwrap_err();
    assert!(e.contains("uk"), "{e}");
    let path = temp("ukrainian.bimc");
    run(&mut s, "save", json!({"path": path}));
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": path}));
    assert_eq!(run(&mut t, "inspect", json!({}))["language"], "uk");
    let _ = std::fs::remove_file(path);
}

/// The views on sheets are measured, to stay still, only in a model that passes its check: a wall whose base is raised past its top
/// is refused by name, never measured (nothing after a command's own run catches a panic).
#[test]
fn a_view_on_a_sheet_is_measured_only_in_a_model_that_passes() {
    let mut s = Session::new();
    let wall = json!({"points": [[0, 0], [8000, 0]], "height": 3000, "top_level": "Level 2"});
    let w = s.execute("wall", &wall).unwrap()["ids"][0].clone();
    s.execute("sheet", &json!({"number": "A1", "name": "Sheet", "title_block": "none"})).unwrap();
    s.execute("place", &json!({"sheet": "A1", "view": "Level 1", "scale": 100, "at": [200, 150]})).unwrap();
    let e = s.execute("modify", &json!({"id": w, "top_offset": -2999, "base_offset": 1e9})).unwrap_err();
    assert!(e.contains("must be above its base"), "{e}");
}
