//! Scale (RE) through the `scale` command: annotation, CAD drawings, images and PDFs `factor` times their size about a point
//! that stays; text, tags, groups, families and model elements left out, each with why.

use serde_json::{Value, json};

use crate::commands::element_json;
use crate::engine::Session;
use crate::model::{Element, Id};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    match s.execute(id, &p) {
        Ok(v) => panic!("{id} {p} was taken: {v}"),
        Err(e) => e,
    }
}

fn id(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_else(|| panic!("no id in {v}")) as Id
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// A folder of this test's own, empty.
fn dir(test: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bimcraft-scale-{}-{test}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A DXF in millimetres of one line from (0, 0) to (1000, 0).
fn one_line() -> &'static str {
    "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
     0\nLINE\n8\n0\n10\n0\n20\n0\n11\n1000\n21\n0\n0\nENDSEC\n0\nEOF\n"
}

/// A PNG 40 px by 20, grey.
fn png(path: &std::path::Path) {
    let rgba: Vec<u8> = std::iter::repeat_n([128u8, 128, 128, 255], 40 * 20).flatten().collect();
    let pm = tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(40, 20).unwrap()).unwrap();
    std::fs::write(path, pm.encode_png().unwrap()).unwrap();
}

#[test]
fn lines_regions_and_circles_go_twice_as_big_about_the_point_that_stays() {
    let mut s = Session::new();
    let line = id(&run(&mut s, "detail_line", json!({"points": [[1000, 1000], [3000, 1000]], "arcs": [90]})));
    let circle = id(&run(&mut s, "detail_line", json!({"centre": [2000, 3000], "radius": 500})));
    let region =
        id(&run(&mut s, "filled_region", json!({"sketch": [[[0, 0], [1000, 0]], [[1000, 0], [1000, 1000]], [[1000, 1000], [0, 0]]]})));
    let r = run(&mut s, "scale_elements", json!({"ids": [line, circle, region], "about": [1000, 1000], "factor": 2}));
    assert_eq!((r["scaled"].clone(), r["left_out"].clone()), (json!([line, circle, region]), json!([])), "{r}");
    let Some(Element::DetailLine(l)) = s.model.elements.get(line) else { panic!("no line") };
    let crate::curves::Curve::Poly { points, arcs, .. } = &l.curve else { panic!("{:?}", l.curve) };
    // Its start stays; its end twice as far from it, the arc turning as far.
    assert_eq!((points.clone(), arcs.clone()), (vec![crate::geom::P2(1000.0, 1000.0), crate::geom::P2(5000.0, 1000.0)], vec![90.0]));
    let Some(Element::DetailLine(c)) = s.model.elements.get(circle) else { panic!("no circle") };
    assert_eq!(c.curve, crate::curves::Curve::Circle { centre: crate::geom::P2(3000.0, 5000.0), radius: 1000.0 });
    let Some(Element::FilledRegion(f)) = s.model.elements.get(region) else { panic!("no region") };
    let ends: Vec<_> = f.sketch.iter().map(|l| l.curve.points()[0]).collect();
    assert_eq!(ends, [crate::geom::P2(-1000.0, -1000.0), crate::geom::P2(1000.0, -1000.0), crate::geom::P2(1000.0, 1000.0)]);
    // One step to take back.
    run(&mut s, "undo", json!({}));
    let Some(Element::DetailLine(c)) = s.model.elements.get(circle) else { panic!("no circle") };
    assert_eq!(c.curve, crate::curves::Curve::Circle { centre: crate::geom::P2(2000.0, 3000.0), radius: 500.0 });
}

