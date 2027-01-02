//! Parts of building elements (`parts.rs`): their solids and what those measure, worked out by hand for each kind of host and
//! whatever cuts it, and the commands that make, change and list them.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Guid, Id, Model};
use crate::parts::{BuildingPart, Source};
use crate::parts_tests::{fails, historic, id_of, layer_part, layers, made, part, put, run, shown, three};
use crate::view3d::P3;

/// A solid's volume, mm³, each closed piece's signed by the way its triangles face.
fn held(pieces: &[Vec<[P3; 3]>]) -> f64 {
    let six =
        |[a, b, c]: &[P3; 3]| a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
    pieces.iter().flatten().map(six).sum::<f64>() / 6.0
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * (1.0 + b.abs())
}

/// The box round a solid: its lowest corner and its highest.
fn extent(pieces: &[Vec<[P3; 3]>]) -> (P3, P3) {
    pieces.iter().flatten().flatten().fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(lo, hi), p| {
        (std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k])))
    })
}

/// What `p` measures: its solid, whose pieces are each closed and turned out, its net area (none, NaN) and its net volume.
fn measure(m: &Model, p: &BuildingPart) -> (Vec<Vec<[P3; 3]>>, f64, f64) {
    let solid = m.part_solid(p).unwrap();
    for piece in &solid {
        assert!(crate::project_geometry::occupied(piece).is_some_and(|v| v > 0.0), "each piece is closed, its triangles facing out");
    }
    let (area, volume) = m.part_quantities(p).unwrap();
    assert!(near(volume, held(&solid)), "{volume} of a solid of {}", held(&solid));
    (solid, area.unwrap_or(f64::NAN), volume)
}

fn measured(m: &Model, id: Id) -> (Vec<Vec<[P3; 3]>>, f64, f64) {
    measure(m, part(m, id))
}

/// All of element `host`, measured as if it had no other part.
fn whole(m: &Model, host: Id) -> (Vec<Vec<[P3; 3]>>, f64, f64) {
    let mut m = m.clone();
    for id in m.parts_of(host) {
        m.elements.remove(id);
    }
    measure(&m, &BuildingPart::new(m.guid(host), Source::Whole))
}

/// The areas, m², and volumes, m³, of the parts of `host`, which `create_parts` makes.
fn taken_apart(s: &mut Session, host: Id) -> Vec<(f64, f64)> {
    run(s, "create_parts", json!({"id": host}));
    apart(&s.model, host)
}

fn apart(m: &Model, host: Id) -> Vec<(f64, f64)> {
    m.parts_of(host).into_iter().map(|id| measured(m, id)).map(|(_, a, v)| (a / 1e6, v / 1e9)).collect()
}

#[track_caller]
fn all_near(got: &[(f64, f64)], want: &[(f64, f64)]) {
    assert_eq!(got.len(), want.len(), "{got:?}");
    assert!(got.iter().zip(want).all(|(g, w)| near(g.0, w.0) && near(g.1, w.1)), "{got:?}, not {want:?}");
}

/// The volume the 3D view draws of each layer of `host`, m³: its solids split into their layers.
pub(crate) fn drawn(m: &Model, host: Id) -> BTreeMap<usize, f64> {
    let mut out = BTreeMap::new();
    for s in crate::view3d::solids(m).into_iter().filter(|s| s.owner() == host) {
        for (piece, k) in crate::view3d::layered_with_at(m, s, None) {
            let mut tris = Vec::new();
            piece.tris(&mut tris);
            *out.entry(k.unwrap()).or_default() += held(&[tris.into_iter().map(|t| t.p).collect()]) / 1e9;
        }
    }
    out
}

/// The layers of `host` hold what the 3D view draws of each, and between them all of it.
#[track_caller]
fn as_drawn(m: &Model, host: Id) {
    let ids = m.parts_of(host);
    let drawn = drawn(m, host);
    for (k, id) in ids.iter().enumerate() {
        let v = measured(m, *id).2 / 1e9;
        assert!((v - drawn[&k]).abs() < 1e-6 * drawn[&k], "layer {k} of {host}: {v} m³, drawn {}", drawn[&k]);
    }
    let sum: f64 = ids.iter().map(|id| measured(m, *id).2).sum();
    let all = whole(m, host).2;
    assert!((sum - all).abs() < 1e-6 * all, "the layers of {host} hold {sum}, all of it {all}");
}

// ---------- walls ----------

#[test]
fn a_walls_part_is_its_layer_between_the_layers_faces() {
    let (mut s, wall) = historic();
    let ids = three(&mut s, wall);
    let m = &s.model;
    // The wall runs east, so its exterior side is north: 250 mm from its centre line, the plaster's first 20 of them.
    for (id, (y0, y1), thick) in [(ids[0], (230.0, 250.0), 20.0), (ids[1], (-230.0, 230.0), 460.0), (ids[2], (-250.0, -230.0), 20.0)] {
        let (solid, area, volume) = measured(m, id);
        assert_eq!(extent(&solid), ([0.0, y0, 0.0], [4000.0, y1, 3000.0]));
        assert!(near(volume, 12e6 * thick) && near(area, 12e6), "{area} mm², {volume} mm³");
    }
    let (solid, area, volume) = whole(m, wall);
    assert_eq!(extent(&solid), ([0.0, -250.0, 0.0], [4000.0, 250.0, 3000.0]));
    assert!(near(volume, 12e6 * 500.0) && near(area, 12e6));
    let all = BuildingPart::new(m.guid(wall), Source::Whole);
    assert_eq!((m.part_thickness(&all), m.part_material(&all).as_deref()), (Some(500.0), Some("Rubble Masonry")));
    assert!(m.part_conflict(&all).is_some_and(|c| c.contains("would be counted twice with them")));
}

#[test]
fn doors_and_windows_are_out_of_a_walls_parts_which_follow_it() {
    let (mut s, wall) = historic();
    let ids = three(&mut s, wall);
    run(&mut s, "type", json!({"category": "window", "name": "W 1000x1200", "width": 1000, "height": 1200, "sill": 900}));
    run(&mut s, "type", json!({"category": "door", "name": "D 900x2100", "width": 900, "height": 2100}));
    let window = id_of(&run(&mut s, "window", json!({"at": [1500, 0], "type": "W 1000x1200"})));
    run(&mut s, "door", json!({"at": [3000, 0], "type": "D 900x2100"}));
    let net = 12.0 - 1.2 - 1.89;
    all_near(&apart(&s.model, wall), &[(net, net * 0.02), (net, net * 0.46), (net, net * 0.02)]);
    as_drawn(&s.model, wall);
    // The window gone, the wall longer, taller and elsewhere, its plaster thicker: nothing of a part was stored.
    let before = part(&s.model, ids[0]).clone();
    run(&mut s, "delete", json!({"ids": [window]}));
    run(&mut s, "modify", json!({"id": wall, "end": [6000, 0], "height": 3500}));
    run(&mut s, "move", json!({"ids": [wall], "by": [1000, 2000]}));
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Historic - 500mm", "layers": [
            {"function": "finish", "material": "Lime Plaster", "thickness": 35},
            {"function": "structure", "material": "Rubble Masonry", "thickness": 400},
            {"function": "finish", "material": "Lime Plaster", "thickness": 20},
        ]}),
    );
    let net = 21.0 - 1.89;
    all_near(&apart(&s.model, wall), &[(net, net * 0.035), (net, net * 0.4), (net, net * 0.02)]);
    assert_eq!(extent(&measured(&s.model, ids[0]).0).0[0], 1000.0);
    assert_eq!(*part(&s.model, ids[0]), before);
    run(&mut s, "undo", json!({"count": 4}));
    let net = 12.0 - 1.2 - 1.89;
    all_near(&apart(&s.model, wall)[..1], &[(net, net * 0.02)]);
}

