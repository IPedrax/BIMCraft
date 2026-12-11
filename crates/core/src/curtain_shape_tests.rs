//! Shaped curtain walls: an edited profile, a top or a base attached, a pattern turned or staggered. Driven through the commands
//! every front end drives, and checked through what the layout, the 3D scene, plans and IFC make of them.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::curtain::{self, Address, Layout, PartKind, Region};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{Element, Wall};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should fail"));
    assert_eq!(*s.model, *before, "a refused {id} changes nothing");
    e
}

fn wall_of(s: &Session, id: u64) -> &Wall {
    let Some(Element::Wall(w)) = s.model.elements.get(id) else { panic!("no wall {id}") };
    w
}

fn layout_of(s: &Session, id: u64) -> Layout {
    curtain::layout(&s.model, wall_of(s, id))
}

/// A wall of a 1000 by 1000 pattern (with `extra` over it), 3000 long and 3000 high, its profile `profile` if it's given.
fn shaped(extra: Value, profile: Value) -> (Session, u64) {
    let mut s = Session::new();
    let mut c = json!({"columns": {"segments": [1000]}, "rows": {"segments": [1000]}});
    for (k, v) in extra.as_object().into_iter().flatten() {
        c[k] = v.clone();
    }
    run(&mut s, "type", json!({"category": "wall", "name": "CW", "curtain": c}));
    let id = run(&mut s, "wall", json!({"points": [[0, 0], [3000, 0]], "type": "CW", "height": 3000}))["ids"][0].as_u64().unwrap();
    if !profile.is_null() {
        run(&mut s, "modify", json!({"id": id, "profile": profile}));
    }
    (s, id)
}

const GABLE: [[f64; 2]; 5] = [[0.0, 0.0], [3000.0, 0.0], [3000.0, 3000.0], [1500.0, 4500.0], [0.0, 3000.0]];

fn gable() -> Value {
    json!([GABLE])
}

/// A part's kind, place, outline and holes on the face.
type Face = (PartKind, Address, Vec<P2>, Vec<Vec<P2>>);

/// Each part's face, with its kind and place.
fn faces(l: &Layout) -> Vec<Face> {
    l.parts
        .iter()
        .filter_map(|p| {
            let s = l.shapes.get(p.shape as usize)?;
            let (outline, holes) = l.face_of(p)?;
            Some((s.kind, p.address, outline, holes))
        })
        .collect()
}

/// Whether `p` is in `r` or within a hair of its edge.
fn within(r: &[Region], p: P2) -> bool {
    r.iter().any(|r| r.contains(p) || r.edges().any(|(_, _, a, b)| geom::dist_to_segment(p, a, b) < 1e-3))
}

/// What every shaped layout holds to: each part inside the region, no two overlapping on the face but where a mullion runs
/// through a crossing, and every cut part a closed solid.
fn sound(l: &Layout) {
    assert!(!l.region.is_empty(), "a shaped wall has its region");
    let all = faces(l);
    for (kind, at, outline, holes) in &all {
        for p in outline.iter().chain(holes.iter().flatten()) {
            assert!(within(&l.region, *p), "{kind:?} {at:?} reaches out of the region at {p:?}");
        }
    }
    // The panels lie apart from each other and from every mullion.
    let area = |o: &Vec<P2>, h: &Vec<Vec<P2>>| geom::area(o) + h.iter().map(|x| geom::area(x)).sum::<f64>();
    let panels: f64 = all.iter().filter(|x| x.0 == PartKind::Panel).map(|x| area(&x.2, &x.3)).sum();
    let edges: f64 = all.iter().filter(|x| matches!(x.1, Address::Edge { .. })).map(|x| area(&x.2, &x.3)).sum();
    let region: f64 = l.region.iter().map(Region::area).sum();
    assert!(panels + edges <= region + 1.0, "panels {panels} and border mullions {edges} overlap in a region of {region}");
    for s in l.shapes.iter().filter(|s| s.face.is_some()) {
        closed(&s.tris());
    }
}

/// Every edge of the mesh is two triangles', each way once: a closed solid.
fn closed(tris: &[[[f64; 3]; 3]]) {
    let key = |p: [f64; 3]| p.map(|x| (x * 1000.0).round() as i64);
    let mut edges: HashMap<([i64; 3], [i64; 3]), i32> = HashMap::new();
    for t in tris {
        for i in 0..3 {
            let (a, b) = (key(t[i]), key(t[(i + 1) % 3]));
            *edges.entry((a, b)).or_default() += 1;
            *edges.entry((b, a)).or_default() -= 1;
        }
    }
    assert!(edges.values().all(|n| *n == 0), "an open mesh: {} unmatched edges", edges.values().filter(|n| **n != 0).count());
}

