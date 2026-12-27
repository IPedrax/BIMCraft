//! Revit's Rafter Cut and Fascia Depth on a roof by footprint: how its eaves end. Plumb (the default) ends each eave in a
//! face standing plumb its whole thickness; Two Cut - Plumb in a plumb face `fascia_depth` tall, then level under it; Two
//! Cut - Square in a face square to the slope `fascia_depth` deep, then level under it. A depth past what the roof has
//! is kept as typed and built as the most it has.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Roof};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should fail"));
    assert_eq!(*s.model, *before, "a refused {id} changes nothing");
    e
}

const SLOPE: f64 = 30.0;

/// An 8 by 6 m roof at 30°, its east and west ends gables: eaves along y = 0 (south) and y = 6000 (north).
fn gabled(s: &mut Session, extra: Value) -> u64 {
    let mut p = json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": SLOPE, "gable": true});
    if let (Some(p), Some(extra)) = (p.as_object_mut(), extra.as_object()) {
        p.extend(extra.clone());
    }
    run(s, "roof", p)["id"].as_u64().unwrap()
}

fn roof_of(s: &Session, id: u64) -> &Roof {
    let Some(Element::Roof(r)) = s.model.elements.get(id) else { panic!("no roof {id}") };
    r
}

/// The roof's type's thickness, square to its slope.
fn thickness(s: &Session, id: u64) -> f64 {
    s.model.types.roof.get(&roof_of(s, id).type_name).unwrap().thickness
}

