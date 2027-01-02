//! Dividing and uniting rooms by phase (`room_outline.rs`): a floor, a ceiling or a wall
//! stays one element, and the boundary that moves by phase is an outline snapshot beside
//! its composition snapshot. Drawing a wall in a later phase divides it there by itself;
//! demolishing, deleting or moving the wall follows the frontier.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::Element;

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn id(v: &Value) -> u64 {
    v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
}

fn near(v: &Value, want: f64) {
    let got = v.as_f64().unwrap_or_else(|| panic!("{v} is not a number"));
    assert!((got - want).abs() < 0.011, "{got} isn't {want}");
}

/// The wood build-up the one slab starts with, and the ceramic one region is given.
fn wood() -> Value {
    json!([
        {"function": "finish", "material": "Wood", "thickness": 15},
        {"function": "structure", "material": "Concrete", "thickness": 185},
    ])
}

fn ceramic() -> Value {
    json!([
        {"function": "finish", "material": "Ceramic tile", "thickness": 10},
        {"function": "structure", "material": "Concrete", "thickness": 190},
    ])
}

/// An 8 x 6 m box of existing walls, one existing floor over the whole of it in wood, and
/// two rooms placed in the one space: the living room and the bathroom it will become.
fn slab(s: &mut Session) -> (u64, u64, u64) {
    // The box is measured at the finished faces, as the project these tests
    // were drawn from is; the division follows Room Area Computation, and
    // `the_division_follows_the_projects_room_area_computation` covers the
    // centre line and by-wall bases.
    run(s, "room_area", json!({"at": "finish"}));
    run(s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let floor = id(&run(s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]})));
    run(s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": wood()}));
    let living = id(&run(s, "room", json!({"point": [2000, 3000], "name": "Living"})));
    let bath = id(&run(s, "room", json!({"point": [6000, 3000], "name": "Bath"})));
    (floor, living, bath)
}

/// The partition wall drawn in New Construction across the slab, and its id.
fn partition(s: &mut Session) -> u64 {
    run(s, "phase", json!({"now": "New Construction"}));
    id(&run(s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "type": "Interior - 100mm"})))
}

fn outline(s: &mut Session, element: u64, phase: &str) -> Value {
    run(s, "room_outline", json!({"id": element, "phase": phase}))
}

fn regions(s: &mut Session, element: u64, phase: &str) -> Vec<Value> {
    outline(s, element, phase)["regions"].as_array().cloned().unwrap_or_default()
}

fn region_of(s: &mut Session, element: u64, phase: &str, room: u64) -> Value {
    regions(s, element, phase)
        .into_iter()
        .find(|r| r["room"] == room || r["interior_room"] == room || r["exterior_room"] == room)
        .unwrap_or_else(|| panic!("no region of room {room} in {phase}"))
}

#[test]
fn drawing_a_wall_in_a_later_phase_divides_the_one_slab_and_ceramic_goes_on_one_side_only() {
    let mut s = Session::new();
    let (floor, living, bath) = slab(&mut s);
    // No snapshot: one region, exactly as before, and reading a phase writes nothing.
    assert_eq!(outline(&mut s, floor, "Existing")["snapshot_phase"], Value::Null);
    assert!(regions(&mut s, floor, "New Construction").is_empty());

    partition(&mut s);
    // The wall alone did it: a snapshot in New Construction, the same floor id, two
    // regions at the finished faces (3850 x 5800 each), Existing still whole.
    let read = outline(&mut s, floor, "New Construction");
    assert_eq!(read["id"], floor);
    assert_eq!(read["snapshot_phase"], "New Construction");
    assert_eq!(read["regions"].as_array().unwrap().len(), 2, "{read}");
    near(&region_of(&mut s, floor, "New Construction", living)["area_m2"], 22.33);
    near(&region_of(&mut s, floor, "New Construction", bath)["area_m2"], 22.33);
    assert!(regions(&mut s, floor, "Existing").is_empty(), "the wall does not bound Existing yet");
    assert!(regions(&mut s, floor, "Demolition").is_empty());

    // Ceramic in the bathroom only, over the one slab the wood runs through.
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "room": bath, "layers": ceramic()}));
    let bath_region = region_of(&mut s, floor, "New Construction", bath);
    assert_eq!(bath_region["layers"][0]["material"], "Ceramic tile");
    let living_region = region_of(&mut s, floor, "New Construction", living);
    assert_eq!(living_region["layers"], Value::Null, "the living room keeps the element's composition");
    assert_eq!(living_region["effective_layers"][0]["material"], "Wood");

    // The takeoff of the last phase sums the regions with their compositions, and what
    // no region covers (under the walls) with the element's: ceramic over the bathroom
    // alone, wood over the living room and under the walls.
    let out = run(&mut s, "takeoff", json!({"categories": ["floor"]}));
    let row = |material: &str| {
        out["rows"].as_array().unwrap().iter().find(|r| r["material"] == material).unwrap_or_else(|| panic!("no {material}: {out}")).clone()
    };
    near(&row("Ceramic tile")["area_m2"], 22.33);
    near(&row("Wood")["area_m2"], 48.0 - 22.33);
    near(&row("Concrete")["area_m2"], 48.0);
}

#[test]
fn demolishing_the_wall_unites_the_regions_and_the_finish_is_the_designers_to_redo() {
    let mut s = Session::new();
    let (floor, living, bath) = slab(&mut s);
    // The partition stands from Existing, so the division there is cut explicitly and
    // the bathroom given its ceramic.
    let wall = id(&run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "type": "Interior - 100mm"})));
    run(&mut s, "room_outline", json!({"id": floor, "phase": "Existing", "regions": true}));
    run(&mut s, "room_outline", json!({"id": floor, "phase": "Existing", "room": bath, "layers": ceramic()}));
    assert_eq!(regions(&mut s, floor, "Existing").len(), 2);
    // Demolished in Demolition, it still bounds that phase, drawn demolished; New
    // Construction is where the regions unite — one region again, with no composition
    // of its own: the system picks neither wood nor ceramic.
    run(&mut s, "renovation", json!({"status": "demolished", "ids": [wall]}));
    assert_eq!(regions(&mut s, floor, "Demolition").len(), 2);
    let regions = regions(&mut s, floor, "New Construction");
    assert_eq!(regions.len(), 1, "{regions:?}");
    assert_eq!(regions[0]["layers"], Value::Null);
    assert_eq!(regions[0]["effective_layers"][0]["material"], "Wood");
    let _ = living;
}

#[test]
fn deleting_the_wall_follows_the_frontier_back_to_one_region() {
    let mut s = Session::new();
    let (floor, _, bath) = slab(&mut s);
    let wall = partition(&mut s);
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "room": bath, "layers": ceramic()}));
    run(&mut s, "delete", json!({"ids": [wall]}));
    let regions = regions(&mut s, floor, "New Construction");
    assert_eq!(regions.len(), 1, "{regions:?}");
    assert_eq!(regions[0]["layers"], Value::Null, "united, the finish is redone by the designer");
}

#[test]
fn moving_the_wall_moves_the_frontier_and_each_room_keeps_its_composition() {
    let mut s = Session::new();
    let (floor, living, bath) = slab(&mut s);
    let wall = partition(&mut s);
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "room": bath, "layers": ceramic()}));
    run(&mut s, "move", json!({"ids": [wall], "by": [1000, 0]}));
    // The bathroom shrinks by a metre of width and keeps its ceramic; the living room
    // grows and keeps the element's wood.
    let bath_region = region_of(&mut s, floor, "New Construction", bath);
    near(&bath_region["area_m2"], 16.53);
    assert_eq!(bath_region["layers"][0]["material"], "Ceramic tile");
    let living_region = region_of(&mut s, floor, "New Construction", living);
    near(&living_region["area_m2"], 28.13);
    assert_eq!(living_region["layers"], Value::Null);
}

#[test]
fn the_rest_outside_every_room_is_a_region_to_design() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let floor = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [12000, 0], [12000, 6000], [0, 6000]]})));
    run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": wood()}));
    let room = id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"})));
    partition(&mut s);
    let cut = regions(&mut s, floor, "New Construction");
    assert!(cut.iter().any(|r| r["room"] == room), "{cut:?}");
    assert!(cut.iter().any(|r| r["room"].is_null()), "the terrace outside is the rest: {cut:?}");
    // The rest takes a composition of its own like any room.
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "room": null, "layers": ceramic()}));
    let rest: Vec<Value> = regions(&mut s, floor, "New Construction").into_iter().filter(|r| r["room"].is_null()).collect();
    assert!(rest.iter().all(|r| r["layers"][0]["material"] == "Ceramic tile"), "{rest:?}");
}

#[test]
fn a_basement_cut_into_four_rooms_is_four_regions_of_the_one_slab() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [10000, 0], [10000, 8000], [0, 8000]], "closed": true}));
    let floor = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [10000, 0], [10000, 8000], [0, 8000]]})));
    let mut rooms = Vec::new();
    for (point, name) in [([2500, 2000], "Office"), ([7500, 2000], "Studio"), ([2500, 6000], "Laundry"), ([7500, 6000], "Store")] {
        rooms.push(id(&run(&mut s, "room", json!({"point": point, "name": name}))));
    }
    run(&mut s, "phase", json!({"now": "New Construction"}));
    run(&mut s, "wall", json!({"points": [[5000, 0], [5000, 8000]], "type": "Interior - 100mm"}));
    run(&mut s, "wall", json!({"points": [[0, 4000], [10000, 4000]], "type": "Interior - 100mm"}));
    let regions = regions(&mut s, floor, "New Construction");
    assert_eq!(regions.len(), 4, "{regions:?}");
    for room in rooms {
        near(&region_of(&mut s, floor, "New Construction", room)["area_m2"], 18.67);
    }
}

#[test]
fn a_ceiling_is_divided_by_the_same_wall() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let ceiling = id(&run(&mut s, "ceiling", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "offset": 2600})));
    let living = id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"})));
    let bath = id(&run(&mut s, "room", json!({"point": [6000, 3000], "name": "Bath"})));
    partition(&mut s);
    assert_eq!(regions(&mut s, ceiling, "New Construction").len(), 2);
    run(
        &mut s,
        "room_outline",
        json!({"id": ceiling, "phase": "New Construction", "room": bath, "layers": [
            {"function": "structure", "material": "Concrete", "thickness": 100},
            {"function": "finish", "material": "Ceramic tile", "thickness": 10},
        ]}),
    );
    assert_eq!(region_of(&mut s, ceiling, "New Construction", bath)["layers"][1]["material"], "Ceramic tile");
    assert_eq!(region_of(&mut s, ceiling, "New Construction", living)["layers"], Value::Null);
}

#[test]
fn a_wall_is_cut_into_stretches_along_its_line() {
    let mut s = Session::new();
    // One long existing wall, rooms on its interior side placed before the partition.
    let walls = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let south = walls["ids"][0].as_u64().unwrap();
    let living = id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"})));
    let bath = id(&run(&mut s, "room", json!({"point": [6000, 3000], "name": "Bath"})));
    partition(&mut s);
    let regions = regions(&mut s, south, "New Construction");
    assert_eq!(regions.len(), 2, "{regions:?}");
    assert_eq!(region_of(&mut s, south, "New Construction", living)["span"], json!([0.0, 4000.0]));
    assert_eq!(region_of(&mut s, south, "New Construction", bath)["span"], json!([4000.0, 8000.0]));
    // A stretch's face takes its own finish, outside the structure on that side;
    // the other stretch's face and this stretch's other face are untouched.
    run(
        &mut s,
        "room_outline",
        json!({"id": south, "phase": "New Construction", "room": bath, "face": "interior",
               "layers": [{"function": "finish", "material": "Ceramic tile", "thickness": 10}]}),
    );
    let stretch = region_of(&mut s, south, "New Construction", bath);
    assert_eq!(stretch["interior_layers"][0]["material"], "Ceramic tile", "{stretch}");
    assert_eq!(stretch["exterior_layers"], Value::Null);
    assert_eq!(region_of(&mut s, south, "New Construction", living)["interior_layers"], Value::Null);
    // And the takeoff counts the stretches: the wall's net area between them, no more.
    let out = run(&mut s, "takeoff", json!({"categories": ["wall"]}));
    assert!(out["rows"].as_array().is_some_and(|rows| !rows.is_empty()), "{out}");
}

#[test]
fn configuring_before_or_after_the_wall_arrives_at_the_same_division() {
    // The explicit cut first, in the phase the wall will be drawn in: no wall yet, one
    // region; the wall then divides it and the composition set beforehand is kept.
    let mut s = Session::new();
    let (floor, _, bath) = slab(&mut s);
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "regions": true}));
    assert_eq!(regions(&mut s, floor, "New Construction").len(), 1);
    partition(&mut s);
    assert_eq!(regions(&mut s, floor, "New Construction").len(), 2);
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "room": bath, "layers": ceramic()}));
    let first = outline(&mut s, floor, "New Construction");

    // The wall first, the composition after: the same division.
    let mut t = Session::new();
    let (floor, _, bath) = slab(&mut t);
    partition(&mut t);
    run(&mut t, "room_outline", json!({"id": floor, "phase": "New Construction", "room": bath, "layers": ceramic()}));
    let second = outline(&mut t, floor, "New Construction");
    assert_eq!(first["regions"], second["regions"]);

    // A phase merely looked at writes nothing, in either order.
    let history = outline(&mut t, floor, "Existing")["history"].clone();
    outline(&mut t, floor, "Demolition");
    assert_eq!(outline(&mut t, floor, "Existing")["history"], history);
}

#[test]
fn a_snapshot_is_inherited_forward_and_follows_a_phase_renamed() {
    let mut s = Session::new();
    let (floor, _, bath) = slab(&mut s);
    partition(&mut s);
    run(&mut s, "phase", json!({"name": "Furniture"}));
    // Inherited into the phase after, with no snapshot written there.
    let read = outline(&mut s, floor, "Furniture");
    assert_eq!(read["snapshot_phase"], "New Construction");
    assert_eq!(read["regions"].as_array().unwrap().len(), 2);
    // Editing the region there writes that phase's snapshot, keeping the earlier one.
    run(&mut s, "room_outline", json!({"id": floor, "phase": "Furniture", "room": bath, "layers": ceramic()}));
    assert_eq!(outline(&mut s, floor, "Furniture")["snapshot_phase"], "Furniture");
    assert_eq!(outline(&mut s, floor, "New Construction")["snapshot_phase"], "New Construction");
    assert_eq!(region_of(&mut s, floor, "New Construction", bath)["layers"], Value::Null);
    // Renaming the phase renames the snapshot with it.
    run(&mut s, "phase", json!({"name": "Furniture", "rename": "Fit-out"}));
    assert_eq!(outline(&mut s, floor, "Fit-out")["snapshot_phase"], "Fit-out");
    // And the phase is held against deleting while a snapshot stands in it.
    let e = s.execute("phase", &json!({"name": "Fit-out", "delete": true})).unwrap_err();
    assert!(e.contains("in use"), "{e}");
}

#[test]
fn what_may_not_be_cut_is_refused_by_name_and_a_wall_across_it_simply_does_not_activate() {
    // A sloped floor.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let floor = id(&run(
        &mut s,
        "floor",
        json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 2, "arrow": [[0, 0], [8000, 0]]}),
    ));
    id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"})));
    id(&run(&mut s, "room", json!({"point": [6000, 3000], "name": "Bath"})));
    let e = s.execute("room_outline", &json!({"id": floor, "phase": "New Construction", "regions": true})).unwrap_err();
    assert!(e.contains("sloped floor"), "{e}");
    // Drawing the wall still works; it just does not activate the floor.
    partition(&mut s);
    assert!(regions(&mut s, floor, "New Construction").is_empty());

    // A sloped ceiling.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let ceiling =
        id(&run(&mut s, "ceiling", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "offset": 2600, "slopes": 30})));
    let e = s.execute("room_outline", &json!({"id": ceiling, "phase": "New Construction", "regions": true})).unwrap_err();
    assert!(e.contains("sloped ceiling"), "{e}");

    // An opening crossing the frontier.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let floor = id(&run(
        &mut s,
        "floor",
        json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]],
               "openings": [[[3500, 2500], [4500, 2500], [4500, 3500], [3500, 3500]]]}),
    ));
    id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"})));
    id(&run(&mut s, "room", json!({"point": [6000, 3000], "name": "Bath"})));
    partition(&mut s);
    assert!(regions(&mut s, floor, "New Construction").is_empty(), "the opening astride the frontier stops activation");
    let e = s.execute("room_outline", &json!({"id": floor, "phase": "New Construction", "regions": true})).unwrap_err();
    assert!(e.contains("opening") && e.contains("crosses a room boundary"), "{e}");
}

#[test]
fn without_a_snapshot_the_element_is_exactly_as_it_was() {
    let mut s = Session::new();
    let (floor, _, _) = slab(&mut s);
    // A wall of the same phase as the floor divides the rooms but writes no snapshot:
    // the division was always there.
    run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "type": "Interior - 100mm"}));
    assert!(regions(&mut s, floor, "Existing").is_empty());
    assert!(regions(&mut s, floor, "New Construction").is_empty());
    let Some(Element::Floor(f)) = s.model.elements.get(floor) else { panic!("the floor") };
    assert!(f.outlines.is_empty());
    // The takeoff counts the whole slab in wood, as it always did.
    let out = run(&mut s, "takeoff", json!({"categories": ["floor"]}));
    let wood = out["rows"].as_array().unwrap().iter().find(|r| r["material"] == "Wood").unwrap();
    near(&wood["area_m2"], 48.0);
}

#[test]
fn clearing_removes_that_phases_snapshot_and_no_other() {
    let mut s = Session::new();
    let (floor, _, _) = slab(&mut s);
    partition(&mut s);
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "clear": true}));
    assert!(regions(&mut s, floor, "New Construction").is_empty());
    let e = s.execute("room_outline", &json!({"id": floor, "phase": "New Construction", "clear": true})).unwrap_err();
    assert!(e.contains("no outline snapshot"), "{e}");
}

fn grass() -> Value {
    json!([
        {"function": "finish", "material": "Grass", "thickness": 100},
        {"function": "structure", "material": "Concrete", "thickness": 100},
    ])
}