#[test]
fn a_gable_profile_cuts_the_top_row_into_triangles_and_borders_its_slopes() {
    let (s, id) = shaped(json!({}), gable());
    let l = layout_of(&s, id);
    sound(&l);
    // A border mullion along each of its five edges.
    for edge in 0..5 {
        assert!(l.parts.iter().any(|p| p.address == Address::Edge { column: 0, row: edge }), "edge {edge}");
    }
    // Nothing of the rectangle's own borders: the region's take their place.
    assert!(!l.parts.iter().any(|p| matches!(p.address, Address::Vertical { column: 0, .. } | Address::Horizontal { row: 0, .. })));
    // The cells under the slopes are triangles, the rest stay boxes, shared.
    let all = faces(&l);
    let triangle = |a: &Address| all.iter().any(|x| x.1 == *a && x.0 == PartKind::Panel && geom::corners(&x.2).len() == 3);
    assert!(triangle(&Address::Cell { column: 0, row: 3 }), "under the left slope");
    assert!(triangle(&Address::Cell { column: 2, row: 3 }), "under the right slope");
    let boxed = l.parts.iter().filter(|p| l.shapes[p.shape as usize].kind == PartKind::Panel && l.shapes[p.shape as usize].face.is_none());
    assert!(boxed.count() >= 6, "the whole cells below stay boxes");
    // Nothing over the slope.
    let under = |p: P2| p.1 <= 3000.0 + p.0.min(3000.0 - p.0) + 1e-3;
    assert!(all.iter().all(|x| x.2.iter().all(|p| under(*p))));
    // In 3D, every solid of it is under the ridge, and a cut one is a closed mesh.
    let solids: Vec<_> = crate::view3d::solids(&s.model).into_iter().filter(|x| x.owner() == id).collect();
    assert!(!solids.is_empty());
    for x in &solids {
        let (lo, hi) = x.heights();
        assert!(lo >= -1e-6 && hi <= 4500.0 + 1e-6, "{lo} to {hi}");
    }
    // IFC: a plate for each panel, a member for each mullion, each its own GlobalId.
    let f = crate::ifc::export(&s.model);
    let count = |kind: PartKind| l.parts.iter().filter(|p| l.shapes[p.shape as usize].kind == kind).count();
    assert_eq!(f.matches("IFCPLATE(").count(), count(PartKind::Panel));
    assert_eq!(f.matches("IFCMEMBER(").count(), count(PartKind::Mullion));
    let ids: Vec<&str> =
        f.lines().filter(|x| x.contains("IFCPLATE(") || x.contains("IFCMEMBER(")).filter_map(|x| x.split('\'').nth(1)).collect();
    let unique: std::collections::HashSet<_> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len(), "GlobalIds are each one part's");
}

#[test]
fn a_hole_in_the_profile_has_borders_round_it_and_no_panel_in_it() {
    let outline = [[0, 0], [3000, 0], [3000, 3000], [0, 3000]];
    // One inside a cell, one across a grid line.
    let inner = [[1300, 1300], [1700, 1300], [1700, 1700], [1300, 1700]];
    let across = [[600, 400], [1400, 400], [1400, 700], [600, 700]];
    let (s, id) = shaped(json!({}), json!([outline, inner, across]));
    let l = layout_of(&s, id);
    sound(&l);
    for ring in 1..=2 {
        for edge in 0..4 {
            assert!(l.parts.iter().any(|p| p.address == Address::Edge { column: ring, row: edge }), "ring {ring} edge {edge}");
        }
    }
    let all = faces(&l);
    // No panel covers what's in a hole.
    for p in [P2(1500.0, 1500.0), P2(1000.0, 550.0)] {
        let covered = all.iter().any(|x| x.0 == PartKind::Panel && geom::contains(&x.2, p) && !x.3.iter().any(|h| geom::contains(h, p)));
        assert!(!covered, "{p:?}");
    }
    // The panel round the hole inside its cell has it as a hole.
    assert!(all.iter().any(|x| x.1 == Address::Cell { column: 1, row: 1 } && x.3.len() == 1), "a panel with a hole");
    // The mullion across the hole stops at it.
    let v = all.iter().filter(|x| matches!(x.1, Address::Vertical { column: 1, row: 0 })).count();
    assert_eq!(v, 2, "the line through the hole leaves a mullion either side of it");
}

