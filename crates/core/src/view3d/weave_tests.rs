//! Elements that overlap cut each other by their materials' priorities ([`crate::view3d::weave`]). Every kind is crossed with
//! every other, and the result held to an oracle that knows nothing of how it is cut: at each of many points, of the skins
//! that fill it before anything is cut (the same project with priorities off), the one the rules name fills it after, and no
//! other. The oracle works the rules out again from the materials, on its own.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::face_void_tests::{filled, id_of, run};
use crate::geom::P2;
use crate::model::{Element, Id};
use crate::render::{self, Prim};
use crate::view3d::{self, P3};

/// A layer of an element as the view draws it: whose, which, its material, its triangles.
pub(super) struct Piece {
    pub(super) owner: Id,
    pub(super) layer: Option<usize>,
    pub(super) material: String,
    tris: Vec<[P3; 3]>,
    lo: P3,
    hi: P3,
}

impl Piece {
    pub(super) fn holds(&self, p: P3) -> bool {
        (0..3).all(|c| self.lo[c] <= p[c] && p[c] <= self.hi[c]) && inside(&self.tris, p)
    }
}

pub(super) fn pieces(s: &Session) -> Vec<Piece> {
    let m = &s.model;
    view3d::solids(m)
        .into_iter()
        .filter(|x| x.vis() & crate::family::visibility::SWEEP == 0)
        .flat_map(|x| view3d::layered_with_at(m, x, None))
        .map(|(x, layer)| {
            let owner = x.owner();
            let e = m.elements.get(owner).unwrap();
            let layers = match e {
                Element::Wall(w) => m.type_layers("wall", &w.type_name),
                Element::Floor(f) => m.type_layers("floor", &f.type_name),
                Element::Roof(r) => m.type_layers("roof", &r.type_name),
                Element::Ceiling(c) => m.type_layers("ceiling", &c.type_name),
                _ => &[],
            };
            let material = match layer {
                Some(k) => layers[k].material.clone(),
                None => m.column_type(e).map(|t| &t.material).or(m.run_type(e).map(|t| &t.material)).cloned().unwrap_or_default(),
            };
            let tris = x.triangles();
            let ends = |low: bool, c: usize| {
                let all = tris.iter().flatten().map(|p| p[c]);
                if low { all.fold(f64::INFINITY, f64::min) } else { all.fold(f64::NEG_INFINITY, f64::max) }
            };
            let (lo, hi) = (std::array::from_fn(|c| ends(true, c)), std::array::from_fn(|c| ends(false, c)));
            Piece { owner, layer, material, tris, lo, hi }
        })
        .collect()
}

/// Whether `p` is in closed mesh `tris`: how many times a ray from it, along no edge there is, goes through its skin.
fn inside(tris: &[[P3; 3]], p: P3) -> bool {
    let d = [0.6123, 0.3571, 0.7054];
    let sub = |a: P3, b: P3| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: P3, b: P3| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let dot = |a: P3, b: P3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let hits = tris
        .iter()
        .filter(|[a, b, c]| {
            let (e1, e2, t) = (sub(*b, *a), sub(*c, *a), sub(p, *a));
            let h = cross(d, e2);
            let det = dot(e1, h);
            if det.abs() < 1e-9 {
                return false;
            }
            let u = dot(t, h) / det;
            let q = cross(t, e1);
            let v = dot(d, q) / det;
            u >= 0.0 && v >= 0.0 && u + v <= 1.0 && dot(e2, q) / det > 0.0
        })
        .count();
    hits % 2 == 1
}

/// How strong a skin is by the rules as they are written, worked out here again.
pub(super) fn strength(s: &Session, x: &Piece) -> (u64, u8, std::cmp::Reverse<String>) {
    let kind = match s.model.elements.get(x.owner).unwrap() {
        Element::Column(_) | Element::StructuralColumn(_) => 7,
        Element::Beam(_) => 6,
        Element::Footing(_) | Element::StripFooting(_) => 5,
        Element::Floor(_) => 4,
        Element::Wall(_) => 3,
        Element::Roof(_) => 2,
        Element::Ceiling(_) => 1,
        e => panic!("{} takes no part", e.category()),
    };
    let said = s.model.materials.get(&x.material).and_then(|m| m.priority).map(u64::from);
    let none = if x.material.is_empty() && kind >= 5 { 900 } else { 500 };
    (said.unwrap_or(none), kind, std::cmp::Reverse(s.model.guid(x.owner).to_string()))
}