/// One yard slab, grass in Existing, no wall and no room anywhere near it.
fn yard(s: &mut Session) -> u64 {
    run(s, "material", json!({"name": "Grass"}));
    let floor = id(&run(s, "floor", json!({"boundary": [[0, 0], [12000, 0], [12000, 8000], [0, 8000]]})));
    run(s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": grass()}));
    floor
}

#[test]
fn a_region_drawn_inside_the_slab_is_no_longer_made_and_the_separator_is_named() {
    let mut s = Session::new();
    let floor = yard(&mut s);
    run(&mut s, "phase", json!({"now": "New Construction"}));
    let e = s
        .execute(
            "room_outline",
            &json!({"id": floor, "phase": "New Construction",
                    "drawn": {"name": "Barbecue", "boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]]},
                    "layers": ceramic()}),
        )
        .unwrap_err();
    assert!(e.contains("room separator") && e.contains("room_finishes"), "{e}");
    assert!(regions(&mut s, floor, "New Construction").is_empty(), "nothing was written");
}

/// The yard delimited as Fabio's is: separators and a room in each open area — the
/// barbecue and two grassed areas on the one slab, no wall separating any of them.
/// Returns the floor and the three rooms.
fn yard_rooms(s: &mut Session) -> (u64, u64, u64, u64) {
    let floor = yard(s);
    // The yard as Fabio's: walls round it, separators inside. The separators are
    // drawn to the finished faces and a little short of them, as the snap leaves
    // them — the limit the Room tool shows is the limit that cuts.
    run(s, "wall", json!({"points": [[0, 0], [12000, 0], [12000, 8000], [0, 8000]], "closed": true}));
    run(s, "phase", json!({"now": "New Construction"}));
    // Barbecue 4 x 8 m at the west, grass north-east and grass south-east.
    run(s, "room_separator", json!({"points": [[4000, 150], [4000, 7850]]}));
    run(s, "room_separator", json!({"points": [[4050, 4000], [11850, 4000]]}));
    let barbecue = id(&run(s, "room", json!({"point": [2000, 4000], "name": "Barbecue"})));
    let north = id(&run(s, "room", json!({"point": [8000, 6000], "name": "Grass north"})));
    let east = id(&run(s, "room", json!({"point": [8000, 2000], "name": "Grass east"})));
    (floor, barbecue, north, east)
}

fn finishes(s: &mut Session, room: u64, phase: &str) -> Vec<Value> {
    run(s, "room_finishes", json!({"id": room, "phase": phase}))["surfaces"].as_array().cloned().unwrap_or_default()
}

fn surface(s: &mut Session, room: u64, phase: &str, kind: &str) -> Value {
    finishes(s, room, phase)
        .into_iter()
        .find(|x| x["surface"] == kind)
        .unwrap_or_else(|| panic!("no {kind} surface of room {room} in {phase}"))
}

#[test]
fn separators_and_rooms_give_the_barbecue_ceramic_and_the_grassed_areas_grass() {
    let mut s = Session::new();
    let (floor, barbecue, north, east) = yard_rooms(&mut s);
    // Drawing the separators and placing the rooms divided the one slab there.
    assert_eq!(regions(&mut s, floor, "New Construction").len(), 3);
    near(&region_of(&mut s, floor, "New Construction", barbecue)["area_m2"], 30.42);
    near(&region_of(&mut s, floor, "New Construction", north)["area_m2"], 30.81);
    near(&region_of(&mut s, floor, "New Construction", east)["area_m2"], 30.81);
    assert!(regions(&mut s, floor, "Existing").is_empty(), "Existing is still the one grass finish");
    // Configured at each room, once, without entering the floor.
    run(
        &mut s,
        "room_finishes",
        json!({"id": barbecue, "phase": "New Construction",
               "edits": [{"element": floor, "surface": "floor", "layers": ceramic()}]}),
    );
    assert_eq!(surface(&mut s, barbecue, "New Construction", "floor")["layers"][0]["material"], "Ceramic tile");
    assert_eq!(surface(&mut s, barbecue, "New Construction", "floor")["own"], true);
    // The grassed areas stand with the element's grass until given their own; the
    // same composition on both does not make them one region.
    for room in [north, east] {
        let floor_surface = surface(&mut s, room, "New Construction", "floor");
        assert_eq!(floor_surface["layers"][0]["material"], "Grass");
        assert_eq!(floor_surface["own"], false);
    }
    run(
        &mut s,
        "room_finishes",
        json!({"id": east, "phase": "New Construction",
               "edits": [{"element": floor, "surface": "floor", "layers": wood()}]}),
    );
    assert_eq!(surface(&mut s, east, "New Construction", "floor")["layers"][0]["material"], "Wood");
    assert_eq!(surface(&mut s, north, "New Construction", "floor")["layers"][0]["material"], "Grass", "the other grass is intact");
    // The takeoff of the last phase counts each finish over its own area.
    let out = run(&mut s, "takeoff", json!({"categories": ["floor"]}));
    let row = |material: &str| {
        out["rows"].as_array().unwrap().iter().find(|r| r["material"] == material).unwrap_or_else(|| panic!("no {material}: {out}")).clone()
    };
    near(&row("Ceramic tile")["area_m2"], 30.42);
    near(&row("Wood")["area_m2"], 30.81);
    near(&row("Grass")["area_m2"], 96.0 - 30.42 - 30.81);
    // A wall drawn across the yard afterwards recuts around the rooms, finishes kept.
    let wall = id(&run(&mut s, "wall", json!({"points": [[6000, 0], [6000, 8000]], "type": "Interior - 100mm"})));
    assert_eq!(surface(&mut s, barbecue, "New Construction", "floor")["layers"][0]["material"], "Ceramic tile");
    run(&mut s, "delete", json!({"ids": [wall]}));
    assert_eq!(surface(&mut s, barbecue, "New Construction", "floor")["layers"][0]["material"], "Ceramic tile");
    near(&region_of(&mut s, floor, "New Construction", barbecue)["area_m2"], 30.42);
}

#[test]
fn configuring_the_yard_before_or_after_the_phase_arrives_at_the_same_division() {
    // Configured for New Construction while still standing in Existing: the
    // separators and rooms are made there, the finish written for the later phase.
    let build = |move_first: bool| {
        let mut s = Session::new();
        let floor = yard(&mut s);
        run(&mut s, "wall", json!({"points": [[0, 0], [12000, 0], [12000, 8000], [0, 8000]], "closed": true}));
        if move_first {
            run(&mut s, "phase", json!({"now": "New Construction"}));
        }
        run(&mut s, "room_separator", json!({"points": [[4000, 0], [4000, 8000]]}));
        let barbecue = id(&run(&mut s, "room", json!({"point": [2000, 4000], "name": "Barbecue"})));
        let _grass = id(&run(&mut s, "room", json!({"point": [8000, 4000], "name": "Grass"})));
        run(
            &mut s,
            "room_finishes",
            json!({"id": barbecue, "phase": "New Construction",
                   "edits": [{"element": floor, "surface": "floor", "layers": ceramic()}]}),
        );
        outline(&mut s, floor, "New Construction")["regions"].clone()
    };
    assert_eq!(build(false), build(true), "no order of configuration is the right one");
}

/// The layers a dialog seeds a region with, from the JSON a command takes.
fn layers_of(value: Value) -> Vec<crate::model::Layer> {
    serde_json::from_value(value).unwrap()
}

/// A room region's key, as the selector holds it.
fn key_of(s: &Session, room: u64) -> crate::room_outline::RegionKey {
    crate::room_outline::RegionKey { room: s.model.elements.guid(room), name: None, face: None }
}

/// Apply a sitting's region edits as the dialog does: in phase order, through
/// `room_outline`, a room's region by its room, the rest as the rest, a drawn
/// region by its name.
fn apply_region_draft(s: &mut Session, element: u64, draft: &crate::room_outline::RegionCompositionDraft) {
    for edit in draft.edited_in_phase_order(&s.model.phases.clone()) {
        let layers = edit.layers.as_ref().map_or(Value::Null, |layers| serde_json::to_value(layers).unwrap());
        let params = if let Some(face) = edit.key.face {
            let room = edit.key.room.and_then(|guid| s.model.elements.id(guid)).map_or(Value::Null, |room| json!(room));
            json!({"id": element, "phase": edit.phase, "room": room, "face": face.word(), "layers": layers})
        } else if let Some(name) = &edit.key.name {
            json!({"id": element, "phase": edit.phase, "region": name, "layers": layers})
        } else if let Some(room) = edit.key.room.and_then(|guid| s.model.elements.id(guid)) {
            json!({"id": element, "phase": edit.phase, "room": room, "layers": layers})
        } else {
            json!({"id": element, "phase": edit.phase, "room": null, "layers": layers})
        };
        run(s, "room_outline", params);
    }
}

/// The slab divided from Existing, the bathroom in ceramic of its own there.
fn divided_from_existing(s: &mut Session) -> (u64, u64, u64) {
    let (floor, living, bath) = slab(s);
    run(s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "type": "Interior - 100mm"}));
    run(s, "room_outline", json!({"id": floor, "phase": "Existing", "regions": true}));
    run(s, "room_outline", json!({"id": floor, "phase": "Existing", "room": bath, "layers": ceramic()}));
    (floor, living, bath)
}

#[test]
fn a_region_draft_writes_only_the_regions_edited_in_whatever_order() {
    // One sitting, configured backwards: the living room given stone in New
    // Construction first, the bathroom's ceramic marked demolished in Demolition
    // after it, the living room in Demolition merely looked at.
    let sitting = |backwards: bool| {
        let mut s = Session::new();
        let (floor, living, bath) = divided_from_existing(&mut s);
        let element = s.model.elements.get(floor).unwrap().clone();
        let seed = layers_of(wood());
        let mut draft = crate::room_outline::RegionCompositionDraft::default();
        let living_new = |draft: &mut crate::room_outline::RegionCompositionDraft, s: &Session| {
            let (own, layers) = draft.enter(&s.model, &element, "New Construction", &key_of(s, living), &seed);
            assert!(!own, "the living room uses the element's composition until given its own");
            assert_eq!(layers[0].material, "Wood", "seeded with the element's build-up");
            let mut stone = layers_of(ceramic());
            stone[0].material = "Stone".into();
            draft.leave("New Construction", &key_of(s, living), true, stone);
        };
        let bath_demolition = |draft: &mut crate::room_outline::RegionCompositionDraft, s: &Session| {
            let (own, mut layers) = draft.enter(&s.model, &element, "Demolition", &key_of(s, bath), &seed);
            assert!(own, "the bathroom's ceramic is its own, inherited from Existing");
            assert_eq!(layers[0].material, "Ceramic tile");
            layers[0].demolished = true;
            draft.leave("Demolition", &key_of(s, bath), true, layers);
        };
        if backwards {
            living_new(&mut draft, &s);
            bath_demolition(&mut draft, &s);
        } else {
            bath_demolition(&mut draft, &s);
            living_new(&mut draft, &s);
        }
        // Merely looked at: entered and left unchanged, in both orders.
        let (own, layers) = draft.enter(&s.model, &element, "Demolition", &key_of(&s, living), &seed);
        draft.leave("Demolition", &key_of(&s, living), own, layers);
        assert_eq!(draft.edited_in_phase_order(&s.model.phases).len(), 2, "only the two regions edited are held");
        apply_region_draft(&mut s, floor, &draft);
        (s, floor, living, bath)
    };
    let (mut backwards, floor, living, bath) = sitting(true);
    let (mut forwards, floor_f, living_f, bath_f) = sitting(false);
    // The same snapshots either way round, and no snapshot for the phase only
    // looked at beyond the ones the edits wrote.
    assert_eq!(
        outline(&mut backwards, floor, "New Construction")["history"],
        outline(&mut forwards, floor_f, "New Construction")["history"],
        "any order of configuration reaches the same result"
    );
    let history = outline(&mut backwards, floor, "New Construction")["history"].as_array().unwrap().clone();
    let phases: Vec<&str> = history.iter().map(|snapshot| snapshot["phase"].as_str().unwrap()).collect();
    assert_eq!(phases, ["Existing", "Demolition", "New Construction"]);
    // The bathroom's ceramic, demolished in Demolition, does not stand in New
    // Construction; the living room's stone does, and the other region is intact.
    let bath_new = region_of(&mut backwards, floor, "New Construction", bath);
    assert_eq!(bath_new["effective_layers"].as_array().unwrap().len(), 1, "{bath_new}");
    assert_eq!(bath_new["effective_layers"][0]["material"], "Concrete");
    assert_eq!(region_of(&mut backwards, floor, "New Construction", living)["layers"][0]["material"], "Stone");
    assert_eq!(region_of(&mut backwards, floor, "Demolition", living)["layers"], Value::Null, "looked at, never written");
    // The cut is at the finished faces in the phase, as this project measures
    // room areas: 3850 x 5800, not the 4000 x 6000 the centre lines give.
    near(&region_of(&mut backwards, floor, "Demolition", bath)["area_m2"], 22.33);
    let _ = (living_f, bath_f);

    // Reopening shows what was written, and taking the living room's own
    // composition away returns it to the element's, the bathroom untouched.
    let element = backwards.model.elements.get(floor).unwrap().clone();
    let seed = layers_of(wood());
    let mut draft = crate::room_outline::RegionCompositionDraft::default();
    let (own, layers) = draft.enter(&backwards.model, &element, "New Construction", &key_of(&backwards, living), &seed);
    assert!(own && layers[0].material == "Stone", "reopening shows the region's own composition");
    draft.leave("New Construction", &key_of(&backwards, living), false, seed.clone());
    apply_region_draft(&mut backwards, floor, &draft);
    let living_new = region_of(&mut backwards, floor, "New Construction", living);
    assert_eq!(living_new["layers"], Value::Null);
    assert_eq!(living_new["effective_layers"][0]["material"], "Wood");
    assert_eq!(region_of(&mut backwards, floor, "New Construction", bath)["effective_layers"][0]["material"], "Concrete");
}

#[test]
fn the_rest_and_a_separator_area_are_edited_through_the_draft_like_a_room() {
    // The terrace outside the one room: the rest, given ceramic of its own.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let floor = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [12000, 0], [12000, 6000], [0, 6000]]})));
    run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": wood()}));
    let living = id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"})));
    partition(&mut s);
    let element = s.model.elements.get(floor).unwrap().clone();
    let mut draft = crate::room_outline::RegionCompositionDraft::default();
    let rest = crate::room_outline::RegionKey::default();
    assert!(rest.is_rest());
    let (own, layers) = draft.enter(&s.model, &element, "New Construction", &rest, &layers_of(wood()));
    assert!(!own && layers[0].material == "Wood");
    draft.leave("New Construction", &rest, true, layers_of(ceramic()));
    apply_region_draft(&mut s, floor, &draft);
    let rest_regions: Vec<Value> =
        regions(&mut s, floor, "New Construction").into_iter().filter(|r| r["room"].is_null() && r["name"].is_null()).collect();
    assert!(!rest_regions.is_empty() && rest_regions.iter().all(|r| r["layers"][0]["material"] == "Ceramic tile"), "{rest_regions:?}");
    assert_eq!(region_of(&mut s, floor, "New Construction", living)["layers"], Value::Null, "the room is intact");

    // A separator-delimited area by its room, the rest of the yard intact.
    let mut s = Session::new();
    let (floor, barbecue, _north, _east) = yard_rooms(&mut s);
    run(
        &mut s,
        "room_finishes",
        json!({"id": barbecue, "phase": "New Construction",
               "edits": [{"element": floor, "surface": "floor", "layers": ceramic()}]}),
    );
    let element = s.model.elements.get(floor).unwrap().clone();
    let mut draft = crate::room_outline::RegionCompositionDraft::default();
    let (own, mut layers) = draft.enter(&s.model, &element, "New Construction", &key_of(&s, barbecue), &layers_of(grass()));
    assert!(own && layers[0].material == "Ceramic tile");
    layers[0].thickness = 20.0;
    layers[0].new = true;
    draft.leave("New Construction", &key_of(&s, barbecue), true, layers);
    apply_region_draft(&mut s, floor, &draft);
    let barbecue_region = region_of(&mut s, floor, "New Construction", barbecue);
    assert_eq!(barbecue_region["layers"][0]["thickness"], 20.0);
    assert_eq!(barbecue_region["layers"][0]["new"], true);
    assert_eq!(surface(&mut s, _north, "New Construction", "floor")["layers"][0]["material"], "Grass", "the grass is intact");
}

#[test]
fn a_regions_demolished_and_new_layers_do_not_stand_on_into_the_next_phase() {
    let mut s = Session::new();
    let (floor, living, bath) = slab(&mut s);
    run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "type": "Interior - 100mm"}));
    run(&mut s, "room_outline", json!({"id": floor, "phase": "Existing", "regions": true}));
    // The bathroom's ceramic marked demolished in Existing, the living room's wood
    // marked new there.
    let mut ceramic = ceramic();
    ceramic[0]["demolished"] = json!(true);
    run(&mut s, "room_outline", json!({"id": floor, "phase": "Existing", "room": bath, "layers": ceramic}));
    let mut wood = wood();
    wood[0]["new"] = json!(true);
    run(&mut s, "room_outline", json!({"id": floor, "phase": "Existing", "room": living, "layers": wood}));
    // In Existing both stand as written; inherited into Demolition the demolished
    // ceramic is gone and the new wood is existing work, in what the dialog seeds
    // and in what stands there.
    let bath_existing = region_of(&mut s, floor, "Existing", bath);
    assert_eq!(bath_existing["effective_layers"].as_array().unwrap().len(), 2);
    let bath_next = region_of(&mut s, floor, "Demolition", bath);
    assert_eq!(bath_next["effective_layers"].as_array().unwrap().len(), 1, "{bath_next}");
    assert_eq!(bath_next["effective_layers"][0]["material"], "Concrete");
    let living_next = region_of(&mut s, floor, "Demolition", living);
    assert_eq!(living_next["effective_layers"][0]["material"], "Wood");
    assert_eq!(living_next["effective_layers"][0]["new"], false, "a new mark belongs to its own phase");
    let element = s.model.elements.get(floor).unwrap().clone();
    let mut draft = crate::room_outline::RegionCompositionDraft::default();
    let (own, layers) = draft.enter(&s.model, &element, "Demolition", &key_of(&s, bath), &layers_of(wood.clone()));
    assert!(own && layers.len() == 1 && layers[0].material == "Concrete", "the dialog seeds what stands: {layers:?}");
}

#[test]
fn a_wall_creating_one_room_and_facing_two_takes_a_finish_per_stretch_per_face() {
    // Fabio's case: a new wall creates a room on one side and faces two rooms on the
    // other; each stretch of that face takes its own finish — tile against one room,
    // paint against the other — and the created room's face is untouched by either.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [12000, 0], [12000, 6000], [0, 6000]], "closed": true}));
    let floor = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [12000, 0], [12000, 6000], [0, 6000]]})));
    run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": wood()}));
    let created = id(&run(&mut s, "room", json!({"point": [3000, 3000], "name": "Created"})));
    let west = id(&run(&mut s, "room", json!({"point": [9000, 1500], "name": "West"})));
    let east = id(&run(&mut s, "room", json!({"point": [9000, 4500], "name": "East"})));
    run(&mut s, "phase", json!({"now": "New Construction"}));
    // The wall creating the room, then the wall dividing the other side in two.
    let wall = id(&run(&mut s, "wall", json!({"points": [[6000, 0], [6000, 6000]], "type": "Interior - 100mm"})));
    run(&mut s, "wall", json!({"points": [[6000, 3000], [12000, 3000]], "type": "Interior - 100mm"}));
    // From the created room the wall is one stretch; from each room opposite, its
    // own stretch of the other face.
    let created_walls: Vec<Value> = finishes(&mut s, created, "New Construction").into_iter().filter(|x| x["element"] == wall).collect();
    assert_eq!(created_walls.len(), 1, "{created_walls:?}");
    let west_wall = finishes(&mut s, west, "New Construction").into_iter().find(|x| x["element"] == wall).unwrap();
    let east_wall = finishes(&mut s, east, "New Construction").into_iter().find(|x| x["element"] == wall).unwrap();
    assert_ne!(west_wall["span"], east_wall["span"], "two stretches opposite: {west_wall} {east_wall}");
    assert_ne!(created_walls[0]["surface"], west_wall["surface"], "opposite faces");
    // Tile against West, paint against East, configured at each room.
    run(
        &mut s,
        "room_finishes",
        json!({"id": west, "phase": "New Construction", "edits": [{
            "element": wall, "surface": west_wall["surface"], "span": west_wall["span"],
            "layers": [{"function": "finish", "material": "Ceramic tile", "thickness": 10}],
        }]}),
    );
    run(
        &mut s,
        "room_finishes",
        json!({"id": east, "phase": "New Construction", "edits": [{
            "element": wall, "surface": east_wall["surface"], "span": east_wall["span"],
            "layers": [{"function": "finish", "material": "Paint", "thickness": 2}],
        }]}),
    );
    let west_after = finishes(&mut s, west, "New Construction").into_iter().find(|x| x["element"] == wall).unwrap();
    let east_after = finishes(&mut s, east, "New Construction").into_iter().find(|x| x["element"] == wall).unwrap();
    assert_eq!(west_after["layers"][0]["material"], "Ceramic tile");
    assert_eq!(east_after["layers"][0]["material"], "Paint");
    // The created room's face still stands with the element's finish, unedited.
    let created_after = finishes(&mut s, created, "New Construction").into_iter().find(|x| x["element"] == wall).unwrap();
    assert_eq!(created_after["own"], false, "{created_after}");
    assert!(created_after["layers"].as_array().unwrap().iter().all(|l| l["material"] != "Ceramic tile" && l["material"] != "Paint"));
    // And the wall's stretches carry both faces apart in the outline itself.
    let stretches = regions(&mut s, wall, "New Construction");
    assert_eq!(stretches.len(), 2, "{stretches:?}");
    assert!(stretches.iter().all(|r| r["exterior_room"] == created || r["interior_room"] == created), "{stretches:?}");
}

#[test]
fn a_rooms_surfaces_are_its_floor_ceiling_walls_and_members_and_looking_writes_nothing() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let floor = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]})));
    run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": wood()}));
    let ceiling = id(&run(&mut s, "ceiling", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "offset": 2600})));
    let room = id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"})));
    let _bath = id(&run(&mut s, "room", json!({"point": [6000, 3000], "name": "Bath"})));
    partition(&mut s);
    let column = id(&run(&mut s, "structural_column", json!({"at": [2000, 1500]})));
    let surfaces = finishes(&mut s, room, "New Construction");
    let kinds: Vec<&str> = surfaces.iter().map(|x| x["surface"].as_str().unwrap()).collect();
    assert!(kinds.contains(&"floor"), "{kinds:?}");
    assert!(kinds.contains(&"ceiling"), "{kinds:?}");
    assert!(kinds.iter().any(|k| k.starts_with("wall-")), "{kinds:?}");
    assert!(surfaces.iter().any(|x| x["element"] == column), "the column in the room: {surfaces:?}");
    assert!(surfaces.iter().any(|x| x["element"] == floor) && surfaces.iter().any(|x| x["element"] == ceiling));
    // Looking at every phase writes no snapshot anywhere.
    for phase in ["Existing", "Demolition", "New Construction"] {
        finishes(&mut s, room, phase);
    }
    let Some(Element::Floor(f)) = s.model.elements.get(floor) else { panic!("the floor") };
    assert!(f.outlines.iter().all(|o| o.phase == "New Construction"), "only the wall's cut stands: {:?}", f.outlines.len());
    // A surface that is not this room's is refused by name, nothing written.
    let e = s
        .execute(
            "room_finishes",
            &json!({"id": room, "phase": "New Construction",
                    "edits": [{"element": ceiling, "surface": "floor", "layers": ceramic()}]}),
        )
        .unwrap_err();
    assert!(e.contains("no floor surface of this room"), "{e}");
}