#[test]
fn a_sloped_top_a_notch_and_a_triangle_cut_it_too() {
    let shed = json!([[[0, 0], [3000, 0], [3000, 2000], [0, 3500]]]);
    let notch = json!([[[0, 0], [3000, 0], [3000, 3000], [2000, 3000], [2000, 1500], [1200, 1500], [1200, 3000], [0, 3000]]]);
    let triangle = json!([[[0, 0], [3000, 0], [1200, 2600]]]);
    for profile in [shed, notch, triangle] {
        let (s, id) = shaped(json!({}), profile.clone());
        let l = layout_of(&s, id);
        sound(&l);
        let edges = profile[0].as_array().unwrap().len() as i64;
        let along: usize = l.parts.iter().filter(|p| matches!(p.address, Address::Edge { .. })).count();
        assert_eq!(along as i64, edges, "{profile}: a border along each edge");
        // A plan cuts the mullion standing on the middle grid line, wherever the region leaves one.
        let level = s.model.levels()[0].0;
        let d = crate::render::plan(&s.model, level, 1600, 400);
        assert!(crate::render::png(&d).is_ok(), "{profile}");
        assert!(d.owners.contains(&Some(id)), "{profile}");
    }
}

#[test]
fn an_edge_mullion_takes_another_type_or_none_and_comes_back() {
    let (mut s, id) = shaped(json!({}), gable());
    run(&mut s, "type", json!({"category": "mullion", "name": "Wide", "width": 120, "depth": 150}));
    let edge =
        |s: &Session| faces(&layout_of(s, id)).into_iter().filter(|x| x.1 == Address::Edge { column: 0, row: 3 }).collect::<Vec<_>>();
    let narrow = geom::area(&edge(&s)[0].2);
    run(&mut s, "curtain_part", json!({"wall": id, "part": "edge", "column": 0, "row": 3, "type": "Wide"}));
    let wide = geom::area(&edge(&s)[0].2);
    assert!(wide > narrow * 2.0, "{wide} against {narrow}");
    run(&mut s, "curtain_part", json!({"wall": id, "part": "edge", "column": 0, "row": 3, "type": null}));
    assert!(edge(&s).is_empty(), "none");
    sound(&layout_of(&s, id));
    // A place with none there can take a type again.
    run(&mut s, "curtain_part", json!({"wall": id, "part": "edge", "column": 0, "row": 3, "type": curtain::RECTANGULAR_MULLION}));
    assert_eq!(edge(&s).len(), 1);
    assert!(s.execute("curtain_part", &json!({"wall": id, "part": "edge", "column": 0, "row": 9, "type": null})).is_err());
}

#[test]
fn picking_a_shaped_wall_finds_its_border_and_the_triangle_under_it() {
    let (s, id) = shaped(json!({}), gable());
    let l = layout_of(&s, id);
    // On the left slope, halfway up the triangle's cell.
    let on_slope = l.at(500.0, 3500.0, 10.0);
    assert_eq!(on_slope.first(), Some(&Address::Edge { column: 0, row: 3 }), "{on_slope:?}");
    let inside = l.at(400.0, 3200.0, 10.0);
    assert_eq!(inside.last(), Some(&Address::Cell { column: 0, row: 3 }), "{inside:?}");
    // Over the slope, nothing.
    assert!(l.at(200.0, 4200.0, 10.0).is_empty());
    // A grid line inside it can still be picked, to move.
    assert!(l.at(1000.0, 1500.0, 10.0).contains(&Address::VerticalGrid { column: 1, row: 0 }));
    // Its mark in 3D is its own face: a triangle.
    let rings = curtain::face_rings(&l, &s.model, wall_of(&s, id), Address::Cell { column: 0, row: 3 });
    assert_eq!(rings.len(), 1);
    assert_eq!(rings[0].len(), 3);
}

