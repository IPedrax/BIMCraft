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
        json!({"ids": [mass], "data": file(&[node(1, 5.0, 0.0, r#""window":"yes","level":"-200-200","window:width":"1e300""#)]), "windows": 7}),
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
fn a_building_of_many_parts_is_one_building_and_only_so_many_are_taken() {
    let most = crate::geo::MAX_PLANNED as i64;
    let mut parts = vec![rect(1, 0.0, 0.0, 60.0, 10.0, r#""building":"yes","height":"6""#)];
    parts.extend((0..most + 10).map(|i| {
        let x = i as f64 * 2.0;
        rect(100 + i, x, 0.0, x + 2.0, 10.0, r#""building:part":"yes","height":"6""#)
    }));
    let mut s = Session::new();
    crate::geo_tests::locate(&mut s, HOME.0, HOME.1);
    let ids = run(&mut s, "import_osm", json!({"data": file(&parts)}))["ids"].clone();
    assert_eq!(ids.as_array().unwrap().len() as i64, most + 10, "a mass for each part");
    let inside = rect(200, 2.0, 2.0, 8.0, 8.0, r#""indoor":"room","level":"0""#);
    let r = run(&mut s, "osm_floor_plans", json!({"ids": ids, "data": file(&[inside])}));
    assert_eq!((r["buildings"].as_array().unwrap().len(), r["rooms"].clone()), (1, json!(1)));

    let houses: Vec<String> =
        (0..=most).map(|i| rect(i + 1, i as f64 * 20.0, 0.0, i as f64 * 20.0 + 10.0, 10.0, r#""building":"yes""#)).collect();
    let mut s = Session::new();
    crate::geo_tests::locate(&mut s, HOME.0, HOME.1);
    let ids = run(&mut s, "import_osm", json!({"data": file(&houses)}))["ids"].clone();
    assert!(refused(&mut s, json!({"ids": ids, "data": school()})).contains(&format!("more than {most} buildings")));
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

fn windows(s: &Session) -> Vec<(Id, crate::model::Opening)> {
    s.model.elements.iter().filter_map(|(id, e)| if let Element::Window(o) = e { Some((*id, o.clone())) } else { None }).collect()
}

#[test]
fn windows_are_cut_where_they_are_mapped_in_outer_walls_and_partitions() {
    let (mut s, mass, _) = project();
    let data = file(&[
        rect(10, 0.0, 0.0, 10.0, 12.0, r#""indoor":"room","level":"0-1","name":"A""#),
        rect(11, 10.0, 0.0, 20.0, 12.0, r#""indoor":"room","level":"0-1","name":"B""#),
        // The same place on both storeys, its size and sill as tagged; one inside; one that says nothing of itself.
        node(30, 5.0, 0.0, r#""window":"yes","level":"0-1","window:width":"1.8","window:height":"1.2","window:breast":"1","ref":"W1""#),
        node(31, 10.0, 6.0, r#""window":"yes","level":"1","window:width":"0.8","window:shape":"circle""#),
        node(32, 15.0, 12.0, r#""window":"yes""#),
        // Not windows of a wall, a door with glass, one over another, one with no wall near it, and the neighbour's.
        node(33, 14.0, 0.0, r#""window":"no","level":"0""#),
        node(34, 16.0, 0.0, r#""window":"skylight","level":"0""#),
        node(35, 10.0, 3.0, r#""window":"yes","door":"hinged","level":"0""#),
        node(36, 5.5, 0.0, r#""window":"yes","level":"0""#),
        node(37, 5.0, 6.0, r#""window":"yes","level":"0""#),
        node(38, 45.0, 0.0, r#""window":"yes","level":"0""#),
    ]);
    let r = run(&mut s, "osm_floor_plans", json!({"ids": [mass], "data": data}));
    assert_eq!((r["windows"].clone(), r["buildings"][0]["windows"].clone(), r["doors"].clone()), (json!(4), json!(4), json!(1)), "{r}");
    let all = windows(&s);
    let of = |osm: &str| all.iter().filter(|(_, o)| o.params["OSM Id"] == json!(osm)).map(|(id, _)| *id).collect::<Vec<_>>();
    let told = |id: Id| {
        let e = s.model.elements.get(id).unwrap();
        let t = s.model.opening_type(e).unwrap();
        (s.model.elevation(s.model.level_of(e).unwrap()), s.model.sill_height(e).round(), t.width, t.height)
    };
    let mut both: Vec<_> = of("node/30").into_iter().map(told).collect();
    both.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(both, [(0.0, 1000.0, 1800.0, 1200.0), (3500.0, 1000.0, 1800.0, 1200.0)]);
    // Where nothing says: a metre wide, half a storey high, three tenths of one off the floor, on the ground floor.
    assert_eq!(of("node/32").into_iter().map(told).collect::<Vec<_>>(), [(0.0, 1050.0, 1000.0, 1750.0)]);
    // The one inside is in the partition, and the others in the shell's walls, where they are mapped.
    let [inside] = of("node/31")[..] else { panic!("one: {all:?}") };
    let host = |id: Id| all.iter().find(|(i, _)| *i == id).map(|(_, o)| o.host).unwrap();
    assert!(partitions(&s).iter().any(|(id, _)| s.model.guid(*id) == host(inside)));
    for id in of("node/30") {
        let (_, o) = all.iter().find(|(i, _)| *i == id).unwrap();
        let w = s.model.wall(o.host).unwrap();
        assert!(!w.params.contains_key("OSM Floor Plan"));
        let at = w.start + (w.end - w.start).unit() * o.offset;
        assert!((at.0 - s.model.wall(host(inside)).unwrap().start.0 + 5000.0).abs() < 100.0, "five metres west of the partition: {at:?}");
    }
    let notes = r["notes"].to_string();
    for part in [
        "node/31 on storey 1 is `circle`",
        "node/36 on storey 0 has no window: it overlaps",
        "node/37 on storey 0 has no window: no straight wall",
    ] {
        assert!(notes.contains(part), "{part}: {notes}");
    }
    assert!(!notes.contains("node/38"), "the neighbour's is its own: {notes}");
    // Made again, there are as many; not asked for, none.
    run(&mut s, "osm_floor_plans", json!({"ids": [mass], "data": data, "replace": true}));
    assert_eq!(windows(&s).len(), 4);
    run(&mut s, "osm_floor_plans", json!({"ids": [mass], "data": data, "replace": true, "windows": false}));
    assert_eq!(windows(&s).len(), 0);
}

#[test]
fn a_building_with_only_its_windows_mapped_gets_a_shell_with_them() {
    let (mut s, _, other) = project();
    let odd = r#""window":"yes","level":"0","window:width":"1e999","window:height":"-3","window:breast":"tall""#;
    let data = file(&[
        node(30, 45.0, 0.0, odd),
        node(31, 50.0, 0.0, r#""window":"yes","level":"0","window:height":"9","window:breast":"5""#),
        node(32, 45.0, 10.0, r#""window":"yes","level":"0","window:breast":"5.95""#),
    ]);
    let r = run(&mut s, "osm_floor_plans", json!({"ids": [other], "data": data}));
    assert_eq!((r["windows"].clone(), r["rooms"].clone()), (json!(2), json!(0)), "{r}");
    // One mapped at a corner stands clear of it, and one too tall stops at the wall's top.
    let tall = windows(&s).into_iter().find(|(_, o)| o.params["OSM Id"] == json!("node/31")).unwrap().0;
    let e = s.model.elements.get(tall).unwrap();
    assert!((900.0..=1000.0).contains(&s.model.opening_type(e).unwrap().height), "{:?}", s.model.opening_type(e));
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

/// A building moved, turned, mirrored or scaled since it was imported has its rooms and its doors where it stands, and what is fetched
/// for it is asked for where it is mapped.
#[test]
fn a_building_moved_since_its_import_gets_its_floor_plans_where_it_stands() {
    use crate::geom::P2;
    type Motion = (&'static str, Value, fn(P2) -> P2);
    let motions: [Motion; 5] = [
        ("move", json!({"by": [30000, -7000]}), |p| p + P2(30000.0, -7000.0)),
        ("rotate", json!({"about": [0, 0], "angle": 90}), |p| P2(-p.1, p.0)),
        ("rotate", json!({"about": [0, 0], "angle": 180}), |p| P2(-p.0, -p.1)),
        ("mirror", json!({"axis": [[0, 0], [0, 1000]], "copy": false}), |p| P2(-p.0, p.1)),
        ("scale_elements", json!({"about": [0, 0], "factor": 1.25}), |p| p * 1.25),
    ];
    let (mut s, mass, _) = project();
    let mapped = crate::geo::floor_plans_bbox(&s.model, &[mass]).unwrap().as_array();
    let made = run(&mut s, "osm_floor_plans", json!({"ids": [mass], "data": school()}));
    let was = rooms(&s);
    let doors = |s: &Session| -> Vec<P2> {
        let mut all: Vec<P2> = Vec::new();
        for e in s.model.elements.values() {
            if let Element::Door(d) = e
                && d.params.contains_key("OSM Floor Plan")
            {
                let w = s.model.wall(d.host).unwrap();
                all.push(w.start + (w.end - w.start).unit() * d.offset);
            }
        }
        all
    };
    let doors_were = doors(&s);
    for (what, p, to) in motions {
        let (mut s, mass, _) = project();
        let mut p = p.clone();
        p["ids"] = json!([mass]);
        run(&mut s, what, p);
        let asks = crate::geo::floor_plans_bbox(&s.model, &[mass]).unwrap().as_array();
        assert!(asks.iter().zip(mapped).all(|(a, b)| (a - b).abs() < 1e-7), "{what}: {asks:?} for {mapped:?}");
        let r = run(&mut s, "osm_floor_plans", json!({"ids": [mass], "data": school()}));
        for k in ["rooms", "doors", "walls", "elsewhere"] {
            assert_eq!(r[k], made[k], "{what}: {k}, {}", r["notes"]);
        }
        for (now, then) in rooms(&s).iter().zip(&was) {
            assert_eq!(now.name, then.name);
            // Its point may be any inside it: the same room is round where the old one's comes to.
            let own = s.model.elements.values().find_map(|e| match e {
                Element::Room(o) if o.number == now.number => Some(o),
                _ => None,
            });
            let bound = s.model.room_bound(own.unwrap(), s.model.room_area).unwrap();
            assert!(crate::geom::contains(&bound.outer, to(then.point)), "{what}: {} is at {:?}", now.name, now.point);
        }
        let doors_are = doors(&s);
        for at in &doors_were {
            let near = doors_are.iter().map(|q| q.dist(to(*at))).fold(f64::MAX, f64::min);
            assert!(near < 60.0, "{what}: a door is {near:.0} mm off");
        }
        assert_eq!(s.model.check(), Ok(()));
    }
}

#[test]
fn where_a_changed_buildings_rooms_go_is_told_or_refused_and_one_that_says_nothing_is_where_it_is_mapped() {
    let widen = |s: &mut Session, mass: Id, by: f64| {
        let Some(Element::Mass(ms)) = s.model.elements.get(mass) else { panic!("a mass") };
        // Its far end drawn out: no turn or scale of what it was.
        let far = ms.boundary.iter().map(|p| p.0).fold(f64::MIN, f64::max);
        let ring: Vec<[f64; 2]> = ms.boundary.iter().map(|p| [if (p.0 - far).abs() < 1000.0 { p.0 + by } else { p.0 }, p.1]).collect();
        run(s, "modify", json!({"id": mass, "boundary": ring}));
    };
    // Widened where it stands, its rooms are where they were.
    let (mut s, mass, _) = project();
    widen(&mut s, mass, 2000.0);
    assert_eq!(run(&mut s, "osm_floor_plans", json!({"ids": [mass], "data": school()}))["rooms"], json!(7));
    // Moved too, there is no telling.
    let (mut s, mass, _) = project();
    widen(&mut s, mass, 2000.0);
    run(&mut s, "move", json!({"ids": [mass], "by": [60000, 0]}));
    let why = refused(&mut s, json!({"ids": [mass], "data": school()}));
    assert!(why.contains("way/1 was moved and its footprint changed"), "{why}");
    // Imported again, it is where it is mapped, and says so.
    run(&mut s, "import_osm", json!({"data": school()}));
    assert_eq!(run(&mut s, "osm_floor_plans", json!({"ids": [mass], "data": school()}))["rooms"], json!(7));
    // One from before a mass kept its place, and one whose place no import wrote.
    for text in [Value::Null, json!("0 1e999 2; x; 3"), json!("99999999999999999999 1 1; 1 1 1; 2 2 2"), json!("0 0 0; 1 0 0; 2 0 0")] {
        let (mut s, mass, _) = project();
        run(&mut s, "modify", json!({"id": mass, "params": {"OSM Place": text}}));
        let r = s.execute("osm_floor_plans", &json!({"ids": [mass], "data": school()}));
        assert!(r.is_ok() || r.as_ref().is_err_and(|e| e.contains("import it again")), "{text}: {r:?}");
        run(&mut s, "mirror", json!({"ids": [mass], "axis": [[0, 0], [0, 1000]], "copy": false}));
    }
}