#[test]
fn only_the_slab_at_the_rooms_own_limit_is_its_floor_or_ceiling() {
    // The bathroom as tested: slabs of the storeys below and above overlap it in
    // plan, and every one of them was listed as its floor — three floors for a
    // 2.76 m² bathroom, with nothing to say which one to remodel. Only the floor
    // whose top is at the room's base, and the ceiling whose underside is at its
    // top, face the room.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true}));
    let boundary = json!([[0, 0], [4000, 0], [4000, 3000], [0, 3000]]);
    // The basement slab under the room and the next storey's over it, drawn on the
    // room's level at their own heights as a project that puts every slab on one
    // level holds them, beside the room's own floor at its base.
    let below = id(&run(&mut s, "floor", json!({"boundary": boundary, "offset": -2600})));
    let own_floor = id(&run(&mut s, "floor", json!({"boundary": boundary})));
    let above = id(&run(&mut s, "floor", json!({"boundary": boundary, "offset": 3000})));
    // Likewise the ceilings: the basement's underside under the room, its own at
    // its top (2600, under the room's limit below the level above), and the next
    // storey's over it.
    let low_ceiling = id(&run(&mut s, "ceiling", json!({"boundary": boundary, "offset": -400})));
    let own_ceiling = id(&run(&mut s, "ceiling", json!({"boundary": boundary, "offset": 2600})));
    let high_ceiling = id(&run(&mut s, "ceiling", json!({"boundary": boundary, "offset": 5600})));
    let bath = id(&run(&mut s, "room", json!({"point": [2000, 1500], "name": "Bath"})));

    let surfaces = finishes(&mut s, bath, "Existing");
    let floors: Vec<&Value> = surfaces.iter().filter(|x| x["surface"] == "floor").collect();
    assert_eq!(floors.len(), 1, "one floor faces the bathroom, not three: {surfaces:?}");
    assert_eq!(floors[0]["element"], own_floor);
    assert!(floors.iter().all(|x| x["element"] != below && x["element"] != above), "{floors:?}");
    // And it says what it covers in the room, so it is told from another slab by
    // more than its id: the room at the finished faces, about 3.8 x 2.8 m.
    near(&floors[0]["area_m2"], 10.64);
    let ceilings: Vec<&Value> = surfaces.iter().filter(|x| x["surface"] == "ceiling").collect();
    assert_eq!(ceilings.len(), 1, "one ceiling faces the bathroom: {surfaces:?}");
    assert_eq!(ceilings[0]["element"], own_ceiling);
    assert!(ceilings.iter().all(|x| x["element"] != low_ceiling && x["element"] != high_ceiling), "{ceilings:?}");
    near(&ceilings[0]["area_m2"], 10.64);

    // A finish laid over the floor raises its top by its thickness and it is
    // still the room's floor: the tolerance is for the build-up, not for a storey.
    run(
        &mut s,
        "room_finishes",
        json!({"id": bath, "phase": "Existing",
               "edits": [{"element": own_floor, "surface": "floor", "layers": ceramic()}]}),
    );
    let floors: Vec<Value> = finishes(&mut s, bath, "Existing").into_iter().filter(|x| x["surface"] == "floor").collect();
    assert_eq!(floors.len(), 1, "{floors:?}");
    assert_eq!(floors[0]["element"], own_floor);
}

#[test]
fn a_floor_surface_lights_from_the_calculated_division_before_any_snapshot_is_written() {
    // The surface picked in Room Merge & Cut is lit in the view before it is
    // edited, as a beam or column side is. Lighting only the regions of a
    // snapshot already written left a floor dark until Apply — the designer
    // chose between slabs by eye, and only the strip he had just written lit
    // afterwards. The calculated division names the room before anything is
    // written, and that is what lights.
    let mut s = Session::new();
    let (floor, _living, bath) = slab(&mut s);
    let element = s.model.elements.get(floor).unwrap().clone();
    assert!(
        crate::room_outline::regions_at(&s.model, &element, Some("Existing")).is_none(),
        "nothing written yet: no snapshot names the room"
    );
    let preview = crate::room_outline::surface_regions(&s.model, floor, bath, "Existing");
    assert_eq!(preview.len(), 1, "{preview:?}");
    assert!((preview[0].area() / 1e6 - 45.24).abs() < 0.011, "the room at the finished faces: {}", preview[0].area() / 1e6);
    // Looking wrote nothing.
    let element = s.model.elements.get(floor).unwrap().clone();
    assert!(crate::room_outline::regions_at(&s.model, &element, Some("Existing")).is_none());

    // And what no region covers — the strip under the partition wall, between
    // the two rooms' finished faces — is no hole in the floor: it stands with
    // the element's composition, in the pieces the 3D solid is built from and
    // in the takeoff, as the plan already paints the whole floor first.
    partition(&mut s);
    let element = s.model.elements.get(floor).unwrap().clone();
    let regions = crate::room_outline::regions_at(&s.model, &element, Some("New Construction")).unwrap();
    let covered: f64 = regions.iter().map(|r| r.area()).sum::<f64>() / 1e6;
    assert!((covered - 44.66).abs() < 0.011, "two rooms of 22.33: {covered}");
    let Some(Element::Floor(f)) = s.model.elements.get(floor) else { panic!("the floor") };
    let rest: f64 = crate::room_outline::remainder_pieces(&f.boundary, &f.openings, regions)
        .iter()
        .map(|piece| crate::geom::area(piece).abs())
        .sum::<f64>()
        / 1e6;
    assert!((rest - (48.0 - covered)).abs() < 0.011, "under the walls, with the element's composition: {rest}");
}

#[test]
fn separators_stopping_short_of_each_other_still_divide_the_old_total_region() {
    // The yard as tested: an old snapshot holds the whole floor as one room's
    // region, then a separator divides it — its north end stopping short of
    // the horizontal separator, whose own end stops short of it, each drawn
    // to the other and neither crossing it. The plan closed that corner and
    // showed two rooms; the division here stayed one face, the east room
    // redundant, and the west room's floor surface was the whole floor.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [12000, 0], [12000, 8000], [0, 8000]], "closed": true}));
    let floor = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [12000, 0], [12000, 8000], [0, 8000]]})));
    run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": grass()}));
    let west = id(&run(&mut s, "room", json!({"point": [3000, 4000], "name": "Yard west"})));
    // The old total division, written before any separator.
    run(&mut s, "room_outline", json!({"id": floor, "phase": "Existing", "regions": true}));
    assert_eq!(regions(&mut s, floor, "Existing").len(), 1);
    near(&region_of(&mut s, floor, "Existing", west)["area_m2"], 90.09);

    // The renovation: the two separators stopping short of each other at the
    // north-west corner of the east area, and a room in the east.
    run(&mut s, "phase", json!({"now": "New Construction"}));
    run(&mut s, "room_separator", json!({"points": [[150, 7850], [5850, 7850]]}));
    run(&mut s, "room_separator", json!({"points": [[6000, 7700], [6000, 150]]}));
    let east = id(&run(&mut s, "room", json!({"point": [9000, 4000], "name": "Yard east"})));

    // Each room's floor surface is its own side, not the old total.
    let west_floor = surface(&mut s, west, "New Construction", "floor");
    assert_eq!(west_floor["element"], floor);
    near(&west_floor["area_m2"], 45.05);
    let east_floor = surface(&mut s, east, "New Construction", "floor");
    assert_eq!(east_floor["element"], floor);
    near(&east_floor["area_m2"], 45.05);
    // Existing still stands whole: the separators are not there yet.
    assert_eq!(regions(&mut s, floor, "Existing").len(), 1);

    // Apply at the west room writes the new division: two regions, the west
    // in ceramic of its own, the east standing with the element's grass.
    run(
        &mut s,
        "room_finishes",
        json!({"id": west, "phase": "New Construction",
               "edits": [{"element": floor, "surface": "floor", "layers": ceramic()}]}),
    );
    let written = regions(&mut s, floor, "New Construction");
    assert_eq!(written.len(), 2, "{written:?}");
    near(&region_of(&mut s, floor, "New Construction", west)["area_m2"], 45.05);
    assert_eq!(region_of(&mut s, floor, "New Construction", west)["layers"][0]["material"], "Ceramic tile");
    near(&region_of(&mut s, floor, "New Construction", east)["area_m2"], 45.05);
    assert_eq!(region_of(&mut s, floor, "New Construction", east)["layers"], Value::Null);
}

#[test]
fn a_room_demolished_with_its_walls_has_no_surfaces_and_the_new_room_has_its_own() {
    let mut s = Session::new();
    let (floor, living, bath) = slab(&mut s);
    let wall = id(&run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "type": "Interior - 100mm"})));
    run(&mut s, "room_outline", json!({"id": floor, "phase": "Existing", "regions": true}));
    // The partition and the bathroom demolished in Demolition; a new room placed for
    // the renovation over the whole space.
    run(&mut s, "renovation", json!({"status": "demolished", "ids": [wall, bath]}));
    run(&mut s, "phase", json!({"now": "New Construction"}));
    let new_room = id(&run(&mut s, "room", json!({"point": [6000, 3000], "name": "Suite"})));
    assert!(finishes(&mut s, bath, "New Construction").is_empty(), "demolished with its walls");
    assert!(!finishes(&mut s, living, "New Construction").is_empty());
    let suite_floor = surface(&mut s, new_room, "New Construction", "floor");
    assert_eq!(suite_floor["element"], floor);
    // Configured at the new room, in any order with another phase's edit in the
    // same sitting: New Construction first, Existing after.
    run(
        &mut s,
        "room_finishes",
        json!({"id": new_room, "phase": "New Construction", "edits": [
            {"element": floor, "surface": "floor", "layers": ceramic()},
            {"element": floor, "surface": "floor", "phase": "Existing", "layers": wood()},
        ]}),
    );
    assert_eq!(surface(&mut s, new_room, "New Construction", "floor")["layers"][0]["material"], "Ceramic tile");
}

#[test]
fn a_selected_rooms_boundary_is_at_the_finished_faces_and_rest_slivers_are_no_region() {
    // The basement as tested: rooms cut in New Construction, and the boundary a
    // selected room is demarcated by is the finished-face boundary of that phase.
    let mut s = Session::new();
    let (floor, living, _bath) = slab(&mut s);
    partition(&mut s);
    let boundary = crate::room_outline::room_boundary(&s.model, living, "New Construction").unwrap();
    let area = crate::geom::area(&boundary.outer).abs() / 1e6;
    assert!((area - 22.33).abs() < 0.011, "finished faces, not centre lines: {area}");
    assert!(crate::room_outline::room_boundary(&s.model, living, "Existing").is_some());
    // No rest sliver of a hairline stands in the division as a region of its own.
    for region in regions(&mut s, floor, "New Construction") {
        if region["room"].is_null() && region["name"].is_null() {
            assert!(region["area_m2"].as_f64().unwrap() >= 0.01, "a Rest of nothing: {region}");
        }
    }
}

#[test]
fn a_small_bathroom_beside_the_bedroom_takes_its_floor_from_its_own_room() {
    // Fabio's case, Casa - Reforma: Room 6 the bedroom, 11.77 m², Room 7 the
    // bathroom, 2.76 m², one floor under both. Applying the bathroom's floor
    // from the bathroom room must land there and only there.
    let mut s = Session::new();
    // Bedroom 4.4 x 2.9 m with a 1.6 x 1.9 m bathroom in its corner, walls
    // bounding both, one slab under the whole.
    run(&mut s, "wall", json!({"points": [[0, 0], [4400, 0], [4400, 2900], [0, 2900]], "closed": true}));
    run(&mut s, "wall", json!({"points": [[2800, 1000], [2800, 2900]], "type": "Interior - 100mm"}));
    run(&mut s, "wall", json!({"points": [[2800, 1000], [4400, 1000]], "type": "Interior - 100mm"}));
    let floor = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [4400, 0], [4400, 2900], [0, 2900]]})));
    run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": wood()}));
    let bedroom = id(&run(&mut s, "room", json!({"point": [1400, 1450], "name": "Room 6"})));
    let bathroom = id(&run(&mut s, "room", json!({"point": [3600, 1950], "name": "Room 7"})));
    run(&mut s, "phase", json!({"now": "New Construction"}));
    // The bathroom's own floor surface is there, small as it is.
    let bath_floor = surface(&mut s, bathroom, "New Construction", "floor");
    assert_eq!(bath_floor["element"], floor, "{bath_floor}");
    run(
        &mut s,
        "room_finishes",
        json!({"id": bathroom, "phase": "New Construction",
               "edits": [{"element": floor, "surface": "floor", "layers": ceramic()}]}),
    );
    assert_eq!(surface(&mut s, bathroom, "New Construction", "floor")["layers"][0]["material"], "Ceramic tile");
    assert_eq!(surface(&mut s, bathroom, "New Construction", "floor")["own"], true);
    // The bedroom keeps the element's wood, untouched.
    let bed_floor = surface(&mut s, bedroom, "New Construction", "floor");
    assert_eq!(bed_floor["layers"][0]["material"], "Wood", "{bed_floor}");
    assert_eq!(bed_floor["own"], false);
    // And the division itself names both rooms, the bathroom's region its own.
    let bath_region = region_of(&mut s, floor, "New Construction", bathroom);
    assert_eq!(bath_region["layers"][0]["material"], "Ceramic tile", "{bath_region}");
    assert!(bath_region["area_m2"].as_f64().unwrap() < 3.5, "the small bathroom: {bath_region}");
    assert_eq!(region_of(&mut s, floor, "New Construction", bedroom)["layers"], Value::Null);
}

/// A vão — a door whose Aperture (Opening) the designer marked yes, no leaf —
/// joins the two spaces either side of its wall into one room: the room placed
/// on one side covers both, and its floor finish is configured once for the
/// whole. A door with a leaf in the same wall keeps the two rooms apart, and
/// so does an opening type nobody marked: Aperture (Opening) is born no.
#[test]
fn a_passage_with_no_leaf_joins_two_spaces_into_one_room_and_a_door_does_not() {
    let build = |operation: &str, marked: bool| {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 4000], [0, 4000]], "closed": true}));
        run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 4000]], "type": "Interior - 100mm"}));
        let floor = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 4000], [0, 4000]]})));
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": wood()}));
        run(&mut s, "type", json!({"category": "door", "name": "Vao 900", "width": 900, "height": 2100, "operation": operation}));
        run(&mut s, "door", json!({"at": [4000, 2000], "type": "Vao 900", "no_leaf": marked}));
        let room = id(&run(&mut s, "room", json!({"point": [2000, 2000], "name": "Living"})));
        (s, floor, room)
    };
    // The vão: one room over both spaces, near the whole 8 x 4 m inside the walls.
    let (mut s, floor, room) = build("opening", true);
    let boundary = crate::room_outline::room_boundary(&s.model, room, "Existing").expect("the room crosses the passage");
    let area = boundary.area() / 1e6;
    assert!(area > 28.0, "both spaces are the one room: {area} m2");
    let surfaces = run(&mut s, "room_finishes", json!({"id": room, "phase": "Existing"}));
    let floors: Vec<&Value> = surfaces["surfaces"].as_array().unwrap().iter().filter(|x| x["surface"] == "floor").collect();
    assert_eq!(floors.len(), 1, "one floor surface for the joined room: {surfaces}");
    let _ = floor;
    // The leaf: the same wall and opening keep two rooms, this one its half only.
    // An opening type nobody marked is the same: born no, it divides.
    for (operation, marked) in [("swing", false), ("opening", false)] {
        let (s, _floor, room) = build(operation, marked);
        let boundary = crate::room_outline::room_boundary(&s.model, room, "Existing").expect("the room is bounded");
        let area = boundary.area() / 1e6;
        assert!(area < 17.0, "{operation} unmarked keeps the rooms apart: {area} m2");
    }
    let (s, _floor, room) = build("swing", false);
    let boundary = crate::room_outline::room_boundary(&s.model, room, "Existing").expect("the room is bounded");
    let area = boundary.area() / 1e6;
    assert!(area < 17.0, "a door's leaf keeps the rooms apart: {area} m2");
}

#[test]
fn a_stale_snapshot_does_not_hide_the_new_area_from_its_room() {
    // The yard divided after its floor already carried a snapshot naming the old
    // room over the whole of it: the new room's surfaces are the division as the
    // boundary stands now, and applying writes that division.
    let mut s = Session::new();
    let floor = yard(&mut s);
    run(&mut s, "wall", json!({"points": [[0, 0], [12000, 0], [12000, 8000], [0, 8000]], "closed": true}));
    let whole = id(&run(&mut s, "room", json!({"point": [6000, 4000], "name": "Quintal"})));
    run(&mut s, "phase", json!({"now": "New Construction"}));
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "regions": true}));
    assert_eq!(regions(&mut s, floor, "New Construction").len(), 1);
    run(&mut s, "room_separator", json!({"points": [[6000, 150], [6000, 7850]]}));
    let barbecue = id(&run(&mut s, "room", json!({"point": [3000, 4000], "name": "Barbecue"})));
    let _ = whole;
    let floor_surface = surface(&mut s, barbecue, "New Construction", "floor");
    assert_eq!(floor_surface["element"], floor, "{floor_surface}");
    run(
        &mut s,
        "room_finishes",
        json!({"id": barbecue, "phase": "New Construction",
               "edits": [{"element": floor, "surface": "floor", "layers": ceramic()}]}),
    );
    assert_eq!(regions(&mut s, floor, "New Construction").len(), 2);
    assert_eq!(region_of(&mut s, floor, "New Construction", barbecue)["layers"][0]["material"], "Ceramic tile");
}

#[test]
fn a_bathroom_with_its_own_floor_takes_ceramic_from_its_room_not_the_bedrooms() {
    // Fabio's case: the bedroom floor and the bathroom floor are two elements.
    // Configuring at the bathroom room writes the bathroom floor alone; the
    // bedroom floor is configured only as itself.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [4400, 0], [4400, 2900], [0, 2900]], "closed": true}));
    run(&mut s, "wall", json!({"points": [[2800, 1000], [2800, 2900]], "type": "Interior - 100mm"}));
    run(&mut s, "wall", json!({"points": [[2800, 1000], [4400, 1000]], "type": "Interior - 100mm"}));
    let bedroom_floor = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [2850, 0], [2850, 2900], [0, 2900]]})));
    let bathroom_floor = id(&run(&mut s, "floor", json!({"boundary": [[2800, 1000], [4400, 1000], [4400, 2900], [2800, 2900]]})));
    run(&mut s, "floor_composition", json!({"id": bedroom_floor, "phase": "Existing", "layers": wood()}));
    run(&mut s, "floor_composition", json!({"id": bathroom_floor, "phase": "Existing", "layers": wood()}));
    let bedroom = id(&run(&mut s, "room", json!({"point": [1400, 1450], "name": "Room", "number": "6"})));
    let bathroom = id(&run(&mut s, "room", json!({"point": [3600, 1950], "name": "Room", "number": "7"})));
    run(&mut s, "phase", json!({"now": "New Construction"}));
    let bath_floor = surface(&mut s, bathroom, "New Construction", "floor");
    assert_eq!(bath_floor["element"], bathroom_floor, "{bath_floor}");
    run(
        &mut s,
        "room_finishes",
        json!({"id": bathroom, "phase": "New Construction",
               "edits": [{"element": bathroom_floor, "surface": "floor", "layers": ceramic()}]}),
    );
    assert_eq!(surface(&mut s, bathroom, "New Construction", "floor")["layers"][0]["material"], "Ceramic tile");
    let bed_floor = surface(&mut s, bedroom, "New Construction", "floor");
    assert_eq!(bed_floor["element"], bedroom_floor, "{bed_floor}");
    assert_eq!(bed_floor["layers"][0]["material"], "Wood", "{bed_floor}");
}