#[test]
fn a_profile_is_refused_on_a_curved_or_slanted_curtain_wall_and_reset_brings_the_rectangle_back() {
    let (mut s, id) = shaped(json!({}), gable());
    assert!(fails(&mut s, "modify", json!({"id": id, "arc": 30})).contains("curved"));
    assert!(fails(&mut s, "modify", json!({"id": id, "slant": 10})).contains("slanted"));
    run(&mut s, "modify", json!({"id": id, "profile": []}));
    let l = layout_of(&s, id);
    assert!(l.region.is_empty());
    assert!(l.parts.iter().all(|p| !matches!(p.address, Address::Edge { .. })));
    // A plain wall in one of its cells stays a rectangle fitted to it: a profile given it doesn't last.
    let made = run(&mut s, "curtain_panel_wall", json!({"wall": id, "column": 1, "row": 1}))["id"].as_u64().unwrap();
    let _ = s.execute("modify", &json!({"id": made, "profile": gable()}));
    assert!(wall_of(&s, made).profile.is_empty());
}

#[test]
fn a_wall_in_a_cell_stays_where_the_profile_leaves_its_cell_whole() {
    let (mut s, id) = shaped(json!({}), gable());
    run(&mut s, "curtain_panel_wall", json!({"wall": id, "column": 1, "row": 1}));
    assert!(layout_of(&s, id).walls.iter().any(|h| (h.column, h.row) == (1, 1)));
    // Under the slope a cell isn't whole: a wall there would leave it.
    let e = s.execute("curtain_panel_wall", &json!({"wall": id, "column": 0, "row": 3}));
    assert!(e.is_err() || !layout_of(&s, id).walls.iter().any(|h| (h.column, h.row) == (0, 3)));
}

#[test]
fn a_shaped_wall_goes_through_a_file() {
    let (mut s, id) = shaped(json!({"angle": 30, "rows": {"segments": [1000, 1000], "offsets": [0, 250]}}), gable());
    run(&mut s, "curtain_part", json!({"wall": id, "part": "edge", "column": 0, "row": 2, "type": null}));
    let (back, left_out) = crate::model::Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    let w = back.wall(back.guid(id)).unwrap();
    assert_eq!(curtain::layout(&back, w), layout_of(&s, id));
}

// ---------- attached ----------

/// A sloped floor over the wall, rising 10° east from 3500 mm at its start: its underside 200 mm below that.
fn sloped_floor(s: &mut Session) -> (u64, f64) {
    let boundary = json!([[-1000, -1000], [4000, -1000], [4000, 1000], [-1000, 1000]]);
    let f = run(s, "floor", json!({"boundary": boundary, "level": 100000, "offset": 3500, "slope": 10, "arrow": [[0, 0], [3000, 0]]}));
    (f["id"].as_u64().unwrap(), 10f64.to_radians().tan())
}

#[test]
fn a_curtain_wall_attached_to_a_sloped_floor_stops_under_it() {
    let (mut s, id) = shaped(json!({}), Value::Null);
    let (floor, _) = sloped_floor(&mut s);
    run(&mut s, "modify", json!({"id": id, "attach_top": floor}));
    let l = layout_of(&s, id);
    sound(&l);
    let base = s.model.own_base(wall_of(&s, id));
    let under = |u: f64| crate::walls::underside(&s.model, floor, P2(u, 0.0)).unwrap() - base;
    // Rising: past its own 3000 mm at the east end, the grid has another row there.
    assert!(under(3000.0) > 3000.0 + 100.0);
    for (_, at, outline, _) in faces(&l) {
        for p in outline {
            assert!(p.1 <= under(p.0) + 5.0, "{at:?} reaches {p:?} over the floor at {}", under(p.0));
        }
    }
    // The top border follows the slope, and some top panels are cut to it.
    assert!(
        faces(&l)
            .iter()
            .any(|x| x.0 == PartKind::Panel && geom::corners(&x.2).len() == 4 && x.2.iter().any(|p| (p.1 - under(p.0)).abs() < 200.0))
    );
    // Detached, it's the rectangle again.
    run(&mut s, "modify", json!({"id": id, "attach_top": null}));
    assert!(layout_of(&s, id).region.is_empty());
}

