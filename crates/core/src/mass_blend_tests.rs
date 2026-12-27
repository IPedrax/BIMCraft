use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{Element, Id, Mass};
use crate::render::{self, Drawing, Prim};

const HEIGHT: f64 = 6000.0;
const SQUARE: [P2; 4] = [P2(0.0, 0.0), P2(8000.0, 0.0), P2(8000.0, 8000.0), P2(0.0, 8000.0)];
const OCTAGON: [P2; 8] = [
    P2(2500.0, 1000.0),
    P2(5500.0, 1000.0),
    P2(7000.0, 2500.0),
    P2(7000.0, 5500.0),
    P2(5500.0, 7000.0),
    P2(2500.0, 7000.0),
    P2(1000.0, 5500.0),
    P2(1000.0, 2500.0),
];

fn run(s: &mut Session, command: &str, p: Value) -> Value {
    s.execute(command, &p).unwrap_or_else(|e| panic!("{command} {p}: {e}"))
}

fn mass(s: &Session, id: Id) -> &Mass {
    let Some(Element::Mass(ms)) = s.model.elements.get(id) else { panic!("{id} is not a mass") };
    ms
}

/// Compare cross sections without assuming where collinear subdivisions are placed.
fn same_outline(actual: &[P2], expected: &[P2]) {
    assert!((geom::area(actual) - geom::area(expected)).abs() < 0.01, "{actual:?} vs {expected:?}");
    for (points, ring) in [(actual, expected), (expected, actual)] {
        for p in points {
            assert!(geom::ring_edges(ring).any(|(a, b)| geom::dist_to_segment(*p, a, b) < 1e-6), "{p:?} off {ring:?}");
        }
    }
}

#[test]
fn unequal_mass_outlines_integrate_to_the_reported_volume() {
    let triangle = [P2(1000.0, 1000.0), P2(7000.0, 1000.0), P2(4000.0, 7500.0)];
    let rectangle = [P2(-1000.0, 0.0), P2(9000.0, 0.0), P2(9000.0, 8000.0), P2(-1000.0, 8000.0)];
    let circle: Vec<P2> = (0..20)
        .map(|i| {
            let angle = std::f64::consts::TAU * (f64::from(i) / 20.0 - 0.375);
            P2(4000.0 + 3000.0 * angle.cos(), 4000.0 + 3000.0 * angle.sin())
        })
        .collect();
    let shapes: [(&[P2], &[P2]); 4] = [(&SQUARE, &OCTAGON), (&triangle, &SQUARE), (&rectangle, &circle), (&circle, &rectangle)];
    for (base, top) in shapes {
        let mut s = Session::new();
        let reply = run(&mut s, "mass", json!({"boundary": base, "top": top, "height": HEIGHT}));
        let ms = mass(&s, reply["id"].as_u64().unwrap());
        same_outline(&s.model.mass_outline(ms, 0.0), base);
        same_outline(&s.model.mass_outline(ms, HEIGHT), top);

        let area_at = |z| geom::area(&s.model.mass_outline(ms, z));
        let middle = area_at(HEIGHT / 2.0);
        let (a, b) = (geom::area(base), geom::area(top));
        assert!(middle > a.min(b) && middle < a.max(b), "midsection area {middle} between {a} and {b}");
        for (from, to) in [(0.0, HEIGHT), (700.0, 3600.0)] {
            // Sum thin horizontal slices instead of using Simpson's three samples.
            let slices = 2000;
            let dz = (to - from) / f64::from(slices);
            let integrated = (0..slices).map(|i| area_at(from + (f64::from(i) + 0.5) * dz) * dz).sum::<f64>();
            let exact = s.model.mass_volume(ms, from, to);
            assert!((exact - integrated).abs() < integrated * 1e-7, "{exact} vs {integrated} over {from}..{to}");
        }
        let volume_m3 = s.model.mass_volume(ms, 0.0, HEIGHT) / 1e9;
        assert!((reply["volume_m3"].as_f64().unwrap() - volume_m3).abs() <= 0.005001, "{reply}");
    }
}

fn dashed(d: &Drawing, id: Id) -> Vec<&[(f32, f32)]> {
    d.prims
        .iter()
        .zip(&d.owners)
        .filter_map(|(p, o)| match p {
            Prim::Line { pts, dash: Some(_), .. } if *o == Some(id) => Some(pts.as_slice()),
            _ => None,
        })
        .collect()
}

fn shows_point(lines: &[&[(f32, f32)]], p: (f32, f32)) -> bool {
    lines.iter().flat_map(|line| line.iter()).any(|q| (q.0 - p.0).abs() < 0.05 && (q.1 - p.1).abs() < 0.05)
}

