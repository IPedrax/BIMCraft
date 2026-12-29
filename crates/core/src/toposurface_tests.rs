//! Toposurfaces through commands: terrain brought in from other software, kept as it came
//! ([the site](../../../docs/areas/site.md#toposurfaces)).

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Id};
use crate::site::toposurface::Toposurface;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// The error `id` gives with `p`, the project left as it was.
fn refused(s: &mut Session, id: &str, p: Value) -> String {
    let before = run(s, "elements", json!({}));
    let e = match s.execute(id, &p) {
        Ok(v) => panic!("{id} {p} was taken: {v}"),
        Err(e) => e,
    };
    assert_eq!(run(s, "elements", json!({})), before, "{id} refused, but the project changed");
    e
}

fn id(v: &Value) -> u64 {
    v["id"].as_u64().unwrap_or_default()
}

fn surface_of(s: &Session, id: u64) -> Toposurface {
    match s.model.elements.get(id as Id) {
        Some(Element::Toposurface(t)) => t.clone(),
        other => panic!("{id} is no toposurface: {other:?}"),
    }
}

/// A 10 m square rising to 2 m at its middle: five points and four triangles, given in no tidy order, one of them
/// clockwise.
fn tent() -> (Value, Value) {
    let points = json!([[0, 0, 0], [10000, 0, 0], [10000, 10000, 0], [0, 10000, 0], [5000, 5000, 2000]]);
    let triangles = json!([[4, 0, 1], [2, 4, 1], [3, 4, 2], [0, 4, 3]]);
    (points, triangles)
}

/// An `n` by `n` grid of points `step` apart over rolling ground, and its triangles.
fn rolling(n: usize, step: f64) -> (Vec<[f64; 3]>, Vec<[u32; 3]>) {
    let mut points = Vec::with_capacity(n * n);
    for j in 0..n {
        for i in 0..n {
            let (x, y) = (i as f64 * step, j as f64 * step);
            points.push([x, y, (800.0 * (x / 9000.0).sin() + 600.0 * (y / 7000.0).cos()).round()]);
        }
    }
    let mut triangles = Vec::with_capacity(2 * (n - 1) * (n - 1));
    for j in 0..n - 1 {
        for i in 0..n - 1 {
            let a = (j * n + i) as u32;
            let (b, c, d) = (a + 1, a + n as u32, a + n as u32 + 1);
            triangles.extend([[a, b, d], [a, d, c]]);
        }
    }
    (points, triangles)
}

fn temp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("bimcraft-toposurface-{}-{name}", std::process::id()))
}