#[test]
fn attached_and_profiled_both_cut_it() {
    let (mut s, id) = shaped(json!({}), gable());
    let (floor, _) = sloped_floor(&mut s);
    run(&mut s, "modify", json!({"id": id, "attach_top": floor}));
    let l = layout_of(&s, id);
    sound(&l);
    let base = s.model.own_base(wall_of(&s, id));
    let under = |u: f64| crate::walls::underside(&s.model, floor, P2(u, 0.0)).unwrap() - base;
    let top = l.parts.iter().filter_map(|p| l.face_of(p)).flat_map(|(o, _)| o).map(|p| p.1).fold(0.0, f64::max);
    // The floor cuts the gable's ridge off.
    assert!(top < 4500.0 - 100.0 && top <= under(3000.0) + 5.0, "{top}");
    for (_, at, outline, _) in faces(&l) {
        for p in outline {
            assert!(p.1 <= under(p.0) + 5.0 && p.1 <= 3000.0 + p.0.min(3000.0 - p.0) + 5.0, "{at:?} at {p:?}");
        }
    }
    // A curved or slanted one can't be attached yet.
    run(&mut s, "modify", json!({"id": id, "profile": []}));
    assert!(fails(&mut s, "modify", json!({"id": id, "slant": 10})).contains("attached"));
}

// ---------- staggered and turned ----------

/// The vertical mullions' lines in each row, by the row's bottom.
fn verticals(l: &Layout) -> Vec<(i64, f64)> {
    let mut out: Vec<(i64, f64)> = faces(l)
        .into_iter()
        .filter(|x| matches!(x.1, Address::Vertical { .. }))
        .map(|x| {
            let Address::Vertical { row, .. } = x.1 else { panic!("{:?}", x.1) };
            let (lo, hi) = x.2.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.0), hi.max(p.0)));
            (row, ((lo + hi) / 2.0).round())
        })
        .collect();
    out.sort_by(|a, b| a.partial_cmp(b).unwrap());
    out.dedup();
    out
}

#[test]
fn rows_of_two_the_second_offset_half_a_module_lay_a_brick_bond() {
    let (s, id) = shaped(json!({"rows": {"segments": [500, 500], "offsets": [0, 500]}}), Value::Null);
    let l = layout_of(&s, id);
    assert!(l.free);
    sound(&l);
    let v = verticals(&l);
    let row = |r: i64| v.iter().filter(|x| x.0 == r).map(|x| x.1).collect::<Vec<_>>();
    assert_eq!(row(0), vec![1000.0, 2000.0]);
    assert_eq!(row(1), vec![500.0, 1500.0, 2500.0]);
    assert_eq!(row(2), vec![1000.0, 2000.0]);
    // The horizontals run through, unbroken by the staggered verticals.
    let h = faces(&l).into_iter().filter(|x| matches!(x.1, Address::Horizontal { row: 1, .. })).count();
    assert!(h >= 3);
    // A half panel at each end of the shifted rows.
    let cells = faces(&l).into_iter().filter(|x| x.0 == PartKind::Panel && matches!(x.1, Address::Cell { row: 1, .. })).count();
    assert_eq!(cells, 4);
}

#[test]
fn each_row_of_the_pattern_has_its_own_offset() {
    // Three rows to the module, offset 0, 250 and 600: no row's offset adds to the one below's.
    let (s, id) = shaped(json!({"rows": {"segments": [500, 500, 500], "offsets": [0, 250, 600]}}), Value::Null);
    let l = layout_of(&s, id);
    sound(&l);
    let v = verticals(&l);
    let row = |r: i64| v.iter().filter(|x| x.0 == r).map(|x| x.1).collect::<Vec<_>>();
    assert_eq!(row(0), vec![1000.0, 2000.0]);
    assert_eq!(row(1), vec![250.0, 1250.0, 2250.0]);
    assert_eq!(row(2), vec![600.0, 1600.0, 2600.0]);
    assert_eq!(row(3), vec![1000.0, 2000.0], "the module again");
    assert_eq!(row(4), vec![250.0, 1250.0, 2250.0]);
    // An offset of every row the same is a pattern laid on from there, no stagger.
    let (s, id) = shaped(json!({"rows": {"segments": [500], "offsets": [300]}}), Value::Null);
    let v = verticals(&layout_of(&s, id));
    assert!((0..6).all(|r| v.iter().filter(|x| x.0 == r).map(|x| x.1).collect::<Vec<_>>() == vec![300.0, 1300.0, 2300.0]), "{v:?}");
}