#[test]
fn a_cad_drawing_and_an_image_grow_about_the_point_and_a_dimension_reads_the_new_length() {
    let dir = dir("cad-image");
    let (dxf, picture) = (dir.join("line.dxf"), dir.join("site.png"));
    std::fs::write(&dxf, one_line()).unwrap();
    png(&picture);
    let mut s = Session::new();
    let cad = id(&run(&mut s, "import_cad", json!({"path": dxf.to_string_lossy(), "at": [0, 0], "position": "origin", "scale": 1})));
    let image = id(&run(&mut s, "image", json!({"path": picture.to_string_lossy(), "at": [2000, 0], "width": 4000})));
    let line = id(&run(&mut s, "detail_line", json!({"points": [[0, 5000], [1000, 5000]]})));
    let dim =
        id(&run(&mut s, "dimension", json!({"refs": [{"id": line, "point": "start"}, {"id": line, "point": "end"}], "at": [500, 6000]})));
    run(&mut s, "scale_elements", json!({"ids": [cad, image, line, dim], "about": [0, 0], "factor": 0.5}));
    let Some(Element::CadImport(ci)) = s.model.elements.get(cad) else { panic!("no import") };
    assert!(near(ci.scale, 0.5) && ci.at == crate::geom::P2(0.0, 0.0), "{ci:?}");
    let Some(Element::Image(im)) = s.model.elements.get(image) else { panic!("no image") };
    assert!(near(im.width, 2000.0) && im.at == crate::geom::P2(1000.0, 0.0), "{im:?}");
    assert_eq!(im.height(&s.model), Some(1000.0), "as tall as its pixels say");
    // The dimension measures the line half as long, its own line halfway to the point.
    let d = element_json(&s.model, dim);
    assert_eq!(d["values"], json!([500.0]), "{d}");
    let Some(Element::Dimension(dm)) = s.model.elements.get(dim) else { panic!("no dimension") };
    assert_eq!(dm.at, crate::geom::P2(250.0, 3000.0));
}

#[test]
fn text_and_tags_keep_their_size_and_say_why_and_nothing_scalable_is_refused() {
    let mut s = Session::new();
    let line = id(&run(&mut s, "detail_line", json!({"points": [[0, 0], [1000, 0]]})));
    let note = id(&run(&mut s, "text", json!({"text": "Kitchen", "at": [0, 2000]})));
    let level = s.model.levels()[0].0;
    let before = s.model.elements.get(note).cloned();
    let r = run(&mut s, "scale_elements", json!({"ids": [line, note], "about": [0, 0], "factor": 3}));
    assert_eq!(r["scaled"], json!([line]), "{r}");
    let why: Vec<(u64, &str)> =
        r["left_out"].as_array().unwrap().iter().map(|l| (l["id"].as_u64().unwrap(), l["why"].as_str().unwrap())).collect();
    assert_eq!(why.iter().map(|w| w.0).collect::<Vec<_>>(), [note as u64], "{r}");
    assert!(why[0].1.contains("text keeps its size"), "{why:?}");
    assert_eq!(s.model.elements.get(note).cloned(), before, "left where it was, as big");
    // Only what keeps its size: refused, with why.
    let e = fails(&mut s, "scale_elements", json!({"ids": [note, level], "about": [0, 0], "factor": 3}));
    assert!(e.contains("nothing selected is scaled") && e.contains("text"), "{e}");
}