#[test]
fn a_toposurface_keeps_its_triangles_exactly() {
    let mut s = Session::new();
    let (points, triangles) = tent();
    let made = run(&mut s, "toposurface", json!({"points": points, "triangles": triangles, "source": "landxml:EG"}));
    let surface = id(&made);
    assert_eq!(made["points"], 5);
    assert_eq!(made["triangles"], 4);
    assert_eq!(made["area_m2"], 100.0);
    assert_eq!(made["top"], json!([0.0, 2000.0]));
    assert_eq!(made["source"], "landxml:EG");
    assert_eq!(made["name"], "Toposurface 1");
    // Its triangles are the ones given, in their order and their turn; its points too.
    let t = surface_of(&s, surface);
    assert_eq!(serde_json::to_value(&t.triangles).unwrap(), triangles);
    assert_eq!(
        serde_json::to_value(&t.points).unwrap(),
        json!([[0.0, 0.0, 0.0], [10000.0, 0.0, 0.0], [10000.0, 10000.0, 0.0], [0.0, 10000.0, 0.0], [5000.0, 5000.0, 2000.0]])
    );
    // What a reply tells of it is how many, never the numbers themselves.
    let all = run(&mut s, "elements", json!({"category": "toposurface"}));
    let told = &all["elements"][0];
    assert_eq!(told["id"], surface);
    assert_eq!(told["category"], "toposurface");
    assert_eq!(told["points"], 5);
    assert_eq!(told["triangles"], 4);
    assert_eq!(told["interval"], 1000.0);
    // It stands where its triangles do.
    let kept = s.model.toposurface_kept(&t);
    assert_eq!(kept.height(P2(5000.0, 5000.0)), Some(2000.0));
    assert!((kept.height(P2(2500.0, 5000.0)).unwrap() - 1000.0).abs() < 1e-6);
    assert_eq!(kept.height(P2(-1.0, 5000.0)), None);
    assert_eq!(kept.edges.len(), 1, "one outline");
    assert_eq!(kept.edges[0].len(), 4);
    // Saved and read again, it is the same to the last triangle.
    let path = temp("tent.bimc");
    run(&mut s, "save", json!({"path": path}));
    let mut again = Session::new();
    run(&mut again, "open", json!({"path": path}));
    assert_eq!(surface_of(&again, surface), t);
    let _ = std::fs::remove_file(&path);
    // Moved, its points go and its triangles stay; undone, it is back.
    run(&mut s, "move", json!({"ids": [surface], "by": [1000, 0]}));
    let moved = surface_of(&s, surface);
    assert_eq!(moved.points[4], [6000.0, 5000.0, 2000.0]);
    assert_eq!(moved.triangles, t.triangles);
    // Its name, interval, shading and material change; its points never do.
    run(&mut s, "modify", json!({"id": surface, "name": "Existing ground", "interval": 250, "smooth": true}));
    let changed = surface_of(&s, surface);
    assert_eq!((changed.name.as_str(), changed.interval, changed.smooth), ("Existing ground", 250.0, true));
    assert_eq!(changed.points, moved.points);
    let e = refused(&mut s, "modify", json!({"id": surface, "points": [[0, 0, 0], [1, 0, 0], [0, 1, 0]]}));
    assert!(e.contains("stay as they came"), "{e}");
    let e = refused(&mut s, "modify", json!({"id": surface, "material": "No such"}));
    assert!(e.contains("no material"), "{e}");
    run(&mut s, "delete", json!({"ids": [surface]}));
    assert_eq!(s.model.toposurfaces().count(), 0);
}

#[test]
fn points_without_triangles_are_triangulated_and_breaklines_kept() {
    let mut s = Session::new();
    let points = json!([[0, 0, 0], [10000, 0, 0], [10000, 10000, 0], [0, 10000, 0], [5000, 5000, 2000], [2000, 5000, 500]]);
    let made = run(&mut s, "toposurface", json!({"points": points, "breaklines": [[0, 4, 2]], "name": "Survey"}));
    assert_eq!(made["name"], "Survey");
    assert_eq!(made["points"], 6);
    assert_eq!(made["area_m2"], 100.0);
    assert_eq!(made["breaklines"], 1);
    let t = surface_of(&s, id(&made));
    // The breakline runs along triangles' edges: each stretch of it is a side of some triangle.
    let at = |k: u32| P2(t.points[k as usize][0], t.points[k as usize][1]);
    let line = &t.breaklines[0];
    assert_eq!(line.len(), 3);
    for pair in line.windows(2) {
        let (a, b) = (at(pair[0]), at(pair[1]));
        let side = t.triangles.iter().any(|tri| {
            (0..3).any(|k| {
                let (p, q) = (at(tri[k]), at(tri[(k + 1) % 3]));
                (p.dist(a) < 1e-6 && q.dist(b) < 1e-6) || (p.dist(b) < 1e-6 && q.dist(a) < 1e-6)
            })
        });
        assert!(side, "{a:?} to {b:?} is no triangle's side");
    }
    // A second of the same name takes the next.
    let second = run(&mut s, "toposurface", json!({"points": points, "name": "Survey"}));
    assert_eq!(second["name"], "Survey 2");
}