#[test]
fn a_separator_beside_a_corner_still_divides_the_yard() {
    // The yard as tested: the separator's north end stops beside the corner
    // it was drawn to, offset by the finish — neither crossing the north
    // wall's face nor meeting its end. Running the end straight on past
    // that corner left a corridor open round it: one face, the west room
    // holding the whole yard, and its finish applied over all of it.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [12000, 0], [12000, 8000], [6150, 8000]]}));
    run(&mut s, "wall", json!({"points": [[5850, 8000], [0, 8000], [0, 0]]}));
    let floor = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [12000, 0], [12000, 8000], [0, 8000]]})));
    run(&mut s, "room_separator", json!({"points": [[6000, 150], [6000, 7700]]}));
    let west = id(&run(&mut s, "room", json!({"point": [3000, 4000], "name": "Yard west"})));
    let west_floor = surface(&mut s, west, "Existing", "floor");
    assert_eq!(west_floor["element"], floor);
    let area = west_floor["area_m2"].as_f64().unwrap();
    assert!((40.0..50.0).contains(&area), "the west area alone, not the whole yard: {area}");
}

#[test]
fn a_floor_in_two_elements_is_finished_as_one_room() {
    // The bathroom's floor in two slabs: editing one part unifies the
    // finishing over the whole room instead of leaving the other part
    // standing as a tear across it.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let west = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [4000, 0], [4000, 6000], [0, 6000]]})));
    let east = id(&run(&mut s, "floor", json!({"boundary": [[4000, 0], [8000, 0], [8000, 6000], [4000, 6000]]})));
    for floor in [west, east] {
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": wood()}));
    }
    let bath = id(&run(&mut s, "room", json!({"point": [4000, 3000], "name": "Bath"})));
    run(
        &mut s,
        "room_finishes",
        json!({"id": bath, "phase": "Existing",
               "edits": [{"element": west, "surface": "floor", "layers": ceramic()}]}),
    );
    let floors: Vec<Value> = finishes(&mut s, bath, "Existing").into_iter().filter(|x| x["surface"] == "floor").collect();
    assert_eq!(floors.len(), 2, "{floors:?}");
    for part in &floors {
        assert_eq!(part["layers"][0]["material"], "Ceramic tile", "{part}");
        assert_eq!(part["own"], true, "{part}");
    }
}

#[test]
fn a_wall_on_another_level_bounding_the_room_is_listed() {
    // A wall drawn on the foundation level still bounds the room beside it:
    // reading only walls of the room's own level left it out of the list.
    let mut s = Session::new();
    run(&mut s, "level", json!({"name": "Foundation", "elevation": -200}));
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000]], "level": "Foundation", "height": 3200}));
    run(&mut s, "wall", json!({"points": [[8000, 6000], [0, 6000], [0, 0]]}));
    let room = id(&run(&mut s, "room", json!({"point": [4000, 3000], "name": "Room"})));
    let walls: Vec<Value> =
        finishes(&mut s, room, "Existing").into_iter().filter(|x| x["surface"].as_str().is_some_and(|w| w.starts_with("wall"))).collect();
    assert!(walls.len() >= 4, "every bounding wall listed: {walls:?}");
}

#[test]
fn a_demolished_existing_room_does_not_take_the_new_rooms_space() {
    // Fabio's hypothesis: a room existing in Existing, demolished in the
    // demolition, and a new room placed in the new construction over the
    // same ground — the system must understand the first was demolished,
    // as it does a demolished door or window, and the new room is the
    // room of its phase, with its surfaces to configure.
    let mut s = Session::new();
    let (floor, living, _bath) = slab(&mut s);
    run(&mut s, "renovation", json!({"status": "demolished", "ids": [living]}));
    run(&mut s, "phase", json!({"now": "New Construction"}));
    let new_room = id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living new"})));
    // The new room bounds in New Construction and its floor is listed.
    let floor_surface = surface(&mut s, new_room, "New Construction", "floor");
    assert_eq!(floor_surface["element"], floor);
    near(&floor_surface["area_m2"], 43.89);
    // The demolished room has no surfaces in New Construction.
    assert!(finishes(&mut s, living, "New Construction").is_empty());
    // And the new room has none in Existing, where the old one stands.
    assert!(finishes(&mut s, new_room, "Existing").is_empty());
    assert!(!finishes(&mut s, living, "Existing").is_empty());
}

#[test]
fn a_separator_meets_the_finished_face_of_the_walls_layers_in_the_phase() {
    // The separator drawn to the wall's centre line: measured at the
    // finished faces, its end runs on to the face the wall's layers in
    // the phase give it, so the two areas are two rooms and the floor
    // is cut along the separator, not left one area.
    let mut s = Session::new();
    let (floor, barbecue, north, east) = yard_rooms(&mut s);
    let _ = (barbecue, north);
    near(&surface(&mut s, east, "New Construction", "floor")["area_m2"], 30.81);
    assert_eq!(regions(&mut s, floor, "New Construction").len(), 3);
}

#[test]
fn a_floor_drawn_on_another_level_at_the_rooms_base_is_part_of_its_floor() {
    // The bedroom's west strip drawn on the yard level, offset up to the
    // house level: reading only the floor's own level's rooms left that
    // strip out of the division, a tooth of wood standing in the room and
    // its area missing from the room's floor.
    let mut s = Session::new();
    run(&mut s, "level", json!({"name": "House", "elevation": 2200}));
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "level": "House"}));
    let west = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [2000, 0], [2000, 6000], [0, 6000]], "offset": 2200})));
    let east = id(&run(&mut s, "floor", json!({"boundary": [[2000, 0], [8000, 0], [8000, 6000], [2000, 6000]], "level": "House"})));
    for floor in [west, east] {
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": wood()}));
    }
    let room = id(&run(&mut s, "room", json!({"point": [4000, 3000], "name": "Bedroom", "level": "House"})));
    let floors: Vec<Value> = finishes(&mut s, room, "Existing").into_iter().filter(|x| x["surface"] == "floor").collect();
    assert_eq!(floors.len(), 2, "both parts of the room's floor: {floors:?}");
    // Editing one part unifies the whole room, the strip included.
    run(
        &mut s,
        "room_finishes",
        json!({"id": room, "phase": "Existing",
               "edits": [{"element": east, "surface": "floor", "layers": ceramic()}]}),
    );
    for part in finishes(&mut s, room, "Existing").into_iter().filter(|x| x["surface"] == "floor") {
        assert_eq!(part["layers"][0]["material"], "Ceramic tile", "{part}");
    }
}

#[test]
fn a_ceiling_drawn_on_another_level_at_the_rooms_top_is_part_of_its_ceiling() {
    let mut s = Session::new();
    run(&mut s, "level", json!({"name": "House", "elevation": 2200}));
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "level": "House"}));
    let room = id(&run(&mut s, "room", json!({"point": [4000, 3000], "name": "Bedroom", "level": "House"})));
    // The room's top: 2200 + 2500 where no level above bounds it.
    let west = id(&run(&mut s, "ceiling", json!({"boundary": [[0, 0], [2000, 0], [2000, 6000], [0, 6000]], "offset": 4700})));
    let east = id(&run(
        &mut s,
        "ceiling",
        json!({"boundary": [[2000, 0], [8000, 0], [8000, 6000], [2000, 6000]], "level": "House", "offset": 2500}),
    ));
    let ceilings: Vec<Value> = finishes(&mut s, room, "Existing").into_iter().filter(|x| x["surface"] == "ceiling").collect();
    assert_eq!(ceilings.len(), 2, "both parts of the room's ceiling: {ceilings:?}");
    assert!(ceilings.iter().any(|x| x["element"] == west));
    assert!(ceilings.iter().any(|x| x["element"] == east));
}

#[test]
fn a_separator_beside_a_corner_stays_on_the_line_drawn() {
    // The connector joining the separator's end to the corner beside it is
    // a short segment of its own: the separator itself, and the floor cut
    // along it, stay on the line drawn instead of slanting to that corner.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [12000, 0], [12000, 8000], [6150, 8000]]}));
    run(&mut s, "wall", json!({"points": [[5850, 8000], [0, 8000], [0, 0]]}));
    let floor = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [12000, 0], [12000, 8000], [0, 8000]]})));
    run(&mut s, "room_separator", json!({"points": [[6000, 150], [6000, 7700]]}));
    let west = id(&run(&mut s, "room", json!({"point": [3000, 4000], "name": "Yard west"})));
    run(&mut s, "room_outline", json!({"id": floor, "phase": "Existing", "regions": true}));
    let region = region_of(&mut s, floor, "Existing", west);
    let boundary = region["boundary"].as_array().unwrap_or_else(|| panic!("no boundary in {region}"));
    for point in boundary {
        let (x, y) = (point[0].as_f64().unwrap(), point[1].as_f64().unwrap());
        assert!(!(5800.0 < x && x < 6000.0 && y < 7000.0), "the cut slants to ({x}, {y}): {region}");
    }
}

#[test]
fn a_demolished_room_does_not_take_the_new_rooms_space_with_no_phase_asked() {
    // Readings with no phase of their own — properties, schedules, the
    // plan's redundant mark — read the last phase: the demolished room
    // bounds nothing there and the new room over its ground is bounded.
    let mut s = Session::new();
    let (_floor, living, _bath) = slab(&mut s);
    run(&mut s, "renovation", json!({"status": "demolished", "ids": [living]}));
    run(&mut s, "phase", json!({"now": "New Construction"}));
    let new_room = id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living new"})));
    let rooms = crate::rooms::Rooms::new(&s.model);
    let element = |room: u64| match s.model.elements.get(room) {
        Some(Element::Room(r)) => r,
        _ => panic!("no room {room}"),
    };
    assert!(rooms.region(element(new_room)).is_some(), "the new room is bounded with no phase asked");
    assert!(rooms.region(element(living)).is_none(), "the demolished room bounds nothing in the last phase");
}

#[test]
fn a_room_is_in_a_plan_only_while_it_stands_in_the_plans_phase() {
    // The sample's case: the Living Room stands in Existing and comes down
    // in Demolition, and Room 5 is made in New Construction over the same
    // ground. In the Existing plan Room 5 is not there at all — not drawn,
    // not labelled, and not REDUNDANT over the Living Room — and in the New
    // Construction plan the Living Room is not there. Whichever was placed
    // first: a room of another phase neither takes the space nor is taken
    // by it, in either order of ids.
    for inverse in [false, true] {
        let mut s = Session::new();
        run(&mut s, "room_area", json!({"at": "finish"}));
        run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
        run(&mut s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]}));
        let living = |s: &mut Session| {
            run(s, "phase", json!({"now": "Existing"}));
            id(&run(s, "room", json!({"point": [4000, 3000], "name": "Living Room"})))
        };
        let room5 = |s: &mut Session| {
            run(s, "phase", json!({"now": "New Construction"}));
            id(&run(s, "room", json!({"point": [4000, 3000], "name": "Room", "number": "5"})))
        };
        let (living, room5) = if inverse {
            let room5 = room5(&mut s);
            (living(&mut s), room5)
        } else {
            let living = living(&mut s);
            (living, room5(&mut s))
        };
        run(&mut s, "modify", json!({"id": living, "params": {"Phase Demolished": "Demolition"}}));
        run(&mut s, "phase", json!({"now": null}));

        // Bounded in its own phase, nothing in the other's — never Shared
        // with the room of the other phase over the same ground.
        let rooms = crate::rooms::Rooms::new(&s.model);
        let element = |room: u64| match s.model.elements.get(room) {
            Some(Element::Room(r)) => r,
            _ => panic!("no room {room}"),
        };
        let bound = |room: u64, phase: &str| rooms.bound_in_phase(element(room), s.model.room_area, Some(phase));
        assert!(bound(living, "Existing").is_ok(), "inverse {inverse}: the living room bounds Existing");
        assert_eq!(bound(living, "New Construction").err(), Some(crate::model::Unbound::NotEnclosed), "inverse {inverse}");
        assert_eq!(bound(room5, "Existing").err(), Some(crate::model::Unbound::NotEnclosed), "inverse {inverse}: not redundant, not there");
        assert!(bound(room5, "New Construction").is_ok(), "inverse {inverse}: Room 5 bounds New Construction");
        drop(rooms);

        // The dialogue's surfaces follow the same rule.
        assert!(!crate::room_outline::room_surfaces(&s.model, living, "Existing").is_empty(), "inverse {inverse}");
        assert!(crate::room_outline::room_surfaces(&s.model, living, "New Construction").is_empty(), "inverse {inverse}");
        assert!(crate::room_outline::room_surfaces(&s.model, room5, "Existing").is_empty(), "inverse {inverse}");
        assert!(!crate::room_outline::room_surfaces(&s.model, room5, "New Construction").is_empty(), "inverse {inverse}");

        // Each plan draws and labels its own room alone, and a schedule
        // listing what the plan shows lists that room alone.
        let drawn = |s: &Session, room: u64| crate::render::plan(&s.model, 100000, 1600, 1000).owners.iter().any(|o| *o == Some(room));
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Existing"}));
        assert!(drawn(&s, living) && !drawn(&s, room5), "inverse {inverse}: Existing plan");
        let shown = crate::render::shown_in_plan(&s.model, 100000, false);
        assert!(shown.contains(&living) && !shown.contains(&room5), "inverse {inverse}: shown in Existing");
        run(&mut s, "graphics", json!({"view": 100000, "phase": "New Construction"}));
        assert!(!drawn(&s, living) && drawn(&s, room5), "inverse {inverse}: New Construction plan");
        let shown = crate::render::shown_in_plan(&s.model, 100000, false);
        assert!(!shown.contains(&living) && shown.contains(&room5), "inverse {inverse}: shown in New Construction");

        // Its tag letters only in a plan of a phase it stands in.
        let tag = id(&run(&mut s, "tag", json!({"ids": [room5]})));
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Existing"}));
        assert!(crate::render::tags_lettered(&s.model, 100000, false, [tag]).is_empty(), "inverse {inverse}: tag in Existing");
        assert!(!drawn(&s, tag) && !drawn(&s, room5), "inverse {inverse}: neither tag nor room in Existing");
        run(&mut s, "graphics", json!({"view": 100000, "phase": "New Construction"}));
        assert_eq!(crate::render::tags_lettered(&s.model, 100000, false, [tag]), [tag], "inverse {inverse}: tag in New Construction");
        assert!(drawn(&s, tag), "inverse {inverse}: tag drawn in New Construction");
    }
}

#[test]
fn a_separator_carries_its_phase_and_divides_only_where_it_stands() {
    let mut s = Session::new();
    let floor = yard(&mut s);
    run(&mut s, "wall", json!({"points": [[0, 0], [12000, 0], [12000, 8000], [0, 8000]], "closed": true}));
    let whole = id(&run(&mut s, "room", json!({"point": [2000, 4000], "name": "Yard"})));
    run(&mut s, "phase", json!({"now": "New Construction"}));
    let separator = id(&run(&mut s, "room_separator", json!({"points": [[4000, 150], [4000, 7850]]})));
    // Drawn in New Construction, it is made there, as any other element is.
    let params = match s.model.elements.get(separator) {
        Some(Element::RoomSeparator(rs)) => rs.params.clone(),
        other => panic!("no separator: {other:?}"),
    };
    assert_eq!(params["Phase Created"], json!("New Construction"), "{params:?}");
    // The existing yard is still one room there; the separator divides the new
    // construction alone.
    near(&surface(&mut s, whole, "Existing", "floor")["area_m2"], 90.09);
    assert!(regions(&mut s, floor, "Existing").is_empty());
    let barbecue = id(&run(&mut s, "room", json!({"point": [2000, 4000], "name": "Barbecue"})));
    near(&surface(&mut s, barbecue, "New Construction", "floor")["area_m2"], 30.42);
    // Taken down in a phase, it no longer divides that phase.
    run(&mut s, "modify", json!({"id": separator, "params": {"Phase Demolished": "New Construction"}}));
    assert!(
        finishes(&mut s, barbecue, "New Construction").is_empty()
            || surface(&mut s, barbecue, "New Construction", "floor")["area_m2"].as_f64().unwrap() > 60.0,
        "a demolished separator still divided the yard"
    );
}

#[test]
fn a_separator_end_on_a_finished_face_gains_no_diagonal_connector() {
    // Fabio's yard: the separator ends exactly on the east wall's finished
    // face, with another limit ahead and to the side. Looking past the face
    // for something to join bent a diagonal connector to it and cut a white
    // wedge out of the room.
    let separators = [(crate::geom::P2(3880.0, 5155.0), crate::geom::P2(4605.0, 5155.0))];
    let limits = [
        (crate::geom::P2(4605.0, 1565.0), crate::geom::P2(4605.0, 9350.0)),
        (crate::geom::P2(4730.0, 5280.0), crate::geom::P2(4730.0, 6000.0)),
    ];
    let out = crate::model::extend_separators(&separators, &limits);
    assert_eq!(out, separators.to_vec(), "the end on the face was already closed there");
}

#[test]
fn a_room_cell_inside_the_slab_outline_is_counted_once_not_with_the_whole_floor() {
    // The sample house: the floor's outline at the wall centre lines, the
    // room's boundary at the finished faces inside it. The outline's face
    // whole beside the cell listed the room at its cell and at the whole
    // floor again, and applying a finish painted the house entire.
    let mut s = Session::new();
    let (floor, _living, bath) = slab(&mut s);
    partition(&mut s);
    let floors: Vec<Value> = finishes(&mut s, bath, "New Construction").into_iter().filter(|x| x["surface"] == "floor").collect();
    assert_eq!(floors.len(), 1, "one floor surface, not the cell and the whole slab: {floors:?}");
    let cell = floors[0]["area_m2"].as_f64().unwrap();
    assert!(cell < 24.0, "the cell, not the 48 m² slab: {cell}");
    run(
        &mut s,
        "room_finishes",
        json!({"id": bath, "phase": "New Construction",
               "edits": [{"element": floor, "surface": "floor", "layers": ceramic()}]}),
    );
    let out = run(&mut s, "takeoff", json!({"categories": ["floor"]}));
    let rows = out["rows"].as_array().unwrap();
    let area = |material: &str, status: &str| {
        rows.iter()
            .filter(|r| r["material"] == material && r["status"] == status)
            .map(|r| r["area_m2"].as_f64().unwrap_or(0.0))
            .sum::<f64>()
    };
    near(&json!(area("Ceramic tile", "new")), cell);
    // Cells and rest together are the element: the structure counts once over
    // the whole slab, the wood only where the room did not take the space.
    near(&json!(area("Concrete", "existing") + area("Concrete", "new")), 48.0);
    near(&json!(area("Wood", "existing")), 48.0 - cell);
    for row in rows {
        assert_eq!(row["phase"], "New Construction", "{row}");
    }
}

#[test]
fn a_room_cell_with_no_build_up_is_a_shaft_and_counts_nothing_there() {
    let mut s = Session::new();
    let (floor, _living, bath) = slab(&mut s);
    partition(&mut s);
    let cell = surface(&mut s, bath, "New Construction", "floor")["area_m2"].as_f64().unwrap();
    run(
        &mut s,
        "room_finishes",
        json!({"id": bath, "phase": "New Construction",
               "edits": [{"element": floor, "surface": "floor", "layers": []}]}),
    );
    let out = run(&mut s, "takeoff", json!({"categories": ["floor"]}));
    let concrete: f64 =
        out["rows"].as_array().unwrap().iter().filter(|r| r["material"] == "Concrete").map(|r| r["area_m2"].as_f64().unwrap_or(0.0)).sum();
    near(&json!(concrete), 48.0 - cell);
}

#[test]
fn a_door_sill_rises_with_the_room_cells_finished_floor_in_that_phase() {
    let mut s = Session::new();
    let (floor, _living, bath) = slab(&mut s);
    partition(&mut s);
    run(&mut s, "type", json!({"category": "door", "name": "Vao 900", "width": 900, "height": 2100, "operation": "single"}));
    let door = id(&run(&mut s, "door", json!({"at": [4000, 3000], "type": "Vao 900"})));
    // The bathroom's cell finishes 25 mm thicker above the structure than the
    // slab's wood does: finish 40 against 15, the structure staying put.
    let thick = json!([
        {"function": "finish", "material": "Ceramic tile", "thickness": 40},
        {"function": "structure", "material": "Concrete", "thickness": 160},
    ]);
    run(
        &mut s,
        "room_finishes",
        json!({"id": bath, "phase": "New Construction",
               "edits": [{"element": floor, "surface": "floor", "layers": thick}]}),
    );
    let opening = match s.model.elements.get(door) {
        Some(Element::Door(o)) => o.clone(),
        other => panic!("no door: {other:?}"),
    };
    near(&json!(s.model.opening_sill_rise_in_phase(&opening, Some("New Construction")) / 1000.0), 0.025);
    near(&json!(s.model.opening_sill_rise_in_phase(&opening, Some("Existing"))), 0.0);
    // The sill itself is a value of the phase: raised in New Construction,
    // the drawn value standing in Existing — what Properties shows per view.
    let door_element = s.model.elements.get(door).unwrap().clone();
    near(
        &json!((s.model.sill_height_in_phase(&door_element, Some("New Construction")) - s.model.sill_height(&door_element)) / 1000.0),
        0.025,
    );
    near(&json!(s.model.sill_height_in_phase(&door_element, Some("Existing")) - s.model.sill_height(&door_element)), 0.0);
    let placed = s.model.opening_placement_in_phase(&opening, Some("New Construction")).unwrap();
    let before = s.model.opening_placement_in_phase(&opening, Some("Existing")).unwrap();
    near(&json!((placed.origin[2] - before.origin[2]) / 1000.0), 0.025);
}