/// Points over the box from `lo` to `hi`, `n` along each axis, off every round number a wall or a floor's face is at.
fn grid(lo: P3, hi: P3, n: usize) -> Vec<P3> {
    let at = |c: usize, k: usize| lo[c] + (hi[c] - lo[c]) * ((k as f64 + 0.4137) / n as f64) + 0.0371 * (c as f64 + 1.0);
    (0..n).flat_map(|x| (0..n).flat_map(move |y| (0..n).map(move |z| (x, y, z)))).map(|(x, y, z)| [at(0, x), at(1, y), at(2, z)]).collect()
}

/// Points a hair inside each surface of `all` within the box: what is as thin as a steel section's web is looked at too.
fn skin_deep(all: &[Piece], (lo, hi): (P3, P3)) -> Vec<P3> {
    let mut out = Vec::new();
    for [a, b, c] in all.iter().flat_map(|x| &x.tris) {
        let (u, v): (P3, P3) = (std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| c[k] - a[k]));
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let len = n.iter().map(|x| x * x).sum::<f64>().sqrt();
        if len < 1.0 {
            continue;
        }
        for (i, j) in [(0.31, 0.37), (0.71, 0.13), (0.11, 0.79), (0.07, 0.11), (0.48, 0.49), (0.53, 0.05), (0.04, 0.47)] {
            let p: P3 = std::array::from_fn(|k| a[k] + u[k] * i + v[k] * j - n[k] / len * 1.7);
            if (0..3).all(|k| lo[k] < p[k] && p[k] < hi[k]) {
                out.push(p);
            }
        }
    }
    out
}

pub(super) fn set(s: &mut Session, on: bool) {
    run(s, "material_priorities", json!({"on": on}));
}

/// Holds what is drawn over the box to the oracle, in 3D: how many of the points more than one skin filled, so a test can say
/// something was there to cut.
pub(super) fn check(s: &mut Session, what: &str, (lo, hi): (P3, P3)) -> usize {
    set(s, true);
    let after = pieces(s);
    // The materials stay as turning it on made them.
    set(s, false);
    let before = pieces(s);
    set(s, true);
    let mut contested = 0;
    let mut wrong = Vec::new();
    let points = grid(lo, hi, 23).into_iter().chain(skin_deep(&before, (lo, hi)));
    for p in points {
        let mut claims: Vec<&Piece> = before.iter().filter(|x| x.holds(p)).collect();
        let owners: std::collections::BTreeSet<Id> = claims.iter().map(|x| x.owner).collect();
        contested += usize::from(owners.len() > 1);
        claims.sort_by_key(|x| std::cmp::Reverse(strength(s, x)));
        let want: Vec<(Id, Option<usize>)> = claims.first().map(|x| (x.owner, x.layer)).into_iter().collect();
        let got: Vec<(Id, Option<usize>)> = after.iter().filter(|x| x.holds(p)).map(|x| (x.owner, x.layer)).collect();
        if got != want {
            let of = claims.iter().map(|x| (x.owner, x.layer, &x.material, strength(s, x).0)).collect::<Vec<_>>();
            wrong.push(format!("{p:.1?}: {got:?} of {of:?}"));
        }
    }
    assert!(wrong.is_empty(), "{what}: {} points of {contested} shared, such as {:#?}", wrong.len(), &wrong[..wrong.len().min(4)]);
    contested
}

/// The types the scenes are made of, each of layers that are weaker and stronger than the others'.
pub(crate) fn session() -> Session {
    let mut s = Session::new();
    let l = |f: &str, m: &str, t: f64| json!({"function": f, "material": m, "thickness": t});
    run(
        &mut s,
        "type",
        json!({"category": "floor", "name": "Slab", "layers": [l("finish", "Ceramic tile", 20.0), l("substrate", "Screed", 60.0), l("structure", "Concrete", 200.0)]}),
    );
    run(
        &mut s,
        "type",
        json!({"category": "roof", "name": "Warm", "layers": [l("membrane", "Membrane", 10.0), l("thermal", "Insulation", 140.0), l("structure", "Concrete", 160.0)]}),
    );
    run(
        &mut s,
        "type",
        json!({"category": "ceiling", "name": "Lined", "layers": [l("structure", "Timber", 40.0), l("finish", "Gypsum board", 25.0)]}),
    );
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Core", "layers": [l("finish", "Plaster", 15.0), l("structure", "Concrete", 200.0), l("finish", "Plaster", 15.0)]}),
    );
    s
}