#[test]
fn overlapping_triangles_are_refused() {
    let mut s = Session::new();
    let points = json!([[0, 0, 0], [10000, 0, 0], [10000, 10000, 0], [0, 10000, 0], [5000, 5000, 2000], [6000, 1000, 100]]);
    // The second lies over the first.
    let e = refused(&mut s, "toposurface", json!({"points": points, "triangles": [[0, 1, 4], [0, 1, 2]]}));
    assert!(e.contains("has triangles 0 and 1 overlapping in plan"), "{e}");
    // Two that share an edge only do not overlap.
    run(&mut s, "toposurface", json!({"points": points, "triangles": [[0, 1, 4], [1, 2, 4]]}));
    // One naming a point it has not, one with no area, and too few points.
    let e = refused(&mut s, "toposurface", json!({"points": points, "triangles": [[0, 1, 9]]}));
    assert!(e.contains("triangle 0 names point 9"), "{e}");
    let e = refused(&mut s, "toposurface", json!({"points": points, "triangles": [[0, 1, 4], [2, 2, 3]]}));
    assert!(e.contains("triangle 1 has no area"), "{e}");
    let e = refused(&mut s, "toposurface", json!({"points": [[0, 0, 0], [1, 1, 1]]}));
    assert!(e.contains("three points"), "{e}");
    let e = refused(&mut s, "toposurface", json!({"points": [[0, 0, 0], [1000, 0, 0], [0, 1000, "high"]]}));
    assert!(e.contains("`points` is"), "{e}");
    let e = refused(&mut s, "toposurface", json!({"points": [[0, 0, 0], [1000, 0, 0], [0, 1e300, 0]], "triangles": [[0, 1, 2]]}));
    assert!(e.contains("no place in the model"), "{e}");
    let e = refused(&mut s, "toposurface", json!({"points": points, "triangles": [[0, 1, 4]], "breaklines": [[0, 77]]}));
    assert!(e.contains("breakline names point 77"), "{e}");
}

#[test]
fn a_toposolid_from_a_toposurface_has_its_heights() {
    let mut s = Session::new();
    let (points, triangles) = rolling(21, 2000.0);
    let surface = id(&run(&mut s, "toposurface", json!({"points": points, "triangles": triangles})));
    let made = run(&mut s, "toposolid_from_toposurface", json!({"id": surface}));
    let ground = id(&made);
    assert_eq!(made["from"], surface);
    assert_eq!(made["points"], 441);
    assert_eq!(made["of"], 441);
    assert_eq!(made["area_m2"], 1600.0);
    assert_eq!(made["notes"], json!([]));
    // Its outline is the surface's edge, straight sides run together.
    let Some(Element::Toposolid(t)) = s.model.elements.get(ground as Id) else { panic!("no toposolid") };
    assert_eq!(t.boundary.len(), 4, "{:?}", t.boundary);
    // At each of the surface's points the ground stands as high as the surface.
    let at: Vec<[f64; 2]> = points.iter().step_by(7).map(|p| [p[0], p[1]]).collect();
    let want: Vec<f64> = points.iter().step_by(7).map(|p| p[2]).collect();
    let got = run(&mut s, "ground_at", json!({"points": at, "id": ground}));
    for (k, z) in want.iter().enumerate() {
        let read = got["points"][k]["z"].as_f64().unwrap_or(f64::NAN);
        assert!((read - z).abs() < 0.02, "at {:?}: {read}, not {z}", at[k]);
    }
    // The surface is still there, as it was.
    assert_eq!(surface_of(&s, surface).points.len(), 441);
    // A quarter of its points kept: fewer points, the same outline, heights near the surface's.
    let fewer = run(&mut s, "toposolid_from_toposurface", json!({"id": surface, "simplify": 25, "name": "Coarse"}));
    assert_eq!(fewer["name"], "Coarse");
    assert!(fewer["points"].as_u64().unwrap() <= 111 && fewer["points"].as_u64().unwrap() >= 100, "{}", fewer["points"]);
    assert_eq!(fewer["area_m2"], 1600.0);
    assert!(fewer["notes"][0].as_str().unwrap().contains("simplified from 441"), "{}", fewer["notes"]);
    // A boundary of its own, inside the surface: only the points in it, and its corners at the surface's height.
    let inner = json!([[5000, 5000], [15000, 5000], [15000, 15000], [5000, 15000]]);
    let part = run(&mut s, "toposolid_from_toposurface", json!({"id": surface, "boundary": inner}));
    assert_eq!(part["area_m2"], 100.0);
    let kept = s.model.toposurface_kept(&surface_of(&s, surface));
    let corner = run(&mut s, "ground_at", json!({"at": [5000, 5000], "id": id(&part)}))["points"][0]["z"].as_f64().unwrap();
    assert!((corner - kept.height(P2(5000.0, 5000.0)).unwrap()).abs() < 0.02, "{corner}");
    let e = refused(&mut s, "toposolid_from_toposurface", json!({"id": ground}));
    assert!(e.contains("is not a toposurface"), "{e}");
    let e = refused(&mut s, "toposolid_from_toposurface", json!({"id": surface, "simplify": 0}));
    assert!(e.contains("`simplify`"), "{e}");
}