/// The slab solid drawn at plan point `at` in New Construction: the room
/// cell holding it, as 3D and a section have it.
fn cell_solid(s: &Session, element: u64, at: [f64; 2]) -> crate::view3d::Solid {
    let q = crate::geom::P2(at[0], at[1]);
    crate::view3d::solids_of_at(&s.model, element, Some("New Construction"))
        .into_iter()
        .find(|solid| match solid {
            crate::view3d::Solid::Slab { face, .. } => {
                crate::geom::contains(&face.iter().map(|p| crate::geom::P2(p[0], p[1])).collect::<Vec<_>>(), q)
            }
            _ => false,
        })
        .unwrap_or_else(|| panic!("no slab solid at {at:?}"))
}

/// A cell solid's underside and top, mm.
fn cell_span(s: &Session, element: u64, at: [f64; 2]) -> (f64, f64) {
    match cell_solid(s, element, at) {
        crate::view3d::Solid::Slab { face, rise, .. } => (face[0][2], face[0][2] + rise),
        _ => unreachable!("cell_solid only returns slabs"),
    }
}

/// The layer set usage line of the IFC part named for `room`.
fn ifc_part_usage(ifc: &str, room: &str) -> String {
    let part =
        ifc.lines().find(|line| line.contains(&format!("'Room region: {room}'"))).unwrap_or_else(|| panic!("no IFC part for {room}"));
    let part = part.split('=').next().unwrap().trim().trim_start_matches('#');
    let association = ifc
        .lines()
        .find(|line| line.contains("IFCRELASSOCIATESMATERIAL") && line.contains(&format!("(#{part}),#")))
        .unwrap_or_else(|| panic!("no material association for part {part}"));
    let usage = association.rsplit(",#").next().unwrap().trim_end_matches([')', ';']);
    ifc.lines().find(|line| line.starts_with(&format!("#{usage}="))).unwrap_or_else(|| panic!("no usage {usage}")).to_string()
}

/// The sample slab with the bathroom's cell finished 40 thick above its
/// structure in New Construction, over the element's wood 15 over 185: the
/// structure `structure` thick under the finish.
fn thick_cell(structure: u64) -> (Session, u64) {
    let mut s = Session::new();
    let (floor, _living, bath) = slab(&mut s);
    partition(&mut s);
    let thick = json!([
        {"function": "finish", "material": "Ceramic tile", "thickness": 40},
        {"function": "structure", "material": "Concrete", "thickness": structure},
    ]);
    run(
        &mut s,
        "room_finishes",
        json!({"id": bath, "phase": "New Construction",
               "edits": [{"element": floor, "surface": "floor", "layers": thick}]}),
    );
    (s, floor)
}

#[test]
fn a_room_cells_floor_grows_up_from_the_structure_not_down_from_the_top() {
    // Finish 40 over the slab's own structure 185, 225 in all against the
    // element's 15 over 185: the structure stays put, so the cell's top
    // stands 25 over the element's and its underside where the element's
    // is — the height the door's sill already rises by, drawn.
    let (s, floor) = thick_cell(185);
    let (living_bottom, living_top) = cell_span(&s, floor, [2000.0, 3000.0]);
    let (bath_bottom, bath_top) = cell_span(&s, floor, [6000.0, 3000.0]);
    assert!((bath_top - living_top - 25.0).abs() < 1e-6, "cell top {bath_top} over element top {living_top}");
    assert!((bath_bottom - living_bottom).abs() < 1e-6, "cell underside {bath_bottom} at element underside {living_bottom}");
    // A section cuts the same solid, so it cuts the cell at that height.
    let cuts = cell_solid(&s, floor, [6000.0, 3000.0]).section_cuts(crate::geom::P2(5000.0, 3000.0), crate::geom::P2(1.0, 0.0), 2000.0);
    let (cut_bottom, cut_top) = cuts.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.1), hi.max(p.1)));
    assert!((cut_top - bath_top).abs() < 1e-6 && (cut_bottom - bath_bottom).abs() < 1e-6, "section {cut_bottom}..{cut_top}");
    // What stands hosted on the floor stands on the cell's finished top;
    // its underside is the element's.
    let g = s.model.guid(floor);
    let at = |face, x: f64| s.model.face_at(g, face, [x, 3000.0]).unwrap().point[2];
    let top_rise = at(crate::model::FaceRole::Top, 6000.0) - at(crate::model::FaceRole::Top, 2000.0);
    assert!((top_rise - 25.0).abs() < 1e-6, "hosted top rises {top_rise}");
    let bottom_rise = at(crate::model::FaceRole::Bottom, 6000.0) - at(crate::model::FaceRole::Bottom, 2000.0);
    assert!(bottom_rise.abs() < 1e-6, "hosted underside rises {bottom_rise}");
    // The IFC part stands there too: its layer set hangs from a top 25 over
    // the element's offset 0, its body 225 deep from the element's underside.
    let ifc = crate::ifc::export(&s.model);
    let usage = ifc_part_usage(&ifc, "Bath");
    assert!(usage.contains(".AXIS3.,.NEGATIVE.,25.,$"), "{usage}");
    assert!(ifc.lines().any(|line| line.contains("IFCEXTRUDEDAREASOLID") && line.ends_with(",225.);")), "no 225 deep part body");
}

#[test]
fn a_room_cell_as_thick_as_the_slab_stands_whole_above_it() {
    // Finish 40 over structure 160 is the element's 200 in all, finished 25
    // thicker above the structure: top and underside both stand 25 over the
    // element's, the cell whole above where the pinned top had it.
    let (s, floor) = thick_cell(160);
    let (living_bottom, living_top) = cell_span(&s, floor, [2000.0, 3000.0]);
    let (bath_bottom, bath_top) = cell_span(&s, floor, [6000.0, 3000.0]);
    assert!((bath_top - living_top - 25.0).abs() < 1e-6, "cell top {bath_top} over element top {living_top}");
    assert!((bath_bottom - living_bottom - 25.0).abs() < 1e-6, "cell underside {bath_bottom} over element underside {living_bottom}");
    let g = s.model.guid(floor);
    let top_rise = s.model.face_at(g, crate::model::FaceRole::Top, [6000.0, 3000.0]).unwrap().point[2]
        - s.model.face_at(g, crate::model::FaceRole::Top, [2000.0, 3000.0]).unwrap().point[2];
    assert!((top_rise - 25.0).abs() < 1e-6, "hosted top rises {top_rise}");
    // The IFC part likewise: usage from 25, body from 25 over the element's
    // underside at -200.
    let ifc = crate::ifc::export(&s.model);
    let usage = ifc_part_usage(&ifc, "Bath");
    assert!(usage.contains(".AXIS3.,.NEGATIVE.,25.,$"), "{usage}");
    assert!(ifc.contains("IFCCARTESIANPOINT((0.,0.,-175.))"), "no part body standing at -175");
}

#[test]
fn a_room_cells_ceiling_keeps_its_underside_and_grows_up() {
    // The mirror of the floor, already right and held to it: a ceiling cell
    // finished thicker under its structure keeps the element's underside
    // and grows up, never down into the room.
    let mut s = Session::new();
    let (_floor, _living, bath) = slab(&mut s);
    let ceiling = id(&run(&mut s, "ceiling", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "offset": 2600})));
    run(
        &mut s,
        "ceiling_composition",
        json!({"id": ceiling, "phase": "Existing", "layers": [
            {"function": "structure", "material": "Concrete", "thickness": 185},
            {"function": "finish", "material": "Plaster", "thickness": 15},
        ]}),
    );
    partition(&mut s);
    run(
        &mut s,
        "room_finishes",
        json!({"id": bath, "phase": "New Construction",
        "edits": [{"element": ceiling, "surface": "ceiling", "layers": [
            {"function": "structure", "material": "Concrete", "thickness": 185},
            {"function": "finish", "material": "Ceramic tile", "thickness": 40},
        ]}]}),
    );
    let (living_bottom, living_top) = cell_span(&s, ceiling, [2000.0, 3000.0]);
    let (bath_bottom, bath_top) = cell_span(&s, ceiling, [6000.0, 3000.0]);
    assert!((bath_bottom - living_bottom).abs() < 1e-6, "cell underside {bath_bottom} at element underside {living_bottom}");
    assert!((bath_top - living_top - 25.0).abs() < 1e-6, "cell top {bath_top} over element top {living_top}");
    // What hangs hosted under it hangs from that same underside.
    let g = s.model.guid(ceiling);
    let bottom_rise = s.model.face_at(g, crate::model::FaceRole::Bottom, [6000.0, 3000.0]).unwrap().point[2]
        - s.model.face_at(g, crate::model::FaceRole::Bottom, [2000.0, 3000.0]).unwrap().point[2];
    assert!(bottom_rise.abs() < 1e-6, "hosted underside rises {bottom_rise}");
}

#[test]
fn a_finish_laid_over_an_existing_floor_grows_up_by_whichever_tool_gave_it() {
    // The yard that did not rise: the element's own snapshot in New
    // Construction already carried ceramic and substrate over the
    // structure, and the room's cell was given exactly that build-up.
    // Comparing the cell with the element gave a rise of nothing and the
    // structure sank under its finish. There is one calculation, anchored
    // on the structure where it was drawn: the finished top is the
    // structure's top plus what stands above it, for the element and for
    // the cell alike, so both stand 15 over the existing floor — and the
    // door's sill with them.
    let mut s = Session::new();
    let (floor, living, bath) = slab(&mut s);
    // Existing: the bare structure, finished at the level.
    run(
        &mut s,
        "floor_composition",
        json!({"id": floor, "phase": "Existing", "layers": [
            {"function": "structure", "material": "Concrete", "thickness": 200},
        ]}),
    );
    partition(&mut s);
    run(&mut s, "type", json!({"category": "door", "name": "Vao 900", "width": 900, "height": 2100, "operation": "single"}));
    let door = id(&run(&mut s, "door", json!({"at": [4000, 3000], "type": "Vao 900"})));
    let finished = json!([
        {"function": "finish", "material": "Ceramic tile", "thickness": 10},
        {"function": "substrate", "material": "Plaster", "thickness": 5},
        {"function": "structure", "material": "Concrete", "thickness": 200},
    ]);
    // The instance composition lays it over the whole element first, no
    // top offset set by hand; the room then gives the bathroom's cell
    // exactly the same build-up.
    run(&mut s, "floor_composition", json!({"id": floor, "phase": "New Construction", "layers": finished}));
    run(
        &mut s,
        "room_finishes",
        json!({"id": bath, "phase": "New Construction",
               "edits": [{"element": floor, "surface": "floor", "layers": finished}]}),
    );
    let Some(Element::Floor(f)) = s.model.elements.get(floor) else { panic!("floor") };
    assert_eq!(s.model.floor_top_offset_at(f, Some("Existing")), 0.0, "the bare structure finished at the level");
    assert_eq!(s.model.floor_top_offset_at(f, Some("New Construction")), 15.0, "the element grew up from its structure");
    // Both cells stand there: the bathroom's own and the living room's,
    // which keeps the element's composition — the structure's underside
    // unmoved under both.
    for at in [[2000.0, 3000.0], [6000.0, 3000.0]] {
        let (bottom, top) = cell_span(&s, floor, at);
        assert!((top - 15.0).abs() < 1e-6, "finished top {top} at {at:?}");
        assert!((bottom + 200.0).abs() < 1e-6, "structure underside {bottom} at {at:?}");
    }
    let _ = living;
    // The sill stands on the finished floor of the phase, the finish
    // having come from the instance and the room alike; Existing keeps
    // the drawn sill.
    let opening = match s.model.elements.get(door) {
        Some(Element::Door(o)) => o.clone(),
        other => panic!("no door: {other:?}"),
    };
    near(&json!(s.model.opening_sill_rise_in_phase(&opening, Some("New Construction")) / 1000.0), 0.015);
    near(&json!(s.model.opening_sill_rise_in_phase(&opening, Some("Existing"))), 0.0);
    // Demolishing the finish back to the structure lets the top fall to
    // it — the only way an existing floor goes down short of demolishing
    // the structure whole to dig deeper.
    run(
        &mut s,
        "floor_composition",
        json!({"id": floor, "phase": "New Construction", "layers": [
            {"function": "structure", "material": "Concrete", "thickness": 200},
        ]}),
    );
    let Some(Element::Floor(f)) = s.model.elements.get(floor) else { panic!("floor") };
    assert_eq!(s.model.floor_top_offset_at(f, Some("New Construction")), 0.0, "back to the structure");
}

#[test]
fn selecting_a_slab_demarcates_the_cell_only_where_the_room_was_reconfigured() {
    // A room defined is not a room reconfigured: picking the bedroom's
    // floor where only the bathroom was given a finish demarcates
    // nothing of the room's — the element's original geometry, strip
    // inside the bathroom and all, is the selection. Picking the
    // bathroom's floor demarcates its cell alone. Before any room is
    // reconfigured, neither pick demarcates a cell.
    let mut s = Session::new();
    let (floor, living, bath) = slab(&mut s);
    partition(&mut s);
    let selection_at =
        |s: &Session, at: Option<crate::geom::P2>| crate::room_outline::slab_selection(&s.model, floor, "New Construction", at);
    let area = |set: &[(u64, Vec<crate::model::OutlineRegion>)]| {
        set.iter().flat_map(|(_, regions)| regions).map(|region| region.area().max(0.0) / 1e6).sum::<f64>()
    };
    assert!(selection_at(&s, Some(crate::geom::P2(2000.0, 3000.0))).is_none(), "defined, not reconfigured: the original");
    assert!(selection_at(&s, Some(crate::geom::P2(6000.0, 3000.0))).is_none(), "defined, not reconfigured: the original");
    assert!(selection_at(&s, None).is_none(), "nothing reconfigured on the slab");
    run(
        &mut s,
        "room_finishes",
        json!({"id": bath, "phase": "New Construction",
               "edits": [{"element": floor, "surface": "floor", "layers": ceramic()}]}),
    );
    assert!(
        selection_at(&s, Some(crate::geom::P2(2000.0, 3000.0))).is_none(),
        "the living room was not reconfigured: its floor is the original geometry"
    );
    let set = selection_at(&s, Some(crate::geom::P2(6000.0, 3000.0))).expect("the bathroom was reconfigured");
    assert!(
        set.iter().flat_map(|(_, regions)| regions).all(|region| region.room == s.model.elements.guid(bath)),
        "only the bathroom's cell: {set:?}"
    );
    near(&json!(area(&set)), 22.33);
    // No point: the reconfigured room's cells, and not the other's.
    let set = selection_at(&s, None).expect("a room was reconfigured on the slab");
    assert!(
        set.iter().flat_map(|(_, regions)| regions).all(|region| region.room == s.model.elements.guid(bath)),
        "only the reconfigured room: {set:?}"
    );
    near(&json!(area(&set)), 22.33);
    // In Existing, where nothing was reconfigured, the original stands.
    assert!(crate::room_outline::slab_selection(&s.model, floor, "Existing", Some(crate::geom::P2(6000.0, 3000.0))).is_none());
    let _ = living;
}

#[test]
fn a_generic_slabs_cell_inherits_its_implicit_structure_and_keeps_its_depth() {
    // The sample house: a generic floor whose type holds only its thickness and
    // no layers, no composition snapshot. Inheriting the raw layers inherited
    // nothing — the surface opened with no layers to edit from, and applying
    // one room's finish left every other room's cell with no depth in 3D, the
    // floor vanishing outside the room configured.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let floor = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]})));
    let living = id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"})));
    let bath = id(&run(&mut s, "room", json!({"point": [6000, 3000], "name": "Bath"})));
    partition(&mut s);
    // The surface as the dialog lists it: not its own, standing with the
    // element's implicit structure to edit from.
    let surfaces = crate::room_outline::room_surfaces(&s.model, living, "New Construction");
    let surface = surfaces.iter().find(|surface| surface.element == floor).expect("the living room's floor");
    assert!(!surface.own, "no composition of its own yet");
    assert_eq!(surface.layers.len(), 1, "the implicit structure is inherited: {:?}", surface.layers);
    near(&json!(surface.layers[0].thickness / 1000.0), 0.2);
    // Finish the bathroom over the structure; the living room's cell keeps the
    // element's depth whole beside it.
    let finished = json!([
        {"function": "finish", "material": "Ceramic tile", "thickness": 20},
        {"function": "structure", "material": "", "thickness": 200},
    ]);
    run(
        &mut s,
        "room_finishes",
        json!({"id": bath, "phase": "New Construction",
               "edits": [{"element": floor, "surface": "floor", "layers": finished}]}),
    );
    let living_region = region_of(&mut s, floor, "New Construction", living);
    assert_eq!(living_region["layers"], Value::Null, "the living room keeps the element's composition");
    let depth: f64 = living_region["effective_layers"].as_array().unwrap().iter().map(|l| l["thickness"].as_f64().unwrap_or(0.0)).sum();
    near(&json!(depth / 1000.0), 0.2);
    let bath_region = region_of(&mut s, floor, "New Construction", bath);
    let depth: f64 = bath_region["effective_layers"].as_array().unwrap().iter().map(|l| l["thickness"].as_f64().unwrap_or(0.0)).sum();
    near(&json!(depth / 1000.0), 0.22);
}

#[test]
fn the_division_follows_the_projects_room_area_computation() {
    // Room Area Computation is the project's to set — centre line, finished
    // face, or by wall — and the division, the room's boundary and the cell's
    // area follow it, never a measure fixed in the tool.
    let mut s = Session::new();
    let (floor, living, _bath) = slab(&mut s);
    partition(&mut s);
    let cell = |s: &mut Session| region_of(s, floor, "New Construction", living)["area_m2"].as_f64().unwrap();
    run(&mut s, "room_area", json!({"at": "centre"}));
    let centre = cell(&mut s);
    run(&mut s, "room_area", json!({"at": "finish"}));
    let finish = cell(&mut s);
    assert!(centre > finish, "centre line {centre} stands outside the finished face {finish}");
    // By wall, a wall with no measure of its own follows the last uniform
    // setting — the finish just set — so the cell stands as at the finish.
    run(&mut s, "room_area", json!({"at": "wall"}));
    near(&json!(cell(&mut s)), finish);
    // The room's own boundary is on the same base as its cell.
    let boundary = crate::room_outline::room_boundary(&s.model, living, "New Construction").expect("the living room closes");
    near(&json!(boundary.area() / 1e6), finish);
}

#[test]
fn a_demolished_leaf_door_no_longer_divides_and_a_demolished_vao_divides_again() {
    // Aperture (Opening) marked yes is a cased opening with no leaf and joins
    // while it stands; unmarked — born no, opening operation or not — a leaf
    // door divides while it stands and stops dividing in the phase it is
    // demolished.
    let build = |operation: &str, marked: bool| {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 4000], [0, 4000]], "closed": true}));
        run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 4000]], "type": "Interior - 100mm"}));
        run(&mut s, "type", json!({"category": "door", "name": "Porta 415", "width": 415, "height": 2100, "operation": operation}));
        let door = id(&run(&mut s, "door", json!({"at": [4000, 2000], "type": "Porta 415", "no_leaf": marked})));
        let room = id(&run(&mut s, "room", json!({"point": [2000, 2000], "name": "Room", "number": "15"})));
        run(&mut s, "modify", json!({"id": door, "params": {"Phase Demolished": "Demolition"}}));
        (s, room)
    };
    let area = |s: &Session, room: u64, phase: &str| {
        crate::room_outline::room_boundary(&s.model, room, phase).expect("the room closes").area() / 1e6
    };
    let (s, room) = build("swing", false);
    assert!(area(&s, room, "Existing") < 17.0, "the leaf divides while it stands");
    assert!(area(&s, room, "Demolition") > 28.0, "demolished, the leaf no longer divides");
    assert!(area(&s, room, "New Construction") > 28.0, "and stays joined after");
    let (s, room) = build("opening", true);
    assert!(area(&s, room, "Existing") > 28.0, "the marked cased opening joins while it stands");
    assert!(area(&s, room, "Demolition") < 17.0, "demolished, the vão divides again");
}