#[test]
fn a_square_to_octagon_mass_uses_its_blend_in_views_and_floors() {
    let mut s = Session::new();
    let id = run(&mut s, "mass", json!({"boundary": SQUARE, "top": OCTAGON, "height": HEIGHT}))["id"].as_u64().unwrap();

    let plan = render::plan(&s.model, 100000, 800, 600);
    let lines = dashed(&plan, id);
    assert_eq!(lines.len(), 1);
    let cut = s.model.mass_outline(mass(&s, id), 1200.0);
    for p in cut {
        assert!(shows_point(&lines, plan.view.px(p)), "plan cut misses {p:?}");
    }

    let section = run(&mut s, "section", json!({"start": [4000, -2000], "end": [4000, 10000]}))["id"].as_u64().unwrap();
    let view = render::section_fit(&s.model, section, 800, 600);
    let section = render::section(&s.model, section, view);
    let lines = dashed(&section, id);
    for p in [P2(2000.0, 0.0), P2(10000.0, 0.0), P2(3000.0, HEIGHT), P2(9000.0, HEIGHT)] {
        assert!(shows_point(&lines, section.view.px(p)), "section cut misses {p:?}");
    }

    let floors = run(&mut s, "mass_floors", json!({"mass": id}));
    let floors = floors["ids"].as_array().unwrap();
    assert_eq!(floors.len(), 2);
    for (floor, z) in floors.iter().zip([0.0, 3000.0]) {
        let Some(Element::Floor(fl)) = s.model.elements.get(floor.as_u64().unwrap()) else { panic!("missing mass floor {floor}") };
        assert_eq!(s.model.elevation(fl.level), z);
        same_outline(&fl.boundary, &s.model.mass_outline(mass(&s, id), z));
    }
    let top_floor = run(&mut s, "floor_by_face", json!({"mass": id}))["id"].as_u64().unwrap();
    let top_roof = run(&mut s, "roof_by_face", json!({"mass": id}))["id"].as_u64().unwrap();
    let Some(Element::Floor(fl)) = s.model.elements.get(top_floor) else { panic!("missing top floor") };
    let Some(Element::Roof(rf)) = s.model.elements.get(top_roof) else { panic!("missing top roof") };
    same_outline(&fl.boundary, &OCTAGON);
    same_outline(&rf.boundary, &OCTAGON);
    assert_eq!(s.model.elevation(fl.level) + fl.offset, HEIGHT);
    assert_eq!(s.model.elevation(rf.level) + rf.offset, HEIGHT);
}

#[test]
fn walls_by_face_use_only_full_plumb_footprint_edges_of_a_blend() {
    // Both outlines have a 16 m perimeter and the same first edge. Every other face leans.
    let rectangle = [P2(0.0, 0.0), P2(6000.0, 0.0), P2(6000.0, 2000.0), P2(0.0, 2000.0)];
    let triangle = [P2(0.0, 0.0), P2(6000.0, 0.0), P2(3000.0, 4000.0)];
    let pairs: [(&[P2], &[P2]); 2] = [(&rectangle, &triangle), (&triangle, &rectangle)];
    for (base, top) in pairs {
        let mut s = Session::new();
        let id = run(&mut s, "mass", json!({"boundary": base, "top": top, "height": HEIGHT}))["id"].as_u64().unwrap();
        let error = s.execute("wall_by_face", &json!({"mass": id, "faces": [1]})).unwrap_err();
        assert!(error.contains("face 1") && error.contains("plumb"), "{error}");

        let walls = run(&mut s, "wall_by_face", json!({"mass": id}));
        let walls = walls["ids"].as_array().unwrap();
        assert_eq!(walls.len(), 1);
        let wall = walls[0].as_u64().unwrap();
        let e = &s.model.elements[&wall];
        assert_eq!(e.params().unwrap()["Mass Face"]["face"], json!(0));
        let Element::Wall(w) = e else { panic!("{wall} is not a wall") };
        assert_eq!((w.start, w.end, w.height), (base[1], base[0], HEIGHT));
        run(&mut s, "update_by_face", json!({"ids": [wall]}));
    }
}