#[test]
fn a_walls_layer_is_measured_on_the_face_of_its_own_side() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Three", "layers": [
            {"function": "finish", "thickness": 20}, {"function": "structure", "thickness": 460}, {"function": "finish", "thickness": 15}
        ]}),
    );
    // Drawn clockwise, so each wall's exterior, its left, is outside the room.
    let walls = made(&run(
        &mut s,
        "wall",
        json!({"points": [[0, 0], [0, 6000], [8000, 6000], [8000, 0]], "closed": true, "type": "Three", "height": 3000}),
    ));
    let areas: Vec<f64> = taken_apart(&mut s, walls[0]).iter().map(|q| q.0).collect();
    // 6 m between the axes' corners, the wall 495 mm thick: outside 6.495 m long, its masonry's outer face 6.455 m, the
    // room's face 5.505 m.
    assert!(areas.iter().zip([19.485, 19.365, 16.515]).all(|(a, b)| near(*a, b)), "{areas:?}");
    as_drawn(&s.model, walls[0]);
}

/// What three layers measure: each one's area, m², and volume, m³.
type Three = [(f64, f64); 3];

/// A room of four historic walls, 6 m and 8 m between their axes' corners, each drawn with its exterior outside, and for each
/// wall what its three layers measure by hand: area, m², and volume, m³. At a corner the finishes mitre and the masonry of the
/// wall of the lower GUID runs through to the far face of the other's, which stops at its near one (`walls::compound`).
fn room() -> (Session, Vec<(Id, Three)>) {
    let (mut s, wall) = historic();
    run(&mut s, "delete", json!({"ids": [wall]}));
    let points = json!([[0, 0], [0, 6000], [8000, 6000], [8000, 0]]);
    let ids = made(&run(&mut s, "wall", json!({"points": points, "closed": true, "type": "Historic - 500mm", "height": 3000})));
    let m = &s.model;
    let by_hand = |k: usize| {
        let long = [6.0, 8.0][k % 2];
        let runs = |other: usize| if m.guid(ids[k]) < m.guid(ids[other % 4]) { 0.23 } else { -0.23 };
        let core = (long + runs(k + 1) + runs(k + 3)) * 3.0;
        // Each finish is a trapezoid in plan, measured on its face and swept by its middle.
        [((long + 0.5) * 3.0, (long + 0.48) * 0.06), (core, core * 0.46), ((long - 0.5) * 3.0, (long - 0.48) * 0.06)]
    };
    let want = (0..4).map(|k| (ids[k], by_hand(k))).collect();
    (s, want)
}

#[test]
fn at_a_square_corner_the_core_that_runs_through_leaves_no_layer_more_than_it_has() {
    let (mut s, want) = room();
    for (wall, layers) in &want {
        all_near(&taken_apart(&mut s, *wall), layers);
        as_drawn(&s.model, *wall);
    }
}

#[test]
fn what_cuts_walls_that_meet_at_a_square_corner_cuts_each_layer_by_its_own() {
    let (mut s, want) = room();
    holed(&mut s);
    for (wall, layers) in &want {
        run(&mut s, "window", json!({"wall": wall, "offset": 3000, "family": "Holed"}));
        let thick = [0.02, 0.46, 0.02];
        let less: Vec<(f64, f64)> = layers.iter().zip(thick).map(|((a, v), t)| (a - 1.5, v - 1.5 * t)).collect();
        all_near(&taken_apart(&mut s, *wall), &less);
    }
    // A floor through all four, over the windows, takes its thickness of each layer's height.
    let (mut s, want) = room();
    let floor = id_of(&run(
        &mut s,
        "floor",
        json!({"boundary": [[-1000, -1000], [9000, -1000], [9000, 7000], [-1000, 7000]], "type": "Generic - 200mm", "offset": 1500}),
    ));
    for (wall, layers) in &want {
        run(&mut s, "join_geometry", json!({"first": floor, "second": wall}));
        let left = layers.map(|(a, v)| (a * 2.8 / 3.0, v * 2.8 / 3.0));
        all_near(&taken_apart(&mut s, *wall), &left);
    }
}

#[test]
fn a_wall_split_along_its_length_by_what_it_is_attached_to_has_each_face_once() {
    // Under a ridge: its two halves meet along its middle, on no face of a layer's.
    let (mut s, wall) = historic();
    let boundary = json!([[-1000, -3000], [5000, -3000], [5000, 3000], [-1000, 3000]]);
    let roof = id_of(&run(&mut s, "roof", json!({"boundary": boundary, "slope": 30, "gable": true})));
    run(&mut s, "modify", json!({"id": wall, "attach_top": roof}));
    let layers = taken_apart(&mut s, wall);
    // The plasters' faces are 250 mm down each slope from the ridge, the masonry's 230 mm; a plaster's middle is 240 mm down.
    let ridge = extent(&whole(&s.model, wall).0).1[2] / 1000.0;
    let fall = 30f64.to_radians().tan();
    let side = |across: f64| 4.0 * (ridge - across * fall);
    let plaster = (side(0.25), side(0.24) * 0.02);
    all_near(&layers, &[plaster, (side(0.23), side(0.115) * 0.46), plaster]);
    let (_, area, _) = whole(&s.model, wall);
    assert!(near(area / 1e6, side(0.25)), "{area}");
    // Under the edge of a floor that ends on its middle: the exterior half stops at the floor's underside, the other goes on up.
    run(&mut s, "modify", json!({"id": wall, "attach_top": null}));
    let boundary = json!([[-1000, 0], [5000, 0], [5000, 3000], [-1000, 3000]]);
    let floor = id_of(&run(&mut s, "floor", json!({"boundary": boundary, "type": "Generic - 200mm", "offset": 3000})));
    run(&mut s, "modify", json!({"id": wall, "attach_top": floor}));
    let (low, high) = (4.0 * 2.8, 12.0);
    all_near(&apart(&s.model, wall), &[(low, low * 0.02), (low, (low + high) * 0.23), (high, high * 0.02)]);
}

#[test]
fn walls_that_join_give_their_parts_their_ends_and_curved_ones_their_bow() {
    let (mut s, wall) = historic();
    let more = |s: &mut Session, p: Value| made(&run(s, "wall", p))[0];
    let other = more(&mut s, json!({"points": [[4000, 0], [2000, 3000]], "type": "Historic - 500mm", "height": 3000}));
    let bow = more(&mut s, json!({"points": [[0, 8000], [4000, 8000]], "arc": 90, "type": "Historic - 500mm", "height": 3000}));
    for host in [wall, other, bow] {
        let outline = crate::geom::area(&crate::walls::outline(&s.model, host)).abs();
        three(&mut s, host);
        as_drawn(&s.model, host);
        let all = whole(&s.model, host).2;
        assert!((all - outline * 3000.0).abs() <= 1e-6 * all, "wall {host}: {all} is its outline, {outline} mm², swept up");
    }
    // The curved wall's plasters: each its own face's arc, a little short of it in flat pieces.
    let radius = crate::walls::Axis::of(s.model.wall(bow).unwrap()).radius().unwrap();
    let sweep = 90f64.to_radians();
    let parts = apart(&s.model, bow);
    for (k, r) in [(0, radius - 250.0), (2, radius + 250.0)] {
        let face = r * sweep * 3000.0 / 1e6;
        assert!(parts[k].0 <= face && parts[k].0 > 0.999 * face, "{} of {face}", parts[k].0);
    }
    // Mitred with a straight wall, its plasters still have their whole face: near enough their volume over their thickness.
    more(&mut s, json!({"points": [[4000, 8000], [8000, 8000]], "type": "Historic - 500mm", "height": 3000}));
    for (area, volume) in [apart(&s.model, bow)[0], apart(&s.model, bow)[2]] {
        assert!((area - volume / 0.02).abs() < 0.01 * area, "{area} m², {volume} m³");
    }
}