pub(super) fn wall(s: &mut Session, p: Value) -> Id {
    run(s, "wall", p)["ids"][0].as_u64().unwrap()
}

pub(super) const BRICK: &str = "Exterior - 300mm";

/// An element of kind `k` that fills some of the box from (2000, 1000, -500) to (4000, 3000, 1500), all of it near its middle.
pub(crate) fn put(s: &mut Session, k: &str) -> Id {
    let at = [3000.0, 2000.0];
    match k {
        "wall" => wall(s, json!({"points": [[0, 2000], [6000, 2000]], "type": BRICK, "height": 3000, "base_offset": -1000, "join": false})),
        "concrete wall" => {
            wall(s, json!({"points": [[3000, -1000], [3000, 5000]], "type": "Core", "height": 3000, "base_offset": -1000, "join": false}))
        }
        "curved wall" => wall(
            s,
            json!({"points": [[1098, 902], [4098, 3902]], "arc": 60, "type": BRICK, "height": 3000, "base_offset": -1000, "join": false}),
        ),
        "floor" => {
            id_of(&run(s, "floor", json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "type": "Slab", "offset": 600})))
        }
        "ceiling" => id_of(&run(
            s,
            "ceiling",
            json!({"boundary": [[500, 500], [5000, 500], [5000, 3500], [500, 3500]], "type": "Lined", "offset": 420}),
        )),
        // Its two long edges slope up to a ridge over the middle.
        "sloped ceiling" => id_of(&run(
            s,
            "ceiling",
            json!({"boundary": [[500, 500], [5000, 500], [5000, 3500], [500, 3500]], "type": "Lined", "offset": 110, "slopes": [12, 0, 12, 0]}),
        )),
        "roof" => id_of(&run(
            s,
            "roof",
            json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "level": 100000, "type": "Warm", "slope": 0, "offset": 380, "overhang": 0}),
        )),
        "sloped roof" => id_of(&run(
            s,
            "roof",
            json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "level": 100000, "type": "Warm", "slope": 20, "offset": -500, "overhang": 300}),
        )),
        "column" => id_of(&run(s, "column", json!({"at": at, "height": 3000, "base_offset": -1000}))),
        "round column" => {
            id_of(&run(s, "structural_column", json!({"at": at, "height": 3000, "base_offset": -1000, "type": "Concrete Round 400"})))
        }
        "steel column" => id_of(&run(s, "structural_column", json!({"at": at, "height": 3000, "base_offset": -1000, "type": "HEB 300"}))),
        "beam" => run(s, "beam", json!({"points": [[0, 2050], [6000, 1900]], "offset": 700}))["ids"][0].as_u64().unwrap(),
        "steel beam" => {
            run(s, "beam", json!({"points": [[3050, -500], [2900, 4500]], "offset": 650, "type": "IPE 300"}))["ids"][0].as_u64().unwrap()
        }
        "footing" => id_of(&run(s, "footing", json!({"at": at, "thickness": 700, "offset": 500}))),
        "strip footing" => run(s, "strip_footing", json!({"points": [[0, 2100], [6000, 2100]], "offset": 500}))["ids"][0].as_u64().unwrap(),
        k => panic!("{k}"),
    }
}

pub(crate) const KINDS: [&str; 15] = [
    "wall",
    "concrete wall",
    "curved wall",
    "floor",
    "ceiling",
    "sloped ceiling",
    "roof",
    "sloped roof",
    "column",
    "round column",
    "steel column",
    "beam",
    "steel beam",
    "footing",
    "strip footing",
];
const BOX: (P3, P3) = ([2300.0, 1300.0, -150.0], [3700.0, 2700.0, 1100.0]);

/// What `f` fails with, added to `wrong`, so that each pair is looked at whatever the one before it did.
pub(super) fn told(wrong: &mut Vec<String>, f: impl FnOnce()) {
    if let Err(e) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        wrong.push(e.downcast_ref::<String>().cloned().unwrap_or_else(|| "it failed".into()));
    }
}