/// Its underside and top over (`x`, `y`): of the piece of its solid there.
fn under_top(s: &Session, id: u64, x: f64, y: f64) -> (f64, f64) {
    let q = P2(x, y);
    let pieces = s.model.roof_prisms(roof_of(s, id));
    let (_, bottom, top) = pieces.iter().find(|(ring, ..)| crate::geom::contains(ring, q)).unwrap_or_else(|| panic!("nothing over {q:?}"));
    (bottom.at(q), top.at(q))
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn a_plumb_cut_is_the_default_and_ends_each_eave_its_whole_thickness_plumb() {
    let mut s = Session::default();
    let id = gabled(&mut s, json!({}));
    let r = roof_of(&s, id);
    assert_eq!(r.rafter_cut, crate::model::RafterCut::Plumb);
    let v = serde_json::to_value(r).unwrap();
    assert!(v.get("rafter_cut").is_none() && v.get("fascia_depth").is_none(), "the defaults aren't written: {v}");
    let plumb = thickness(&s, id) / SLOPE.to_radians().cos();
    for y in [0.5, 300.0, 5999.5] {
        let (under, top) = under_top(&s, id, 4000.0, y);
        assert!(near(top - under, plumb), "plumb its whole thickness at y {y}: {}", top - under);
    }
}

#[test]
fn two_cut_plumb_ends_each_eave_in_a_plumb_face_fascia_depth_tall_then_level() {
    let mut s = Session::default();
    let plain = gabled(&mut s, json!({}));
    let t = thickness(&s, plain);
    let tan = SLOPE.to_radians().tan();
    let plumb = t / SLOPE.to_radians().cos();
    let depth = (0.4 * plumb).round();
    let id = gabled(&mut s, json!({"rafter_cut": "two_cut_plumb", "fascia_depth": depth}));
    let r = roof_of(&s, id);
    assert_eq!((r.rafter_cut, r.fascia_depth), (crate::model::RafterCut::TwoCutPlumb, depth));
    // The eave's top: where the plumb face starts down from.
    let eave = under_top(&s, id, 4000.0, 0.0).1;
    // The level cut meets the underside where it has risen the rest of the plumb thickness.
    let meets = (plumb - depth) / tan;
    for y in [0.5, meets / 2.0, meets - 1.0] {
        let (under, _) = under_top(&s, id, 4000.0, y);
        assert!(near(under, eave - depth), "level at the eave's top less the fascia depth, at y {y}: {under} vs {}", eave - depth);
    }
    let (under, top) = under_top(&s, id, 4000.0, meets + 50.0);
    assert!(near(top - under, plumb), "past the level cut, its underside: {}", top - under);
    // The north eave too; not the gable ends.
    let (under, _) = under_top(&s, id, 4000.0, 6000.0 - 1.0);
    assert!(near(under, eave - depth), "the north eave is cut: {under}");
    let (under, top) = under_top(&s, id, 1.0, 3000.0);
    assert!(near(top - under, plumb), "a gable end isn't: {}", top - under);
    // Its 3D view shows it: nothing of it under the level cut.
    let low = crate::view3d::own_meshes(&s.model, s.model.elements.id(id).unwrap(), None)
        .iter()
        .flatten()
        .flatten()
        .map(|p| p[2])
        .fold(f64::INFINITY, f64::min);
    assert!(near(low, eave - depth), "the 3D view's lowest point is the level cut's: {low}");
    assert!(s.model.volume(id).unwrap() < s.model.volume(plain).unwrap(), "the cut takes from its volume");
}

#[test]
fn two_cut_square_ends_each_eave_in_a_face_square_to_the_slope_fascia_depth_deep_then_level() {
    let mut s = Session::default();
    let plain = gabled(&mut s, json!({}));
    let t = thickness(&s, plain);
    let (sin, cos) = SLOPE.to_radians().sin_cos();
    let depth = (0.5 * t).round();
    let id = gabled(&mut s, json!({"rafter_cut": "two_cut_square", "fascia_depth": depth}));
    let eave = under_top(&s, id, 4000.0, 0.0).1;
    // The square face runs in from the eave's top, `depth` along it down square to the slope.
    let foot = depth * sin;
    for y in [0.5, foot / 2.0, foot - 0.5] {
        let (under, _) = under_top(&s, id, 4000.0, y);
        assert!(near(under, eave - y * cos / sin), "on the square face at y {y}: {under}");
    }
    // Then level from its foot until it meets the underside.
    let (under, _) = under_top(&s, id, 4000.0, foot + 1.0);
    assert!(near(under, eave - depth * cos), "level from the square face's foot: {under}");
    let (under, top) = under_top(&s, id, 4000.0, 3000.0 - 1.0);
    assert!(near(top - under, t / cos), "up the slope, its underside: {}", top - under);
}

#[test]
fn a_fascia_depth_past_the_roofs_thickness_is_kept_as_typed_and_built_as_the_whole_thickness() {
    let mut s = Session::default();
    let plain = gabled(&mut s, json!({}));
    let t = thickness(&s, plain);
    let (sin, cos) = SLOPE.to_radians().sin_cos();
    // Two Cut - Plumb past the plumb thickness: a plumb cut.
    let id = gabled(&mut s, json!({"rafter_cut": "two_cut_plumb", "fascia_depth": 10.0 * t}));
    assert_eq!(roof_of(&s, id).fascia_depth, 10.0 * t, "kept as typed");
    for y in [0.5, 200.0, 5999.5] {
        let (under, top) = under_top(&s, id, 4000.0, y);
        assert!(near(top - under, t / cos), "the whole plumb thickness at y {y}: {}", top - under);
    }
    // Two Cut - Square past the thickness: square to the slope all the way down to its underside, and nothing level.
    let id = gabled(&mut s, json!({"rafter_cut": "two_cut_square", "fascia_depth": 10.0 * t}));
    assert_eq!(roof_of(&s, id).fascia_depth, 10.0 * t, "kept as typed");
    let eave = under_top(&s, id, 4000.0, 0.0).1;
    let foot = t * sin;
    let (under, _) = under_top(&s, id, 4000.0, foot - 1.0);
    assert!(near(under, eave - (foot - 1.0) * cos / sin), "on the square face just short of its foot: {under}");
    let (under, top) = under_top(&s, id, 4000.0, foot + 1.0);
    assert!(near(top - under, t / cos), "just past its foot, the underside: {}", top - under);
}

#[test]
fn a_rafter_cut_changes_with_modify_and_undoes() {
    let mut s = Session::default();
    let id = gabled(&mut s, json!({}));
    run(&mut s, "modify", json!({"id": id, "rafter_cut": "two_cut_square", "fascia_depth": 100}));
    let r = roof_of(&s, id);
    assert_eq!((r.rafter_cut, r.fascia_depth), (crate::model::RafterCut::TwoCutSquare, 100.0));
    run(&mut s, "modify", json!({"id": id, "rafter_cut": "plumb"}));
    assert_eq!(roof_of(&s, id).fascia_depth, 100.0, "a plumb cut keeps the depth typed, for a two cut again");
    run(&mut s, "undo", json!({}));
    assert_eq!(roof_of(&s, id).rafter_cut, crate::model::RafterCut::TwoCutSquare);
}

#[test]
fn a_rafter_cut_refuses_what_it_cannot_build() {
    let mut s = Session::default();
    let id = gabled(&mut s, json!({}));
    for (p, says) in [
        (json!({"rafter_cut": "two_cut_plumb", "fascia_depth": -10}), "fascia_depth"),
        (json!({"rafter_cut": "two_cut_plumb", "fascia_depth": 1e12}), "fascia_depth"),
        (json!({"rafter_cut": "bird"}), "rafter_cut"),
        (json!({"fascia_depth": "deep"}), "fascia_depth"),
    ] {
        let mut m = p.clone();
        m["id"] = json!(id);
        // `modify` reads the roof's fields as a file does: a value of the wrong kind says what it expected.
        let e = fails(&mut s, "modify", m);
        assert!(e.contains(says) || e.contains("expected"), "{p}: {e}");
        let mut b = json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": SLOPE});
        if let (Some(b), Some(p)) = (b.as_object_mut(), p.as_object()) {
            b.extend(p.clone());
        }
        let e = fails(&mut s, "roof", b);
        assert!(e.contains(says), "roof {p}: {e}");
    }
    // An extruded roof's ends are its profile's: it takes no rafter cut.
    let x =
        run(&mut s, "roof", json!({"extrusion": {"line": [[0, 0], [0, 6000]], "profile": [[0, 0], [3000, 1500], [6000, 0]], "to": 8000}}))
            ["id"]
            .as_u64()
            .unwrap();
    let e = fails(&mut s, "modify", json!({"id": x, "rafter_cut": "two_cut_plumb", "fascia_depth": 100}));
    assert!(e.contains("rafter_cut"), "{e}");
}

#[test]
fn a_wall_attached_under_a_two_cut_eave_stops_at_its_level_cut() {
    let mut s = Session::default();
    let id = gabled(&mut s, json!({}));
    let plumb = thickness(&s, id) / SLOPE.to_radians().cos();
    let depth = (0.4 * plumb).round();
    let made = run(&mut s, "wall", json!({"points": [[1000, 150], [7000, 150]]}));
    let w = made["id"].as_u64().or(made["ids"][0].as_u64()).unwrap_or_else(|| panic!("{made}"));
    run(&mut s, "modify", json!({"id": w, "attach_top": id}));
    let top = |s: &Session| {
        let Some(Element::Wall(wall)) = s.model.elements.get(w) else { panic!("no wall {w}") };
        crate::walls::top_over(&s.model, wall, P2(4000.0, 150.0))
    };
    let (under, _) = under_top(&s, id, 4000.0, 150.0);
    assert!(near(top(&s), under), "under a plumb eave, at its underside: {} vs {under}", top(&s));
    run(&mut s, "modify", json!({"id": id, "rafter_cut": "two_cut_plumb", "fascia_depth": depth}));
    let eave = under_top(&s, id, 4000.0, 0.0).1;
    assert!(near(top(&s), eave - depth), "under a two cut, at its level cut: {} vs {}", top(&s), eave - depth);
}

#[test]
fn a_two_cut_with_no_fascia_depth_ends_its_eave_in_a_knife_edge_as_revit_draws_it() {
    let mut s = Session::default();
    let plain = gabled(&mut s, json!({}));
    let plumb = thickness(&s, plain) / SLOPE.to_radians().cos();
    let tan = SLOPE.to_radians().tan();
    for cut in ["two_cut_plumb", "two_cut_square"] {
        let id = gabled(&mut s, json!({"rafter_cut": cut}));
        assert_eq!(roof_of(&s, id).fascia_depth, 0.0);
        let eave = under_top(&s, id, 4000.0, 0.0).1;
        // Level with the eave's top until the underside rises to it.
        for y in [0.5, plumb / tan / 2.0] {
            let (under, _) = under_top(&s, id, 4000.0, y);
            assert!(near(under, eave), "{cut}: level with the eave's top at y {y}: {under} vs {eave}");
        }
        // No piece of no area or of a height that isn't a number.
        for (ring, bottom, top) in s.model.roof_prisms(roof_of(&s, id)) {
            assert!(crate::geom::area(&ring).abs() > 1.0, "{cut}: a piece of no area");
            assert!(ring.iter().all(|q| bottom.at(*q).is_finite() && top.at(*q) >= bottom.at(*q) - 1e-6), "{cut}: {ring:?}");
        }
        // Its 3D view and a section through it draw it.
        let key = s.model.elements.id(id).unwrap();
        let tris: Vec<_> = crate::view3d::own_meshes(&s.model, key, None).into_iter().flatten().collect();
        assert!(!tris.is_empty() && tris.iter().flatten().flatten().all(|v| v.is_finite()), "{cut}: its 3D view");
        let v = run(&mut s, "section", json!({"start": [4000, -1000], "end": [4000, 7000]}))["id"].as_u64().unwrap();
        let view = crate::render::section_fit(&s.model, v, 400, 300);
        let img = crate::render::section_image(&s.model, &crate::view3d::Scene::new(&s.model), v, view, &[]).unwrap();
        let first = img.color(0.5, 0.5);
        let drawn = (0..img.height)
            .flat_map(|y| (0..img.width).map(move |x| (f64::from(x) + 0.5, f64::from(y) + 0.5)))
            .filter(|&(x, y)| img.color(x, y) != first)
            .count();
        assert!(drawn > 100, "{cut}: the section draws it: {drawn} pixels");
    }
}

#[test]
fn a_two_cut_cuts_the_eaves_of_a_roof_whose_slopes_are_mitred() {
    // Two pitches: the tops mitre at the hips (`roof_tops`), and the two cut takes from each eave beneath them.
    let mut s = Session::default();
    let shape = json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30, "slopes": [45, 30, 45, 30]});
    let plain = run(&mut s, "roof", shape.clone())["id"].as_u64().unwrap();
    let mut cut = shape;
    cut["rafter_cut"] = json!("two_cut_plumb");
    cut["fascia_depth"] = json!(100);
    let id = run(&mut s, "roof", cut)["id"].as_u64().unwrap();
    assert!(s.model.roof_tops(roof_of(&s, id)).is_some(), "its tops are mitred");
    // The steep south eave: level 100 under its top.
    let eave = under_top(&s, id, 4000.0, 0.0).1;
    let (under, _) = under_top(&s, id, 4000.0, 20.0);
    assert!(near(under, eave - 100.0), "cut under the mitred roof: {under} vs {}", eave - 100.0);
    // Up the slope, over the hips and the ridge, the two tops are one.
    for (x, y) in [(4000.0, 2500.0), (1500.0, 1400.0), (6000.0, 3000.0)] {
        let (a, b) = (under_top(&s, id, x, y), under_top(&s, plain, x, y));
        assert!(near(a.0, b.0) && near(a.1, b.1), "away from the eaves it is the mitred roof at ({x}, {y}): {a:?} vs {b:?}");
    }
}