#[test]
fn a_wall_under_a_roof_gives_its_parts_its_top() {
    let mut s = Session::new();
    s.script(
        r#"wall {"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "type": "Exterior - 300mm"}
           roof {"gable": true}"#,
    )
    .unwrap();
    let (gable, roof) = (100003, 100006);
    run(&mut s, "modify", json!({"id": gable, "attach_top": roof}));
    taken_apart(&mut s, gable);
    let prisms: f64 = crate::walls::prisms(&s.model, gable, true).iter().map(crate::walls::prism_volume).sum();
    let (solid, _, volume) = whole(&s.model, gable);
    assert!((volume - prisms).abs() <= 1e-6 * prisms, "{volume} of {prisms}");
    assert!(extent(&solid).1[2] > 4000.0, "taller in its middle than the wall was");
    as_drawn(&s.model, gable);
}

#[test]
fn a_leaning_wall_and_one_that_joins_it_have_their_layers_too() {
    let (mut s, wall) = historic();
    let upright = made(&run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 4000]], "type": "Historic - 500mm", "height": 3000})))[0];
    run(&mut s, "modify", json!({"id": wall, "slant": 20}));
    for host in [wall, upright] {
        three(&mut s, host);
        as_drawn(&s.model, host);
    }
    // Alone, 4 m by 3 m up, leaning 20°: its faces 3 / cos 20° up their slope, and across in plan its layers as much wider.
    run(&mut s, "delete", json!({"ids": [upright]}));
    let cos = 20f64.to_radians().cos();
    let face = 12.0 / cos;
    all_near(&apart(&s.model, wall), &[(face, face * 0.02), (face, face * 0.46), (face, face * 0.02)]);
    // A window's rectangle is through its lean, as wide and as tall.
    run(&mut s, "type", json!({"category": "window", "name": "W 1000x1200", "width": 1000, "height": 1200, "sill": 900}));
    run(&mut s, "window", json!({"at": [2000, 0], "type": "W 1000x1200"}));
    let face = (12.0 - 1.2) / cos;
    all_near(&apart(&s.model, wall), &[(face, face * 0.02), (face, face * 0.46), (face, face * 0.02)]);
    // Curved and leaning.
    run(&mut s, "delete", json!({"ids": [wall]}));
    let bow = made(&run(
        &mut s,
        "wall",
        json!({"points": [[0, 0], [6000, 0]], "arc": 60, "type": "Historic - 500mm", "height": 3000, "slant": 10}),
    ))[0];
    three(&mut s, bow);
    as_drawn(&s.model, bow);
    assert!(apart(&s.model, bow).iter().all(|q| q.0 > 15.0), "each has its face");
}

// ---------- what else cuts a host ----------

/// Window family `Holed`, 1 by 1.5 m, whose own void is what it cuts of its wall.
fn holed(s: &mut Session) {
    run(
        s,
        "family",
        json!({"name": "Holed", "category": "window", "types": {"A": {}},
        "parameters": [{"name": "Width", "value": 1000}, {"name": "Height", "value": 1500}, {"name": "Sill Height", "value": 900}],
        "forms": [
            {"void": true, "plane": "xz", "profile": [[-500, 0], [500, 0], [500, 1500], [-500, 1500]], "from": -250, "to": 250},
            {"profile": [[-500, -40], [500, -40], [500, 40], [-500, 40]], "from": 0, "to": 40, "material": ""}
        ]}),
    );
}

#[test]
fn a_window_whose_family_has_its_own_void_is_out_of_the_parts() {
    let (mut s, wall) = historic();
    holed(&mut s);
    run(&mut s, "window", json!({"wall": wall, "offset": 2000, "family": "Holed"}));
    // 4 by 3 m less 1 by 1.5 m.
    all_near(&taken_apart(&mut s, wall), &[(10.5, 0.21), (10.5, 4.83), (10.5, 0.21)]);
    as_drawn(&s.model, wall);
}

/// A family that is only a void, 500 square and `depth` into the face it is on.
pub(crate) fn niche(s: &mut Session, depth: f64) {
    run(
        s,
        "family",
        json!({"name": "Niche", "category": "generic", "types": {"A": {}}, "options": {"work_plane_based": true, "always_vertical": false},
            "forms": [{"void": true, "profile": [[-250, -250], [250, -250], [250, 250], [-250, 250]], "from": -depth, "to": 10},
                {"profile": [[-20, -20], [20, -20], [20, 20], [-20, 20]], "to": 5}]}),
    );
}

#[test]
fn a_niche_takes_its_layers_faces_and_its_back_is_no_face_of_theirs() {
    let (mut s, wall) = historic();
    niche(&mut s, 120.0);
    let face = json!({"face": {"element": wall, "face": "exterior"}});
    let at = id_of(&run(&mut s, "component", json!({"family": "Niche", "host": face, "at": [2000, 0, 1500]})));
    // Half a metre square through the plaster and 100 mm into the masonry, whose face it takes; the back of the niche looks the
    // same way and is not that face. The far plaster is whole.
    all_near(&taken_apart(&mut s, wall), &[(11.75, 11.75 * 0.02), (11.75, 5.52 - 0.25 * 0.1), (12.0, 0.24)]);
    as_drawn(&s.model, wall);
    run(&mut s, "delete", json!({"ids": [at]}));
    all_near(&apart(&s.model, wall)[..1], &[(12.0, 0.24)]);
}

#[test]
fn what_cuts_a_floor_cuts_its_parts() {
    let (mut s, floor) = slab(json!({}));
    niche(&mut s, 50.0);
    let face = json!({"face": {"element": floor, "face": "top"}});
    run(&mut s, "component", json!({"family": "Niche", "host": face, "at": [3500, 3000]}));
    // 19 m², and half a metre square out of the finish (20 mm) and 30 mm into the screed (60 mm).
    all_near(&taken_apart(&mut s, floor), &[(18.75, 18.75 * 0.02), (18.75, 19.0 * 0.06 - 0.25 * 0.03), (19.0, 3.8)]);
    as_drawn(&s.model, floor);
}

#[test]
fn join_geometry_takes_off_a_part_what_it_takes_off_its_host() {
    let mut s = Session::new();
    let wall = made(&run(&mut s, "wall", json!({"points": [[0, 2000], [6000, 2000]], "height": 3000})))[0];
    // Its top 300 mm up, through the wall's foot.
    let floor = id_of(&run(&mut s, "floor", json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "offset": 300})));
    let ids = made(&run(&mut s, "create_parts", json!({"ids": [wall, floor]})));
    let both = |s: &Session| [measured(&s.model, ids[0]), measured(&s.model, ids[1])].map(|(_, a, v)| (a / 1e6, v / 1e9));
    all_near(&both(&s), &[(18.0, 3.6), (24.0, 4.8)]);
    run(&mut s, "join_geometry", json!({"first": wall, "second": floor}));
    all_near(&both(&s), &[(18.0, 3.6), (22.8, 4.56)]);
    run(&mut s, "switch_join_order", json!({"first": wall, "second": floor}));
    all_near(&both(&s), &[(16.8, 3.36), (24.0, 4.8)]);
}