/// Aperture (Opening) is the door's own mark in the project, born no always:
/// marked yes by the designer, no leaf and the spaces either side are one room
/// for floor and ceiling alike; unmarked, a leaf divides them, whatever the
/// family or type operation — opening never marks it yes by itself, and the
/// mark is never read from the family's name, its geometry or a leaf's position.
#[test]
fn aperture_opening_is_the_doors_own_choice_over_its_operation() {
    let walls = |s: &mut Session| {
        run(s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 4000], [0, 4000]], "closed": true}));
        run(s, "wall", json!({"points": [[4000, 0], [4000, 4000]], "type": "Interior - 100mm"}));
    };
    let area = |s: &Session, room: u64, phase: &str| {
        crate::room_outline::room_boundary(&s.model, room, phase).expect("the room closes").area() / 1e6
    };
    let stored = |s: &Session, door: u64| match s.model.elements.get(door) {
        Some(Element::Door(o)) => o.no_leaf,
        _ => panic!("door {door} stands"),
    };
    let effective = |s: &Session, door: u64| s.model.door_no_leaf(s.model.elements.get(door).expect("the door stands"));
    // A project door type of `operation`, its door in the partition, and a room.
    let project = |operation: &str| {
        let mut s = Session::new();
        walls(&mut s);
        run(&mut s, "type", json!({"category": "door", "name": "Porta", "width": 900, "height": 2100, "operation": operation}));
        let door = id(&run(&mut s, "door", json!({"at": [4000, 2000], "type": "Porta"})));
        let room = id(&run(&mut s, "room", json!({"point": [2000, 2000], "name": "Room"})));
        (s, door, room)
    };

    // A swing family with Aperture (Opening) yes joins, floor and ceiling one
    // surface each over the joined room; a separator across the vão divides again.
    let mut s = Session::new();
    walls(&mut s);
    run(&mut s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 4000], [0, 4000]]}));
    run(&mut s, "ceiling", json!({"boundary": [[0, 0], [8000, 0], [8000, 4000], [0, 4000]], "offset": 2600}));
    run(
        &mut s,
        "family",
        json!({"name": "Porta do projetista", "category": "door", "operation": "swing",
        "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 2100}],
        "types": {"900 x 2100": {"Width": 900, "Height": 2100}},
        "forms": [{"sketch": [
            {"start": [0, -200], "end": ["Width", -200]}, {"start": ["Width", -200], "end": ["Width", 200]},
            {"start": ["Width", 200], "end": [0, 200]}, {"start": [0, 200], "end": [0, -200]}
        ], "from": 0, "to": "Height", "void": true, "cuts": "host"}]}),
    );
    let door = id(&run(&mut s, "door", json!({"at": [4000, 2000], "family": "Porta do projetista", "type": "900 x 2100"})));
    let room = id(&run(&mut s, "room", json!({"point": [2000, 2000], "name": "Room"})));
    assert_eq!(stored(&s, door), None, "born no: no mark yet");
    assert!(!effective(&s, door) && area(&s, room, "Existing") < 17.0, "a swing leaf divides");
    run(&mut s, "modify", json!({"id": door, "no_leaf": true}));
    assert_eq!(stored(&s, door), Some(true));
    assert!(effective(&s, door) && area(&s, room, "Existing") > 28.0, "Aperture (Opening) yes joins over a swing family");
    let surfaces = run(&mut s, "room_finishes", json!({"id": room, "phase": "Existing"}));
    for part in ["floor", "ceiling"] {
        let n = surfaces["surfaces"].as_array().unwrap().iter().filter(|x| x["surface"] == part).count();
        assert_eq!(n, 1, "one {part} surface for the joined room: {surfaces}");
    }
    // The choice persists in the file, under the current format.
    let text = s.model.to_json().unwrap();
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["format"], crate::model::FORMAT);
    let back = crate::model::Model::from_json(&text).unwrap();
    assert!(
        matches!(back.elements.get(door), Some(Element::Door(o)) if o.no_leaf == Some(true)),
        "the Aperture (Opening) choice round-trips"
    );
    run(&mut s, "room_separator", json!({"points": [[4000, 1700], [4000, 2300]]}));
    assert!(area(&s, room, "Existing") < 17.0, "a separator across the vão divides again");

    // An opening type is born no like every door: unmarked it divides, the
    // operation never marks it yes by itself. Marked yes by the designer it
    // joins; set back to no, no mark is kept and it divides again.
    let (mut s, door, room) = project("opening");
    assert_eq!(stored(&s, door), None);
    assert!(!effective(&s, door) && area(&s, room, "Existing") < 17.0, "unmarked: opening divides, born no");
    run(&mut s, "modify", json!({"id": door, "no_leaf": true}));
    assert_eq!(stored(&s, door), Some(true));
    assert!(effective(&s, door) && area(&s, room, "Existing") > 28.0, "marked yes, the opening joins");
    run(&mut s, "modify", json!({"id": door, "no_leaf": false}));
    assert_eq!(stored(&s, door), None, "set to no, no mark is kept");
    assert!(!effective(&s, door) && area(&s, room, "Existing") < 17.0, "Aperture (Opening) no divides over an opening type");
    // A swing type set to no keeps no mark either.
    let (mut s, door, room) = project("swing");
    assert!(!effective(&s, door) && area(&s, room, "Existing") < 17.0, "unmarked: swing divides");
    run(&mut s, "modify", json!({"id": door, "no_leaf": false}));
    assert_eq!(stored(&s, door), None);
    assert!(area(&s, room, "Existing") < 17.0);

    // The phase is respected either way: an aperture demolished divides again,
    // and a leaf demolished no longer divides.
    for (operation, choice, joined) in [("swing", true, false), ("opening", false, true)] {
        let (mut s, door, room) = project(operation);
        run(&mut s, "modify", json!({"id": door, "no_leaf": choice, "params": {"Phase Demolished": "Demolition"}}));
        assert_eq!(area(&s, room, "Existing") > 28.0, choice, "{operation} with Aperture (Opening) {choice} while it stands");
        assert_eq!(area(&s, room, "Demolition") > 28.0, joined, "{operation} with Aperture (Opening) {choice} demolished");
    }

    // A window has no Aperture (Opening) to set, by modify or at placement.
    let mut s = Session::new();
    walls(&mut s);
    let window = id(&run(&mut s, "window", json!({"at": [4000, 2000]})));
    let e = s.execute("modify", &json!({"id": window, "no_leaf": true})).unwrap_err();
    assert!(e.contains("Aperture (Opening)"), "{e}");
    let e = s.execute("window", &json!({"at": [4000, 3000], "no_leaf": true})).unwrap_err();
    assert!(e.contains("Aperture (Opening)"), "{e}");
}

/// Fabio's Quarto 20, on the package-60 base where the leaf door divided: a
/// bedroom in New Construction with a leaf door in its partition does not leak
/// into the neighbour there — the room is the bedroom alone, in every phase,
/// whatever operation the type declares (none said is swing by default, and
/// opening unmarked is born no). Only Aperture
/// (Opening) yes standing joins, and a separator across that vão divides again
/// (the aperture test above).
#[test]
fn a_leaf_door_in_new_construction_does_not_leak_the_bedroom() {
    for operation in [None, Some("swing"), Some("fixed"), Some("sliding")] {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 4000], [0, 4000]], "closed": true}));
        run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 4000]], "type": "Interior - 100mm"}));
        let mut door_type = json!({"category": "door", "name": "Porta", "width": 900, "height": 2100});
        if let Some(operation) = operation {
            door_type["operation"] = json!(operation);
        }
        run(&mut s, "type", door_type);
        let door = id(&run(&mut s, "door", json!({"at": [4000, 2000], "type": "Porta"})));
        let room = id(&run(&mut s, "room", json!({"point": [2000, 2000], "name": "Quarto", "number": "20"})));
        // The leaf is new work: made in New Construction, standing there.
        run(&mut s, "modify", json!({"id": door, "params": {"Phase Created": "New Construction"}}));
        let area =
            |s: &Session, phase: &str| crate::room_outline::room_boundary(&s.model, room, phase).expect("the room closes").area() / 1e6;
        for phase in ["Existing", "Demolition", "New Construction"] {
            assert!(area(&s, phase) < 17.0, "{operation:?} leaf divides in {phase}: {} m²", area(&s, phase));
        }
        assert!(!s.model.door_no_leaf(s.model.elements.get(door).expect("the door stands")), "{operation:?} is a leaf");
    }
    // An opening type nobody marked, made in New Construction: born no, the
    // leaf divides there too, whatever the type says.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 4000], [0, 4000]], "closed": true}));
    run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 4000]], "type": "Interior - 100mm"}));
    run(&mut s, "type", json!({"category": "door", "name": "Vão", "width": 900, "height": 2100, "operation": "opening"}));
    let door = id(&run(&mut s, "door", json!({"at": [4000, 2000], "type": "Vão"})));
    let room = id(&run(&mut s, "room", json!({"point": [2000, 2000], "name": "Quarto", "number": "20"})));
    run(&mut s, "modify", json!({"id": door, "params": {"Phase Created": "New Construction"}}));
    let area = crate::room_outline::room_boundary(&s.model, room, "New Construction").expect("the room closes").area() / 1e6;
    assert!(area < 17.0, "opening unmarked divides in New Construction: {area} m²");
}

#[test]
fn the_named_area_follows_room_area_computation_and_the_cell_stops_at_the_finished_face() {
    // Room Area Computation is the project's to set — centre line, finished
    // face, or by wall — and the area the room and its cell are named by
    // follows it, never a measure fixed in the tool. The geometry drawn and
    // counted does not: as the element's own instance composition stops at
    // the finished face, the cell stops there on every measure, and the strip
    // under the wall is the rest of the element, so cells and rest together
    // are the element exactly. Measured to the centre lines the living room
    // is 4.0 x 6.0 m named; its floor geometry is 3.85 x 5.8 m at the faces.
    let mut s = Session::new();
    let (floor, living, bath) = slab(&mut s);
    partition(&mut s);
    run(
        &mut s,
        "room_finishes",
        json!({"id": bath, "phase": "New Construction",
               "edits": [{"element": floor, "surface": "floor", "layers": ceramic()}]}),
    );
    let cell = |s: &mut Session| region_of(s, floor, "New Construction", living)["area_m2"].as_f64().unwrap();
    let named = |s: &Session| {
        crate::room_outline::room_surfaces(&s.model, living, "New Construction")
            .iter()
            .find(|surface| surface.element == floor)
            .expect("the living room's floor")
            .area
            / 1e6
    };
    run(&mut s, "room_area", json!({"at": "centre"}));
    near(&json!(named(&s)), 24.0);
    near(&json!(cell(&mut s)), 22.33);
    let boundary = crate::room_outline::room_boundary(&s.model, living, "New Construction").expect("the living room closes");
    near(&json!(boundary.area() / 1e6), 24.0);
    // The ceramic is counted over the bathroom's geometry at the faces, not
    // over its named 24 m², and the wood under the walls closes the element:
    // 48 m² of structure in all, neither more nor less.
    let takeoff = run(&mut s, "takeoff", json!({"categories": ["floor"]}));
    let quantity = |material: &str| {
        takeoff["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["material"] == material)
            .map(|row| row["area_m2"].as_f64().unwrap_or(0.0))
            .sum::<f64>()
    };
    near(&json!(quantity("Ceramic tile")), 22.33);
    near(&json!(quantity("Concrete")), 48.0);
    run(&mut s, "room_area", json!({"at": "finish"}));
    near(&json!(named(&s)), 22.33);
    near(&json!(cell(&mut s)), 22.33);
    // By wall, a wall with no measure of its own follows the last uniform
    // setting — the finish just set — for the name; the geometry stands at
    // the faces as it did.
    run(&mut s, "room_area", json!({"at": "wall"}));
    near(&json!(named(&s)), 22.33);
    near(&json!(cell(&mut s)), 22.33);
    let boundary = crate::room_outline::room_boundary(&s.model, living, "New Construction").expect("the living room closes");
    near(&json!(boundary.area() / 1e6), 22.33);
}

#[test]
fn the_ceiling_strip_where_a_demolished_wall_stood_closes_after_demolition() {
    // The sample house's ceiling in two parts, each drawn to a face of the
    // partition between them: demolish the partition and unite the rooms,
    // and the strip where the wall stood is ceiling again — the room's
    // ceiling covers the whole room, the strip counted once, not left as
    // a gap between the parts and not the room's centre-line area either.
    let build = |room_bounding: bool| {
        let mut s = Session::new();
        run(&mut s, "room_area", json!({"at": "finish"}));
        run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
        let wall = id(&run(
            &mut s,
            "wall",
            json!({"points": [[4000, 0], [4000, 6000]], "type": "Interior - 100mm", "room_bounding": room_bounding}),
        ));
        let plaster = json!([
            {"function": "structure", "material": "Concrete", "thickness": 100},
            {"function": "finish", "material": "Plaster", "thickness": 10},
        ]);
        let mut ceilings = Vec::new();
        for boundary in
            [json!([[100, 100], [3950, 100], [3950, 5900], [100, 5900]]), json!([[4050, 100], [7900, 100], [7900, 5900], [4050, 5900]])]
        {
            let ceiling = id(&run(&mut s, "ceiling", json!({"boundary": boundary, "offset": 2600})));
            run(&mut s, "ceiling_composition", json!({"id": ceiling, "phase": "Existing", "layers": plaster}));
            ceilings.push(ceiling);
        }
        let living = id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"})));
        let bath = id(&run(&mut s, "room", json!({"point": [6000, 3000], "name": "Bath"})));
        (s, wall, ceilings, living, bath)
    };
    let ceiling_area = |s: &mut Session, room: u64, phase: &str| -> f64 {
        finishes(s, room, phase).iter().filter(|x| x["surface"] == "ceiling").map(|x| x["area_m2"].as_f64().unwrap_or(0.0)).sum()
    };

    let (mut s, wall, ceilings, living, bath) = build(true);
    // Before demolition the wall limits: each room's ceiling is its part,
    // 3850 x 5800, and the strip over the wall is no room's ceiling.
    near(&json!(ceiling_area(&mut s, living, "Existing")), 22.33);
    near(&json!(ceiling_area(&mut s, bath, "Existing")), 22.33);
    // Demolished in Demolition, it still limits that phase.
    run(&mut s, "renovation", json!({"status": "demolished", "ids": [wall, living, bath]}));
    run(&mut s, "phase", json!({"now": "New Construction"}));
    let united = id(&run(&mut s, "room", json!({"point": [4000, 3000], "name": "Living new"})));
    // After demolition the strip closes: 22.33 + 22.33 + 0.58 of strip,
    // the ceiling geometry whole, counted once between the two parts.
    near(&json!(ceiling_area(&mut s, united, "New Construction")), 45.24);
    // The mark the ceiling plan draws for the picked ceiling surface —
    // every part's regions of the room — covers the strip too.
    let marked: f64 = ceilings
        .iter()
        .flat_map(|ceiling| crate::room_outline::surface_regions(&s.model, *ceiling, united, "New Construction"))
        .map(|region| region.area().max(0.0) / 1e6)
        .sum();
    near(&json!(marked), 45.24);
    // The takeoff counts the strip once with the ceiling it closed into,
    // neither scaled back to the part's own outline nor counted twice.
    let takeoff_area = |s: &mut Session, material: &str| -> f64 {
        let out = run(s, "takeoff", json!({"categories": ["ceiling"]}));
        out["rows"].as_array().unwrap().iter().filter(|r| r["material"] == material).map(|r| r["area_m2"].as_f64().unwrap_or(0.0)).sum()
    };
    near(&json!(takeoff_area(&mut s, "Plaster")), 45.24);
    // Applying the room's ceiling finish unifies both parts and the strip.
    run(
        &mut s,
        "room_finishes",
        json!({"id": united, "phase": "New Construction",
        "edits": [{"element": ceilings[0], "surface": "ceiling", "layers": [
            {"function": "structure", "material": "Concrete", "thickness": 100},
            {"function": "finish", "material": "Ceramic tile", "thickness": 10},
        ]}]}),
    );
    near(&json!(ceiling_area(&mut s, united, "New Construction")), 45.24);
    near(&json!(takeoff_area(&mut s, "Ceramic tile")), 45.24);
    near(&json!(takeoff_area(&mut s, "Plaster")), 0.0);
    // The IFC part of the room's ceiling carries the strip's profile:
    // a polyline through both faces of where the wall stood.
    let ifc = crate::ifc::export(&s.model);
    let points: std::collections::HashMap<u64, (f64, f64)> = ifc
        .lines()
        .filter_map(|line| {
            let (id, rest) = line.split_once('=')?;
            let coords = rest.strip_prefix("IFCCARTESIANPOINT((")?.strip_suffix("));")?;
            let mut parts = coords.split(',');
            Some((id.trim_start_matches('#').parse().ok()?, (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?)))
        })
        .collect();
    let strip_in_ifc = ifc.lines().filter(|line| line.contains("IFCPOLYLINE")).any(|line| {
        let refs: Vec<(f64, f64)> = line
            .split(|c: char| !c.is_ascii_digit() && c != '#')
            .filter_map(|token| token.strip_prefix('#')?.parse::<u64>().ok())
            .filter_map(|id| points.get(&id).copied())
            .collect();
        refs.iter().any(|p| (p.0 - 3.95).abs() < 0.001 && (p.1 - 0.1).abs() < 0.001)
            && refs.iter().any(|p| (p.0 - 4.05).abs() < 0.001 && (p.1 - 5.9).abs() < 0.001)
            && refs.iter().all(|p| p.0 >= 3.95 - 0.001 && p.0 <= 4.05 + 0.001)
    });
    assert!(strip_in_ifc, "the strip's profile is an IFC part of the ceiling");

    // The set of pieces inside the perimeter is one ceiling, areas
    // summed, whichever piece is picked.
    for piece in &ceilings {
        let set = crate::room_outline::slab_set(&s.model, *piece, "New Construction", None);
        assert_eq!(set.len(), 2, "both parts in the set: {set:?}");
        let total: f64 = set.iter().flat_map(|(_, regions)| regions).map(|region| region.area().max(0.0) / 1e6).sum();
        near(&json!(total), 45.24);
    }
    // Saved and reopened, the strip stays closed in every reading: the
    // division, the drawing's regions and the room's surfaces alike —
    // not a state of the session an unrelated edit happened to force.
    let text = serde_json::to_string(&*s.model).unwrap();
    let (back, left_out) = crate::model::Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    let back_area: f64 = crate::room_outline::room_surfaces(&back, united, "New Construction")
        .iter()
        .filter(|surface| surface.kind == crate::room_outline::RoomSurfaceKind::Ceiling)
        .map(|surface| surface.area / 1e6)
        .sum();
    near(&json!(back_area), 45.24);
    for piece in &ceilings {
        let element = back.elements.get(*piece).unwrap();
        let drawn = crate::room_outline::regions_read(&back, element, *piece, Some("New Construction")).unwrap();
        let mine: f64 = drawn.iter().filter(|region| region.room.is_some()).map(|region| region.area().max(0.0) / 1e6).sum();
        assert!(mine > 22.0, "the reopened ceiling reads whole, not a part: {mine}");
    }

    // A wall that never bounded rooms closes nothing when demolished:
    // the gap between the parts stays a gap.
    let (mut s, wall, _ceilings, living, bath) = build(false);
    run(&mut s, "renovation", json!({"status": "demolished", "ids": [wall, living, bath]}));
    run(&mut s, "phase", json!({"now": "New Construction"}));
    let united = id(&run(&mut s, "room", json!({"point": [4000, 3000], "name": "Living new"})));
    near(&json!(ceiling_area(&mut s, united, "New Construction")), 44.66);
}

#[test]
fn a_stale_ceiling_snapshot_reads_as_the_one_division_in_every_view() {
    // The sample as saved: one ceiling whole in outline, its snapshot
    // still the two parts a demolished wall divided it into, the rooms
    // since united. The dialog, the takeoff and the IFC read the division
    // as the boundary stands and had it whole; the ceiling plan and the
    // 3D view read the snapshot and drew it separated, the strip where
    // the wall stood a remainder — until an unrelated wall composition
    // edit recut the snapshot, in that session only. One reading now.
    let mut s = Session::new();
    run(&mut s, "room_area", json!({"at": "finish"}));
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let wall = id(&run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "type": "Interior - 100mm"})));
    let ceiling = id(&run(&mut s, "ceiling", json!({"boundary": [[100, 100], [7900, 100], [7900, 5900], [100, 5900]], "offset": 2600})));
    let living = id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"})));
    let bath = id(&run(&mut s, "room", json!({"point": [6000, 3000], "name": "Bath"})));
    run(&mut s, "room_outline", json!({"id": ceiling, "phase": "Existing", "regions": true}));
    let stale = regions(&mut s, ceiling, "Existing");
    assert_eq!(stale.len(), 2, "{stale:?}");
    run(&mut s, "renovation", json!({"status": "demolished", "ids": [wall, living, bath]}));
    run(&mut s, "phase", json!({"now": "New Construction"}));
    let united = id(&run(&mut s, "room", json!({"point": [4000, 3000], "name": "Living new"})));
    // The saved snapshot as it stood, written back over whatever the
    // commands above recut: a file reopened with the old division in it.
    let old_snapshot = match s.model.elements.get(ceiling) {
        Some(Element::Ceiling(c)) => c.outlines.iter().find(|x| x.phase == "Existing").cloned(),
        _ => None,
    };
    if let Some(snapshot) = old_snapshot {
        let m = s.model_mut();
        if let Some(Element::Ceiling(c)) = m.elements.get_mut(ceiling) {
            c.outlines.retain(|x| x.phase == "Existing");
            let mut snapshot = snapshot;
            snapshot.phase = "New Construction".into();
            c.outlines.push(snapshot);
        }
    }
    // Every reading has the cell whole, strip included: the room's
    // surface, the mark, and the drawing's regions the ceiling plan and
    // the 3D view share.
    let surface = surface(&mut s, united, "New Construction", "ceiling");
    near(&surface["area_m2"], 45.24);
    let marked: f64 = crate::room_outline::surface_regions(&s.model, ceiling, united, "New Construction")
        .iter()
        .map(|region| region.area().max(0.0) / 1e6)
        .sum();
    near(&json!(marked), 45.24);
    let element = s.model.elements.get(ceiling).unwrap().clone();
    let drawn = crate::room_outline::regions_read(&s.model, &element, ceiling, Some("New Construction")).unwrap();
    let drawn_area: f64 = drawn.iter().filter(|region| region.room.is_some()).map(|region| region.area().max(0.0) / 1e6).sum();
    near(&json!(drawn_area), 45.24);
    // And reopened from the file, the same.
    let (back, _) = crate::model::Model::read(&serde_json::to_string(&*s.model).unwrap()).unwrap();
    let element = back.elements.get(ceiling).unwrap();
    let drawn = crate::room_outline::regions_read(&back, element, ceiling, Some("New Construction")).unwrap();
    let drawn_area: f64 = drawn.iter().filter(|region| region.room.is_some()).map(|region| region.area().max(0.0) / 1e6).sum();
    near(&json!(drawn_area), 45.24);
}