fn wall(s: &mut Session, points: Value) -> Vec<Id> {
    run(s, "wall", json!({"points": points}))["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as Id).collect()
}

fn p(x: f64, y: f64) -> crate::geom::P2 {
    crate::geom::P2(x, y)
}

#[test]
fn a_floor_plan_grows_in_plan_and_keeps_its_heights_and_its_families_sizes() {
    let mut s = Session::new();
    // A room of four joined walls, a door in the south one, a floor under it, a desk and a column in it.
    let walls = wall(&mut s, json!([[0, 0], [4000, 0], [4000, 3000], [0, 3000], [0, 0]]));
    let door = id(&run(&mut s, "door", json!({"wall": walls[0], "offset": 1000})));
    let floor = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "offset": 150})));
    let outlet = id(&run(&mut s, "component", json!({"family": "Outlet", "at": [1000, 1000]})));
    let column = id(&run(&mut s, "column", json!({"at": [3000, 2000]})));
    let grid = id(&run(&mut s, "grid", json!({"start": [0, -2000], "end": [4000, -2000]})));
    let section = id(&run(&mut s, "section", json!({"start": [-1000, 1500], "end": [5000, 1500]})));
    let mut ids = walls.clone();
    ids.extend([door, floor, outlet, column, grid, section]);
    let before = s.model.clone();
    let r = run(&mut s, "scale_elements", json!({"ids": ids, "about": [0, 0], "factor": 2}));
    assert_eq!(r["left_out"], json!([]), "{r}");
    let m = &s.model;
    // The walls are twice as long, still joined at the corners, as tall as they were.
    let w: Vec<_> = walls.iter().map(|id| m.wall(*id).unwrap().clone()).collect();
    assert_eq!((w[0].start, w[0].end, w[1].end, w[2].end), (p(0.0, 0.0), p(8000.0, 0.0), p(8000.0, 6000.0), p(0.0, 6000.0)));
    for (id, now) in walls.iter().zip(&w) {
        let was = before.wall(*id).unwrap();
        assert_eq!(
            (now.height, now.base_offset, now.top_offset, now.level, now.top_level),
            (was.height, was.base_offset, was.top_offset, was.level, was.top_level)
        );
    }
    // The door twice as far along its wall, the same door.
    let (Some(Element::Door(now)), Some(Element::Door(was))) = (m.elements.get(door), before.elements.get(door)) else { panic!("no door") };
    assert!(near(now.offset, 2000.0) && now.type_name == was.type_name && now.sill == was.sill, "{now:?}");
    // The floor's outline twice as big, at its height.
    let (Some(Element::Floor(now)), Some(Element::Floor(was))) = (m.elements.get(floor), before.elements.get(floor)) else {
        panic!("no floor")
    };
    assert_eq!(now.boundary, [p(0.0, 0.0), p(8000.0, 0.0), p(8000.0, 6000.0), p(0.0, 6000.0)]);
    assert_eq!((now.offset, now.level), (was.offset, was.level));
    // The outlet and the column where their points go, as big as their types say.
    let (Some(Element::Component(now)), Some(Element::Component(was))) = (m.elements.get(outlet), before.elements.get(outlet)) else {
        panic!()
    };
    assert_eq!(
        (now.at, now.angle, now.offset, &now.type_name, &now.params),
        (p(2000.0, 2000.0), was.angle, was.offset, &was.type_name, &was.params)
    );
    let (Some(Element::Column(now)), Some(Element::Column(was))) = (m.elements.get(column), before.elements.get(column)) else { panic!() };
    assert_eq!((now.at, &now.type_name), (p(6000.0, 4000.0), &was.type_name));
    let Some(Element::Grid(g)) = m.elements.get(grid) else { panic!("no grid") };
    assert_eq!((g.start, g.end), (p(0.0, -4000.0), p(8000.0, -4000.0)));
    // A section's line too, as long again, so it still cuts across the house.
    let Some(Element::Section(v)) = m.elements.get(section) else { panic!("no section") };
    assert_eq!((v.start, v.end), (p(-2000.0, 3000.0), p(10000.0, 3000.0)));
    // One step back.
    run(&mut s, "undo", json!({}));
    assert_eq!(s.model.wall(walls[0]).map(|w| w.end), Some(p(4000.0, 0.0)));
}

#[test]
fn a_sketched_floors_circle_grows_and_a_stair_only_moves() {
    let mut s = Session::new();
    let floor = id(&run(&mut s, "floor", json!({"sketch": [{"centre": [1000, 1000], "radius": 500}]})));
    let stair = id(&run(&mut s, "stair", json!({"start": [3000, 1000], "angle": 90, "width": 1000})));
    let before = s.model.clone();
    run(&mut s, "scale_elements", json!({"ids": [floor, stair], "about": [0, 0], "factor": 3}));
    let Some(Element::Floor(f)) = s.model.elements.get(floor) else { panic!("no floor") };
    assert_eq!(f.sketch[0].curve, crate::curves::Curve::Circle { centre: p(3000.0, 3000.0), radius: 1500.0 });
    let (Some(Element::Stair(now)), Some(Element::Stair(was))) = (s.model.elements.get(stair), before.elements.get(stair)) else {
        panic!()
    };
    // The stair's start goes where the scale takes it; it keeps its risers, its treads and its width.
    assert_eq!(now.start, p(9000.0, 3000.0));
    assert_eq!(crate::model::Stair { start: was.start, ..now.clone() }, *was);
}