#[test]
fn a_part_with_nothing_left_of_it_is_in_conflict() {
    let (mut s, wall) = historic();
    niche(&mut s, 25.0);
    run(&mut s, "modify", json!({"id": wall, "end": [400, 0], "height": 400}));
    let ids = three(&mut s, wall);
    let face = json!({"face": {"element": wall, "face": "exterior"}});
    run(&mut s, "component", json!({"family": "Niche", "host": face, "at": [200, 0, 200]}));
    let gone = shown(&mut s, ids[0]);
    assert_eq!(gone["conflict"], format!("there is nothing of it: wall {wall} has no solid there now; exclude it or delete it"));
    assert!(["area_m2", "volume_m3", "mass_kg"].iter().all(|k| gone.get(*k).is_none()), "{gone}");
    assert_eq!(s.model.check(), Ok(()));
    all_near(&[measured(&s.model, ids[1])].map(|(_, a, v)| (a, v)), &[(0.0, 400.0 * 400.0 * 455.0)]);
}

// ---------- floors, roofs, ceilings and components ----------

/// A floor of three layers (20 mm finish, 60 mm screed, 200 mm slab), 5 by 4 m with a hole a metre square, on Level 1.
fn slab(more: Value) -> (Session, Id) {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "floor", "name": "Historic Floor", "layers": [
            {"function": "finish", "thickness": 20}, {"function": "substrate", "thickness": 60}, {"function": "structure", "thickness": 200}
        ]}),
    );
    let mut p = json!({"boundary": [[0, 0], [5000, 0], [5000, 4000], [0, 4000]], "type": "Historic Floor",
        "openings": [[[1000, 1000], [2000, 1000], [2000, 2000], [1000, 2000]]]});
    p.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
    let floor = id_of(&run(&mut s, "floor", p));
    (s, floor)
}

#[test]
fn a_floors_part_is_its_layer_from_the_top_down_less_its_openings_and_shafts() {
    let (mut s, floor) = slab(json!({}));
    all_near(&taken_apart(&mut s, floor), &[(19.0, 0.38), (19.0, 1.14), (19.0, 3.8)]);
    let heights: Vec<(f64, f64)> =
        s.model.parts_of(floor).iter().map(|id| extent(&measured(&s.model, *id).0)).map(|(lo, hi)| (lo[2], hi[2])).collect();
    assert_eq!(heights, [(-20.0, 0.0), (-80.0, -20.0), (-280.0, -80.0)]);
    // A shaft that reaches into it, be it only into its finish, is out of every layer.
    run(&mut s, "shaft", json!({"boundary": [[3000, 2500], [4000, 2500], [4000, 3500], [3000, 3500]], "base_offset": -10}));
    all_near(&apart(&s.model, floor), &[(18.0, 0.36), (18.0, 1.08), (18.0, 3.6)]);
    // Sloped, its top is measured along the slope, and its layers across it.
    let (mut s, floor) = slab(json!({"slope": 10, "arrow": [[0, 0], [5000, 0]]}));
    let top = 19.0 / 10f64.to_radians().cos();
    all_near(&taken_apart(&mut s, floor), &[(top, top * 0.02), (top, top * 0.06), (top, top * 0.2)]);
}

#[test]
fn over_a_variable_layer_a_shaped_floors_parts_follow_its_top_and_its_level_underside() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "floor", "name": "Terrace", "layers": [
            {"function": "finish", "thickness": 10},
            {"function": "substrate", "thickness": 60, "variable": true},
            {"function": "structure", "thickness": 200},
        ]}),
    );
    let floor = id_of(&run(&mut s, "floor", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "type": "Terrace"})));
    run(&mut s, "edit_shape", json!({"id": floor, "points": [{"at": [2000, 2000], "z": -30}]}));
    let parts = taken_apart(&mut s, floor);
    // A funnel 30 mm deep at its middle: a pyramid's worth of screed less, and all of the slab under it. Its four slopes fall 30
    // mm in 2 m.
    let top = 16.0 * 0.015f64.hypot(1.0);
    all_near(&parts, &[(top, 0.16), (top, 0.96 - 0.16), (16.0, 3.2)]);
    let Some(Element::Floor(f)) = s.model.elements.get(floor) else { panic!("no floor {floor}") };
    assert!(near(parts.iter().map(|q| q.1).sum(), s.model.floor_volume(f) / 1e9));
}

#[test]
fn a_roofs_layers_hold_what_the_roof_does_with_slopes_alike_or_mitred() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "roof", "name": "Tiled", "layers": [{"function": "finish", "thickness": 50}, {"function": "structure", "thickness": 150}]}),
    );
    let outline = json!([[0, 0], [8000, 0], [8000, 6000], [0, 6000]]);
    let alike = id_of(&run(&mut s, "roof", json!({"boundary": outline, "type": "Tiled", "slope": 30, "overhang": 0})));
    let mitred =
        id_of(&run(&mut s, "roof", json!({"boundary": outline, "type": "Tiled", "slope": 30, "slopes": [20, 45, 20, 45], "overhang": 0})));
    let Some(Element::Roof(r)) = s.model.elements.get(mitred) else { panic!("no roof {mitred}") };
    assert!(s.model.roof_tops(r).is_some(), "its tops meet where they cross, off the lines its undersides meet on");
    for roof in [alike, mitred] {
        let parts = taken_apart(&mut s, roof);
        let all = s.model.volume(roof).unwrap() / 1e9;
        // A quarter of it its tiles.
        assert!(near(parts[0].1, all / 4.0) && near(parts[1].1, all * 0.75), "{parts:?} of {all}");
    }
    let top = 48.0 / 30f64.to_radians().cos();
    all_near(&apart(&s.model, alike), &[(top, top * 0.05), (top, top * 0.15)]);
}

#[test]
fn a_ceilings_plaster_is_measured_from_below_and_a_component_is_its_forms() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "ceiling", "name": "Lath and Plaster", "layers": [
            {"function": "structure", "thickness": 25}, {"function": "finish", "thickness": 15}]}),
    );
    let square = json!([[0, 0], [3000, 0], [3000, 2000], [0, 2000]]);
    let ceiling = id_of(&run(&mut s, "ceiling", json!({"boundary": square, "type": "Lath and Plaster"})));
    // A niche up into the plaster from below, 10 mm deep: out of the plaster's underside, and of nothing else.
    niche(&mut s, 10.0);
    let face = json!({"face": {"element": ceiling, "face": "bottom"}});
    run(&mut s, "component", json!({"family": "Niche", "host": face, "at": [1500, 1000]}));
    all_near(&taken_apart(&mut s, ceiling), &[(6.0, 0.15), (5.75, 0.09 - 0.0025)]);
    // Two blocks: their volume, and no face to name.
    run(
        &mut s,
        "family",
        json!({"name": "Altar", "category": "generic", "types": {"A": {}}, "forms": [
            {"profile": [[-1000, -500], [1000, -500], [1000, 500], [-1000, 500]], "to": 900},
            {"profile": [[-1200, -600], [1200, -600], [1200, 600], [-1200, 600]], "from": 900, "to": 1000}]}),
    );
    let altar = id_of(&run(&mut s, "component", json!({"family": "Altar", "at": [8000, 0], "angle": 30})));
    let one = made(&run(&mut s, "create_parts", json!({"id": altar})))[0];
    let (_, area, volume) = measured(&s.model, one);
    assert!(area.is_nan() && near(volume, 1.8e9 + 2.4 * 1.2 * 0.1e9), "{volume}");
    let listed = shown(&mut s, one);
    assert_eq!((listed.get("area_m2"), &listed["volume_m3"], listed.get("thickness")), (None, &json!(2.088), None));
}

// ---------- mass ----------