/// Whatever goes through the corner of two walls of layers that join, each place there is one element's and none is lost: a
/// layer trimmed at the corner keeps an edge that runs out and straight back, which isn't a side of it.
#[test]
fn what_goes_through_a_corner_of_walls_shares_it_out_once() {
    let mut wrong = Vec::new();
    for (one, two) in [("Core", "Core"), ("Core", BRICK), (BRICK, BRICK)] {
        for k in KINDS.iter().filter(|k| !k.ends_with("wall")) {
            for corner in [[3000.0, 2000.0], [3100.0, 1900.0]] {
                told(&mut wrong, || {
                    let mut s = session();
                    let [x, y] = corner;
                    let walls = [
                        wall(&mut s, json!({"points": [[x, y], [x + 4000.0, y]], "type": one, "height": 3000, "base_offset": -1000})),
                        wall(&mut s, json!({"points": [[x, y + 4000.0], [x, y]], "type": two, "height": 3000, "base_offset": -1000})),
                    ];
                    let other = put(&mut s, k);
                    let before = pieces(&s);
                    set(&mut s, true);
                    let after = pieces(&s);
                    let (lo, hi) = ([x - 450.0, y - 450.0, -150.0], [x + 700.0, y + 700.0, 1100.0]);
                    let (mut shared, mut bad) = (0, Vec::new());
                    for p in grid(lo, hi, 21) {
                        let of = |all: &[Piece]| all.iter().filter(|q| q.holds(p)).map(|q| q.owner).collect::<Vec<Id>>();
                        let (had, has) = (of(&before), of(&after));
                        shared += usize::from(had.contains(&other) && had.iter().any(|o| walls.contains(o)));
                        if has.len() != usize::from(!had.is_empty()) || (has.contains(&other) && !had.contains(&other)) {
                            bad.push(format!("{p:.1?}: {has:?} of {had:?}"));
                        }
                    }
                    let what = format!("{one}, {two} and {k} at {corner:?}");
                    assert!(shared > 0, "{what} share nothing");
                    assert!(bad.is_empty(), "{what}: {} of {shared} shared, such as {:?}", bad.len(), &bad[..bad.len().min(3)]);
                });
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// Every pair of kinds, `part` of three so that they are made side by side.
fn pairs(part: usize) {
    let mut wrong = Vec::new();
    let all = KINDS.iter().enumerate().flat_map(|(i, a)| KINDS[i + 1..].iter().map(move |b| (*a, *b)));
    for (a, b) in all.enumerate().filter(|(n, _)| n % 3 == part).map(|(_, x)| x) {
        let mut s = session();
        put(&mut s, a);
        put(&mut s, b);
        let what = format!("{a} and {b}");
        told(&mut wrong, || {
            let contested = check(&mut s, &what, BOX);
            assert!(contested > 0, "{what} share {contested} points");
        });
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn every_kind_is_cut_by_every_other_as_their_materials_say_1() {
    pairs(0);
}

#[test]
fn every_kind_is_cut_by_every_other_as_their_materials_say_2() {
    pairs(1);
}

#[test]
fn every_kind_is_cut_by_every_other_as_their_materials_say_3() {
    pairs(2);
}

/// Everything at once: every place has one owner still, whatever cuts what cuts what.
#[test]
fn many_elements_in_one_place_leave_it_to_the_strongest() {
    let mut s = session();
    for k in ["wall", "concrete wall", "floor", "ceiling", "roof", "round column", "beam", "steel beam", "footing"] {
        put(&mut s, k);
    }
    assert!(check(&mut s, "all of them", BOX) > 500);
    // The other way round in strength, the other way round in 3D.
    let weak: BTreeMap<&str, u64> =
        [("Concrete", 5), ("Metal", 3), ("Plaster", 990), ("Brick", 700), ("Ceramic tile", 980), ("Gypsum board", 985)].into();
    run(&mut s, "material_priorities", json!({"set": weak}));
    check(&mut s, "the finishes over the structure", BOX);
    // And all as strong: what kind they are, then which was made with the lower GUID.
    let names: Vec<String> = s.model.materials.keys().cloned().collect();
    let same: serde_json::Map<String, Value> = names.into_iter().map(|n| (n, json!(500))).collect();
    run(&mut s, "material_priorities", json!({"set": same}));
    check(&mut s, "all as strong", BOX);
}

#[test]
fn off_nothing_is_cut_and_on_again_it_is_as_it_was() {
    let mut s = session();
    let (w, f) = (put(&mut s, "wall"), put(&mut s, "floor"));
    let of = |s: &Session, id: Id| view3d::solids(&s.model).iter().filter(|x| x.owner() == id).map(|x| x.triangles()).collect::<Vec<_>>();
    let whole = (of(&s, w), of(&s, f));
    set(&mut s, true);
    let cut = (of(&s, w), of(&s, f));
    assert!(cut.0 != whole.0 && cut.1 != whole.1, "each loses something to the other");
    set(&mut s, false);
    assert!((of(&s, w), of(&s, f)) == whole);
    run(&mut s, "undo", json!({}));
    assert!((of(&s, w), of(&s, f)) == cut);
}

/// A hole is no material: what a stronger element has no volume in, the weaker keeps.
#[test]
fn an_opening_in_the_stronger_leaves_the_weaker_whole_in_it() {
    let mut s = session();
    put(&mut s, "concrete wall");
    let w = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).unwrap();
    run(&mut s, "window", json!({"wall": w, "offset": 3000, "sill": 1200}));
    run(&mut s, "ceiling", json!({"boundary": [[500, 500], [5000, 500], [5000, 3500], [500, 3500]], "type": "Lined", "offset": 420}));
    assert!(check(&mut s, "a ceiling through a wall's opening", ([2300.0, 900.0, -150.0], [3700.0, 3100.0, 1100.0])) > 5);
}

/// A pair joined by hand keeps that join, whatever it is made of, and still cuts and is cut by everything else.
/// The volume drawn of element `id`, mm³.
fn drawn(s: &Session, id: Id) -> f64 {
    pieces(s).iter().filter(|x| x.owner == id).map(|x| crate::clash::volume(&x.tris, [0.0; 3])).sum()
}

/// A wall taken down before another is built where it stood cuts nothing of it; one that stays does.
#[test]
fn what_never_stands_together_cuts_nothing_of_each_other() {
    let mut s = session();
    let (new, old) = (put(&mut s, "wall"), put(&mut s, "concrete wall"));
    let (own, first) = (drawn(&s, new), drawn(&s, old));
    set(&mut s, true);
    let cut = drawn(&s, new);
    assert!(cut < own - 1e8, "{cut} {own}");
    let phased = |s: &mut Session, id: Id, key: &str, v: Value| drop(run(s, "modify", json!({"id": id, "params": {key: v}})));
    phased(&mut s, new, "Phase Created", json!("New Construction"));
    assert!((drawn(&s, new) - cut).abs() < 1.0, "the old one stands still");
    phased(&mut s, old, "Phase Demolished", json!("New Construction"));
    assert!((drawn(&s, new) - own).abs() < 1.0 && (drawn(&s, old) - first).abs() < 1.0, "it came down for the new one");
    phased(&mut s, old, "Phase Demolished", Value::Null);
    assert!((drawn(&s, new) - cut).abs() < 1.0);
    // Two options of a set are never built both; of one option, they are.
    run(&mut s, "option", json!({"set": "Core", "options": ["A", "B"]}));
    phased(&mut s, new, "Design Option", json!("Core: A"));
    phased(&mut s, old, "Design Option", json!("Core: B"));
    assert!((drawn(&s, new) - own).abs() < 1.0 && (drawn(&s, old) - first).abs() < 1.0);
    phased(&mut s, old, "Design Option", json!("Core: A"));
    assert!((drawn(&s, new) - cut).abs() < 1.0);
}

#[test]
fn join_geometry_overrules_the_materials_of_the_pair_it_joins() {
    let mut s = session();
    let (w, f) = (put(&mut s, "wall"), put(&mut s, "floor"));
    set(&mut s, true);
    let owns = |s: &mut Session, id: Id, x: f64, z: f64| filled(s, id, [-1000.0, 2010.0], [8000.0, 2010.0])(x + 1000.0, z);
    // Concrete over a block core: the slab's.
    assert!(owns(&mut s, f, 3000.0, 400.0) && !owns(&mut s, w, 3000.0, 400.0));
    run(&mut s, "join_geometry", json!({"first": w, "second": f}));
    assert!(owns(&mut s, w, 3000.0, 400.0) && !owns(&mut s, f, 3000.0, 400.0));
    // A column through both owns its place still.
    let c = put(&mut s, "round column");
    assert!(owns(&mut s, c, 3000.0, 400.0) && !owns(&mut s, w, 3000.0, 400.0) && !owns(&mut s, f, 3000.0, 400.0));
    run(&mut s, "unjoin_geometry", json!({"first": w, "second": f}));
    assert!(owns(&mut s, f, 4000.0, 400.0) && !owns(&mut s, w, 4000.0, 400.0));
}

/// The sampled points of a skewed section through the box's middle, held to the same oracle: whose cut fills each.
fn check_section(s: &mut Session, what: &str) {
    set(s, false);
    let before = pieces(s);
    set(s, true);
    let (a, b) = (P2(2350.0, 1420.0), P2(3650.0, 2610.0));
    let sec = id_of(&run(s, "section", json!({"start": [a.0, a.1], "end": [b.0, b.1]})));
    let view = render::section_fit(&s.model, sec, 1600, 1200);
    let d = render::section(&s.model, sec, view);
    let fills: Vec<(Id, Vec<Vec<P2>>)> = d
        .prims
        .iter()
        .zip(&d.owners)
        .filter_map(|(p, o)| match p {
            Prim::Fill { rings, .. } => Some(((*o)?, rings.iter().map(|r| r.iter().map(|q| view.mm(*q)).collect()).collect())),
            _ => None,
        })
        .collect();
    let u = (b - a).unit();
    let winner = |p: P3| before.iter().filter(|x| x.holds(p)).max_by_key(|x| strength(s, x)).map(|x| x.owner);
    let len = a.dist(b);
    let owners = |p: P3| before.iter().filter(|x| x.holds(p)).map(|x| x.owner).collect::<std::collections::BTreeSet<Id>>().len();
    let (mut looked, mut contested, mut wrong) = (0, 0, Vec::new());
    for (i, j) in (0..521).flat_map(|i| (0..31).map(move |j| (i, j))) {
        let (x, z) = (len * (f64::from(i) + 0.4137) / 521.0, -150.0 + 1250.0 * (f64::from(j) + 0.3719) / 31.0);
        let at = |dx: f64, dz: f64| {
            let q = a + u * (x + dx);
            winner([q.0, q.1, z + dz])
        };
        let want = at(0.0, 0.0);
        // A pixel is some mm wide: what is that near an edge says nothing.
        if [(1.5, 1.5), (1.5, -1.5), (-1.5, 1.5), (-1.5, -1.5)].iter().any(|(dx, dz)| at(*dx, *dz) != want) {
            continue;
        }
        looked += 1;
        let q = a + u * x;
        contested += usize::from(owners([q.0, q.1, z]) > 1);
        let got: std::collections::BTreeSet<Id> = fills
            .iter()
            .filter(|(_, rings)| rings.iter().filter(|r| crate::geom::contains(r, P2(x, z))).count() % 2 == 1)
            .map(|(o, _)| *o)
            .collect();
        if !got.iter().eq(want.iter()) {
            wrong.push(format!("{x:.1} along, {z:.1} up: {got:?}, not {want:?}"));
        }
    }
    assert!(wrong.is_empty(), "{what} cut wrong at {} of {looked} points: {:#?}", wrong.len(), &wrong[..wrong.len().min(6)]);
    assert!(looked > 300, "{what}: {looked} points away from an edge");
    // A web through a web is a few mm across: the section may miss it.
    let thin = what.matches("steel").count() == 2;
    assert!(contested > 0 || thin, "{what}: the section crosses nothing they share");
}

fn sections(part: usize) {
    let mut wrong = Vec::new();
    let all = KINDS.iter().enumerate().flat_map(|(i, a)| KINDS[i + 1..].iter().map(move |b| (*a, *b)));
    for (a, b) in all.enumerate().filter(|(n, _)| n % 3 == part).map(|(_, x)| x) {
        let mut s = session();
        put(&mut s, a);
        put(&mut s, b);
        told(&mut wrong, || check_section(&mut s, &format!("{a} and {b}")));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_section_cuts_every_pair_as_their_materials_say_1() {
    sections(0);
}

#[test]
fn a_section_cuts_every_pair_as_their_materials_say_2() {
    sections(1);
}

#[test]
fn a_section_cuts_every_pair_as_their_materials_say_3() {
    sections(2);
}

/// A slab that runs to a wall's outer face, and a column and a beam that stand in it: an elevation shows at each place of that
/// face what fills it, the slab's edge where it is the stronger, the wall where its outer layer is.
#[test]
fn an_elevation_shows_the_stronger_at_a_face_they_share() {
    let mut s = session();
    let w = wall(&mut s, json!({"points": [[0, 2000], [6000, 2000]], "type": BRICK, "height": 3000}));
    let f = id_of(&run(
        &mut s,
        "floor",
        json!({"boundary": [[0, 1850], [6000, 1850], [6000, 5000], [0, 5000]], "type": "Slab", "offset": 1600}),
    ));
    let c = id_of(&run(&mut s, "structural_column", json!({"at": [2000, 2000], "height": 3000, "type": "Concrete 300 x 300"})));
    let e = id_of(&run(&mut s, "elevation", json!({"start": [0, -2000], "end": [6000, -2000]})));
    set(&mut s, true);
    set(&mut s, false);
    let before = pieces(&s);
    set(&mut s, true);
    let view = render::section_fit(&s.model, e, 1200, 800);
    let picture = render::section_picture(&s.model, e, view, &[]).unwrap();
    let winner = |x: f64, z: f64| {
        let p = [x, 1851.03, z];
        before.iter().filter(|q| q.holds(p)).max_by_key(|q| strength(&s, q)).map(|q| q.owner)
    };
    let mut seen = std::collections::BTreeSet::new();
    for (i, j) in (0..40).flat_map(|i| (0..60).map(move |j| (i, j))) {
        let (x, z) = (100.37 + 5800.0 * f64::from(i) / 40.0, 60.41 + 2880.0 * f64::from(j) / 60.0);
        let want = winner(x, z);
        if [(9.0, 9.0), (9.0, -9.0), (-9.0, 9.0), (-9.0, -9.0)].iter().any(|(a, b)| winner(x + a, z + b) != want) {
            continue;
        }
        let (u, v) = view.px(P2(x, z));
        assert_eq!(picture.pick(f64::from(u), f64::from(v)), want, "the elevation at {x:.0} along, {z:.0} up");
        seen.extend(want);
    }
    assert_eq!(seen, [w, f, c].into(), "all three show");
}

#[test]
fn a_ring_loses_the_corners_it_does_not_turn_at() {
    let ring = [(0.0, 0.0), (3.0, 0.0), (7.0, 0.0), (10.0, 0.0), (10.0, 5.0), (10.0, 5.0), (10.0, 10.0), (0.0, 10.0), (0.0, 4.0)];
    let left = view3d::straightened(ring.iter().map(|(x, y)| P2(*x, *y)).collect());
    assert_eq!(left, [P2(0.0, 0.0), P2(10.0, 0.0), P2(10.0, 10.0), P2(0.0, 10.0)]);
    // A circle's steps are turns.
    let round: Vec<P2> =
        (0..64).map(|k| f64::from(k) * std::f64::consts::TAU / 64.0).map(|a| P2(200.0 * a.cos(), 200.0 * a.sin())).collect();
    assert_eq!(view3d::straightened(round.clone()), round);
}

/// Every edge a 3D view draws of what is cut is one of its shape: none across a flat face, where a cut left it in pieces.
#[test]
fn a_face_cut_many_times_has_no_line_across_it() {
    let mut s = session();
    let f = put(&mut s, "floor");
    put(&mut s, "wall");
    for (x, y) in [(1000, 700), (3000, 700), (5000, 1100), (1200, 3300), (4100, 3000)] {
        run(&mut s, "structural_column", json!({"at": [x, y], "height": 3000, "base_offset": -1000, "type": "Concrete 300 x 300"}));
    }
    run(&mut s, "structural_column", json!({"at": [2500, 3100], "height": 3000, "base_offset": -1000, "type": "HEB 300"}));
    set(&mut s, true);
    let scene = view3d::Scene::new(&s.model);
    let mut on_top = 0;
    for (i, [a, b]) in scene.edges_cancellable(&|| false).unwrap() {
        if scene.tris.get(*i).unwrap().owner != f || (a[2] - 600.0).abs() > 0.01 || (b[2] - 600.0).abs() > 0.01 {
            continue;
        }
        on_top += 1;
        // The steel section's fillets are the only edges there not along an axis, and each of them is short.
        let (dx, dy) = ((a[0] - b[0]).abs(), (a[1] - b[1]).abs());
        assert!(dx < 0.01 || dy < 0.01 || dx.hypot(dy) < 30.0, "a line across the floor, {a:.1?} to {b:.1?}");
    }
    assert!(on_top >= 4 + 5 * 4, "{on_top} edges");
    let tris: usize = view3d::solids(&s.model).iter().filter(|x| x.owner() == f).map(|x| x.triangles().len()).sum();
    assert!(tris < 900, "{tris} triangles");
}

/// What a round column leaves in a wall is one curved surface: no line down it where its facets meet.
#[test]
fn the_recess_of_a_round_column_is_smooth() {
    let mut s = session();
    let w = put(&mut s, "wall");
    put(&mut s, "round column");
    set(&mut s, true);
    let scene = view3d::Scene::new(&s.model);
    let edges = scene.edges_cancellable(&|| false).unwrap();
    let upright = edges
        .iter()
        .filter(|(i, [a, b])| {
            let p = scene.tris.get(*i).unwrap();
            // Down the recess alone: not the wall's own corners, nor where the recess comes out of its faces or its layers meet.
            p.owner == w && p.curve.is_some() && (a[2] - b[2]).abs() > 100.0 && (a[0] - b[0]).hypot(a[1] - b[1]) < 0.01
        })
        .filter(|(_, [a, _])| ![1850.0, 1950.0, 2000.0, 2130.0, 2150.0].iter().any(|y| (a[1] - y).abs() < 60.0))
        .count();
    let facets = scene.tris.iter().filter(|t| t.owner == w && t.curve.is_some()).count();
    assert!(facets > 20, "{facets} triangles of the recess");
    assert_eq!(upright, 0, "lines down the recess");
}

/// What the cutting adds to a scene made whole and to an edit of it, on the tower of real storeys: `cargo test --release -p
/// bimcraft-core priority_speed -- --ignored --nocapture`.
#[test]
#[ignore = "times the cutting, by hand"]
fn priority_speed() {
    use std::time::Instant;
    let model = crate::sample::tower::tower_on(crate::sample::tower::Plate::REFERENCE, 3).unwrap();
    let mut s = Session::new();
    s.reset(model, None);
    for on in [false, true] {
        set(&mut s, on);
        let t = Instant::now();
        let scene = view3d::Scene::new(&s.model);
        println!("priorities {on}: {} elements, {} triangles in {:?}", s.model.elements.len(), scene.tris.len(), t.elapsed());
        let wall = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).unwrap().0;
        let before = std::sync::Arc::clone(&s.model);
        run(&mut s, "modify", json!({"id": wall, "height": 2750}));
        let t = Instant::now();
        let up = scene.update(&before, &s.model);
        println!("  one wall edited: {} triangles in {:?}", up.tris.len(), t.elapsed());
        run(&mut s, "undo", json!({}));
    }
}

/// Two of a kind a hair apart, shifted one way and the other so that whichever keeps the place is once ahead: nothing is left of
/// the weaker one, neither a film nor a strip of a face that closes nothing. Further apart than touching, what is left is its own.
#[test]
fn two_of_a_kind_a_hair_apart_leave_no_film() {
    let mut wrong = Vec::new();
    for k in ["sloped ceiling", "sloped roof", "curved wall", "floor", "round column", "steel column", "beam"] {
        let mut s = session();
        put(&mut s, k);
        let other = put(&mut s, k);
        let mut at = 0.0;
        for to in [2e-5_f64, -2e-5, 1e-4, -1e-4, 2e-3, -2e-3, 0.013, -0.013] {
            run(&mut s, "move", json!({"ids": [other], "by": [to - at, to - at]}));
            at = to;
            told(&mut wrong, || {
                if [1e-4, 0.013].contains(&to.abs()) {
                    check(&mut s, &format!("two of {k}, {to} apart"), ([2300.0, 1300.0, -150.0], [3700.0, 2700.0, 1100.0]));
                }
                set(&mut s, true);
                let owners: std::collections::BTreeSet<Id> = pieces(&s).iter().map(|x| x.owner).collect();
                assert!(owners.len() == 1 || to.abs() > 0.01, "two of {k}, {to} apart: a film is drawn");
            });
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