#[test]
fn a_columns_offset_staggers_the_rows_in_it() {
    let (s, id) = shaped(json!({"columns": {"segments": [500, 500], "offsets": [0, 500]}}), Value::Null);
    let l = layout_of(&s, id);
    sound(&l);
    // The horizontals' heights in the first two columns differ by the offset.
    let heights = |column: i64| {
        let mut out: Vec<f64> = faces(&l)
            .into_iter()
            .filter(|x| matches!(x.1, Address::Horizontal { column: c, .. } if c == column))
            .map(|x| (x.2.iter().map(|p| p.1).sum::<f64>() / x.2.len() as f64).round())
            .collect();
        out.sort_by(f64::total_cmp);
        out
    };
    assert_eq!(heights(0), vec![1000.0, 2000.0]);
    assert_eq!(heights(1), vec![500.0, 1500.0, 2500.0]);
}

#[test]
fn a_pattern_turned_45_degrees_is_diamonds() {
    let (s, id) = shaped(json!({"angle": 45}), Value::Null);
    let l = layout_of(&s, id);
    sound(&l);
    let all = faces(&l);
    // A whole panel inside: four corners, each side at 45°.
    let whole = all
        .iter()
        .filter(|x| x.0 == PartKind::Panel)
        .find(|x| {
            let c = geom::corners(&x.2);
            c.len() == 4 && geom::ring_edges(&c).all(|(a, b)| ((b.0 - a.0).abs() - (b.1 - a.1).abs()).abs() < 1e-6)
        })
        .expect("a diamond");
    assert!(geom::area(&whole.2) > 500_000.0, "most of a 1000 mm module: {}", geom::area(&whole.2));
    // The edges of the wall cut the rest into triangles.
    assert!(all.iter().any(|x| x.0 == PartKind::Panel && geom::corners(&x.2).len() == 3));
    // A mullion runs at 45°.
    assert!(all.iter().any(|x| x.0 == PartKind::Mullion
        && !matches!(x.1, Address::Edge { .. })
        && geom::ring_edges(&x.2).any(|(a, b)| a.dist(b) > 300.0 && ((b.0 - a.0).abs() - (b.1 - a.1).abs()).abs() < 1e-6)));
    // Picked by its face.
    let c = geom::centroid(&whole.2);
    assert_eq!(l.at(c.0, c.1, 1.0).last(), Some(&whole.1));
    // A diamond keeps its place's type.
    let mut s = s;
    let Address::Cell { column, row } = whole.1 else { panic!("{:?}", whole.1) };
    run(&mut s, "curtain_part", json!({"wall": id, "part": "panel", "column": column, "row": row, "type": curtain::SPANDREL}));
    let l = layout_of(&s, id);
    let p = l.parts.iter().find(|p| p.address == whole.1).unwrap();
    assert_eq!(l.shapes[p.shape as usize].type_name, curtain::SPANDREL);
}

#[test]
fn a_turned_or_staggered_pattern_refuses_what_it_cant_have_yet() {
    let (mut s, id) = shaped(json!({}), Value::Null);
    run(&mut s, "curtain_grid", json!({"wall": id, "way": "vertical", "at": 1500}));
    let turned = json!({"category": "wall", "name": "Turned", "curtain": {"columns": {"segments": [1000]}, "rows": {"segments": [1000]}, "angle": 30}});
    run(&mut s, "type", turned);
    assert!(fails(&mut s, "modify", json!({"id": id, "type": "Turned"})).contains("grids"));
    let both = json!({"category": "wall", "name": "Both", "curtain": {"columns": {"segments": [1000], "offsets": [10]}, "rows": {"segments": [1000], "offsets": [10]}}});
    assert!(fails(&mut s, "type", both).contains("both"));
    let more = json!({"category": "wall", "name": "More", "curtain": {"columns": {"segments": [1000]}, "rows": {"segments": [1000], "offsets": [0, 500]}}});
    assert!(fails(&mut s, "type", more).contains("offsets for 1 segments"));
    let wild = json!({"category": "wall", "name": "Wild", "curtain": {"columns": {"segments": [1000]}, "rows": {"segments": [1000], "offsets": [1e300]}}});
    assert!(fails(&mut s, "type", wild).contains("offset"));
    let bad = json!({"category": "wall", "name": "Bad", "curtain": {"columns": {"segments": [1000]}, "rows": {"segments": [1000]}, "angle": 400}});
    assert!(fails(&mut s, "type", bad).contains("angle"));
    let (mut s, id) = shaped(json!({"angle": 30}), Value::Null);
    assert!(fails(&mut s, "modify", json!({"id": id, "arc": 30})).contains("curved"));
    // Slanted, it leans with its wall.
    run(&mut s, "modify", json!({"id": id, "slant": 15}));
    assert!(layout_of(&s, id).surface.leans());
}
