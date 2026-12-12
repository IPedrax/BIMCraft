//! `import_osm`: buildings from an OpenStreetMap file made into masses on the ground, through `Session::execute`.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::Element;

const HOME: (f64, f64) = (-46.6333, -23.5505);

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn refused(s: &mut Session, p: Value) -> String {
    s.execute("import_osm", &p).expect_err(&format!("import_osm {p} should be refused"))
}

/// A project whose site is at `HOME`, on WGS 84's UTM zone there.
fn placed() -> Session {
    let mut s = Session::new();
    let name = s.model.coordinates.active.clone();
    let crs = format!("EPSG:{}", crate::geo::utm_epsg(HOME.0, HOME.1));
    run(&mut s, "location", json!({"name": name, "crs": crs, "latitude": HOME.1, "longitude": HOME.0}));
    s
}

/// The site's projector.
fn projector(s: &Session) -> crate::geo::Projector {
    crate::geo::Projector::of(&s.model).unwrap()
}

/// A square about `size` metres across with its corner at `HOME` moved by (`east`, `north`) degrees, closed.
fn square(east: f64, north: f64, size: f64) -> Vec<(f64, f64)> {
    let (lon, lat) = (HOME.0 + east, HOME.1 + north);
    let (dx, dy) = (size * 0.000_01, size * 0.000_009);
    vec![(lon, lat), (lon + dx, lat), (lon + dx, lat + dy), (lon, lat + dy), (lon, lat)]
}