#[test]
fn a_part_weighs_by_its_materials_density_or_a_sheet_by_its_area() {
    let (mut s, wall) = historic();
    run(&mut s, "material", json!({"name": "Lime Plaster", "density": 1800}));
    run(&mut s, "material", json!({"name": "Rubble Masonry", "density": 0, "mass_per_m2": 0}));
    run(&mut s, "material", json!({"name": "Felt", "color": "#202020", "density": 1200, "mass_per_m2": 4.5}));
    let ids = three(&mut s, wall);
    let mass = |s: &mut Session, id: Id| shown(s, id).get("mass_kg").cloned();
    assert_eq!(mass(&mut s, ids[0]), Some(json!(432.0)), "0.24 m³ of 1800 kg/m³");
    assert_eq!(mass(&mut s, ids[1]), None, "its material doesn't say");
    run(&mut s, "part", json!({"id": ids[2], "material": "Felt"}));
    assert_eq!(mass(&mut s, ids[2]), Some(json!(54.0)), "12 m² of 4.5 kg/m²");
    // As the takeoff weighs the same layer.
    run(&mut s, "part", json!({"id": ids[2], "material": null}));
    let rows = run(&mut s, "takeoff", json!({"name": "T", "by": "material"}))["rows"].clone();
    let plaster = rows.as_array().unwrap().iter().find(|r| r["material"] == "Lime Plaster").unwrap();
    assert_eq!(plaster["mass_kg"].as_f64(), Some(864.0), "both plasters");
    // All of a wall of several layers weighs what no one material says, unless it has its own.
    run(&mut s, "delete", json!({"ids": ids}));
    run(&mut s, "material", json!({"name": "Rubble Masonry", "density": 2000}));
    let all = put(&mut s, |m| BuildingPart::new(m.guid(wall), Source::Whole));
    assert_eq!((shown(&mut s, all)["material"].clone(), mass(&mut s, all)), (json!("Rubble Masonry"), None));
    run(&mut s, "part", json!({"id": all, "material": "Rubble Masonry"}));
    assert_eq!(mass(&mut s, all), Some(json!(12000.0)));
}

// ---------- the commands ----------