#[test]
fn a_door_without_its_wall_and_a_level_are_left_out() {
    let mut s = Session::new();
    let walls = wall(&mut s, json!([[0, 0], [4000, 0]]));
    let door = id(&run(&mut s, "door", json!({"wall": walls[0], "offset": 1000})));
    let line = id(&run(&mut s, "detail_line", json!({"points": [[0, 0], [1000, 0]]})));
    let r = run(&mut s, "scale_elements", json!({"ids": [door, line], "about": [0, 0], "factor": 2}));
    assert_eq!(r["scaled"], json!([line]), "{r}");
    assert!(r["left_out"][0]["why"].as_str().unwrap().contains("wall"), "{r}");
    let Some(Element::Door(o)) = s.model.elements.get(door) else { panic!("no door") };
    assert!(near(o.offset, 1000.0));
}

#[test]
fn a_family_on_a_walls_side_keeps_its_place_along_the_wall_scaled() {
    let mut s = Session::new();
    let walls = wall(&mut s, json!([[0, 0], [4000, 0]]));
    run(
        &mut s,
        "family",
        json!({"name": "Light", "category": "generic", "types": {"A": {}}, "options": {"work_plane_based": true},
               "forms": [{"profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]], "to": 100}]}),
    );
    let outlet = id(&run(
        &mut s,
        "component",
        json!({"family": "Light", "at": [1000, 500, 300], "host": {"face": {"element": walls[0], "face": "exterior"}}}),
    ));
    run(&mut s, "scale_elements", json!({"ids": [walls[0]], "about": [0, 0], "factor": 2}));
    let Some(Element::Component(c)) = s.model.elements.get(outlet) else { panic!("no outlet") };
    let h = c.host.unwrap();
    assert!(near(h.uv[0], 2000.0) && near(h.uv[1], 300.0), "{h:?}");
}

#[test]
fn a_factor_out_of_range_and_a_pinned_line_are_refused_and_nothing_changes() {
    let mut s = Session::new();
    let line = id(&run(&mut s, "detail_line", json!({"points": [[0, 0], [1000, 0]]})));
    let before = s.model.elements.get(line).cloned();
    for k in [json!(0), json!(-2), json!(0.0001), json!(5000), json!("big"), json!(null)] {
        let e = fails(&mut s, "scale_elements", json!({"ids": [line], "about": [0, 0], "factor": k}));
        assert!(e.starts_with("scale_elements: `factor`"), "{k}: {e}");
    }
    run(&mut s, "pin", json!({"ids": [line]}));
    let e = fails(&mut s, "scale_elements", json!({"ids": [line], "about": [0, 0], "factor": 2}));
    assert!(e.contains("pinned"), "{e}");
    assert_eq!(s.model.elements.get(line).cloned(), before);
}

#[test]
fn a_sections_detail_line_is_scaled_in_the_sections_own_terms() {
    let mut s = Session::new();
    let section = id(&run(&mut s, "section", json!({"start": [0, 0], "end": [10000, 0]})));
    let line = id(&run(&mut s, "detail_line", json!({"view": section, "points": [[1000, 500], [2000, 500]]})));
    run(&mut s, "scale_elements", json!({"ids": [line], "about": [1000, 0], "factor": 2}));
    let Some(Element::DetailLine(l)) = s.model.elements.get(line) else { panic!("no line") };
    assert_eq!(l.curve.points(), [crate::geom::P2(1000.0, 1000.0), crate::geom::P2(3000.0, 1000.0)]);
}