#[test]
fn the_blend_skin_is_closed_across_caps_and_flat_and_twisting_sides() {
    // Uneven subdivisions on a diagonal and a mix of flat and twisted sides.
    let triangle = [P2(0.0, 0.0), P2(7643.0, 0.0), P2(2738.0, 5100.0)];
    let cases: [(&[P2], &[P2]); 3] = [(&SQUARE, &OCTAGON), (&triangle, &OCTAGON), (&OCTAGON, &triangle)];
    for (base, top) in cases {
        let skin = crate::massing::tris(base, top, (0.25, HEIGHT));
        let mut edges = std::collections::BTreeMap::new();
        for [a, b, c] in skin {
            for (p, q) in [(a, b), (b, c), (c, a)] {
                let (p, q) = (p.map(f64::to_bits), q.map(f64::to_bits));
                assert_ne!(p, q);
                *edges.entry((p, q)).or_insert(0) += 1;
            }
        }
        assert!(!edges.is_empty());
        for (&(a, b), &count) in &edges {
            assert_eq!(count, 1);
            assert_eq!(edges.get(&(b, a)), Some(&1), "open edge {:?} to {:?}", a.map(f64::from_bits), b.map(f64::from_bits));
        }
    }
}

#[test]
fn a_blend_keeps_its_seam_and_wall_face_when_mirrored() {
    let base = [P2(0.0, 0.0), P2(6000.0, 0.0), P2(6000.0, 2000.0), P2(0.0, 2000.0)];
    let top = [P2(0.0, 0.0), P2(2500.0, 0.0), P2(6000.0, 0.0), P2(4500.0, 2000.0), P2(3000.0, 4000.0)];
    let mut s = Session::new();
    let id = run(&mut s, "mass", json!({"boundary":base,"top":top,"height":HEIGHT}))["id"].as_u64().unwrap();
    let wall = run(&mut s, "wall_by_face", json!({"mass":id, "faces":[0]}))["ids"][0].as_u64().unwrap();
    let expected: Vec<_> = s.model.mass_outline(mass(&s, id), 2300.0).into_iter().map(|p| P2(-p.0, p.1)).rev().collect();
    run(&mut s, "mirror", json!({"ids":[id], "axis":[[0,0],[0,1000]],"copy":false}));
    same_outline(&s.model.mass_outline(mass(&s, id), 2300.0), &expected);
    run(&mut s, "update_by_face", json!({"ids":[wall]}));
    let Element::Wall(w) = &s.model.elements[&wall] else { panic!("missing wall") };
    assert_eq!((w.start, w.end), (base[0], P2(-6000.0, 0.0)));
}

#[test]
fn a_blend_rejects_reversed_or_collapsing_outlines_even_between_sample_heights() {
    let mut s = Session::new();
    let mut top = OCTAGON;
    top.reverse();
    let error = s.execute("mass", &json!({"boundary":SQUARE, "top":top, "height":HEIGHT})).unwrap_err();
    assert!(error.contains("other way"), "{error}");
    // An upside-down double-size copy with an extra point on its first edge. It shrinks to a point at one third.
    let top = [[16000, 16000], [8000, 16000], [0, 16000], [0, 0], [16000, 0]];
    let error = s.execute("mass", &json!({"boundary":SQUARE,"top":top,"height":HEIGHT})).unwrap_err();
    assert!(error.contains("collapses"), "{error}");
}

#[test]
fn positive_area_does_not_make_a_crossed_blend_a_solid() {
    // At 48% height two sides of the blend cross, although the signed area never reaches zero.
    let top = [P2(4000.0, 8000.0), P2(0.0, 0.0), P2(8000.0, 0.0)];
    let cut = crate::massing::ring_at(&SQUARE, &top, 0.48);
    assert!(geom::area(&cut) > 0.0);
    assert!(geom::crossing(cut[0], cut[1], cut[2], cut[3]).is_some());
    let mut s = Session::new();
    let err = s.execute("mass", &json!({"boundary":SQUARE, "top":top, "height":HEIGHT})).unwrap_err();
    assert!(err.contains("crosses"), "{err}");
    // Starting at the corresponding corner instead gives a valid blend.
    run(&mut s, "mass", json!({"boundary":SQUARE, "top":[top[1],top[2],top[0]], "height":HEIGHT}));
}

#[test]
fn malformed_or_oversized_blend_sections_are_refused() {
    let repeated = [SQUARE[0], SQUARE[1], SQUARE[2], SQUARE[2], SQUARE[3]];
    assert!(crate::massing::loft_problem(&SQUARE, &repeated).unwrap().contains("consecutive"));
    let polygon = |n: usize| {
        (0..n)
            .map(|i| {
                let angle = std::f64::consts::TAU * i as f64 / n as f64;
                P2(10000.0 * angle.cos(), 10000.0 * angle.sin())
            })
            .collect::<Vec<_>>()
    };
    let n = crate::model::MAX_POINTS / 2 + 1;
    assert!(crate::massing::loft_problem(&polygon(n), &polygon(n + 1)).unwrap().contains("points"));
}