#[test]
fn create_parts_makes_a_part_for_each_layer_or_one_of_all_of_it() {
    let (mut s, wall) = historic();
    let plain = made(&run(&mut s, "wall", json!({"points": [[0, 5000], [4000, 5000]], "type": "Generic - 200mm"})))[0];
    let reply = run(&mut s, "create_parts", json!({"ids": [wall, plain]}));
    let ids = made(&reply);
    assert_eq!((ids.len(), &reply["existing"]), (4, &json!([])));
    for (id, layer) in ids.iter().zip(layers(&s.model, "Historic - 500mm")) {
        assert_eq!(*part(&s.model, *id), BuildingPart::new(s.model.guid(wall), Source::Layer(layer)));
    }
    assert_eq!(*part(&s.model, ids[3]), BuildingPart::new(s.model.guid(plain), Source::Whole));
    // One step, taken back and done again as any.
    run(&mut s, "undo", json!({}));
    assert!(s.model.parts_of(wall).is_empty() && s.model.parts_of(plain).is_empty());
    run(&mut s, "redo", json!({}));
    assert_eq!(s.model.parts_of(wall), ids[..3]);
    // By GUID as by id; a layer of no thickness has no part.
    run(
        &mut s,
        "type",
        json!({"category": "floor", "name": "Layered", "layers": [{"function": "finish", "thickness": 20},
            {"function": "membrane", "thickness": 0}, {"function": "structure", "thickness": 200}]}),
    );
    let floor = id_of(&run(&mut s, "floor", json!({"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "type": "Layered"})));
    let by_guid = json!({"id": s.model.guid(floor)});
    let thick: Vec<Value> = made(&run(&mut s, "create_parts", by_guid)).iter().map(|id| shown(&mut s, *id)["thickness"].clone()).collect();
    assert_eq!(thick, [20.0, 200.0]);
}

#[test]
fn create_parts_gives_an_element_the_parts_it_lacks_and_refuses_what_has_none_to_make() {
    let (mut s, wall) = historic();
    let ids = made(&run(&mut s, "create_parts", json!({"id": wall})));
    let e = fails(&mut s, "create_parts", json!({"ids": [wall]}));
    assert_eq!(e, format!("create_parts: the element has its parts already ({ids:?}); `parts` lists them"));
    // One deleted, it is made again; of two elements, the one that lacks them gets them.
    run(&mut s, "delete", json!({"ids": [ids[1]]}));
    let again = run(&mut s, "create_parts", json!({"ids": [wall]}));
    assert_eq!((made(&again).len(), &again["existing"]), (1, &json!([ids[0], ids[2]])));
    assert_eq!(*part(&s.model, made(&again)[0]), layer_part(&s.model, wall, 1));
    let other = made(&run(&mut s, "wall", json!({"points": [[0, 5000], [4000, 5000]], "type": "Historic - 500mm"})))[0];
    let both = run(&mut s, "create_parts", json!({"ids": [wall, other]}));
    assert_eq!((made(&both).len(), both["existing"].as_array().unwrap().len()), (3, 3));
    let e = fails(&mut s, "create_parts", json!({"ids": [wall, other]}));
    assert!(e.contains("every one of the elements has its parts already"), "{e}");
    let level = s.model.levels()[0].0;
    let curtain = made(&run(&mut s, "wall", json!({"points": [[0, 15000], [6000, 15000]], "type": "Curtain Wall"})))[0];
    for (p, said) in [
        (json!({"ids": [level]}), format!("level {level} has no parts; a wall, a floor, a roof, a ceiling or a component has")),
        (json!({"ids": [ids[0]]}), format!("part {} has no parts", ids[0])),
        // Nothing is made of one when another is refused.
        (json!({"ids": [other, curtain]}), format!("wall {curtain} is a curtain wall")),
        (json!({}), "`ids` [id, …] is required".into()),
        (json!({"ids": []}), "`ids` names no element".into()),
        (json!({"ids": [wall], "whole": true}), "`whole` isn't one of its parameters".into()),
        (json!({"ids": [99]}), "no element 99".into()),
    ] {
        let e = fails(&mut s, "create_parts", p.clone());
        assert!(e.contains(&said), "{p}: {e}");
    }
    // A part of all of a wall stands where its layers' would, once its type has layers.
    let plain = made(&run(&mut s, "wall", json!({"points": [[0, 9000], [4000, 9000]], "type": "Generic - 200mm"})))[0];
    let whole = made(&run(&mut s, "create_parts", json!({"id": plain})))[0];
    run(&mut s, "modify", json!({"id": plain, "type": "Historic - 500mm"}));
    let e = fails(&mut s, "create_parts", json!({"id": plain}));
    assert!(e.contains(&format!("wall {plain} has a part of all of it, part {whole}, where its layers' parts would stand")), "{e}");
}

#[test]
fn a_reveal_is_out_of_the_layers_its_groove_reaches() {
    let (mut s, wall) = historic();
    run(
        &mut s,
        "family",
        json!({"name": "Joint", "category": "profile",
            "parameters": [{"name": "Depth", "kind": "length", "value": 20}, {"name": "Height", "kind": "length", "value": 50}],
            "types": {"Small": {}, "Deep": {"Depth": 40}},
            "profile": [{"start": [0, 0], "end": ["Depth", 0]}, {"start": ["Depth", 0], "end": ["Depth", "Height"]},
                {"start": ["Depth", "Height"], "end": [0, "Height"]}, {"start": [0, "Height"], "end": [0, 0]}]}),
    );
    // As deep as the plaster: 50 mm of its height gone, end to end, and nothing of what is behind it.
    run(&mut s, "wall_reveal", json!({"walls": [wall], "profile": "Joint", "type": "Small", "height": 1000}));
    all_near(&taken_apart(&mut s, wall), &[(11.8, 0.236), (12.0, 5.52), (12.0, 0.24)]);
    as_drawn(&s.model, wall);
    // Twice as deep: 20 mm into the masonry too, whose face the groove takes as much of.
    run(&mut s, "wall_reveal", json!({"walls": [wall], "profile": "Joint", "type": "Deep", "height": 2000}));
    all_near(&apart(&s.model, wall), &[(11.6, 0.232), (11.8, 5.52 - 0.004), (12.0, 0.24)]);
    as_drawn(&s.model, wall);
}

#[test]
fn a_sloped_ceilings_layers_are_measured_along_its_slopes() {
    let mut s = Session::new();
    run(&mut s, "material", json!({"name": "Lath Plaster", "color": "#eeeeee"}));
    let layers = json!([{"function": "structure", "thickness": 80}, {"function": "finish", "material": "Lath Plaster", "thickness": 20}]);
    run(&mut s, "type", json!({"category": "ceiling", "name": "Vault", "layers": layers}));
    let boundary = json!([[0, 0], [8000, 0], [8000, 6000], [0, 6000]]);
    let ceiling = id_of(&run(&mut s, "ceiling", json!({"boundary": boundary, "offset": 2400, "type": "Vault", "slopes": [30, 0, 30, 0]})));
    // 8 m by 6 m in plan, 30° up from its two long edges to a ridge, each layer as thick as its type says square to the slope.
    let area = 48.0 / 30f64.to_radians().cos();
    all_near(&taken_apart(&mut s, ceiling), &[(area, area * 0.08), (area, area * 0.02)]);
    // Between them, all the ceiling holds.
    let (all, held) = (s.model.quantities(ceiling).unwrap().volume, whole(&s.model, ceiling).2);
    assert!((all - held).abs() < 1e-6 * all, "{held} of {all}");
}

#[test]
fn the_parts_of_a_ceiling_with_two_pitches_follow_its_mitred_ridges() {
    let mut s = Session::new();
    let layers = json!([{"function": "structure", "thickness": 80}, {"function": "finish", "thickness": 20}]);
    run(&mut s, "type", json!({"category": "ceiling", "name": "Mitred Vault", "layers": layers}));
    let boundary = json!([[0, 0], [8000, 0], [8000, 6000], [0, 6000]]);
    let ceiling =
        id_of(&run(&mut s, "ceiling", json!({"boundary": boundary, "offset": 2400, "type": "Mitred Vault", "slopes": [45, 0, 30, 0]})));
    let (south, north) = (45_f64.to_radians().tan(), 30_f64.to_radians().tan());
    let (south_sec, north_sec) = (south.hypot(1.0), north.hypot(1.0));
    // The 100 mm thick top meets at a different ridge because each slope rises a different amount plumb.
    let ridge = |thickness| (6.0 * north + thickness * (north_sec - south_sec)) / (south + north);
    let area = |y| 8.0 * (y * south_sec + (6.0 - y) * north_sec);
    let parts = taken_apart(&mut s, ceiling);
    assert!(near(parts[0].0, area(ridge(0.1))), "{parts:?}");
    let plaster_area = area(ridge(0.0));
    assert!(near(parts[1].0, plaster_area) && near(parts[1].1, plaster_area * 0.02), "{parts:?}");
    as_drawn(&s.model, ceiling);
}

#[test]
fn a_shaft_a_floor_leaves_uncut_is_not_out_of_its_layers() {
    let mut s = Session::new();
    let boundary = json!([[0, 0], [4000, 0], [4000, 3000], [0, 3000]]);
    let floor = id_of(&run(&mut s, "floor", json!({"boundary": boundary, "type": "Generic - 200mm"})));
    let shaft = json!({"boundary": [[1000, 1000], [2000, 1000], [2000, 2000], [1000, 2000]], "base_offset": -1000});
    let shaft = id_of(&run(&mut s, "shaft", shaft));
    all_near(&taken_apart(&mut s, floor), &[(11.0, 2.2)]);
    let m = s.model_mut();
    let shaft = m.guid(shaft);
    let Some(Element::Floor(f)) = m.elements.get_mut(floor) else { panic!("no floor") };
    f.shaft_exclusions.push(shaft);
    all_near(&apart(&s.model, floor), &[(12.0, 2.4)]);
}

#[test]
fn a_floors_parts_are_of_the_layers_it_has_in_the_projects_last_phase() {
    let mut s = Session::new();
    for (name, color) in [("Concrete", "#999999"), ("Tiles", "#aa5533")] {
        run(&mut s, "material", json!({"name": name, "color": color}));
    }
    let layers = json!([{"function": "structure", "material": "Concrete", "thickness": 200}]);
    run(&mut s, "type", json!({"category": "floor", "name": "Slab", "layers": layers}));
    let boundary = json!([[0, 0], [4000, 0], [4000, 3000], [0, 3000]]);
    let floor = id_of(&run(&mut s, "floor", json!({"boundary": boundary, "type": "Slab"})));
    let slab = made(&run(&mut s, "create_parts", json!({"id": floor})))[0];
    // A finish laid over it in the last phase, the slab kept as the layer it is.
    let phase = s.model.phases.last().unwrap().clone();
    let was = s.model.types.floor["Slab"].layers[0].guid;
    let tiles = Guid::new();
    let laid = json!([{"function": "finish", "material": "Tiles", "thickness": 15, "guid": tiles},
        {"function": "structure", "material": "Concrete", "thickness": 200, "guid": was}]);
    run(&mut s, "floor_composition", json!({"id": floor, "phase": phase, "layers": laid, "top_offset": 15}));
    let one = shown(&mut s, slab);
    assert_eq!((&one["layer"], &one["volume_m3"], one.get("conflict")), (&json!(2), &json!(2.4), None));
    all_near(&taken_apart(&mut s, floor), &[(12.0, 2.4), (12.0, 0.18)]);
    // Layers given with no GUID can't be told apart: a part says so, and none is made.
    let bare = json!([{"function": "structure", "material": "Concrete", "thickness": 180}]);
    run(&mut s, "floor_composition", json!({"id": floor, "phase": phase, "layers": bare, "top_offset": 0}));
    let conflict = shown(&mut s, slab)["conflict"].to_string();
    assert!(conflict.contains(&format!("floor {floor} has layers of its own from phase `{phase}` on")), "{conflict}");
    let e = fails(&mut s, "part", json!({"id": slab, "layer": 1}));
    assert!(e.contains(&format!("layer 1 of {floor} has no `guid`")), "{e}");
    let ids = s.model.parts_of(floor);
    run(&mut s, "delete", json!({"ids": ids}));
    let e = fails(&mut s, "create_parts", json!({"id": floor}));
    assert!(e.contains("have no `guid`") && e.contains("floor_composition"), "{e}");
    // Supplying only the missing GUID must repair the snapshot without disturbing its dimensions.
    let mut repaired = bare;
    repaired[0]["guid"] = json!(was);
    run(&mut s, "floor_composition", json!({"id": floor, "phase": phase, "layers": repaired}));
    all_near(&taken_apart(&mut s, floor), &[(12.0, 2.16)]);
    assert_eq!(s.model.part_thickness(&BuildingPart::new(s.model.guid(floor), Source::Whole)), Some(180.0));
}

#[test]
fn part_says_what_a_part_is_made_of_and_whether_it_counts() {
    let (mut s, wall) = historic();
    let ids = made(&run(&mut s, "create_parts", json!({"id": wall})));
    run(&mut s, "material", json!({"name": "Cocciopesto", "color": "#b5651d"}));
    let one = run(&mut s, "part", json!({"id": ids[0], "material": "Cocciopesto", "excluded": true}));
    assert_eq!(one, shown(&mut s, ids[0]), "it returns the part as it is listed");
    assert_eq!((&one["material"], &one["own_material"], &one["excluded"]), (&json!("Cocciopesto"), &json!(true), &json!(true)));
    // What isn't named stays. Null clears, and so does a blank.
    run(&mut s, "part", json!({"id": ids[0], "excluded": false}));
    assert_eq!(part(&s.model, ids[0]).material.as_deref(), Some("Cocciopesto"));
    run(&mut s, "part", json!({"id": ids[0], "material": null}));
    assert_eq!(*part(&s.model, ids[0]), layer_part(&s.model, wall, 0));
    run(&mut s, "part", json!({"id": ids[0], "material": "Cocciopesto"}));
    run(&mut s, "part", json!({"id": ids[0], "material": " "}));
    assert_eq!(*part(&s.model, ids[0]), layer_part(&s.model, wall, 0));
    // Several at once, one step; and with nothing to change it reads, and makes no step.
    assert_eq!(run(&mut s, "part", json!({"ids": ids, "excluded": true})), json!({"modified": ids}));
    assert!(ids.iter().all(|id| part(&s.model, *id).excluded));
    run(&mut s, "undo", json!({}));
    assert!(ids.iter().all(|id| !part(&s.model, *id).excluded));
    let steps = s.history().len();
    assert_eq!(run(&mut s, "part", json!({"id": ids[1]}))["layer"], 2);
    run(&mut s, "part", json!({"id": ids[1], "excluded": false}));
    assert_eq!(s.history().len(), steps);
}

#[test]
fn part_refuses_what_a_part_cant_be() {
    let (mut s, wall) = historic();
    let ids = made(&run(&mut s, "create_parts", json!({"id": wall})));
    let id = ids[0];
    for (p, said) in [
        (json!({"id": wall, "excluded": true}), format!("wall {wall} isn't a part")),
        (json!({"excluded": true}), "`ids` [id, …] is required".into()),
        (json!({"id": id, "colour": "red"}), "`colour` isn't one of its parameters".into()),
        (json!({"id": id, "material": "Unobtainium"}), "material `Unobtainium` isn't in the library".into()),
        (json!({"id": id, "material": 5}), "`material` must be text".into()),
        (json!({"id": id, "excluded": "yes"}), "`excluded` must be true or false".into()),
        (json!({"id": id, "layer": 2.5}), "or null for all of its host, not 2.5".into()),
        (json!({"id": id, "layer": "2"}), "or null for all of its host, not \"2\"".into()),
        (json!({"id": id, "layer": 0}), "`layer` is a layer of its host in the last phase, counted from 1".into()),
        (json!({"id": id, "layer": 4}), "wall type `Historic - 500mm` has 3 layers, not a layer 4".into()),
        (json!({"id": id, "layer": 2}), format!("part {id}: part {} is that of wall {wall} too", ids[1])),
    ] {
        let e = fails(&mut s, "part", p.clone());
        assert!(e.contains(&said), "{p}: {e}");
    }
}

#[test]
fn a_part_in_conflict_is_put_right_by_saying_which_layer_it_is_now() {
    let (mut s, wall) = historic();
    let ids = made(&run(&mut s, "create_parts", json!({"id": wall})));
    run(&mut s, "part", json!({"id": ids[1], "excluded": true}));
    // The wall becomes one of two layers: brick behind render.
    run(&mut s, "material", json!({"name": "Old Brick", "color": "#a04030"}));
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Rebuilt", "layers": [
            {"function": "finish", "material": "Lime Plaster", "thickness": 20},
            {"function": "structure", "material": "Old Brick", "thickness": 380}]}),
    );
    run(&mut s, "modify", json!({"id": wall, "type": "Rebuilt"}));
    let listed = run(&mut s, "parts", json!({"host": wall}));
    assert_eq!((&listed["count"], &listed["conflicts"]), (&json!(3), &json!(3)));
    // Its masonry is the brick now, with what was said of it.
    let one = run(&mut s, "part", json!({"id": ids[1], "layer": 2}));
    assert_eq!(
        [&one["layer"], &one["material"], &one["volume_m3"], &one["excluded"], &one["conflict"]],
        [&json!(2), &json!("Old Brick"), &json!(4.56), &json!(true), &Value::Null]
    );
    run(&mut s, "part", json!({"id": ids[0], "layer": 1}));
    let listed = run(&mut s, "parts", json!({"host": wall, "conflicts": true}));
    assert_eq!((&listed["count"], &listed["conflicts"], &listed["parts"][0]["id"]), (&json!(1), &json!(1), &json!(ids[2])));
    // All of its wall, once it is the only one.
    run(&mut s, "delete", json!({"ids": ids[..2]}));
    let whole = run(&mut s, "part", json!({"id": ids[2], "layer": null}));
    assert_eq!((whole.get("layer"), &whole["thickness"], whole.get("conflict")), (None, &json!(400.0), None));
}