/// A roof of three layers, each a material whose cut is one solid colour: a finish 13 mm, a substrate 100 mm and a structure
/// 154 mm, square to the slope.
fn layered(s: &mut Session) -> [[u8; 3]; 3] {
    let colours = [[0, 0, 255], [0, 255, 0], [255, 0, 0]];
    for (name, c) in ["Blue", "Green", "Red"].iter().zip(colours) {
        let hex = format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
        run(s, "material", json!({"name": name, "color": hex, "cut_background": "solid", "cut_background_color": hex}));
    }
    run(
        s,
        "type",
        json!({"category": "roof", "name": "Three", "layers": [
            {"function": "finish", "material": "Blue", "thickness": 13},
            {"function": "substrate", "material": "Green", "thickness": 100},
            {"function": "structure", "material": "Red", "thickness": 154}]}),
    );
    colours
}

#[test]
fn a_two_cuts_eave_keeps_its_layers_parallel_to_the_slope_in_3d_and_in_a_section() {
    let mut s = Session::default();
    let [blue, green, red] = layered(&mut s);
    let plumb = 267.0 / SLOPE.to_radians().cos();
    let scale = plumb / 267.0;
    let depth = (0.4 * plumb).round();
    let id = gabled(&mut s, json!({"type": "Three", "rafter_cut": "two_cut_plumb", "fascia_depth": depth}));
    let eave = under_top(&s, id, 4000.0, 0.0).1;
    let (y, q) = (20.0, P2(4000.0, 20.0));
    let top = eave + y * SLOPE.to_radians().tan();
    // 3D: every piece of it in a layer's colour; over the cut, the structure stands on the level cut and the finish under the top.
    let key = s.model.elements.id(id).unwrap();
    let solids: Vec<crate::view3d::Solid> = crate::view3d::shaded(&s.model).into_iter().filter(|x| x.owner() == key).collect();
    let rgb = |c: [u8; 3]| crate::render::Rgb(c[0], c[1], c[2]);
    let mut seen = Vec::new();
    for x in &solids {
        let crate::view3d::Solid::Prism { color, ring, bottom, top: t, .. } = x else { continue };
        assert!([blue, green, red].iter().any(|c| rgb(*c) == *color), "a piece not in a layer's colour: {color:?}");
        if crate::geom::contains(ring, q) {
            seen.push((*color, bottom.at(q), t.at(q)));
        }
    }
    let at = |c: [u8; 3]| {
        seen.iter().find(|(x, ..)| *x == rgb(c)).map(|(_, b, t)| (*b, *t)).unwrap_or_else(|| panic!("no {c:?} over {q:?}: {seen:?}"))
    };
    assert!(near(at(red).0, eave - depth), "the structure stands on the level cut: {:?}", at(red));
    assert!(
        near(at(blue).1, top) && near(at(blue).0, top - 13.0 * scale),
        "the finish lies under the top as thick as ever: {:?}",
        at(blue)
    );
    assert!(near(at(green).0, top - 113.0 * scale), "the substrate as thick as ever: {:?}", at(green));
    // A section through it: the substrate where it lies, parallel to the slope, not squeezed into what the cut leaves.
    let v = run(&mut s, "section", json!({"start": [4000, -1000], "end": [4000, 7000]}))["id"].as_u64().unwrap();
    let view = crate::render::section_fit(&s.model, v, 4000, 3000);
    let png = tiny_skia::Pixmap::decode_png(&crate::render::section_png(&s.model, v, view).unwrap()).unwrap();
    let colour_at = |along: f64, z: f64| {
        let (x, y) = view.px(P2(1000.0 + along, z));
        let p = png.pixel(x as u32, y as u32).unwrap().demultiply();
        rgb([p.red(), p.green(), p.blue()])
    };
    // The structure 300 mm in, still over the level cut: midway between the cut and the substrate, off the outline's ink.
    let inside = 300.0;
    let top_inside = eave + inside * SLOPE.to_radians().tan();
    let structure = (eave - depth + top_inside - 113.0 * scale) / 2.0;
    let samples = [(y, top - 93.0 * scale, green, "substrate"), (inside, structure, red, "structure")];
    for (along, z, want, what) in samples {
        let got = colour_at(along, z);
        assert_eq!(got, rgb(want), "the {what} at {z}");
    }
}