#[test]
fn the_original_boundary_does_not_run_over_a_cell_with_its_own_composition() {
    // Two parts of one bathroom floor, the edge between them at x = 5000
    // running across the bathroom: in New Construction, where the room gave
    // its stretch ceramic, that edge stands only outside the cell (under
    // the walls at its ends), in the plan's primitives as in the reading;
    // in Existing, before the composition, the original boundary is whole.
    // A slab with no cell of its own keeps its boundary whole in every phase.
    let mut s = Session::new();
    run(&mut s, "room_area", json!({"at": "finish"}));
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let west = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [5000, 0], [5000, 6000], [0, 6000]]})));
    let east = id(&run(&mut s, "floor", json!({"boundary": [[5000, 0], [8000, 0], [8000, 6000], [5000, 6000]]})));
    for floor in [west, east] {
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": wood()}));
    }
    let _living = id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Bedroom"})));
    let bath = id(&run(&mut s, "room", json!({"point": [6000, 3000], "name": "Bathroom"})));
    partition(&mut s);
    // Before the room defines its layers, the seam stands whole.
    for floor in [west, east] {
        let e = s.model.elements.get(floor).expect("the floor stands").clone();
        let Element::Floor(f) = &e else { panic!("a floor") };
        let regions = crate::room_outline::regions_read(&s.model, &e, floor, Some("New Construction")).unwrap_or_default();
        let lines = crate::room_outline::boundary_outside_own_cells(&s.model, &e, Some("New Construction"), &f.boundary, &regions);
        assert_eq!(lines, vec![f.boundary.clone()], "no composition of a cell's own, no line suppressed");
    }
    run(
        &mut s,
        "room_finishes",
        json!({"id": bath, "phase": "New Construction",
               "edits": [{"element": east, "surface": "floor", "layers": ceramic()}]}),
    );
    for floor in [west, east] {
        let e = s.model.elements.get(floor).expect("the floor stands").clone();
        let Element::Floor(f) = &e else { panic!("a floor") };
        let regions = crate::room_outline::regions_read(&s.model, &e, floor, Some("New Construction")).unwrap_or_default();
        let lines = crate::room_outline::boundary_outside_own_cells(&s.model, &e, Some("New Construction"), &f.boundary, &regions);
        let seam: f64 = lines
            .iter()
            .filter(|ring| ring.len() == 2 && (ring[0].0 - 5000.0).abs() < 1.0 && (ring[1].0 - 5000.0).abs() < 1.0)
            .map(|ring| (ring[1].1 - ring[0].1).abs())
            .sum();
        near(&json!(seam / 1000.0), 0.2);
        let before_regions = crate::room_outline::regions_read(&s.model, &e, floor, Some("Existing")).unwrap_or_default();
        let before = crate::room_outline::boundary_outside_own_cells(&s.model, &e, Some("Existing"), &f.boundary, &before_regions);
        assert_eq!(before, vec![f.boundary.clone()], "the earlier phase keeps the original boundary whole");
    }
    // The plan of the last phase draws no long line of either part along
    // the seam across the bathroom; the cell's perimeter stands instead.
    let level = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Level(_)).then_some(*id)).expect("a level");
    let d = crate::render::plan(&s.model, level, 1200, 900);
    for (prim, owner) in d.prims.iter().zip(&d.owners) {
        if !matches!(owner, Some(id) if *id == west || *id == east) {
            continue;
        }
        let crate::render::Prim::Line { pts, .. } = prim else { continue };
        for pair in pts.windows(2) {
            let (a, b) = (d.view.mm(pair[0]), d.view.mm(pair[1]));
            let seam = (a.0 - 5000.0).abs() < 1.0 && (b.0 - 5000.0).abs() < 1.0 && (a.1 - b.1).abs() > 1000.0;
            assert!(!seam, "the original seam drawn across the bathroom: {a:?} to {b:?}");
        }
    }
}

#[test]
fn a_ceiling_cells_original_seam_is_suppressed_in_the_ceiling_plan_as_a_floors_is() {
    // The ceiling mirror of the floor above, and no more: the cell's own
    // perimeter is still drawn whole in the ceiling plan — suppressing the
    // original seam between two parts does not cut the demarcation of the
    // room's ceiling cell.
    let mut s = Session::new();
    run(&mut s, "room_area", json!({"at": "finish"}));
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let west = id(&run(&mut s, "ceiling", json!({"boundary": [[0, 0], [5000, 0], [5000, 6000], [0, 6000]], "offset": 2600})));
    let east = id(&run(&mut s, "ceiling", json!({"boundary": [[5000, 0], [8000, 0], [8000, 6000], [5000, 6000]], "offset": 2600})));
    let _living = id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Bedroom"})));
    let bath = id(&run(&mut s, "room", json!({"point": [6000, 3000], "name": "Bathroom"})));
    partition(&mut s);
    run(
        &mut s,
        "room_finishes",
        json!({"id": bath, "phase": "New Construction",
        "edits": [{"element": east, "surface": "ceiling", "layers": [
            {"function": "structure", "material": "Concrete", "thickness": 200},
            {"function": "finish", "material": "Plaster", "thickness": 20},
        ]}]}),
    );
    let level = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Level(_)).then_some(*id)).expect("a level");
    let d = crate::render::ceiling_plan(&s.model, level, 1200, 900);
    let mut cell_perimeter = false;
    for (prim, owner) in d.prims.iter().zip(&d.owners) {
        if !matches!(owner, Some(id) if *id == west || *id == east) {
            continue;
        }
        let crate::render::Prim::Line { pts, .. } = prim else { continue };
        for pair in pts.windows(2) {
            let (a, b) = (d.view.mm(pair[0]), d.view.mm(pair[1]));
            let seam = (a.0 - 5000.0).abs() < 1.0 && (b.0 - 5000.0).abs() < 1.0 && (a.1 - b.1).abs() > 1000.0;
            assert!(!seam, "the original ceiling seam drawn across the bathroom: {a:?} to {b:?}");
            // The bathroom cell's finished face against the partition.
            if (a.0 - 4050.0).abs() < 1.0 && (b.0 - 4050.0).abs() < 1.0 && (a.1 - b.1).abs() > 1000.0 {
                cell_perimeter = true;
            }
        }
    }
    assert!(cell_perimeter, "the ceiling cell's perimeter is drawn in the ceiling plan");
}

#[test]
fn the_ceiling_plan_draws_no_line_where_the_demolished_partition_stood() {
    // The ceiling in two parts, each drawn to a face of the partition
    // (x = 3950 and x = 4050), the partition demolished and the rooms
    // united, the united room's finish applied over the whole ceiling:
    // selecting it demarcates it whole, and the ceiling plan draws it
    // whole too — cell, strip and cell are one room with one composition,
    // so neither face of the demolished wall is a line in New
    // Construction, in a region's perimeter, a status band's outline or
    // the parts' original boundaries. The outer perimeter stands. Before
    // the demolition the wall limits and the line at its faces stands, in
    // Existing and in Demolition alike.
    let level_of =
        |s: &Session| s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Level(_)).then_some(*id)).expect("a level");
    // The long vertical stretches the ceiling plan draws for `ceilings`, by x.
    let long_verticals = |s: &Session, ceilings: &[u64]| -> Vec<f64> {
        let d = crate::render::ceiling_plan(&s.model, level_of(s), 1200, 900);
        let mut out = Vec::new();
        for (prim, owner) in d.prims.iter().zip(&d.owners) {
            if !matches!(owner, Some(id) if ceilings.contains(id)) {
                continue;
            }
            let crate::render::Prim::Line { pts, closed, .. } = prim else { continue };
            let pairs: Vec<_> = pts.windows(2).map(|pair| (pair[0], pair[1])).collect();
            let closing = (*closed && pts.len() > 2).then(|| (*pts.last().unwrap(), pts[0]));
            for (p, q) in pairs.into_iter().chain(closing) {
                let (a, b) = (d.view.mm(p), d.view.mm(q));
                if (a.0 - b.0).abs() < 1.0 && (a.1 - b.1).abs() > 1000.0 {
                    out.push(a.0);
                }
            }
        }
        out
    };
    let at_face = |xs: &[f64]| xs.iter().any(|x| (x - 3950.0).abs() < 1.0 || (x - 4050.0).abs() < 1.0);
    let outer = |xs: &[f64]| xs.iter().any(|x| (x - 100.0).abs() < 1.0) && xs.iter().any(|x| (x - 7900.0).abs() < 1.0);

    let mut s = Session::new();
    run(&mut s, "room_area", json!({"at": "finish"}));
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let wall = id(&run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "type": "Interior - 100mm"})));
    let plaster = json!([
        {"function": "structure", "material": "Concrete", "thickness": 100},
        {"function": "finish", "material": "Plaster", "thickness": 10},
    ]);
    let mut ceilings = Vec::new();
    for boundary in
        [json!([[100, 100], [3950, 100], [3950, 5900], [100, 5900]]), json!([[4050, 100], [7900, 100], [7900, 5900], [4050, 5900]])]
    {
        let ceiling = id(&run(&mut s, "ceiling", json!({"boundary": boundary, "offset": 2600})));
        run(&mut s, "ceiling_composition", json!({"id": ceiling, "phase": "Existing", "layers": plaster}));
        ceilings.push(ceiling);
    }
    let living = id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"})));
    let bath = id(&run(&mut s, "room", json!({"point": [6000, 3000], "name": "Bath"})));
    run(&mut s, "renovation", json!({"status": "demolished", "ids": [wall, living, bath]}));
    run(&mut s, "phase", json!({"now": "New Construction"}));
    let united = id(&run(&mut s, "room", json!({"point": [4000, 3000], "name": "Living new"})));
    run(
        &mut s,
        "room_finishes",
        json!({"id": united, "phase": "New Construction",
        "edits": [{"element": ceilings[0], "surface": "ceiling", "layers": [
            {"function": "structure", "material": "Concrete", "thickness": 100},
            {"function": "finish", "material": "Ceramic tile", "thickness": 10},
        ]}]}),
    );
    let xs = long_verticals(&s, &ceilings);
    assert!(!at_face(&xs), "no line at the demolished wall's faces in New Construction: {xs:?}");
    assert!(outer(&xs), "the ceiling's outer perimeter stands in New Construction: {xs:?}");
    let view = level_of(&s);
    for phase in ["Existing", "Demolition"] {
        run(&mut s, "graphics", json!({"view": view, "phase": phase}));
        let xs = long_verticals(&s, &ceilings);
        assert!(at_face(&xs), "the wall limits in {phase}, its faces drawn: {xs:?}");
    }

    // The old snapshot variant: one ceiling whole in outline, its snapshot
    // still the two parts the demolished wall divided it into, written
    // back as the file saved it. The plan reads the one division, as the
    // floor plan does, for the original boundary as for the cells: no
    // line at the old faces, the outer perimeter whole.
    let mut s = Session::new();
    run(&mut s, "room_area", json!({"at": "finish"}));
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let wall = id(&run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "type": "Interior - 100mm"})));
    let ceiling = id(&run(&mut s, "ceiling", json!({"boundary": [[100, 100], [7900, 100], [7900, 5900], [100, 5900]], "offset": 2600})));
    let living = id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"})));
    let bath = id(&run(&mut s, "room", json!({"point": [6000, 3000], "name": "Bath"})));
    run(&mut s, "room_outline", json!({"id": ceiling, "phase": "Existing", "regions": true}));
    let old_snapshot = match s.model.elements.get(ceiling) {
        Some(Element::Ceiling(c)) => c.outlines.iter().find(|x| x.phase == "Existing").cloned(),
        _ => None,
    };
    run(&mut s, "renovation", json!({"status": "demolished", "ids": [wall, living, bath]}));
    run(&mut s, "phase", json!({"now": "New Construction"}));
    id(&run(&mut s, "room", json!({"point": [4000, 3000], "name": "Living new"})));
    if let Some(snapshot) = old_snapshot {
        let m = s.model_mut();
        if let Some(Element::Ceiling(c)) = m.elements.get_mut(ceiling) {
            c.outlines.retain(|x| x.phase == "Existing");
            let mut snapshot = snapshot;
            snapshot.phase = "New Construction".into();
            c.outlines.push(snapshot);
        }
    }
    let xs = long_verticals(&s, &[ceiling]);
    assert!(!at_face(&xs), "the old snapshot draws no line at the old faces: {xs:?}");
    assert!(outer(&xs), "the old snapshot keeps the outer perimeter: {xs:?}");
}

/// The room's boundary area in `phase`, m², on the project's measure (the
/// centre lines unless set): one space of the 8 x 4 m box below is
/// 4.0 x 4.0 m, both joined near the whole 32 m² less the partition's body.
fn room_area_m2(s: &Session, room: u64, phase: &str) -> f64 {
    crate::room_outline::room_boundary(&s.model, room, phase).expect("the room closes").area() / 1e6
}

/// Two 4 x 4 m spaces in an 8 x 4 m box, a partition between them, one floor
/// over the whole, a room each side, and a leaf door of `old_width` in the
/// partition. Returns the floor, the west room and the door.
fn two_spaces(s: &mut Session, old_width: u64) -> (u64, u64, u64) {
    run(s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 4000], [0, 4000]], "closed": true}));
    run(s, "wall", json!({"points": [[4000, 0], [4000, 4000]], "type": "Interior - 100mm"}));
    let floor = id(&run(s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 4000], [0, 4000]]})));
    run(s, "type", json!({"category": "door", "name": "Antiga", "width": old_width, "height": 2100, "operation": "swing"}));
    let door = id(&run(s, "door", json!({"at": [4000, 2000], "type": "Antiga"})));
    let room = id(&run(s, "room", json!({"point": [2000, 2000], "name": "Quarto"})));
    id(&run(s, "room", json!({"point": [6000, 2000], "name": "Sala"})));
    (floor, room, door)
}

/// A substitute leaf door of `width` in the same vão of the same host wall,
/// made in New Construction; `no_leaf` marks Aperture (Opening) yes.
fn substitute(s: &mut Session, width: u64, no_leaf: bool) -> u64 {
    run(s, "type", json!({"category": "door", "name": "Nova", "width": width, "height": 2100, "operation": "swing"}));
    let door = id(&run(s, "door", json!({"at": [4000, 2000], "type": "Nova", "no_leaf": no_leaf})));
    run(s, "modify", json!({"id": door, "params": {"Phase Created": "New Construction"}}));
    door
}

#[test]
fn a_demolished_door_replaced_in_the_same_vao_divides_again_in_new_construction() {
    // The CasaV2 pairs: the old leaf demolished in Demolition, a new leaf
    // standing in the same vão of the same wall from New Construction. The
    // demolished door's passage must not cut through the substitute: the
    // bedroom is its own 4 x 4 m in New Construction, joined only in
    // Demolition, between the demolition and the new leaf.
    let mut s = Session::new();
    let (floor, room, old) = two_spaces(&mut s, 900);
    near(&json!(room_area_m2(&s, room, "Existing")), 16.0);
    run(&mut s, "room_outline", json!({"id": floor, "phase": "Existing", "regions": true}));
    assert_eq!(regions(&mut s, floor, "Existing").len(), 2);
    run(&mut s, "modify", json!({"id": old, "params": {"Phase Demolished": "Demolition"}}));
    assert!(room_area_m2(&s, room, "Demolition") > 28.0, "demolished and not yet replaced, the spaces join");
    // The door's own change recuts the snapshot and writes the later
    // phase's: Demolition's division is one joined region, not the two
    // inherited from Existing.
    assert_eq!(outline(&mut s, floor, "Demolition")["snapshot_phase"], "Demolition");
    assert_eq!(regions(&mut s, floor, "Demolition").len(), 1);
    substitute(&mut s, 900, false);
    near(&json!(room_area_m2(&s, room, "New Construction")), 16.0);
    assert!(room_area_m2(&s, room, "Demolition") > 28.0, "the substitute is not made yet in Demolition");
    near(&json!(room_area_m2(&s, room, "Existing")), 16.0);
    assert_eq!(outline(&mut s, floor, "New Construction")["snapshot_phase"], "New Construction");
    assert_eq!(regions(&mut s, floor, "New Construction").len(), 2, "the new leaf divides the floor's cells again");
    assert_eq!(regions(&mut s, floor, "Demolition").len(), 1);
}

#[test]
fn a_narrower_substitute_divides_the_whole_vao() {
    // The old vão is 1200 wide, the substitute leaf 700 centred in it:
    // the leaf in the vão divides whole, whatever its width — the host
    // beside it is solid wall, and a sliver of passage left beside the
    // leaf joined the whole face in a real file. An opening beside the
    // leaf is the designer's to mark Aperture (Opening).
    let mut s = Session::new();
    let (_floor, room, old) = two_spaces(&mut s, 1200);
    run(&mut s, "modify", json!({"id": old, "params": {"Phase Demolished": "Demolition"}}));
    substitute(&mut s, 700, false);
    near(&json!(room_area_m2(&s, room, "New Construction")), 16.0);
    assert!(room_area_m2(&s, room, "Demolition") > 28.0, "between demolition and the substitute, joined");
}

#[test]
fn a_standing_aperture_in_the_demolished_doors_vao_still_joins() {
    // Aperture (Opening) yes standing in the old leaf's vão joins in New
    // Construction, as marked: the subtraction is of a standing leaf, and
    // an aperture has none.
    let mut s = Session::new();
    let (_floor, room, old) = two_spaces(&mut s, 900);
    run(&mut s, "modify", json!({"id": old, "params": {"Phase Demolished": "Demolition"}}));
    substitute(&mut s, 900, true);
    near(&json!(room_area_m2(&s, room, "Existing")), 16.0);
    assert!(room_area_m2(&s, room, "Demolition") > 28.0, "between demolition and the aperture, joined");
    assert!(room_area_m2(&s, room, "New Construction") > 28.0, "Aperture (Opening) yes standing joins");
}