#[test]
fn an_excluded_part_is_not_counted_so_nothing_is_counted_twice_with_it() {
    let (mut s, wall) = historic();
    let ids = made(&run(&mut s, "create_parts", json!({"id": wall})));
    let whole = put(&mut s, |m| BuildingPart::new(m.guid(wall), Source::Whole));
    assert_eq!(run(&mut s, "parts", json!({}))["conflicts"], 1);
    run(&mut s, "part", json!({"ids": ids[..2], "excluded": true}));
    let e = shown(&mut s, whole)["conflict"].to_string();
    assert!(e.contains(&format!("which has parts of its layers too ({})", ids[2])), "only the one that counts: {e}");
    run(&mut s, "part", json!({"id": ids[2], "excluded": true}));
    assert_eq!(shown(&mut s, whole)["area_m2"], 12.0);
    let rows = run(&mut s, "schedule", json!({"name": "P", "category": "parts", "fields": ["Id", "Net Area"]}))["rows"].clone();
    assert_eq!(rows, json!([[whole as f64, 12.0]]));
    // The other way round: the layers count, and all of it, excluded, stands in nobody's way.
    run(&mut s, "part", json!({"ids": ids, "excluded": false}));
    run(&mut s, "part", json!({"id": whole, "excluded": true}));
    assert_eq!(run(&mut s, "parts", json!({}))["conflicts"], 0);
    run(&mut s, "delete", json!({"ids": [ids[1]]}));
    assert_eq!(made(&run(&mut s, "create_parts", json!({"id": wall}))).len(), 1);
}

