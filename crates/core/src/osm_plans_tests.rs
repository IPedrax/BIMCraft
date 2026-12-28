//! `osm_floor_plans`: what OpenStreetMap maps inside a building made into levels, partitions, doors and rooms.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geo::{Bbox, GeoSource, Reply};
use crate::model::{Element, Id, Room, Wall};

const HOME: (f64, f64) = (-46.6333, -23.5505);

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn refused(s: &mut Session, p: Value) -> String {
    s.execute("osm_floor_plans", &p).expect_err(&format!("osm_floor_plans {p} should be refused"))
}

/// `x` metres east and `y` north of `HOME`, about.
fn at(x: f64, y: f64) -> (f64, f64) {
    (HOME.0 + x * 0.000_009_8, HOME.1 + y * 0.000_009_03)
}

fn way(id: i64, points: &[(f64, f64)], tags: &str) -> String {
    let g: Vec<String> = points.iter().map(|(x, y)| at(*x, *y)).map(|(lon, lat)| format!(r#"{{"lat":{lat},"lon":{lon}}}"#)).collect();
    format!(r#"{{"type":"way","id":{id},"geometry":[{}],"tags":{{{tags}}}}}"#, g.join(","))
}

fn rect(id: i64, x0: f64, y0: f64, x1: f64, y1: f64, tags: &str) -> String {
    way(id, &[(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)], tags)
}

fn node(id: i64, x: f64, y: f64, tags: &str) -> String {
    let (lon, lat) = at(x, y);
    format!(r#"{{"type":"node","id":{id},"lat":{lat},"lon":{lon},"tags":{{{tags}}}}}"#)
}

fn file(elements: &[String]) -> String {
    format!(r#"{{"version":0.6,"elements":[{}]}}"#, elements.join(","))
}

/// A school of two storeys, 20 m by 12 m: on the ground a corridor along the middle with two rooms south of it and one north; upstairs
/// one big room beside a stair that is on both. And a neighbour with nothing in it.
fn school() -> String {
    file(&[
        rect(1, 0.0, 0.0, 20.0, 12.0, r#""building":"school","height":"7","building:levels":"2","name":"Escola""#),
        rect(2, 40.0, 0.0, 50.0, 10.0, r#""building":"yes","height":"6""#),
        way(
            10,
            &[(0.0, 0.0), (8.0, 0.0), (8.0, 5.0), (0.0, 5.0), (0.0, 0.0)],
            r#""indoor":"room","level":"0","ref":"101","name":"Library""#,
        ),
        rect(11, 8.0, 0.0, 20.0, 5.0, r#""indoor":"room","level":"0","ref":"102","room":"class""#),
        rect(12, 0.0, 5.0, 20.0, 7.0, r#""indoor":"corridor","level":"0""#),
        rect(13, 4.0, 7.0, 20.0, 12.0, r#""indoor":"room","level":"0","room":"toilets""#),
        rect(14, 0.0, 7.0, 4.0, 12.0, r#""indoor":"room","level":"0-1","stairs":"yes""#),
        rect(15, 4.0, 0.0, 20.0, 12.0, r#""indoor":"room","level":"1","ref":"201","name":"Hall""#),
        node(20, 5.0, 5.0, r#""door":"hinged","level":"0","width":"0.9""#),
        node(21, 4.0, 9.0, r#""indoor":"door","level":"1","ref":"D7""#),
        node(22, 10.0, 0.0, r#""entrance":"main","door":"yes","level":"0""#),
    ])
}

/// The school in the sweep's project (placed already), and payloads that ask for its floor plans, with what no file should hold.
pub(crate) fn sweep_payloads(s: &mut Session) -> Vec<(&'static str, Value)> {
    run(s, "import_osm", json!({"data": school()}));
    let of = |(id, e): (&Id, &Element)| matches!(e, Element::Mass(m) if m.params.get("OSM Id") == Some(&json!("way/1"))).then_some(*id);
    let mass = s.model.elements.iter().find_map(of).unwrap();
    [
        json!({"ids": [mass], "data": school()}),
        json!({"ids": [mass], "data": file(&[rect(1, 1.0, 1.0, 9.0, 9.0, r#""indoor":"room","level":"-200-200","repeat_on":"1e300""#)]), "storey_height": 20000}),
        json!({"ids": [mass, mass, 1e300], "data": {"elements": [5]}, "storey_height": -1e300, "type": 7, "shell": "x", "replace": 1}),
        json!({"ids": [mass], "path": "/nonexistent/x.osm", "type": "", "storey_height": f64::MAX}),
    ]
    .map(|p| ("osm_floor_plans", p))
    .to_vec()
}

/// A placed project with the school's masses in it, and the school's own.
fn project() -> (Session, Id, Id) {
    let mut s = Session::new();
    crate::geo_tests::locate(&mut s, HOME.0, HOME.1);
    run(&mut s, "import_osm", json!({"data": school()}));
    let of = |s: &Session, osm: &str| {
        s.model.elements.iter().find(|(_, e)| matches!(e, Element::Mass(m) if m.params["OSM Id"] == json!(osm))).map(|(id, _)| *id).unwrap()
    };
    let (a, b) = (of(&s, "way/1"), of(&s, "way/2"));
    (s, a, b)
}

fn rooms(s: &Session) -> Vec<Room> {
    let mut all: Vec<Room> =
        s.model.elements.values().filter_map(|e| if let Element::Room(r) = e { Some(r.clone()) } else { None }).collect();
    all.sort_by(|a, b| (s.model.elevation(a.level), &a.name).partial_cmp(&(s.model.elevation(b.level), &b.name)).unwrap());
    all
}

fn partitions(s: &Session) -> Vec<(Id, Wall)> {
    let ours = |w: &Wall| w.params.contains_key("OSM Floor Plan");
    s.model.elements.iter().filter_map(|(id, e)| if let Element::Wall(w) = e { ours(w).then(|| (*id, w.clone())) } else { None }).collect()
}

fn count(s: &Session, c: &str) -> usize {
    s.model.elements.values().filter(|e| e.category() == c).count()
}

fn area(s: &Session, r: &Room) -> f64 {
    // The model's own: a copy would be a second room in the same space.
    let own = s.model.elements.values().find_map(|e| match e {
        Element::Room(o) if o.number == r.number => Some(o),
        _ => None,
    });
    s.model.room_bound(own.unwrap(), s.model.room_area).unwrap_or_else(|e| panic!("{} is not enclosed: {e:?}", r.name)).area() / 1e6
}

#[test]
fn a_buildings_rooms_corridors_and_doors_become_its_floor_plans() {
    let (mut s, mass, _) = project();
    let r = run(&mut s, "osm_floor_plans", json!({"ids": [mass], "data": school()}));
    assert_eq!((r["rooms"].clone(), r["doors"].clone()), (json!(7), json!(2)), "{r}");
    // The shell was made first: its storeys are 3.5 m, and so are the levels.
    let b = &r["buildings"][0];
    assert_eq!((b["building"].clone(), b["storey_height"].clone()), (json!("way/1"), json!(3500.0)));
    let levels: Vec<f64> = b["levels"].as_array().unwrap().iter().map(|l| s.model.elevation(l["id"].as_u64().unwrap())).collect();
    assert_eq!(levels, [0.0, 3500.0]);
    let all = rooms(&s);
    let named: Vec<(&str, f64)> = all.iter().map(|r| (r.name.as_str(), s.model.elevation(r.level))).collect();
    let expected =
        [("Class", 0.0), ("Corridor", 0.0), ("Library", 0.0), ("Stairs", 0.0), ("Toilets", 0.0), ("Hall", 3500.0), ("Stairs", 3500.0)];
    assert_eq!(named, expected);
    assert_eq!(all[2].number, "101");
    assert_eq!((all[0].params["OSM Room"].clone(), all[0].params["OSM Id"].clone()), (json!("class"), json!("way/11")));
    // Every room is closed, and as big as it is mapped, less its walls: none runs on into the next.
    for (r, mapped) in all.iter().zip([60.0, 40.0, 40.0, 20.0, 80.0, 192.0, 20.0]) {
        let a = area(&s, r);
        assert!(a > mapped * 0.8 && a < mapped * 1.02, "{} is {a:.1} m² of {mapped}", r.name);
    }
    // The partitions are thin, stop under the slab over them, and are not doubled where rooms meet or along the outer walls.
    let walls = partitions(&s);
    assert_eq!(r["walls"], json!(walls.len()));
    assert_eq!(
        walls.len(),
        4 + 2,
        "ground: two along the corridor, two across, ...: {:?}",
        walls.iter().map(|(_, w)| (w.start, w.end)).collect::<Vec<_>>()
    );
    assert!(walls.iter().all(|(_, w)| w.type_name == "Interior - 100mm" && w.height == 3300.0));
    // A door inside is in a partition; the one on the outline is the shell's.
    let doors: Vec<_> = s.model.elements.values().filter_map(|e| if let Element::Door(d) = e { Some(d) } else { None }).collect();
    let inside: Vec<_> = doors.iter().filter(|d| d.params.contains_key("OSM Floor Plan")).collect();
    assert_eq!((doors.len(), inside.len()), (3, 2));
    assert!(inside.iter().all(|d| walls.iter().any(|(id, _)| s.model.guid(*id) == d.host)));
    assert!(inside.iter().any(|d| d.mark == "D7" && d.params["OSM Id"] == json!("node/21")));
    assert!(r["attribution"].as_str().unwrap().contains("OpenStreetMap"));
    // One step back takes it all away.
    run(&mut s, "undo", json!({}));
    assert_eq!((count(&s, "room"), count(&s, "wall"), count(&s, "door")), (0, 0, 0));
}

#[test]
fn a_building_with_nothing_mapped_in_it_is_refused_and_left_as_it_was() {
    let (mut s, _, other) = project();
    let before = s.model.elements.len();
    assert!(refused(&mut s, json!({"ids": [other], "data": school()})).contains("no rooms mapped"));
    assert_eq!(s.model.elements.len(), before);
    let own = run(&mut s, "mass", json!({"boundary": [[0, 0], [5000, 0], [5000, 5000]], "height": 3000}))["id"].clone();
    assert!(refused(&mut s, json!({"ids": [own], "data": school()})).contains("OpenStreetMap"));
    assert!(refused(&mut s, json!({"ids": []})).contains("required"));
}

#[test]
fn plans_are_made_once_and_again_only_when_asked_to() {
    let (mut s, mass, _) = project();
    run(&mut s, "osm_floor_plans", json!({"ids": [mass], "data": school()}));
    let made = |s: &Session| ["room", "wall", "door", "level", "roomseparator", "floor"].map(|c| count(s, c));
    let first = made(&s);
    assert!(refused(&mut s, json!({"ids": [mass], "data": school()})).contains("replace"));
    let r = run(&mut s, "osm_floor_plans", json!({"ids": [mass], "data": school(), "replace": true}));
    assert!(r["removed"].as_u64().unwrap() > 0);
    assert_eq!(made(&s), first);
}

#[test]
fn without_a_shell_the_rooms_have_walls_all_round() {
    let (mut s, mass, _) = project();
    let r = run(&mut s, "osm_floor_plans", json!({"ids": [mass], "data": school(), "shell": false, "storey_height": 4000}));
    assert_eq!((count(&s, "floor"), count(&s, "roof")), (0, 0));
    assert_eq!(r["buildings"][0]["storey_height"], json!(4000.0));
    for room in rooms(&s) {
        assert!(area(&s, &room) > 10.0);
    }
    // A corridor is walled where nothing is beside it.
    assert_eq!(count(&s, "roomseparator"), 0, "{r}");
}

#[test]
fn passages_columns_open_areas_and_signed_storeys_are_made_as_mapped() {
    let (mut s, mass, _) = project();
    let data = file(&[
        rect(9, 0.0, 0.0, 20.0, 12.0, r#""indoor":"level","level":"0","level:ref":"LG""#),
        rect(9001, 0.0, 0.0, 20.0, 12.0, r#""indoor":"level","level":"1","name":"Mezzanine""#),
        rect(10, 0.0, 0.0, 10.0, 12.0, r#""indoor":"room","level":"1","name":"A""#),
        rect(11, 10.0, 0.0, 20.0, 6.0, r#""indoor":"corridor","level":"1""#),
        rect(12, 10.0, 6.0, 20.0, 12.0, r#""indoor":"area","level":"1","name":"Lounge""#),
        rect(13, 14.0, 3.0, 14.4, 3.4, r#""indoor":"column","level":"1""#),
        node(14, 16.0, 9.0, r#""indoor":"column","level":"-1-1","width":"0.5""#),
        node(15, 10.0, 3.0, r#""door":"no","level":"1","width":"1.5""#),
    ]);
    let r = run(&mut s, "osm_floor_plans", json!({"ids": [mass], "data": data}));
    let b = &r["buildings"][0];
    assert_eq!((b["passages"].clone(), b["doors"].clone(), b["columns"].clone()), (json!(1), json!(0), json!(4)), "{r}");
    assert_eq!((count(&s, "roomseparator"), count(&s, "column")), (1, 4), "a line between the corridor and the lounge");
    let names: Vec<&str> = b["levels"].as_array().unwrap().iter().map(|l| l["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Level -1", "Level 1", "Mezzanine"], "the project's own level at the ground keeps its name");
    let walls = partitions(&s);
    let [(_, w)] = walls.as_slice() else { panic!("one partition: {walls:?}") };
    assert!(!w.profile.is_empty(), "the passage is cut in it");
    for room in rooms(&s) {
        assert!(area(&s, &room) > 50.0, "{} is still bounded", room.name);
    }
}

#[test]
fn the_rooms_at_the_inner_corner_of_an_l_are_enclosed_and_no_partition_is_in_an_outer_wall() {
    let mut s = Session::new();
    crate::geo_tests::locate(&mut s, HOME.0, HOME.1);
    let l = [(0.0, 0.0), (20.0, 0.0), (20.0, 6.0), (12.0, 6.0), (12.0, 14.0), (0.0, 14.0), (0.0, 0.0)];
    let tags = r#""building":"school","height":"6","building:levels":"2""#;
    let data = file(&[
        way(1, &l, tags),
        rect(10, 0.0, 0.0, 12.0, 14.0, r#""indoor":"area","level":"0","name":"Hall""#),
        rect(11, 12.0, 0.0, 20.0, 6.0, r#""indoor":"room","level":"0-1","name":"Office""#),
        rect(12, 0.0, 0.0, 12.0, 14.0, r#""indoor":"room","level":"1","name":"Lab""#),
    ]);
    let made = run(&mut s, "import_osm", json!({"data": data}));
    let r = run(&mut s, "osm_floor_plans", json!({"ids": made["ids"], "data": data}));
    assert_eq!(r["notes"], json!([]), "every room is enclosed");
    let walls = partitions(&s);
    assert_eq!(walls.len(), 2, "the one between them, on each storey");
    for (_, w) in &walls {
        assert!((w.start.dist(w.end) - 6000.0).abs() < 200.0, "it stops at the corner: {}", w.start.dist(w.end));
    }
    for at in ["centre", "finish"] {
        run(&mut s, "room_area", json!({"at": at}));
        assert!(rooms(&s).iter().all(|r| area(&s, r) > 40.0), "at the walls' {at}");
    }
    assert!(walls.iter().all(|(_, w)| !w.join), "the outer walls keep their corner");
}

/// A fetcher that keeps what it was asked.
struct Fake(Mutex<Vec<(Bbox, String)>>);

impl GeoSource for Fake {
    fn overpass(&self, bbox: &Bbox, query: &str) -> Result<Reply, String> {
        self.0.lock().unwrap().push((*bbox, query.to_string()));
        Ok(Reply { text: school(), cached: false })
    }

    fn attribution(&self, _: &str) -> String {
        "Data (c) OpenStreetMap contributors (fetched)".into()
    }
}

#[test]
fn with_no_file_the_building_and_no_more_is_fetched() {
    let (mut s, mass, _) = project();
    assert!(refused(&mut s, json!({"ids": [mass]})).contains("no network access"));
    let fake = Arc::new(Fake(Mutex::default()));
    s.geo = Some(fake.clone());
    let r = run(&mut s, "osm_floor_plans", json!({"ids": [mass]}));
    assert_eq!(r["attribution"], json!("Data (c) OpenStreetMap contributors (fetched)"));
    let asked = fake.0.lock().unwrap().clone();
    let [(bbox, query)] = asked.as_slice() else { panic!("asked once: {asked:?}") };
    assert_eq!(*bbox, crate::geo::floor_plans_bbox(&s.model, &[mass]).unwrap());
    assert!(bbox.area_km2() < 0.003, "the building's own ground: {} km²", bbox.area_km2());
    assert!(query.contains("way[\"indoor\"]") && !query.contains("way[\"building\"]"), "{query}");
}

#[test]
fn hostile_indoor_data_is_left_out_and_never_a_crash() {
    let (mut s, mass, _) = project();
    let odd = file(&[
        rect(10, 1.0, 1.0, 9.0, 9.0, r#""indoor":"room","level":"0;1e999;-99999;x","ref":"","name":"A""#),
        rect(11, 1.0, 1.0, 9.0, 9.0, r#""indoor":"room","level":"0","name":"The same again""#),
        way(12, &[(1.0, 1.0), (2.0, 2.0)], r#""indoor":"room","level":"0""#),
        way(13, &[(1.0, 1.0)], r#""indoor":"wall","level":"0""#),
        way(14, &[(3.0, 3.0), (3.0, 3.0), (3.0, 3.001)], r#""indoor":"wall""#),
        way(15, &[(0.0, 0.0), (9.0, 9.0), (9.0, 0.0), (0.0, 9.0), (0.0, 0.0)], r#""indoor":"room""#),
        r#"{"type":"way","id":16,"nodes":[1,2,3],"tags":{"indoor":"room"}}"#.into(),
        r#"{"type":"relation","id":17,"members":[],"tags":{"indoor":"room","type":"multipolygon"}}"#.into(),
        node(20, 1.0, 5.0, r#""door":"yes","width":"1e999","level":"é""#),
    ]);
    let r = run(&mut s, "osm_floor_plans", json!({"ids": [mass], "data": odd}));
    assert_eq!(r["skipped"], json!(5), "{r}");
    assert!(r["notes"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().contains("already in this space")), "{r}");
    assert!(r["notes"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().contains("no storey")), "{r}");
    for bad in [json!("x"), json!(5), json!([]), json!({"elements": 1})] {
        refused(&mut s, json!({"ids": [mass], "data": bad, "replace": true}));
    }
}