#[test]
fn a_large_toposurface_saves_and_reads_through_the_zip() {
    let mut s = Session::new();
    // 317 by 317: 100,489 points and 199,712 triangles.
    let (points, triangles) = rolling(317, 1000.0);
    let made = run(&mut s, "toposurface", json!({"points": points, "triangles": triangles, "interval": 200}));
    assert_eq!(made["points"], 100_489);
    assert_eq!(made["triangles"], 199_712);
    let surface = id(&made);
    let before = surface_of(&s, surface);
    let path = temp("large.bimc");
    run(&mut s, "save", json!({"path": path}));
    // Packed: a hundred thousand points as text would be megabytes.
    let size = std::fs::metadata(&path).unwrap().len();
    assert!(size < 2_500_000, "{size} bytes");
    let mut again = Session::new();
    run(&mut again, "open", json!({"path": path}));
    let after = surface_of(&again, surface);
    assert_eq!(after.points.len(), 100_489);
    assert!(after == before, "the points and triangles read are the ones saved");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_toposurface_of_more_points_than_a_toposolid_holds_is_thinned_to_fit() {
    let mut s = Session::new();
    // 505 by 505: 255,025 points.
    let (points, triangles) = rolling(505, 1000.0);
    let surface = id(&run(&mut s, "toposurface", json!({"points": points, "triangles": triangles, "interval": 200})));
    let ground = run(&mut s, "toposolid_from_toposurface", json!({"id": surface}));
    let kept = ground["points"].as_u64().unwrap();
    let most = crate::model::MAX_TOPO_POINTS as u64;
    assert!(kept <= most && kept > most / 2, "{kept}");
    assert_eq!(ground["of"], 255_025);
    assert!(ground["notes"][0].as_str().unwrap().contains("simplified from 255025"), "{}", ground["notes"]);
    let at = [[158_300.0, 158_700.0], [20_400.0, 290_100.0], [300_000.0, 12_000.0]];
    let read = run(&mut s, "ground_at", json!({"points": at, "id": id(&ground)}));
    let kept = s.model.toposurface_kept(&surface_of(&s, surface));
    for (k, q) in at.iter().enumerate() {
        let (z, want) = (read["points"][k]["z"].as_f64().unwrap(), kept.height(P2(q[0], q[1])).unwrap());
        assert!((z - want).abs() < 60.0, "at {q:?}: {z}, the surface {want}");
    }
}

#[test]
fn a_toposurface_refuses_shape_editing_and_says_to_make_a_toposolid() {
    let mut s = Session::new();
    let (points, triangles) = tent();
    let surface = id(&run(&mut s, "toposurface", json!({"points": points, "triangles": triangles})));
    let said = "A toposurface is kept as imported: Create Toposolid from it to edit the ground";
    let e = refused(&mut s, "add_point", json!({"id": surface, "at": [2000, 2000], "z": 500}));
    assert!(e.contains(said), "{e}");
    let e = refused(&mut s, "edit_boundary", json!({"id": surface, "sketch": [[0, 0], [5000, 0], [5000, 5000], [0, 5000]]}));
    assert!(e.contains(said), "{e}");
    let e = refused(&mut s, "split_toposolid", json!({"id": surface, "sketch": [[-1000, 5000], [11000, 5000]]}));
    assert!(e.contains(said), "{e}");
    let e = refused(&mut s, "add_split_line", json!({"id": surface, "a": [0, 0], "b": [10000, 10000]}));
    assert!(e.contains(said), "{e}");
}

/// The lines a drawing has of element `id`, in the subcategory `sub` (none: its own category).
fn lines(d: &crate::render::Drawing, id: u64, sub: Option<&str>) -> Vec<Vec<(f32, f32)>> {
    d.prims
        .iter()
        .enumerate()
        .filter(|(i, _)| d.owners.get(*i) == Some(&Some(id as Id)) && d.subs.get(*i).copied().flatten() == sub)
        .filter_map(|(_, p)| match p {
            crate::render::Prim::Line { pts, .. } => Some(pts.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn plans_sections_and_spots_show_a_toposurface() {
    let mut s = Session::new();
    let (points, triangles) = tent();
    let surface = id(&run(&mut s, "toposurface", json!({"points": points, "triangles": triangles, "interval": 100})));
    let level = s.model.levels()[0].0;
    // A plan whose range reaches down to it draws its edge and its contours: 19 heights between 0 and 2 m, each a square
    // of four lines round the tent, every fifth (500, 1000, 1500) a primary one.
    run(&mut s, "modify", json!({"id": level, "view_range": {"cut": 5000, "top": 6000}}));
    let view = crate::render::View { angle: 0.0, scale: 0.05, cx: 5000.0, cy: 5000.0, width: 800, height: 800 };
    let d = crate::render::draw(&s.model, level, view);
    assert_eq!(lines(&d, surface, None).len(), 1, "its edge");
    assert_eq!(lines(&d, surface, Some("toposurfaceprimary")).len(), 3 * 4);
    assert_eq!(lines(&d, surface, Some("toposurfacesecondary")).len(), 16 * 4);
    assert!(lines(&d, surface, Some("toposurfacefolding")).is_empty(), "triangle edges are off unless a view shows them");
    assert_eq!(d.pick(view.px(P2(5000.0, 0.0)), 3.0), Some(surface as Id), "picked by its edge");
    // A section along y = 4 m: its profile, a line up to 1.6 m and down again, and nothing filled.
    let sec = id(&run(&mut s, "section", json!({"start": [-1000, 4000], "end": [11000, 4000]})));
    let view = crate::render::section_fit(&s.model, sec, 1600, 800);
    let d = crate::render::section(&s.model, sec, view);
    let profile = lines(&d, surface, None);
    assert!(!profile.is_empty());
    let top = |x: f64| if (4000.0..=6000.0).contains(&x) { 1600.0 } else { 1600.0 - 0.4 * ((x - 5000.0).abs() - 1000.0) };
    let on_profile = |x: f64| {
        let want = view.px(P2(x + 1000.0, top(x)));
        profile.iter().any(|run| {
            run.windows(2).any(|seg| {
                let (a, b) = (seg[0], seg[1]);
                let (lo, hi) = (a.0.min(b.0), a.0.max(b.0));
                let slope = if (b.0 - a.0).abs() > 1e-3 { (b.1 - a.1) / (b.0 - a.0) } else { 0.0 };
                (lo - 0.5..=hi + 0.5).contains(&want.0) && (a.1 + slope * (want.0 - a.0) - want.1).abs() <= 1.0
            })
        })
    };
    for x in [500.0, 2500.0, 4500.0, 5000.0, 7000.0, 9500.0] {
        assert!(on_profile(x), "the profile at {x}");
    }
    assert!(!d.prims.iter().enumerate().any(|(i, p)| d.owners[i] == Some(surface as Id) && matches!(p, crate::render::Prim::Fill { .. })));
    // A spot elevation in the plan reads it where nothing of the level stands.
    let spot = run(&mut s, "spot", json!({"at": [2500, 5000]}));
    assert_eq!(spot["host"], surface);
    assert_eq!(spot["elevation"], 1000.0);
    // The 3D view has it as one mesh of its four triangles.
    let solids = crate::view3d::solids(&s.model);
    let mesh = solids.iter().find(|x| x.owner() == surface as Id).expect("its mesh");
    assert!(matches!(mesh, crate::view3d::Solid::Mesh { tris, caps: 0, .. } if tris.len() == 4));
}

/// The model an IFC file's text reads as, and what it left out.
fn read_ifc(text: &str) -> (crate::model::Model, Vec<String>) {
    let i = crate::import::ifc(text.as_bytes(), "terrain").unwrap_or_else(|e| panic!("{e}"));
    (i.model, i.skipped)
}

fn solids_of(m: &crate::model::Model) -> Vec<(Id, crate::model::Toposolid)> {
    m.elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::Toposolid(t) => Some((*id, t.clone())),
            _ => None,
        })
        .collect()
}

/// How high toposolid `id`'s ground stands at each of `at`.
fn ground_heights(m: &crate::model::Model, id: Id, at: &[[f64; 2]]) -> Vec<f64> {
    let ground = crate::site::ground::Ground::of(m, Some(id));
    at.iter().map(|q| ground.at(P2(q[0], q[1])).map_or(f64::NAN, |(_, z, _)| z)).collect()
}

#[test]
fn a_toposolid_goes_to_ifc4_as_terrain_and_comes_back_as_a_toposolid() {
    let mut s = Session::new();
    // A hump on a 10 m square, 600 mm thick, named.
    run(&mut s, "type", json!({"category": "toposolid", "name": "Soil 600", "thickness": 600}));
    let points = json!([[0, 0, 0], [0, 10000, 0], [10000, 0, 0], [10000, 10000, 0], [5000, 5000, 2500], [2000, 7000, 800]]);
    let boundary = json!([[0, 0], [10000, 0], [10000, 10000], [0, 10000]]);
    let ground =
        id(&run(&mut s, "toposolid", json!({"boundary": boundary, "points": points, "type": "Soil 600", "name": "Existing ground"})));
    let (tent_points, tent_triangles) = tent();
    let surface = id(&run(&mut s, "toposurface", json!({"points": tent_points, "triangles": tent_triangles, "name": "Survey"})));
    run(&mut s, "move", json!({"ids": [surface], "by": [20000, 0]}));
    let text = crate::ifc::export(&s.model);
    // Both are geographic elements said to be terrain: the toposolid a closed Brep, the toposurface an open face set.
    let terrain: Vec<&str> = text.lines().filter(|l| l.contains("=IFCGEOGRAPHICELEMENT(")).collect();
    assert_eq!(terrain.len(), 2);
    assert!(terrain.iter().all(|l| l.contains(",'TERRAIN',") && l.ends_with(",.TERRAIN.);")), "{terrain:?}");
    assert_eq!(text.lines().filter(|l| l.contains("=IFCFACETEDBREP(")).count(), 1);
    let open: Vec<&str> = text.lines().filter(|l| l.contains("=IFCTRIANGULATEDFACESET(")).collect();
    assert_eq!(open.len(), 1);
    assert!(open[0].contains(",$,.F.,("), "not closed: {}", open[0]);
    assert!(text.contains("IFCELEMENTQUANTITY(") && text.contains("'BaseQuantities'"));
    assert!(!text.contains("Pset_SlabCommon") && !text.contains("=IFCSLAB("));
    // Read again: the toposolid a toposolid, of its thickness and its name, as high everywhere as it was; the
    // toposurface a toposurface of its four triangles.
    let (m, skipped) = read_ifc(&text);
    assert!(skipped.is_empty(), "{skipped:?}");
    let solids = solids_of(&m);
    assert_eq!(solids.len(), 1);
    let (back, t) = &solids[0];
    assert_eq!(t.name, "Existing ground");
    assert!((m.toposolid_thickness(t) - 600.0).abs() < 0.5, "{}", m.toposolid_thickness(t));
    assert!((m.toposolid_area(t) - 1e8).abs() < 1.0);
    let at = [[5000.0, 5000.0], [2000.0, 7000.0], [1000.0, 1000.0], [7500.0, 2500.0], [9000.0, 9000.0], [3500.0, 6000.0]];
    let (was, now) = (ground_heights(&s.model, ground as Id, &at), ground_heights(&m, *back, &at));
    for k in 0..at.len() {
        assert!((was[k] - now[k]).abs() < 0.05, "at {:?}: {}, was {}", at[k], now[k], was[k]);
    }
    let surfaces: Vec<&Toposurface> = m.toposurfaces().map(|(_, t)| t).collect();
    assert_eq!(surfaces.len(), 1);
    assert_eq!(surfaces[0].name, "Survey");
    assert_eq!(surfaces[0].source, "ifc");
    assert_eq!((surfaces[0].points.len(), surfaces[0].triangles.len()), (5, 4));
    let kept = m.toposurface_kept(surfaces[0]);
    assert!((kept.height(P2(25000.0, 5000.0)).unwrap() - 2000.0).abs() < 0.01);
    assert!((kept.height(P2(22500.0, 5000.0)).unwrap() - 1000.0).abs() < 0.01);
}

#[test]
fn an_ifc2x3_terrain_round_trips() {
    let mut s = Session::new();
    let points = json!([[0, 0, 0], [0, 10000, 0], [10000, 0, 0], [10000, 10000, 0], [5000, 5000, 2500]]);
    let boundary = json!([[0, 0], [10000, 0], [10000, 10000], [0, 10000]]);
    let ground = id(&run(&mut s, "toposolid", json!({"boundary": boundary, "points": points, "name": "Ground"})));
    let (tent_points, tent_triangles) = tent();
    let surface = id(&run(&mut s, "toposurface", json!({"points": tent_points, "triangles": tent_triangles, "name": "Survey"})));
    run(&mut s, "move", json!({"ids": [surface], "by": [20000, 0]}));
    let text = crate::ifc::export_as(&s.model, crate::ifc::Origin::default(), crate::ifc::Schema::Ifc2x3);
    // IFC2x3 has no geographic element: each is a proxy whose object type says terrain, the surface an open shell.
    assert!(text.contains("FILE_SCHEMA(('IFC2X3'))"));
    assert!(!text.contains("IFCGEOGRAPHICELEMENT") && !text.contains("IFCTRIANGULATEDFACESET"));
    let proxies: Vec<&str> = text.lines().filter(|l| l.contains("=IFCBUILDINGELEMENTPROXY(") && l.contains(",'TERRAIN',")).collect();
    assert_eq!(proxies.len(), 2, "{text}");
    assert_eq!(text.lines().filter(|l| l.contains("=IFCSHELLBASEDSURFACEMODEL(")).count(), 1);
    assert_eq!(text.lines().filter(|l| l.contains("=IFCOPENSHELL(")).count(), 1);
    let (m, skipped) = read_ifc(&text);
    assert!(skipped.is_empty(), "{skipped:?}");
    let solids = solids_of(&m);
    assert_eq!(solids.len(), 1);
    assert_eq!(solids[0].1.name, "Ground");
    let at = [[5000.0, 5000.0], [2500.0, 2500.0], [9000.0, 1000.0]];
    let (was, now) = (ground_heights(&s.model, ground as Id, &at), ground_heights(&m, solids[0].0, &at));
    for k in 0..at.len() {
        assert!((was[k] - now[k]).abs() < 0.05, "at {:?}: {}, was {}", at[k], now[k], was[k]);
    }
    assert_eq!(m.toposurfaces().count(), 1);
    assert_eq!(m.toposurfaces().next().map(|(_, t)| t.triangles.len()), Some(4));
}

/// An IFC4 file of one storey holding `product`, whose body is the faceted Brep of `faces` over `points` (metres).
fn ifc_of(product: &str, points: &[[f64; 3]], faces: &[&[usize]]) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut n = 100;
    let mut add = |lines: &mut Vec<String>, text: String| {
        n += 1;
        lines.push(format!("#{n}={text};"));
        n
    };
    let corners: Vec<u32> =
        points.iter().map(|p| add(&mut lines, format!("IFCCARTESIANPOINT(({:.3},{:.3},{:.3}))", p[0], p[1], p[2]))).collect();
    let refs = |ids: &[u32]| ids.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(",");
    let mut shell = Vec::new();
    for face in faces {
        let ring: Vec<u32> = face.iter().map(|k| corners[*k]).collect();
        let lp = add(&mut lines, format!("IFCPOLYLOOP(({}))", refs(&ring)));
        let bound = add(&mut lines, format!("IFCFACEOUTERBOUND(#{lp},.T.)"));
        shell.push(add(&mut lines, format!("IFCFACE((#{bound}))")));
    }
    let closed = add(&mut lines, format!("IFCCLOSEDSHELL(({}))", refs(&shell)));
    let brep = add(&mut lines, format!("IFCFACETEDBREP(#{closed})"));
    let rep = add(&mut lines, format!("IFCSHAPEREPRESENTATION(#4,'Body','Brep',(#{brep}))"));
    let shape = add(&mut lines, format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"));
    let ent = add(&mut lines, product.replace("{shape}", &format!("#{shape}")));
    add(&mut lines, format!("IFCRELCONTAINEDINSPATIALSTRUCTURE('3vB2YO$MX4xv5uCqZZG0Xq',$,$,$,(#{ent}),#9)"));
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('ViewDefinition [ReferenceView_V1.2]'),'2;1');\nFILE_NAME('t.ifc','2026-01-01T00:00:00',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
         #1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n#2=IFCUNITASSIGNMENT((#1));\n#3=IFCAXIS2PLACEMENT3D(#20,$,$);\n#20=IFCCARTESIANPOINT((0.,0.,0.));\n\
         #4=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-5,#3,$);\n#5=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,(#4),#2);\n\
         #6=IFCLOCALPLACEMENT($,#3);\n#7=IFCSITE('3rNg_N55v4CRBpQVbZJoHB',$,'Site',$,$,#6,$,$,.ELEMENT.,$,$,$,$,$);\n\
         #8=IFCBUILDING('0iuTdZe6P5NxSrfvOWUzBD',$,'B',$,$,#6,$,$,.ELEMENT.,$,$,$);\n#9=IFCBUILDINGSTOREY('1pzD8pGX12SQzGkR1NSJ2X',$,'Level 1',$,$,#6,$,$,.ELEMENT.,0.);\n\
         #10=IFCRELAGGREGATES('2Y4bJzT9LAnxtGzcRAMJMd',$,$,$,#5,(#7));\n#11=IFCRELAGGREGATES('0sxwUb1cv0SBWhbJ8TLlSo',$,$,$,#7,(#8));\n#12=IFCRELAGGREGATES('1OFLNDlQfAJfxL2bG5gVE6',$,$,$,#8,(#9));\n{}\nENDSEC;\nEND-ISO-10303-21;\n",
        lines.join("\n")
    )
}

#[test]
fn a_baseslab_from_another_tool_comes_in_as_a_toposolid() {
    // A wedge of ground: a 20 m by 10 m rectangle, its top rising from 1 m at the west to 3 m at the east over a ridge,
    // its bottom level at 0.
    let points = [
        [0.0, 0.0, 0.0],
        [20.0, 0.0, 0.0],
        [20.0, 10.0, 0.0],
        [0.0, 10.0, 0.0],
        [0.0, 0.0, 1.0],
        [10.0, 0.0, 2.5],
        [20.0, 0.0, 3.0],
        [20.0, 10.0, 3.0],
        [10.0, 10.0, 2.5],
        [0.0, 10.0, 1.0],
    ];
    let faces: [&[usize]; 9] =
        [&[3, 2, 1, 0], &[4, 5, 8, 9], &[5, 6, 7, 8], &[0, 1, 5, 4], &[1, 6, 5], &[1, 2, 7, 6], &[2, 3, 9, 8], &[2, 8, 7], &[3, 0, 4, 9]];
    let slab = "IFCSLAB('2O2Fr$t4X7Zf8NOew3FLOH',$,'Site ground',$,$,#6,{shape},$,.BASESLAB.)";
    let (m, skipped) = read_ifc(&ifc_of(slab, &points, &faces));
    assert!(skipped.is_empty(), "{skipped:?}");
    let solids = solids_of(&m);
    assert_eq!(solids.len(), 1, "a toposolid, not a floor");
    assert!(!m.elements.values().any(|e| matches!(e, Element::Floor(_))));
    let (ground, t) = &solids[0];
    assert_eq!(t.name, "Site ground");
    assert!((m.toposolid_area(t) - 2e8).abs() < 1.0);
    let heights = ground_heights(&m, *ground, &[[0.0, 5000.0], [5000.0, 5000.0], [10000.0, 2000.0], [15000.0, 8000.0], [20000.0, 5000.0]]);
    for (z, want) in heights.iter().zip([1000.0, 1750.0, 2500.0, 2750.0, 3000.0]) {
        assert!((z - want).abs() < 0.05, "{heights:?}");
    }
    // A geographic element said to be terrain is read the same; one whose top folds over itself comes in as it did, a
    // generic element, and why is said.
    let terrain = "IFCGEOGRAPHICELEMENT('2O2Fr$t4X7Zf8NOew3FLOH',$,'Hill',$,$,#6,{shape},$,.TERRAIN.)";
    let (m, skipped) = read_ifc(&ifc_of(terrain, &points, &faces));
    assert!(skipped.is_empty(), "{skipped:?}");
    assert_eq!(solids_of(&m).len(), 1);
    // An overhang: a second top over part of the first.
    let mut over = points.to_vec();
    over.extend([[2.0, 2.0, 6.0], [8.0, 2.0, 6.0], [5.0, 8.0, 6.0]]);
    let mut faces_over: Vec<&[usize]> = faces.to_vec();
    faces_over.push(&[10, 11, 12]);
    let (m, skipped) = read_ifc(&ifc_of(terrain, &over, &faces_over));
    assert!(solids_of(&m).is_empty() && m.toposurfaces().count() == 0);
    assert!(skipped.iter().any(|s| s.contains("'Hill'") && s.contains("not as terrain") && s.contains("folds over itself")), "{skipped:?}");
}