#[test]
fn parts_lists_them_all_an_elements_or_those_named() {
    let (mut s, wall) = historic();
    let other = made(&run(&mut s, "wall", json!({"points": [[0, 5000], [4000, 5000]], "type": "Generic - 200mm"})))[0];
    assert_eq!(run(&mut s, "parts", json!({})), json!({"count": 0, "returned": 0, "conflicts": 0, "parts": []}));
    let ids = made(&run(&mut s, "create_parts", json!({"ids": [wall, other]})));
    let all = run(&mut s, "parts", json!({}));
    assert_eq!((&all["count"], &all["returned"], &all["conflicts"]), (&json!(4), &json!(4), &json!(0)));
    let listed: Vec<Id> = all["parts"].as_array().unwrap().iter().map(id_of).collect();
    assert_eq!(listed, ids);
    let masonry = &all["parts"][1];
    assert_eq!([&masonry["host"], &masonry["host_category"]], [&json!(s.model.guid(wall)), &json!("wall")]);
    assert_eq!([&masonry["thickness"], &masonry["area_m2"], &masonry["volume_m3"]], [&json!(460.0), &json!(12.0), &json!(5.52)]);
    let host: Guid = s.model.guid(wall);
    assert_eq!(run(&mut s, "parts", json!({"host": host}))["count"], 3);
    assert_eq!(run(&mut s, "parts", json!({"ids": [ids[2], ids[0]]}))["parts"][0]["id"], ids[2]);
    let page = run(&mut s, "parts", json!({"limit": 2, "offset": 1}));
    assert_eq!((&page["count"], &page["returned"], &page["parts"][0]["id"]), (&json!(4), &json!(2), &json!(ids[1])));
    for (p, said) in [
        (json!({"host": wall, "ids": [ids[0]]}), "give `host` or `ids`, not both".to_string()),
        (json!({"ids": [wall]}), format!("wall {wall} isn't a part; give `host` for an element's parts")),
        (json!({"host": 99}), "no element 99".into()),
        (json!({"conflicts": "yes"}), "`conflicts` must be true or false".into()),
        (json!({"category": "wall"}), "`category` isn't one of its parameters".into()),
    ] {
        let e = fails(&mut s, "parts", p.clone());
        assert!(e.contains(&said), "{p}: {e}");
    }
}

#[test]
fn a_schedule_of_parts_is_a_bill_of_their_net_areas_and_volumes() {
    let (mut s, wall) = historic();
    let ids = made(&run(&mut s, "create_parts", json!({"id": wall})));
    run(&mut s, "material", json!({"name": "Lime Plaster", "density": 1800}));
    run(&mut s, "parameter", json!({"name": "Work", "categories": ["parts"]}));
    for id in [ids[0], ids[2]] {
        run(&mut s, "modify", json!({"id": id, "params": {"Work": "Consolidation"}}));
    }
    let all = run(&mut s, "schedule", json!({"name": "All", "category": "parts"}));
    assert_eq!(all["columns"].as_array().unwrap()[8..], [json!("Thickness"), json!("Net Area (m²)"), json!("Net Volume (m³)")]);
    assert_eq!(all["rows"][1].as_array().unwrap()[8..], [json!(460.0), json!(12.0), json!(5.52)]);
    let field = |name: &str| json!({"name": name, "total": true});
    let bill = json!({"name": "Bill", "category": "parts", "sort": ["Work"], "grouped": true,
        "fields": ["Work", field("Net Area"), field("Net Volume"), field("Mass"), field("Count")]});
    let t = run(&mut s, "schedule", bill);
    assert_eq!(t["rows"][1], json!(["Consolidation", 24.0, 0.48, 864.0, 2.0]));
    assert_eq!(t["totals"].as_array().unwrap()[1..3], [json!(36.0), json!(6.0)]);
    // In conflict they measure nothing, which is no value and never 0.
    run(&mut s, "modify", json!({"id": wall, "type": "Generic - 200mm"}));
    let t = run(&mut s, "schedule", json!({"name": "Each", "category": "parts", "fields": ["Net Area", "Net Volume", "Mass"]}));
    assert_eq!(t["rows"][0], json!([null, null, null]));
}

/// A wall and a floor taken apart, put in the sweep's base project
/// (`tests::hostile_params_never_panic_or_break_the_model`), and what is asked of them and of their hosts.
pub(crate) fn sweep_payloads(s: &mut Session) -> Vec<(&'static str, Value)> {
    let wall = made(&run(s, "wall", json!({"points": [[20000, 20000], [24000, 20000]], "type": "Exterior - 300mm"})))[0];
    let floor = id_of(&run(s, "floor", json!({"boundary": [[20000, 21000], [24000, 21000], [24000, 24000], [20000, 24000]]})));
    let ids = made(&run(s, "create_parts", json!({"ids": [wall, floor]})));
    run(s, "part", json!({"id": ids[0], "excluded": true}));
    let (one, two) = (ids[0], ids[1]);
    let long = "x".repeat(100_000);
    let second = part(&s.model, two).source;
    vec![
        ("create_parts", json!({"ids": ids})),
        ("create_parts", json!({"ids": [100002, 100003, wall, 1e300]})),
        ("part", json!({"id": one, "layer": u64::MAX, "material": 5})),
        ("part", json!({"id": one, "layer": -1, "excluded": "x"})),
        ("part", json!({"id": one, "material": long})),
        ("part", json!({"ids": ids, "layer": 2})),
        ("part", json!({"ids": ids, "layer": null})),
        ("part", json!({"id": one, "layer": null, "excluded": true})),
        ("parts", json!({"host": wall, "conflicts": "x", "limit": 1e300, "offset": -1})),
        ("parts", json!({"conflicts": true, "limit": 0, "offset": u64::MAX})),
        ("modify", json!({"id": one, "host": two, "source": {"layer": 7}})),
        ("modify", json!({"id": one, "host": floor})),
        ("modify", json!({"id": one, "source": second})),
        ("modify", json!({"id": one, "source": "everything", "excluded": 1})),
        ("modify", json!({"id": one, "material": ""})),
        ("modify", json!({"id": wall, "type": "Generic - 200mm"})),
        ("modify", json!({"id": wall, "type": "Curtain Wall"})),
        ("modify", json!({"id": wall, "height": 1e-300, "slant": 60})),
        // A quarter turn with material priorities on. The nearly full circle has its own test in tests.rs.
        ("modify", json!({"id": wall, "slant": 60, "arc": 90})),
        ("modify", json!({"id": wall, "arc": 1e-12, "height": 1e8})),
        (
            "type",
            json!({"category": "wall", "name": "Exterior - 300mm", "layers": [{"function": "membrane", "thickness": 0}, {"thickness": 300}]}),
        ),
        ("type", json!({"category": "wall", "name": "Exterior - 300mm", "layers": []})),
        ("move", json!({"ids": ids, "by": [1e9, 0]})),
        ("copy", json!({"ids": [wall, floor, one], "by": [0, 9000]})),
        ("mirror", json!({"ids": [wall, two], "axis": [[0, 0], [1, 1]], "copy": true})),
        ("split", json!({"id": wall, "at": [22000, 20000]})),
        ("delete", json!({"ids": [wall, one]})),
        ("window", json!({"at": [22000, 20000]})),
        ("shaft", json!({"boundary": [[21000, 22000], [22000, 22000], [22000, 23000], [21000, 23000]], "base_offset": -100})),
        ("parameter", json!({"name": "Net Area", "categories": ["part"]})),
        ("graphics", json!({"view": 100000, "hide_elements": ids})),
    ]
}

#[test]
fn the_eave_cut_removes_only_the_roof_layers_it_reaches() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "roof", "name": "Tiled", "layers": [{"function": "finish", "thickness": 50}, {"function": "structure", "thickness": 150}]}),
    );
    for cut in ["two_cut_plumb", "two_cut_square"] {
        let roof = id_of(&run(
            &mut s,
            "roof",
            json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "type": "Tiled",
                "slope": 30, "overhang": 0, "gable": true, "rafter_cut": cut, "fascia_depth": 80}),
        ));
        let parts = taken_apart(&mut s, roof);
        if cut == "two_cut_plumb" {
            // 80 mm of fascia leaves the 50 mm finish intact, even at its plumb thickness.
            let expected = 48.0 * 0.05 / 30f64.to_radians().cos();
            assert!(near(parts[0].1, expected), "{parts:?}");
        }
        as_drawn(&s.model, roof);
    }
}