#[test]
fn picking_a_slab_by_a_point_demarcates_only_the_clicked_rooms_cell() {
    // One slab under two rooms, each cell 3850 x 5800 at the finished
    // faces: the point clicked says which room is demarcated. No point,
    // or a point in no room's cell (under the partition), keeps both.
    let mut s = Session::new();
    let (floor, living, bath) = slab(&mut s);
    partition(&mut s);
    let set_at = |s: &Session, at: Option<crate::geom::P2>| crate::room_outline::slab_set(&s.model, floor, "New Construction", at);
    let total = |set: &[(u64, Vec<crate::model::OutlineRegion>)]| {
        set.iter().flat_map(|(_, regions)| regions).map(|region| region.area().max(0.0) / 1e6).sum::<f64>()
    };
    for (point, room) in [(crate::geom::P2(2000.0, 3000.0), living), (crate::geom::P2(6000.0, 3000.0), bath)] {
        let set = set_at(&s, Some(point));
        assert_eq!(set.len(), 1, "the one slab: {set:?}");
        assert_eq!(set[0].0, floor);
        let guid = s.model.elements.guid(room);
        assert!(set[0].1.iter().all(|region| region.room == guid), "only the clicked room's cell: {:?}", set[0].1);
        near(&json!(total(&set)), 22.33);
    }
    for at in [None, Some(crate::geom::P2(4000.0, 3000.0))] {
        let set = set_at(&s, at);
        near(&json!(total(&set)), 44.66);
        let rooms: Vec<_> = set.iter().flat_map(|(_, regions)| regions).filter_map(|region| region.room).collect();
        assert!(rooms.contains(&s.model.elements.guid(living).unwrap()), "both rooms without a clicked cell: {set:?}");
        assert!(rooms.contains(&s.model.elements.guid(bath).unwrap()), "both rooms without a clicked cell: {set:?}");
    }

    // A bathroom floor in two elements is still one set by the point:
    // picking either part demarcates both parts' cells of the room,
    // 7800 x 5800 inside the finished faces together.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let west = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [4000, 0], [4000, 6000], [0, 6000]]})));
    let east = id(&run(&mut s, "floor", json!({"boundary": [[4000, 0], [8000, 0], [8000, 6000], [4000, 6000]]})));
    for floor in [west, east] {
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": wood()}));
    }
    let bath = id(&run(&mut s, "room", json!({"point": [4000, 3000], "name": "Bath"})));
    run(
        &mut s,
        "room_finishes",
        json!({"id": bath, "phase": "Existing",
               "edits": [{"element": west, "surface": "floor", "layers": ceramic()}]}),
    );
    for (piece, point) in [(west, crate::geom::P2(2000.0, 3000.0)), (east, crate::geom::P2(6000.0, 3000.0))] {
        let set = crate::room_outline::slab_set(&s.model, piece, "Existing", Some(point));
        let pieces: Vec<u64> = set.iter().map(|(id, _)| *id).collect();
        assert!(pieces.contains(&west) && pieces.contains(&east), "both parts of the bathroom floor: {set:?}");
        assert!(
            set.iter().flat_map(|(_, regions)| regions).all(|region| region.room == s.model.elements.guid(bath)),
            "only the bathroom's cells: {set:?}"
        );
        near(&json!(total(&set)), 45.24);
    }
}

#[test]
fn a_lower_slab_projected_under_a_room_is_not_its_floor_and_the_tooth_at_its_base_is() {
    // The bedroom over the yard: its own floor on the house level, the
    // wooden tooth drawn on the yard level with its top at the bedroom's
    // base, and the yard slab projected under the whole bedroom a storey
    // below. Only the first two face the room; the yard slab's area is
    // not the bedroom's floor, even where a stale snapshot on it names
    // the bedroom — the cota decides, not the level drawn on.
    let mut s = Session::new();
    run(&mut s, "room_area", json!({"at": "finish"}));
    run(&mut s, "level", json!({"name": "House", "elevation": 2200}));
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "level": "House"}));
    let tooth = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [2000, 0], [2000, 6000], [0, 6000]], "offset": 2200})));
    let own = id(&run(&mut s, "floor", json!({"boundary": [[2000, 0], [8000, 0], [8000, 6000], [2000, 6000]], "level": "House"})));
    let yard = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]})));
    for floor in [tooth, own, yard] {
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": wood()}));
    }
    let room = id(&run(&mut s, "room", json!({"point": [4000, 3000], "name": "Quarto", "level": "House"})));
    // At the finished faces the room is 7800 x 5800: the tooth's cell
    // 1900 x 5800 and the own floor's 5900 x 5800, together the room.
    let floors: Vec<Value> = finishes(&mut s, room, "Existing").into_iter().filter(|x| x["surface"] == "floor").collect();
    assert_eq!(floors.len(), 2, "the tooth and the own floor, not the yard slab: {floors:?}");
    let area_of = |element: u64| {
        floors.iter().find(|x| x["element"] == element).unwrap_or_else(|| panic!("floor {element} listed: {floors:?}"))["area_m2"].clone()
    };
    near(&area_of(tooth), 11.02);
    near(&area_of(own), 34.22);
    assert!(floors.iter().all(|x| x["element"] != yard), "{floors:?}");
    let guid = s.model.elements.guid(room);
    let yard_element = s.model.elements.get(yard).expect("the yard slab stands").clone();
    assert!(
        crate::room_outline::division(&s.model, &yard_element, yard, "Existing").iter().all(|r| r.room != guid),
        "the yard slab's division names no cell of the bedroom"
    );
    assert!(crate::room_outline::surface_regions(&s.model, yard, room, "Existing").is_empty());
    // A stale snapshot on the yard slab naming the bedroom, as an older
    // division left it: no reader counts it as the bedroom's floor again.
    let m = s.model_mut();
    if let Some(Element::Floor(f)) = m.elements.get_mut(yard) {
        f.outlines.push(crate::model::OutlineSnapshot {
            phase: "Existing".into(),
            regions: vec![crate::model::OutlineRegion {
                room: guid,
                boundary: vec![
                    crate::geom::P2(0.0, 0.0),
                    crate::geom::P2(8000.0, 0.0),
                    crate::geom::P2(8000.0, 6000.0),
                    crate::geom::P2(0.0, 6000.0),
                ],
                ..Default::default()
            }],
        });
    }
    assert!(
        crate::room_outline::surface_regions(&s.model, yard, room, "Existing").is_empty(),
        "the stale cell is not lit as the bedroom's"
    );
    let yard_element = s.model.elements.get(yard).expect("the yard slab stands").clone();
    assert!(crate::room_outline::division(&s.model, &yard_element, yard, "Existing").iter().all(|r| r.room != guid));
    let read = crate::room_outline::regions_read(&s.model, &yard_element, yard, Some("Existing")).unwrap_or_default();
    assert!(read.iter().all(|r| r.room != guid), "nor drawn as the bedroom's cell: {read:?}");
    let floors: Vec<Value> = finishes(&mut s, room, "Existing").into_iter().filter(|x| x["surface"] == "floor").collect();
    assert_eq!(floors.len(), 2, "still the tooth and the own floor: {floors:?}");
}

#[test]
fn the_whole_basement_in_existing_and_its_rooms_in_new_construction_in_either_order() {
    // The basement whole as one room in Existing, demolished in
    // Demolition, and its separate rooms in New Construction over the
    // same ground — created in either order. Each phase recognises,
    // draws and counts only its own rooms: in Existing and Demolition
    // the space is the whole basement's, in New Construction the
    // separate rooms', and placing a room in a phase is never blocked
    // by a room of another phase standing in the same place there.
    for inverse in [false, true] {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 4000], [0, 4000]], "closed": true}));
        run(&mut s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 4000], [0, 4000]]}));
        let whole = |s: &mut Session| {
            run(s, "phase", json!({"now": "Existing"}));
            let placed = run(s, "room", json!({"point": [2000, 2000], "name": "Porão"}));
            near(&placed["area_m2"], 32.0);
            assert!(placed.get("warning").is_none(), "inverse {inverse}: the whole basement is free in Existing: {placed}");
            let room = id(&placed);
            run(s, "modify", json!({"id": room, "params": {"Phase Demolished": "Demolition"}}));
            room
        };
        let separate = |s: &mut Session| {
            run(s, "phase", json!({"now": "New Construction"}));
            run(s, "wall", json!({"points": [[4000, 0], [4000, 4000]], "type": "Interior - 100mm"}));
            let mut rooms = Vec::new();
            for (point, name) in [([2000, 2000], "Escritório"), ([6000, 2000], "Atelier")] {
                let placed = run(s, "room", json!({"point": point, "name": name}));
                near(&placed["area_m2"], 16.0);
                assert!(placed.get("warning").is_none(), "inverse {inverse}: {name} is free in New Construction: {placed}");
                rooms.push(id(&placed));
            }
            (rooms[0], rooms[1])
        };
        let (whole_room, (west, east)) = if inverse {
            let whole_room = whole(&mut s);
            (whole_room, separate(&mut s))
        } else {
            let separate = separate(&mut s);
            (whole(&mut s), separate)
        };
        run(&mut s, "phase", json!({"now": null}));

        // Bounded in its own phases alone, never shared with the other
        // phase's room over the same ground.
        let rooms = crate::rooms::Rooms::new(&s.model);
        let element = |room: u64| match s.model.elements.get(room) {
            Some(Element::Room(r)) => r,
            _ => panic!("no room {room}"),
        };
        let bound_area =
            |room: u64, phase: &str| rooms.bound_in_phase(element(room), s.model.room_area, Some(phase)).map(|g| g.area() / 1e6);
        near(&json!(bound_area(whole_room, "Existing").expect("the whole basement bounds Existing")), 32.0);
        near(&json!(bound_area(whole_room, "Demolition").expect("and Demolition, drawn demolished")), 32.0);
        assert_eq!(bound_area(whole_room, "New Construction").err(), Some(crate::model::Unbound::NotEnclosed), "inverse {inverse}");
        for room in [west, east] {
            assert_eq!(bound_area(room, "Existing").err(), Some(crate::model::Unbound::NotEnclosed), "inverse {inverse}");
            assert_eq!(bound_area(room, "Demolition").err(), Some(crate::model::Unbound::NotEnclosed), "inverse {inverse}");
            near(&json!(bound_area(room, "New Construction").expect("the separate room bounds New Construction")), 16.0);
        }
        drop(rooms);

        // The lines a room placed in each phase is found among: the
        // whole basement before the partition's phase, one separate
        // room from it — the placing preview reads the view's phase.
        let level = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Level(_)).then_some(*id)).expect("a level");
        for (phase, want) in [("Existing", 32.0), ("Demolition", 32.0), ("New Construction", 16.0)] {
            let lines = s.model.room_lines_at_phase(level, s.model.room_area, Some(phase));
            let region = crate::geom::region_at(&lines, crate::geom::P2(2000.0, 2000.0), crate::model::TOL).expect("the space closes");
            near(&json!(region.area() / 1e6), want);
        }

        // Counted in its own phase alone: the dialogue's surfaces.
        for (phase, whole_counted, separate_counted) in
            [("Existing", true, false), ("Demolition", true, false), ("New Construction", false, true)]
        {
            assert_eq!(
                !crate::room_outline::room_surfaces(&s.model, whole_room, phase).is_empty(),
                whole_counted,
                "inverse {inverse}: the whole basement in {phase}"
            );
            assert_eq!(
                !crate::room_outline::room_surfaces(&s.model, west, phase).is_empty(),
                separate_counted,
                "inverse {inverse}: the separate room in {phase}"
            );
        }

        // Drawn and pickable in its own phase alone, in each plan.
        for (phase, whole_drawn, separate_drawn) in
            [("Existing", true, false), ("Demolition", true, false), ("New Construction", false, true)]
        {
            run(&mut s, "graphics", json!({"view": 100000, "phase": phase}));
            let owners = crate::render::plan(&s.model, 100000, 1600, 1000).owners;
            assert_eq!(owners.iter().any(|o| *o == Some(whole_room)), whole_drawn, "inverse {inverse}: whole basement in {phase}");
            assert_eq!(owners.iter().any(|o| *o == Some(west)), separate_drawn, "inverse {inverse}: separate room in {phase}");
            assert_eq!(owners.iter().any(|o| *o == Some(east)), separate_drawn, "inverse {inverse}: separate room in {phase}");
        }
    }
}

#[test]
fn a_cell_never_runs_under_a_wall_that_bounds_no_room() {
    // One room on one side, open ground on the other, and a wall between
    // them with Room Bounding off: the room's boundary says nothing about
    // the open side, so the rest used to take the strip under the wall
    // with the ground beyond it, and its finish ran under the wall. The
    // wall standing in the phase cuts the division at its finished
    // faces whatever it bounds: no region covers the wall's body.
    let mut s = Session::new();
    run(&mut s, "room_area", json!({"at": "finish"}));
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 4000], [0, 4000]], "closed": true}));
    let partition = id(&run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 4000]], "type": "Interior - 100mm"})));
    run(&mut s, "modify", json!({"id": partition, "params": {"Room Bounding": false}}));
    let floor = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 4000], [0, 4000]]})));
    let room = id(&run(&mut s, "room", json!({"point": [2000, 2000], "name": "Quarto"})));
    run(&mut s, "room_outline", json!({"id": floor, "phase": "Existing", "regions": true}));
    let read = regions(&mut s, floor, "Existing");
    let covered: f64 = read.iter().map(|r| r["area_m2"].as_f64().unwrap()).sum();
    // The slab is 32 m²; the partition's body (100 x 4000) and the outer
    // walls' strips are no region's, so the regions fall short of it by
    // at least the partition, and none crosses its faces (x 3950..4050).
    assert!(covered < 32.0 - 0.4 + 0.011, "regions cover {covered} m² of 32, the wall's body included");
    let element = s.model.elements.get(floor).expect("the floor");
    let division = crate::room_outline::regions_read(&s.model, element, floor, Some("Existing")).expect("a division");
    for region in &division {
        for q in &region.boundary {
            assert!(q.0 <= 3950.0 + 0.011 || q.0 >= 4050.0 - 0.011 || region.room.is_none(), "a cell vertex under the wall: {q:?}");
        }
        let inside = crate::geom::contains(&region.boundary, crate::geom::P2(4000.0, 2000.0));
        assert!(!inside, "a region covers the partition's body: {region:?}");
    }
    let _ = room;
}

#[test]
fn the_rest_keeps_its_finish_when_the_frontier_moves() {
    // Open ground finished as the rest, then a separator recuts it: the
    // rest is itself by identity, not by the shape it had, so its
    // composition stands on the reading after the recut — losing it
    // left the cell at the element's top while the sill over it rose.
    let mut s = Session::new();
    run(&mut s, "room_area", json!({"at": "finish"}));
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 4000], [0, 4000]], "closed": true}));
    let floor = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 4000], [0, 4000]]})));
    run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": wood()}));
    run(&mut s, "room_separator", json!({"points": [[4000, 0], [4000, 4000]]}));
    let west = id(&run(&mut s, "room", json!({"point": [2000, 2000], "name": "Oeste"})));
    run(&mut s, "room_outline", json!({"id": floor, "phase": "Existing", "room": west, "layers": ceramic()}));
    // A second separator moves the frontier; the room's cell keeps its
    // ceramic on the recalculated division, own composition and all.
    run(&mut s, "room_separator", json!({"points": [[6000, 0], [6000, 4000]]}));
    let element = s.model.elements.get(floor).expect("the floor");
    let division = crate::room_outline::regions_read(&s.model, element, floor, Some("Existing")).expect("a division");
    let guid = s.model.elements.guid(west);
    let cell = division.iter().find(|r| r.room == guid).expect("the room's cell");
    assert!(cell.layers.is_some(), "the cell lost its own composition on the recut: {division:?}");
    assert_eq!(cell.layers.as_ref().unwrap()[0].material, "Ceramic tile");
}

#[test]
fn the_demolished_walls_strip_draws_no_line_before_the_finish_is_reapplied() {
    // Two rooms united by demolishing the partition, the finish not yet
    // reapplied over the united room: the strip where the wall stood is
    // new ground with no composition of its own between cells keeping
    // theirs, and no line stands at the demolished wall's faces — in
    // the internal edges the drawing and the selection marking share.
    let mut s = Session::new();
    let (floor, living, bath) = slab(&mut s);
    let partition = partition(&mut s);
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "room": bath, "layers": ceramic()}));
    run(&mut s, "modify", json!({"id": partition, "params": {"Phase Demolished": "New Construction"}}));
    let element = s.model.elements.get(floor).expect("the floor");
    let division = crate::room_outline::regions_read(&s.model, element, floor, Some("New Construction")).expect("a division");
    let context: Vec<(&Element, &crate::model::OutlineRegion)> = division.iter().map(|r| (element, r)).collect();
    let internal = crate::room_outline::internal_region_edges(&s.model, Some("New Construction"), &context);
    for region in &division {
        let lines = crate::room_outline::lines_outside_internal_edges(&region.boundary, &internal);
        for line in &lines {
            for pair in line.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let on_face = ((a.0 - 3950.0).abs() < 1.0 && (b.0 - 3950.0).abs() < 1.0)
                    || ((a.0 - 4050.0).abs() < 1.0 && (b.0 - 4050.0).abs() < 1.0);
                assert!(!on_face, "a line stands where the demolished partition stood: {a:?} {b:?}");
            }
        }
    }
    let _ = living;
}

#[test]
fn a_unified_room_floor_in_two_overlapping_elements_draws_no_line_between_the_parts() {
    // The bathroom's floor in two elements overlapping in plan, unified by
    // Room Merge & Cut: one part's perimeter runs through the other's cell,
    // and drawn it shows the two elements the one floor was made of. The
    // same finish written on the parts in two sittings, over structures of
    // different thickness, is one finished surface: no line stands inside
    // the room, in the internal edges the drawing, the selection marking
    // and the dialog share. A different finish on one part is a finish
    // change, and its line stands.
    let mut s = Session::new();
    let (floor, _living, bath) = slab(&mut s);
    let strip = id(&run(&mut s, "floor", json!({"boundary": [[5000, 1000], [7000, 1000], [7000, 5000], [5000, 5000]]})));
    run(&mut s, "floor_composition", json!({"id": strip, "phase": "Existing", "layers": wood()}));
    partition(&mut s);
    let ceramic_over = |structure: u64| {
        json!([
            {"function": "finish", "material": "Ceramic tile", "thickness": 10},
            {"function": "structure", "material": "Concrete", "thickness": structure},
        ])
    };
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "room": bath, "layers": ceramic_over(190)}));
    run(&mut s, "room_outline", json!({"id": strip, "phase": "New Construction", "room": bath, "layers": ceramic_over(150)}));
    let guid = s.model.elements.guid(bath);
    let marked = |s: &Session| -> Vec<(f64, f64, f64, f64)> {
        let mut divisions = Vec::new();
        for element_id in [floor, strip] {
            let element = s.model.elements.get(element_id).expect("the floor stands");
            let regions = crate::room_outline::regions_read(&s.model, element, element_id, Some("New Construction")).unwrap_or_default();
            divisions.push((element.clone(), regions.into_iter().filter(|r| r.room == guid).collect::<Vec<_>>()));
        }
        let context: Vec<(&Element, &crate::model::OutlineRegion)> =
            divisions.iter().flat_map(|(e, regions)| regions.iter().map(move |r| (e, r))).collect();
        let internal = crate::room_outline::internal_region_edges(&s.model, Some("New Construction"), &context);
        context
            .iter()
            .flat_map(|(_, region)| crate::room_outline::lines_outside_internal_edges(&region.boundary, &internal))
            .flat_map(|line| line.windows(2).map(|pair| (pair[0].0, pair[0].1, pair[1].0, pair[1].1)).collect::<Vec<_>>())
            .collect()
    };
    let lines = marked(&s);
    // Nothing strictly inside the bathroom's finished faces: the strip's
    // perimeter (x 5000/7000, y 1000/5000) is gone whole.
    for (x0, y0, x1, y1) in &lines {
        let inside = |x: f64, y: f64| x > 4051.0 && x < 7899.0 && y > 101.0 && y < 5899.0;
        assert!(!(inside(*x0, *y0) && inside(*x1, *y1)), "a line stands inside the unified bathroom floor: {x0},{y0} to {x1},{y1}");
    }
    // The room's own perimeter still stands.
    assert!(
        lines.iter().any(|(x0, _, x1, _)| (x0 - 4050.0).abs() < 1.0 && (x1 - 4050.0).abs() < 1.0),
        "the cell perimeter stands: {lines:?}"
    );
    // One part finished differently: the frontier between the finishes is a line again.
    run(&mut s, "room_outline", json!({"id": strip, "phase": "New Construction", "room": bath, "layers": wood()}));
    let lines = marked(&s);
    assert!(
        lines.iter().any(|(x0, y0, x1, y1)| (x0 - 5000.0).abs() < 1.0 && (x1 - 5000.0).abs() < 1.0 && (y1 - y0).abs() > 1000.0),
        "a finish change keeps its line: {lines:?}"
    );
}