fn geometry(points: &[(f64, f64)]) -> String {
    points.iter().map(|(lon, lat)| format!(r#"{{"lat":{lat},"lon":{lon}}}"#)).collect::<Vec<_>>().join(",")
}

fn way(id: i64, points: &[(f64, f64)], tags: &str) -> String {
    format!(r#"{{"type":"way","id":{id},"geometry":[{}],"tags":{{{tags}}}}}"#, geometry(points))
}

fn file(elements: &[String]) -> String {
    format!(r#"{{"version":0.6,"elements":[{}]}}"#, elements.join(","))
}

fn masses(s: &Session) -> Vec<(u64, crate::model::Mass)> {
    s.model.elements.iter().filter_map(|(id, e)| if let Element::Mass(m) = e { Some((*id, m.clone())) } else { None }).collect()
}

fn osm_id(m: &crate::model::Mass) -> String {
    m.params.get("OSM Id").and_then(Value::as_str).unwrap_or_default().to_string()
}

fn two_houses() -> String {
    file(&[
        way(1, &square(0.0, 0.0, 20.0), r#""building":"house","height":"12","name":"Casa""#),
        way(2, &square(0.0005, 0.0, 30.0), r#""building":"yes","building:levels":"3""#),
    ])
}

#[test]
fn buildings_become_masses_with_their_heights_and_their_osm_ids() {
    let mut s = placed();
    let r = run(&mut s, "import_osm", json!({"data": two_houses()}));
    assert_eq!((r["made"].clone(), r["updated"].clone(), r["skipped"].clone()), (json!(2), json!(0), json!(0)), "{r}");
    let all = masses(&s);
    assert_eq!(all.len(), 2);
    let (_, house) = all.iter().find(|(_, m)| osm_id(m) == "way/1").unwrap();
    assert_eq!((house.name.as_str(), house.height, house.base_offset), ("Casa", 12000.0, 0.0));
    assert_eq!(house.params.get("OSM Building"), Some(&json!("house")));
    let area = crate::geom::area(&house.footprint());
    assert!((380e6..430e6).contains(&area), "20 m by 20 m, about: {area} mm²");
    // North east of the origin, which is where the site is. The project's axes are the map grid's (upstream's convention: project
    // north is grid north unless the site is turned), here about 0.65 degrees off true north, so a corner north of another is a
    // little west of it.
    assert!(house.footprint().iter().all(|p| p.0 > -500.0 && p.1 > -500.0), "from the origin, which is where the site is");
    let (_, other) = all.iter().find(|(_, m)| osm_id(m) == "way/2").unwrap();
    assert_eq!(other.height, 9000.0, "three levels of 3 m");
    assert_eq!(other.name, "way/2", "named for its id when the file names it nothing");
    assert!(r["attribution"].as_str().unwrap().contains("OpenStreetMap"));
    // The parameters it declared are text parameters of masses, and the project still checks.
    assert_eq!(s.model.parameters["OSM Id"].categories, ["mass"]);
}

#[test]
fn a_part_lifted_off_the_ground_stands_on_its_min_height() {
    let mut s = placed();
    let data = file(&[way(1, &square(0.0, 0.0, 20.0), r#""building:part":"yes","height":"20","min_height":"8""#)]);
    run(&mut s, "import_osm", json!({"data": data, "parts": true}));
    let (_, m) = masses(&s).remove(0);
    assert_eq!((m.base_offset, m.height), (8000.0, 12000.0), "from 8 m up to 20 m");
}

#[test]
fn importing_again_updates_the_masses_in_place_and_leaves_the_rest() {
    let mut s = placed();
    run(&mut s, "import_osm", json!({"data": two_houses()}));
    let (id, guid) = {
        let (id, _) = masses(&s).into_iter().find(|(_, m)| osm_id(m) == "way/1").unwrap();
        (id, s.model.guid(id))
    };
    // Someone's own parameter on it, and a mass of their own.
    run(&mut s, "parameter", json!({"name": "Owner", "kind": "text", "categories": ["mass"]}));
    run(&mut s, "modify", json!({"ids": [id], "params": {"Owner": "Ana"}}));
    let own = run(&mut s, "mass", json!({"boundary": [[100000, 100000], [110000, 100000], [110000, 110000]], "height": 3000}))["id"]
        .as_u64()
        .unwrap();
    let taller = file(&[way(1, &square(0.0, 0.0, 20.0), r#""building":"house","height":"18","name":"Casa Grande""#)]);
    let r = run(&mut s, "import_osm", json!({"data": taller}));
    assert_eq!((r["made"].clone(), r["updated"].clone()), (json!(0), json!(1)), "{r}");
    let (_, m) = masses(&s).into_iter().find(|(i, _)| *i == id).unwrap();
    assert_eq!((s.model.guid(id), m.height, m.name.as_str()), (guid, 18000.0, "Casa Grande"));
    assert_eq!(m.params.get("Owner"), Some(&json!("Ana")), "what is theirs stays");
    assert_eq!(masses(&s).len(), 3, "way/2 and the one drawn by hand are still there");
    assert!(masses(&s).iter().any(|(i, _)| *i == own));
    // Not replacing makes another.
    let r = run(&mut s, "import_osm", json!({"data": taller, "replace": false}));
    assert_eq!((r["made"].clone(), r["updated"].clone()), (json!(1), json!(0)));
}

#[test]
fn walls_are_made_on_request_for_the_buildings_asked_for() {
    let mut s = placed();
    let count = |s: &Session, c: &str| s.model.elements.values().filter(|e| e.category() == c).count();
    run(&mut s, "import_osm", json!({"data": two_houses()}));
    assert_eq!((count(&s, "wall"), count(&s, "floor"), count(&s, "roof")), (0, 0, 0), "masses only, by default");
    let r = run(&mut s, "import_osm", json!({"data": two_houses(), "detail": ["way/1"]}));
    assert_eq!(count(&s, "wall"), 4, "{r}");
    // A floor at the ground and over each of the three storeys that 12 m makes, and a roof.
    assert_eq!((count(&s, "floor"), count(&s, "roof")), (4, 1));
    assert_eq!(r["detail"]["detailed"], json!(["way/1"]));
    let r = run(&mut s, "import_osm", json!({"data": two_houses(), "detail": ["way/99"]}));
    assert_eq!(r["detail"]["not_found"], json!(["way/99"]));
}

#[test]
fn courtyards_are_counted_and_buildings_outside_the_box_are_left_out() {
    let mut s = placed();
    let outer = square(0.0, 0.0, 40.0);
    let court = square(0.00015, 0.00013, 8.0);
    let rel = format!(
        r#"{{"type":"relation","id":5,"members":[{{"type":"way","ref":1,"role":"outer","geometry":[{}]}},{{"type":"way","ref":2,"role":"inner","geometry":[{}]}}],"tags":{{"type":"multipolygon","building":"yes","height":"9"}}}}"#,
        geometry(&outer),
        geometry(&court)
    );
    let r = run(
        &mut s,
        "import_osm",
        json!({"data": file(&[rel, way(7, &square(0.5, 0.0, 20.0), r#""building":"yes""#)]), "bbox": [-23.56, -46.64, -23.54, -46.62]}),
    );
    // The courtyard is not filled: the building is cut into masses that leave it open, and the one outside the box is left out.
    assert_eq!(r["courtyards_filled"], 0, "{r}");
    let pieces = r["pieces"].as_u64().unwrap();
    assert!(pieces >= 4 && r["made"].as_u64() == Some(pieces), "{r}");
    assert_eq!(masses(&s).len() as u64, pieces);
    assert!(masses(&s).iter().all(|(_, m)| osm_id(m).starts_with("relation/5~")));
}

#[test]
fn the_same_buildings_come_from_json_xml_and_a_file() {
    let node = |id: i64, p: (f64, f64)| format!(r#"<node id="{id}" lat="{}" lon="{}"/>"#, p.1, p.0);
    let ring = square(0.0, 0.0, 20.0);
    let xml = format!(
        r#"<osm version="0.6">{}<way id="1">{}<tag k="building" v="yes"/><tag k="height" v="12"/></way></osm>"#,
        ring[..4].iter().enumerate().map(|(i, p)| node(i as i64 + 1, *p)).collect::<String>(),
        (1..=4).chain([1]).map(|i| format!(r#"<nd ref="{i}"/>"#)).collect::<String>()
    );
    let json_text = file(&[way(1, &ring, r#""building":"yes","height":"12""#)]);
    let (mut a, mut b, mut c) = (placed(), placed(), placed());
    run(&mut a, "import_osm", json!({"data": xml}));
    run(&mut b, "import_osm", json!({"data": json_text.clone()}));
    // An Overpass reply as a JSON object, not text.
    run(&mut c, "import_osm", json!({"data": serde_json::from_str::<Value>(&json_text).unwrap()}));
    let (ma, mb, mc) = (masses(&a).remove(0).1, masses(&b).remove(0).1, masses(&c).remove(0).1);
    for m in [&mb, &mc] {
        assert_eq!((m.height, m.footprint().len()), (ma.height, ma.footprint().len()));
        assert!(m.footprint().iter().zip(ma.footprint()).all(|(p, q)| (p.0 - q.0).abs() < 1.0 && (p.1 - q.1).abs() < 1.0));
    }
    // A file beside the project.
    let dir = std::env::temp_dir().join(format!("bimcraft-osm-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("block.json"), &json_text).unwrap();
    let mut d = placed();
    let r = run(&mut d, "import_osm", json!({"path": dir.join("block.json").to_str().unwrap()}));
    assert_eq!(r["made"], 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_cannot_be_imported_is_refused_with_what_to_fix() {
    let mut s = Session::new();
    assert!(refused(&mut s, json!({"data": two_houses()})).contains("no place on Earth"));
    let mut s = placed();
    for (p, says) in [
        (json!({}), "`path`"),
        (json!({"data": two_houses(), "path": "x.json"}), "not both"),
        (json!({"data": "hello"}), "neither"),
        (json!({"data": 5}), "`data`"),
        (json!({"path": "/nonexistent/none.json"}), "none.json"),
        (json!({"data": two_houses(), "bbox": [1, 2, 3]}), "bbox"),
        (json!({"data": two_houses(), "bbox": [10, 0, -10, 1]}), "bbox"),
        (json!({"data": two_houses(), "level_height": 5}), "level_height"),
        (json!({"data": two_houses(), "default_height": -1}), "default_height"),
        (json!({"data": two_houses(), "colour": 1}), "colour"),
        (json!({"data": two_houses(), "detail": "all"}), "detail"),
    ] {
        assert!(refused(&mut s, p.clone()).contains(says), "{p}");
    }
    assert!(masses(&s).is_empty(), "nothing was made");
}

#[test]
fn skipped_features_are_reported_by_reason() {
    let mut s = placed();
    let sq = square(0.0, 0.0, 20.0);
    let data = file(&[
        way(1, &sq[..4], r#""building":"yes""#),
        way(2, &sq[..4], r#""building":"yes""#),
        way(3, &sq, r#""building":"yes","height":"4","min_height":"6""#),
        way(4, &sq, r#""building":"yes""#),
    ]);
    let r = run(&mut s, "import_osm", json!({"data": data}));
    assert_eq!((r["made"].clone(), r["skipped"].clone()), (json!(1), json!(3)), "{r}");
    let reasons = r["skipped_by_reason"].as_object().unwrap();
    assert!(reasons.values().any(|n| n == 2), "the two open ways are one reason: {reasons:?}");
    assert_eq!(r["skipped_list"].as_array().unwrap().len(), 3);
    assert_eq!(r["defaulted_height"], 1);
}

#[test]
fn a_district_of_thousands_is_one_command() {
    let mut s = placed();
    let elements: Vec<String> = (0..2000)
        .map(|i| way(i + 1, &square((i % 50) as f64 * 0.0003, (i / 50) as f64 * 0.0003, 20.0), r#""building":"yes","building:levels":"2""#))
        .collect();
    let r = run(&mut s, "import_osm", json!({"data": file(&elements)}));
    assert_eq!(r["made"], 2000);
    assert_eq!(masses(&s).len(), 2000);
    assert_eq!(r["ids"].as_array().unwrap().len(), 1000, "the first thousand are listed");
    assert_eq!(r["ids_truncated"], true);
    // One undo takes the lot back.
    s.execute("undo", &json!({})).unwrap();
    assert!(masses(&s).is_empty());
}

#[test]
fn the_masses_export_to_ifc_and_are_drawn_in_plans() {
    use crate::render::{self, Prim};
    let mut s = placed();
    run(&mut s, "import_osm", json!({"data": two_houses()}));
    let text = crate::ifc::export(&s.model);
    assert_eq!(text.matches("=IFCBUILDINGELEMENTPROXY(").count(), 2);
    assert!(text.contains("IFCMAPCONVERSION"), "and the place");
    let ids: Vec<u64> = masses(&s).iter().map(|(i, _)| *i).collect();
    let d = render::plan(&s.model, 100000, 800, 600);
    let drawn =
        d.prims.iter().zip(&d.owners).filter(|(p, o)| matches!(p, Prim::Line { .. }) && o.is_some_and(|o| ids.contains(&o))).count();
    assert!(drawn >= 2, "both are in the plan: {drawn}");
}

/// The elements of `category` with their ids.
fn of(s: &Session, category: &str) -> Vec<(u64, Element)> {
    s.model.elements.iter().filter(|(_, e)| e.category() == category).map(|(id, e)| (*id, e.clone())).collect()
}

#[test]
fn building_parts_replace_their_outline_and_say_whose_they_are() {
    let mut s = placed();
    let (dx, dy) = (40.0 * 0.000_01, 20.0 * 0.000_009);
    let rect = |x0: f64, x1: f64| {
        vec![(HOME.0 + x0, HOME.1), (HOME.0 + x1, HOME.1), (HOME.0 + x1, HOME.1 + dy), (HOME.0 + x0, HOME.1 + dy), (HOME.0 + x0, HOME.1)]
    };
    let data = file(&[
        way(1, &rect(0.0, dx), r#""building":"yes","name":"Hall""#),
        way(2, &rect(0.0, dx / 2.0), r#""building:part":"yes","height":"8""#),
        way(3, &rect(dx / 2.0, dx), r#""building:part":"yes","height":"14","roof:shape":"gabled","roof:height":"3""#),
    ]);
    // Without parts wanted the outline is the building, as before.
    let r = run(&mut s, "import_osm", json!({"data": data, "parts": false}));
    assert_eq!((r["made"].as_u64(), r["outlines_replaced"].as_u64()), (Some(1), Some(0)), "{r}");
    let mut s = placed();
    let r = run(&mut s, "import_osm", json!({"data": data}));
    assert_eq!((r["made"].as_u64(), r["outlines_replaced"].as_u64()), (Some(2), Some(1)), "{r}");
    assert_eq!(r["skipped_by_reason"]["replaced by its building parts"], 1, "{r}");
    let ms = masses(&s);
    let ids: Vec<String> = ms.iter().map(|(_, m)| osm_id(m)).collect();
    assert!(ids.contains(&"way/2".to_string()) && ids.contains(&"way/3".to_string()) && !ids.contains(&"way/1".to_string()), "{ids:?}");
    for (_, m) in &ms {
        assert_eq!(m.params.get("OSM Part Of").and_then(Value::as_str), Some("way/1"));
        assert_eq!(m.name, "Hall", "a part with no name has its outline's");
    }
    // The tall part's facade is its height less its roof: 14 m less 3 m.
    let tall = ms.iter().find(|(_, m)| osm_id(m) == "way/3").unwrap();
    assert_eq!(tall.1.height, 11000.0);
    assert_eq!(tall.1.params.get("OSM Roof Shape").and_then(Value::as_str), Some("gabled"));
    assert_eq!(tall.1.params.get("OSM Roof Height").and_then(Value::as_str), Some("3000"));
}

#[test]
fn the_shell_of_a_building_follows_its_tags_storeys_roof_shape_and_height() {
    let mut s = placed();
    // 12 m tall with a 3 m gabled roof: a 9 m facade of three storeys; the ridge runs along the 30 m side.
    let (w, h) = (30.0 * 0.000_01, 12.0 * 0.000_009);
    let ring = vec![(HOME.0, HOME.1), (HOME.0 + w, HOME.1), (HOME.0 + w, HOME.1 + h), (HOME.0, HOME.1 + h), (HOME.0, HOME.1)];
    let data = file(&[way(1, &ring, r#""building":"house","height":"12","building:levels":"3","roof:shape":"gabled","roof:height":"3""#)]);
    let r = run(&mut s, "import_osm", json!({"data": data, "detail": ["way/1"]}));
    assert_eq!(r["detail"]["detailed"], json!(["way/1"]), "{r}");
    assert_eq!((r["detail"]["walls"].as_u64(), r["detail"]["floors"].as_u64(), r["detail"]["roofs"].as_u64()), (Some(4), Some(3), Some(1)));
    let mass = &masses(&s)[0].1;
    assert!((mass.height - 9000.0).abs() < 1e-6, "{}", mass.height);
    let offsets: Vec<f64> = {
        let mut v: Vec<f64> = of(&s, "floor")
            .iter()
            .filter_map(|(_, e)| if let Element::Floor(f) = e { Some(f.offset - mass.base_offset) } else { None })
            .collect();
        v.sort_by(f64::total_cmp);
        v
    };
    assert_eq!(offsets, [0.0, 3000.0, 6000.0], "a floor at the ground and over each storey but the last, whose top is the roof's");
    let roofs = of(&s, "roof");
    let Element::Roof(roof) = &roofs[0].1 else { panic!("a roof") };
    assert_eq!(roof.gables.len(), 2, "the short ends stand upright");
    let top = s
        .model
        .roof_faces(roof)
        .unwrap()
        .iter()
        .flat_map(|(loops, plane)| loops.iter().flatten().map(move |q| plane.at(*q)))
        .fold(f64::MIN, f64::max);
    let base = s.model.elevation(roof.level) + roof.offset;
    assert!((top - base - 3000.0).abs() < 1.0, "the roof is the 3 m the tag says: {}", top - base);
    // Importing again with the same detail leaves the shell alone: it is reported skipped, not doubled.
    let before = s.model.elements.len();
    let r = run(&mut s, "import_osm", json!({"data": data, "detail": ["way/1"]}));
    assert_eq!(s.model.elements.len(), before, "{r}");
    assert_eq!(r["detail"]["skipped"], json!(["way/1"]));
}

// ---- 7b: the bell tower files ----

/// A circle of `n` corners `size` metres across at (`east`, `north`) degrees from `HOME`, closed.
fn disc(east: f64, north: f64, size: f64, n: usize) -> Vec<(f64, f64)> {
    let mut ring: Vec<(f64, f64)> = (0..n)
        .map(|i| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            (HOME.0 + east + size / 2.0 * 0.000_01 * a.cos(), HOME.1 + north + size / 2.0 * 0.000_009 * a.sin())
        })
        .collect();
    ring.push(ring[0]);
    ring
}

/// The small tower: a kiosk that is its own part, a roof disc over it with no min_height, and seven 5 cm columns.
fn small_tower() -> String {
    let mut e = vec![
        way(1, &disc(0.0, 0.0, 1.0, 12), r#""building":"kiosk","building:part":"yes","height":"4","material":"concrete""#),
        way(
            2,
            &disc(0.0, 0.0, 1.6, 12),
            r#""building:part":"roof","height":"6","roof:height":"0.05","roof:shape":"flat","roof:material":"concrete""#,
        ),
    ];
    for k in 0..7 {
        let (dx, dy) = (0.2 * f64::from(k).cos() * 0.000_01, 0.2 * f64::from(k).sin() * 0.000_009);
        e.push(way(
            10 + i64::from(k),
            &disc(dx, dy, 0.05, 8),
            r#""man_made":"column","column:shape":"circle","height":"6","min_height":"4","material":"metal""#,
        ));
    }
    file(&e)
}

#[test]
fn the_small_tower_is_a_cylinder_with_columns_under_a_roof_disc() {
    let mut s = placed();
    let r = run(&mut s, "import_osm", json!({"data": small_tower()}));
    assert_eq!((r["made"].as_u64(), r["skipped"].as_u64(), r["outlines_replaced"].as_u64()), (Some(9), Some(0), Some(0)), "{r}");
    let ms = masses(&s);
    let by = |id: &str| ms.iter().find(|(_, m)| osm_id(m) == id).map(|(_, m)| m.clone()).unwrap();
    let kiosk = by("way/1");
    assert_eq!((kiosk.height, kiosk.base_offset), (4000.0, 0.0));
    assert_eq!(kiosk.params.get("OSM Building").and_then(Value::as_str), Some("kiosk"));
    // The roof is a disc 50 mm thick at 6 m, not a prism from the ground.
    let roof = by("way/2");
    assert_eq!((roof.height, roof.base_offset), (50.0, 5950.0));
    // Seven columns from 4 m to 6 m, however thin.
    let columns: Vec<_> = ms.iter().filter(|(_, m)| m.params.get("OSM Building").and_then(Value::as_str) == Some("column")).collect();
    assert_eq!(columns.len(), 7);
    assert!(
        columns.iter().all(|(_, m)| m.height == 2000.0 && m.base_offset == 4000.0),
        "{:?}",
        columns.iter().map(|(_, m)| (m.height, m.base_offset)).collect::<Vec<_>>()
    );
    // Again: the same nine, in place.
    let r = run(&mut s, "import_osm", json!({"data": small_tower()}));
    assert_eq!((r["made"].as_u64(), r["updated"].as_u64()), (Some(0), Some(9)), "{r}");
    assert_eq!(masses(&s).len(), 9);
    // With parts off, the kiosk alone.
    let mut s = placed();
    let r = run(&mut s, "import_osm", json!({"data": small_tower(), "parts": false}));
    assert_eq!(r["made"], 1, "{r}");
}

/// A ring 7.4 m across with a 3 m opening in it, as a multipolygon `building:part=roof` slab between `min` and `top` m.
fn slab(id: i64, min: f64, top: f64) -> String {
    let outer = square(0.0, 0.0, 7.4);
    let hole = square(0.000_02, 0.000_02, 3.0);
    format!(
        r#"{{"type":"relation","id":{id},"members":[{{"type":"way","ref":{id}1,"role":"outer","geometry":[{}]}},{{"type":"way","ref":{id}2,"role":"inner","geometry":[{}]}}],"tags":{{"type":"multipolygon","building:part":"roof","height":"{top}","min_height":"{min}"}}}}"#,
        geometry(&outer),
        geometry(&hole)
    )
}

#[test]
fn a_slab_with_an_opening_is_cut_into_pieces_that_leave_it_open() {
    let mut s = placed();
    let r = run(&mut s, "import_osm", json!({"data": file(&[slab(9, 6.9, 7.1)])}));
    assert_eq!(r["courtyards_filled"], 0, "{r}");
    let pieces = r["pieces"].as_u64().unwrap();
    assert!((4..=12).contains(&pieces), "{r}");
    let ms = masses(&s);
    assert_eq!(ms.len() as u64, pieces);
    assert!(ms.iter().all(|(_, m)| osm_id(m).starts_with("relation/9~") && m.height == 200.0 && m.base_offset == 6900.0));
    // Together they are the ring and not the opening.
    let area: f64 = ms.iter().map(|(_, m)| crate::geom::area(&m.boundary)).sum();
    let loc = projector(&s);
    let project = |r: Vec<(f64, f64)>| r.iter().map(|(lo, la)| loc.point(*lo, *la).unwrap()).collect::<Vec<_>>();
    let (outer, hole) =
        (crate::geom::area(&project(square(0.0, 0.0, 7.4))).abs(), crate::geom::area(&project(square(0.000_02, 0.000_02, 3.0))).abs());
    assert!((area - (outer - hole)).abs() < 0.002 * outer, "{area} {}", outer - hole);
    // The same again replaces the pieces by their ids, and a smaller opening that needs fewer leaves none stale.
    let r = run(&mut s, "import_osm", json!({"data": file(&[slab(9, 6.9, 7.1)])}));
    assert_eq!((r["made"].as_u64(), r["updated"].as_u64()), (Some(0), Some(pieces)), "{r}");
    assert_eq!(masses(&s).len() as u64, pieces);
}

#[test]
fn the_shell_of_a_cut_building_has_no_wall_where_the_cut_was_made() {
    let mut s = placed();
    run(&mut s, "import_osm", json!({"data": file(&[slab(9, 0.0, 3.0)]), "detail": ["relation/9"]}));
    let walls: Vec<_> = s.model.elements.values().filter_map(|e| if let Element::Wall(w) = e { Some(w.clone()) } else { None }).collect();
    assert!(!walls.is_empty());
    // Every wall lies along the outer side or the opening, none across the ring.
    let outer = {
        let r = square(0.0, 0.0, 7.4);
        let loc = projector(&s);
        r.iter().take(4).map(|(lo, la)| loc.point(*lo, *la).unwrap()).collect::<Vec<_>>()
    };
    let hole: Vec<_> = {
        let r = square(0.000_02, 0.000_02, 3.0);
        let loc = projector(&s);
        r.iter().take(4).map(|(lo, la)| loc.point(*lo, *la).unwrap()).collect()
    };
    for w in &walls {
        let mid = (w.start + w.end) * 0.5;
        let near = |ring: &[crate::geom::P2]| crate::geom::ring_edges(ring).any(|(a, b)| crate::geom::dist_to_segment(mid, a, b) < 2.0);
        assert!(near(&outer) || near(&hole), "a wall across the slab at {mid:?}");
    }
}

#[test]
fn a_cone_part_gets_a_conical_roof_of_the_height_its_tag_says() {
    let mut s = placed();
    let round = disc(0.0, 0.0, 14.0, 20);
    let data =
        file(&[way(1, &round, r#""building:part":"yes","building:levels":"1","height":"6.5","roof:height":"2","roof:shape":"cone""#)]);
    let r = run(&mut s, "import_osm", json!({"data": data, "detail": ["way/1"]}));
    assert!(r["detail"]["notes"].as_array().is_none_or(|n| n.is_empty()), "{r}");
    let roofs: Vec<_> = s.model.elements.values().filter_map(|e| if let Element::Roof(r) = e { Some(r.clone()) } else { None }).collect();
    assert_eq!(roofs.len(), 1);
    assert!(roofs[0].slope > 0.0 && roofs[0].gables.is_empty());
    let top = s
        .model
        .roof_faces(&roofs[0])
        .unwrap()
        .iter()
        .flat_map(|(loops, plane)| loops.iter().flatten().map(move |q| plane.at(*q)))
        .fold(f64::MIN, f64::max);
    let base = s.model.elevation(roofs[0].level) + roofs[0].offset;
    assert!((top - base - 2000.0).abs() < 1.0, "{}", top - base);
}

#[test]
fn a_church_with_its_parts_outside_and_no_relation_still_comes_in_as_its_parts() {
    // An outline, two columns and a roof slab outside it, a gabled part inside: no relation anywhere.
    let mut s = placed();
    let outline = square(0.0, 0.0, 30.0);
    let data = file(&[
        way(1, &outline, r#""building":"church","name":"Our Lady""#),
        way(2, &square(0.000_01, 0.000_01, 20.0), r#""building:part":"yes","height":"5","roof:height":"2","roof:shape":"gabled""#),
        way(3, &disc(-0.000_1, 0.0, 1.0, 10), r#""building:part":"column","height":"17.3""#),
        way(4, &disc(-0.000_1, 0.0, 7.0, 16), r#""building:part":"roof","height":"17.1","min_height":"16.9","name":"Belltower""#),
    ]);
    let r = run(&mut s, "import_osm", json!({"data": data}));
    // The nave part covers 20 x 20 of the 30 x 30 outline (44%): the outline stays, and the tower pieces stand on their own.
    assert_eq!(r["made"], 4, "{r}");
    assert_eq!(r["outlines_kept"], 1, "{r}");
    let ids: Vec<String> = masses(&s).iter().map(|(_, m)| osm_id(m)).collect();
    assert!(ids.contains(&"way/3".to_string()) && ids.contains(&"way/4".to_string()), "{ids:?}");
    // A bigger nave covers it, and the outline goes.
    let mut s = placed();
    let big = file(&[
        way(1, &outline, r#""building":"church","name":"Our Lady""#),
        way(2, &square(0.0, 0.0, 30.0), r#""building:part":"yes","height":"5""#),
    ]);
    let r = run(&mut s, "import_osm", json!({"data": big}));
    assert_eq!((r["made"].as_u64(), r["outlines_replaced"].as_u64()), (Some(1), Some(1)), "{r}");
}

// ---- 7c: entrances, doors and exits ----

/// An entrance node `east` and `north` metres from `HOME` (as `square` measures metres).
fn entrance(id: i64, east: f64, north: f64, tags: &str) -> String {
    format!(r#"{{"type":"node","id":{id},"lat":{},"lon":{},"tags":{{{tags}}}}}"#, HOME.1 + north * 9e-6, HOME.0 + east * 1e-5)
}

fn entrances_of(s: &Session, osm: &str) -> Vec<String> {
    masses(s)
        .iter()
        .filter(|(_, m)| osm_id(m) == osm)
        .flat_map(|(_, m)| {
            m.params
                .get("OSM Entrances")
                .and_then(Value::as_str)
                .map(|t| t.split(';').map(str::to_string).collect::<Vec<_>>())
                .unwrap_or_default()
        })
        .collect()
}

#[test]
fn an_entrance_on_a_buildings_edge_is_kept_on_its_mass_with_its_kind_width_and_door() {
    let mut s = placed();
    let data = file(&[
        way(1, &square(0.0, 0.0, 20.0), r#""building":"yes","height":"6""#),
        entrance(10, 10.0, 0.0, r#""entrance":"main","door":"hinged","width":"1.2","height":"2.1""#),
        entrance(11, 20.0, 10.0, r#""entrance":"exit""#),
    ]);
    let r = run(&mut s, "import_osm", json!({"data": data}));
    assert_eq!(
        (r["entrances"].as_u64(), r["entrances_unplaced"].as_u64(), r["entrances_dropped"].as_u64()),
        (Some(2), Some(0), Some(0)),
        "{r}"
    );
    assert_eq!(r["entrances_by_kind"], json!({"main": 1, "exit": 1}), "{r}");
    let held = entrances_of(&s, "way/1");
    assert_eq!(held.len(), 2, "{held:?}");
    let first: Vec<&str> = held[0].split(',').collect();
    assert_eq!(first.len(), 6, "{held:?}");
    let (x, y): (f64, f64) = (first[0].parse().unwrap(), first[1].parse().unwrap());
    assert!((9000.0..11500.0).contains(&x) && y.abs() < 300.0, "{x} {y}: on the south edge, 10 m along");
    assert_eq!(&first[2..], ["main", "1200", "2100", "hinged"]);
    assert!(held[1].contains(",exit,"), "{held:?}");
}

#[test]
fn an_entrance_goes_to_the_mass_whose_edge_is_nearest_and_never_to_a_column_or_a_roof_slab() {
    let mut s = placed();
    // A big house, and a small part inside it; the entrance is on the part's own edge, 5 m in from the house's.
    let data = file(&[
        way(1, &square(0.0, 0.0, 40.0), r#""building":"yes","height":"6""#),
        way(2, &square(0.00005, 0.00005, 6.0), r#""building:part":"yes","height":"9""#),
        entrance(10, 5.0, 5.0, r#""entrance":"yes""#),
    ]);
    let r = run(&mut s, "import_osm", json!({"data": data}));
    assert_eq!(r["entrances"], 1, "{r}");
    assert_eq!((entrances_of(&s, "way/1").len(), entrances_of(&s, "way/2").len()), (0, 1));
    // A column's edge is no wall: an entrance on it finds no mass.
    let mut s = placed();
    let data = file(&[
        way(1, &disc(0.0, 0.0, 1.0, 12), r#""man_made":"column","height":"6","min_height":"4""#),
        entrance(10, 0.5, 0.0, r#""entrance":"yes""#),
    ]);
    let r = run(&mut s, "import_osm", json!({"data": data}));
    assert_eq!((r["entrances"].as_u64(), r["entrances_unplaced"].as_u64()), (Some(0), Some(1)), "{r}");
}

#[test]
fn an_entrance_far_from_every_building_is_listed_unplaced_and_too_many_for_the_parameter_are_counted() {
    let mut s = placed();
    let mut e =
        vec![way(1, &square(0.0, 0.0, 40.0), r#""building":"yes","height":"6""#), entrance(99, 100.0, 100.0, r#""entrance":"yes""#)];
    for k in 0..40 {
        e.push(entrance(100 + k, 1.0 + f64::from(k as u8), 0.0, r#""entrance":"service","width":"0.9""#));
    }
    let r = run(&mut s, "import_osm", json!({"data": file(&e)}));
    assert_eq!(r["entrances_unplaced"], 1, "{r}");
    assert_eq!(r["entrances_unplaced_list"], json!(["node/99"]), "{r}");
    let text = masses(&s)[0].1.params.get("OSM Entrances").and_then(Value::as_str).unwrap().to_string();
    assert!(text.chars().count() <= 256, "{}", text.len());
    assert!(r["entrances_dropped"].as_u64().unwrap() > 0, "{r}");
    assert_eq!(r["entrances"].as_u64().unwrap() as usize + r["entrances_dropped"].as_u64().unwrap() as usize, 40, "{r}");
}

#[test]
fn entrances_are_replaced_by_a_second_import_and_left_out_when_asked() {
    let mut s = placed();
    let with =
        file(&[way(1, &square(0.0, 0.0, 20.0), r#""building":"yes","height":"6""#), entrance(10, 10.0, 0.0, r#""entrance":"main""#)]);
    run(&mut s, "import_osm", json!({"data": with}));
    assert_eq!(entrances_of(&s, "way/1").len(), 1);
    // The door moved: the old place is not kept besides the new one.
    let moved =
        file(&[way(1, &square(0.0, 0.0, 20.0), r#""building":"yes","height":"6""#), entrance(10, 5.0, 0.0, r#""entrance":"main""#)]);
    run(&mut s, "import_osm", json!({"data": moved}));
    assert_eq!(entrances_of(&s, "way/1").len(), 1);
    // None in the file: none kept.
    let none = file(&[way(1, &square(0.0, 0.0, 20.0), r#""building":"yes","height":"6""#)]);
    run(&mut s, "import_osm", json!({"data": none}));
    assert!(entrances_of(&s, "way/1").is_empty());
    // `entrances: false` reads none.
    let mut s = placed();
    let r = run(&mut s, "import_osm", json!({"data": with, "entrances": false}));
    assert_eq!(r["entrances"], 0, "{r}");
    assert!(entrances_of(&s, "way/1").is_empty());
    assert!(refused(&mut s, json!({"data": with, "entrances": "yes"})).contains("entrances"));
}

/// What the project's information keeps of the data's credit.
fn credit(s: &Session) -> Option<String> {
    let (_, info) = s.model.project_info()?;
    info.params.get("Data Attribution").and_then(Value::as_str).map(str::to_string)
}

#[test]
fn the_projects_information_keeps_openstreetmaps_credit_once_in_the_same_undo_step_and_its_files() {
    let mut s = placed();
    // Importing nothing credits nothing.
    run(&mut s, "import_osm", json!({"data": file(&[])}));
    assert_eq!(credit(&s), None);
    let steps = s.history().len();
    run(&mut s, "import_osm", json!({"data": two_houses()}));
    let said = credit(&s).expect("the credit, kept in the project");
    assert!(said.contains("OpenStreetMap contributors") && said.contains("ODbL"), "{said}");
    assert_eq!(s.model.parameters["Data Attribution"].categories, ["project"]);
    assert_eq!(s.history().len(), steps + 1, "one undo step");
    run(&mut s, "undo", json!({}));
    assert_eq!((credit(&s), masses(&s).len()), (None, 0), "taken back with the masses");
    run(&mut s, "redo", json!({}));
    // Importing again does not say it twice; what else it says stays.
    run(&mut s, "import_osm", json!({"data": two_houses()}));
    assert_eq!(credit(&s).unwrap().matches("OpenStreetMap").count(), 1);
    run(&mut s, "project_info", json!({"params": {"Data Attribution": "Survey (c) Topo Ltd"}}));
    run(&mut s, "import_osm", json!({"data": two_houses()}));
    let said = credit(&s).unwrap();
    assert!(said.starts_with("Survey (c) Topo Ltd; Data (c) OpenStreetMap contributors"), "{said}");
    run(&mut s, "import_osm", json!({"data": two_houses()}));
    assert_eq!(credit(&s).unwrap(), said);

    // Through the project's file and IFC.
    let dir = tempfile::tempdir().unwrap();
    let native = dir.path().join("osm.bimcraft").to_string_lossy().into_owned();
    run(&mut s, "save", json!({"path": native}));
    let mut again = Session::new();
    run(&mut again, "open", json!({"path": native}));
    assert_eq!(credit(&again).as_deref(), Some(said.as_str()));
    let ifc = crate::ifc::export(&s.model);
    assert!(ifc.contains("'Data Attribution',$,IFCTEXT('Survey (c) Topo Ltd; Data (c) OpenStreetMap contributors"), "on the project");
}
