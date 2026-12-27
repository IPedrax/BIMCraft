//! Wall ends by their materials' priorities ([`crate::walls::run_on`]) and plans cut by them ([`crate::view3d::weave::level`]).
//! Joined walls fill what they filled before, each place once, and who has it is worked out here again from the rules alone.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::weave_tests::{BRICK, Piece, pieces, put, session, set, strength, told, wall};
use crate::engine::Session;
use crate::face_void_tests::{id_of, run};
use crate::geom::P2;
use crate::model::{Function, Id};
use crate::render::{self, Prim};
use crate::walls;

const Z: f64 = 1200.0;

/// Walls of these types meet: plaster, insulation and brick; concrete in plaster; one of block alone; a lining on studs.
const TYPES: [&str; 5] = [BRICK, "Core", "Block", "Lining", "Clad"];

fn types() -> Session {
    let mut s = session();
    let l = |f: &str, m: &str, t: f64| json!({"function": f, "material": m, "thickness": t});
    run(&mut s, "type", json!({"category": "wall", "name": "Block", "layers": [l("structure", "Concrete block", 190.0)]}));
    let lining = [l("finish", "Gypsum board", 12.0), l("structure", "Insulation", 75.0), l("finish", "Gypsum board", 12.0)];
    run(&mut s, "type", json!({"category": "wall", "name": "Lining", "layers": lining}));
    let clad = [
        l("finish", "Siding", 20.0),
        l("thermal", "Insulation", 100.0),
        l("structure", "Timber", 140.0),
        l("finish", "Gypsum board", 15.0),
    ];
    run(&mut s, "type", json!({"category": "wall", "name": "Clad", "layers": clad}));
    s
}

/// A layer of a wall where a line crosses it: how far along the line it begins and ends, how strong it is, whether it is a
/// finish and which it is.
#[derive(Debug, Clone)]
struct Across {
    lo: f64,
    hi: f64,
    strong: u16,
    core: bool,
    k: usize,
}

/// Wall `id`'s layers across, the way `n` goes.
fn across(s: &Session, id: Id, n: P2) -> Vec<Across> {
    let m = &s.model;
    let w = m.wall(id).unwrap();
    let left = (w.end - w.start).unit().perp();
    let layers = m.type_layers("wall", &w.type_name);
    let mut out: Vec<Across> = walls::boundaries(m, w)
        .windows(2)
        .enumerate()
        .map(|(k, b)| {
            let (a, b) = ((w.start + left * b[0]).dot(n), (w.start + left * b[1]).dot(n));
            let strong = m.materials[&layers[k].material].priority.unwrap_or(500);
            Across { lo: a.min(b), hi: a.max(b), strong, core: layers[k].function == Function::Structure, k }
        })
        .collect();
    out.sort_by(|a, b| a.lo.total_cmp(&b.lo));
    out
}

fn at(bands: &[Across], v: f64) -> Option<usize> {
    bands.iter().position(|b| b.lo < v && v < b.hi)
}

/// Points about `c` at the plan's cut, `r` mm out each way, off every round number.
fn about(c: P2, r: f64) -> Vec<P2> {
    let n = 61;
    let v = |k: usize| -r + 2.0 * r * (k as f64 + 0.4137) / n as f64;
    (0..n).flat_map(|i| (0..n).map(move |j| c + P2(v(i) + 0.0371, v(j) - 0.0213))).collect()
}

fn holders(all: &[Piece], p: P2) -> Vec<(Id, Option<usize>)> {
    all.iter().filter(|x| x.holds([p.0, p.1, Z + 0.37])).map(|x| (x.owner, x.layer)).collect()
}

/// What the plan fills in each element's name.
struct Plan(Vec<(Id, Vec<Vec<P2>>)>);

impl Plan {
    fn of(s: &Session) -> Plan {
        let view = render::View { scale: 1.0, ..render::plan_fit(&s.model, 100000, 1600, 1200, false) };
        let d = render::draw(&s.model, 100000, view);
        let ring = |r: &Vec<(f32, f32)>| r.iter().map(|q| view.mm(*q)).collect::<Vec<P2>>();
        let fills = d.prims.iter().zip(&d.owners).filter_map(|(p, o)| match p {
            Prim::Fill { rings, .. } => Some(((*o)?, rings.iter().map(ring).collect())),
            _ => None,
        });
        Plan(fills.collect())
    }

    fn at(&self, p: P2) -> BTreeSet<Id> {
        let holds = |rings: &Vec<Vec<P2>>| rings.iter().filter(|r| crate::geom::contains(r, p)).count() % 2 == 1;
        self.0.iter().filter(|(_, rings)| holds(rings)).map(|(o, _)| *o).collect()
    }
}

/// Which layers may have a point in two walls' ways; none, nothing is said of it.
type Says<'a> = &'a dyn Fn(&Session, P2) -> Option<Vec<(Id, usize)>>;

/// Holds the walls about `c` to what every join keeps: what they fill together is what they filled, each place is one's, and
/// the plan shows whose. `says`, of a point in two walls' ways, which layers may have it.
fn check(s: &mut Session, what: &str, c: P2, r: f64, says: Says) {
    check_but(s, what, (c, r), &|_| false, says);
}

/// [`check`], of walls that may have left a gap between them, which is filled, and fill no more what `bare` says has nothing
/// of the others behind it.
fn check_but(s: &mut Session, what: &str, (c, r): (P2, f64), bare: &dyn Fn(P2) -> bool, says: Says) {
    set(s, true);
    set(s, false);
    let before = pieces(s);
    set(s, true);
    let (after, plan) = (pieces(s), Plan::of(s));
    let (mut wrong, mut said) = (Vec::new(), 0);
    for p in about(c, r) {
        let (was, is) = (holders(&before, p), holders(&after, p));
        if bare(p) && is.len() < 2 {
            continue;
        }
        let gap = was.is_empty() && !is.is_empty() && !what.contains("corner of");
        if (is.is_empty() && !was.is_empty()) || gap || is.len() > 1 {
            wrong.push(format!("{p:.1?}: {is:?} where {was:?}"));
            continue;
        }
        let near = |d: P2| holders(&after, p + d);
        let edge = [P2(1.5, 1.5), P2(1.5, -1.5), P2(-1.5, 1.5), P2(-1.5, -1.5)].iter().any(|d| near(*d) != is);
        if !edge {
            let (seen, want) = (plan.at(p), is.iter().map(|x| x.0).collect::<BTreeSet<Id>>());
            if seen != want {
                wrong.push(format!("{p:.1?}: the plan has {seen:?}, not {want:?}"));
            }
        }
        if let Some(may) = says(s, p) {
            said += 1;
            if !is.iter().any(|(o, k)| may.contains(&(*o, k.unwrap_or(0)))) {
                wrong.push(format!("{p:.1?}: {is:?}, not of {may:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{what}: {} points, such as {:#?}", wrong.len(), &wrong[..wrong.len().min(5)]);
    assert!(said > 20, "{what}: {said} points where they meet");
}

/// Who may have `p` where wall `a` ends on wall `o`'s side, going the way `on`: `a`'s layer as far as it is stronger than
/// all it goes through, up to the far side of the core.
fn tee(s: &Session, (a, o): (Id, Id), on: P2, p: P2) -> Option<Vec<(Id, usize)>> {
    let dir = |id: Id| s.model.wall(id).map(|w| (w.end - w.start).unit()).unwrap();
    let through = if dir(o).perp().dot(on) > 0.0 { dir(o).perp() } else { dir(o).perp() * -1.0 };
    let (own, their) = (across(s, a, dir(a).perp()), across(s, o, through));
    let (i, j) = (at(&own, p.dot(dir(a).perp()))?, at(&their, p.dot(through))?);
    let core = their.iter().rposition(|b| b.core).unwrap();
    let runs = j <= core && their[..=j].iter().all(|b| b.strong < own[i].strong);
    Some(vec![if runs { (a, own[i].k) } else { (o, their[j].k) }])
}

/// A wall of type `t` along `pts`, either way round.
fn put_wall(s: &mut Session, t: &str, a: P2, b: P2, turned: bool) -> Id {
    let (a, b) = if turned { (b, a) } else { (a, b) };
    wall(s, json!({"points": [[a.0, a.1], [b.0, b.1]], "type": t, "height": 3000}))
}

fn way(degrees: f64) -> P2 {
    let (y, x) = degrees.to_radians().sin_cos();
    P2(x, y)
}

#[test]
fn a_wall_that_ends_on_anothers_side_runs_its_stronger_layers_on() {
    let mut wrong = Vec::new();
    for (n, (a, o)) in TYPES.iter().flat_map(|a| TYPES.iter().map(move |o| (*a, *o))).enumerate() {
        let (angle, turned) = ([90.0, 65.0, 120.0][n % 3], n % 2 == 1);
        let mut s = types();
        let through = put_wall(&mut s, o, P2(-3000.0, 0.0), P2(3000.0, 0.0), n % 4 > 1);
        let stem = put_wall(&mut s, a, P2(0.0, 0.0), way(angle) * 3000.0, turned);
        told(&mut wrong, || {
            check(&mut s, &format!("{a} on {o} at {angle}"), P2(0.0, 0.0), 420.0, &|s, p| tee(s, (stem, through), way(angle) * -1.0, p));
        });
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_wall_that_ends_between_two_in_line_joins_them_as_one() {
    let mut wrong = Vec::new();
    for (n, (a, o)) in TYPES.iter().flat_map(|a| TYPES.iter().map(move |o| (*a, *o))).enumerate() {
        let mut s = types();
        let turned = n % 2 == 1;
        // The exterior the same side of both.
        let (x, y, z) = (P2(-3000.0, 0.0), P2(0.0, 0.0), P2(3000.0, 0.0));
        let (left, right) = (put_wall(&mut s, o, x, y, turned), put_wall(&mut s, o, y, z, turned));
        let stem = put_wall(&mut s, a, y, P2(0.0, 3000.0), n % 3 == 1);
        told(&mut wrong, || {
            check(&mut s, &format!("{a} between two {o}"), y, 420.0, &|s, p| {
                tee(s, (stem, if p.0 < 0.0 { left } else { right }), P2(0.0, -1.0), p)
            });
        });
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// At a corner the finishes past both cores go round it, each core's end under the other's finish; within the cores the stronger
/// runs on.
#[test]
fn a_corner_is_the_stronger_cores_with_the_finishes_round_it() {
    let mut wrong = Vec::new();
    for (n, (a, b)) in TYPES.iter().flat_map(|a| TYPES.iter().map(move |o| (*a, *o))).enumerate() {
        for angle in [90.0, 70.0, 125.0] {
            let mut s = types();
            let x = put_wall(&mut s, a, P2(0.0, 0.0), P2(4000.0, 0.0), n % 2 == 1);
            let y = put_wall(&mut s, b, P2(0.0, 0.0), way(angle) * 4000.0, n % 3 == 1);
            let (u, v) = (P2(-1.0, 0.0), way(angle) * -1.0);
            told(&mut wrong, || {
                check(&mut s, &format!("{a} and {b} at {angle}"), P2(0.0, 0.0), 420.0, &|s, p| {
                    let out = |n: P2, to: P2| if n.dot(to) > 0.0 { n } else { n * -1.0 };
                    let (nx, ny) = (out(u.perp(), v), out(v.perp(), u));
                    let (own, their) = (across(s, x, nx), across(s, y, ny));
                    let (i, j) = (at(&own, p.dot(nx))?, at(&their, p.dot(ny))?);
                    let core = |b: &[Across]| b.iter().rposition(|b| b.core).unwrap();
                    let (xi, yj) = ((x, own[i].k), (y, their[j].k));
                    Some(match (i <= core(&own), j <= core(&their)) {
                        (true, false) => vec![yj],
                        (false, true) => vec![xi],
                        (true, true) if own[i].core && their[j].core && own[i].strong != their[j].strong => {
                            vec![if own[i].strong > their[j].strong { xi } else { yj }]
                        }
                        _ => vec![xi, yj],
                    })
                });
            });
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A wall of another type that goes on from a corner of two alike ends on its outer side; they keep their mitre.
#[test]
fn a_wall_that_goes_on_from_a_corner_ends_on_its_outer_side() {
    let mut wrong = Vec::new();
    for (n, (a, o)) in TYPES.iter().flat_map(|a| TYPES.iter().map(move |o| (*a, *o))).filter(|(a, o)| a != o).enumerate() {
        for third in [0.0, 25.0, -90.0] {
            let mut s = types();
            let c = P2(0.0, 0.0);
            // One going west and one north; the third comes from the east, or from the south.
            let west = put_wall(&mut s, o, c, P2(-4000.0, 0.0), n % 2 == 1);
            let north = put_wall(&mut s, o, c, P2(0.0, 4000.0), n % 2 == 0);
            let stem = put_wall(&mut s, a, c, way(third) * 4000.0, n % 3 == 1);
            let over = if third < -45.0 { west } else { north };
            told(&mut wrong, || {
                // Where the third is wider than the corner, what of it is past the corner's outer face ends at that wall's line.
                let half = s.model.types.wall[o].thickness / 2.0;
                let bare = |p: P2| if third < -45.0 { p.0 > half && p.1.abs() < half } else { p.1 < -half && p.0.abs() < half };
                check_but(&mut s, &format!("{a} at {third} from a corner of {o}"), (c, 420.0), &bare, &|s, p| {
                    let who = tee(s, (stem, over), way(third) * -1.0, p)?;
                    // Past that wall's own end the other of the corner may have it.
                    Some(if who[0].0 == stem { who } else { [west, north].iter().flat_map(|w| (0..4).map(move |k| (*w, k))).collect() })
                });
            });
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Two walls through each other, drawn as two or as four that end where they meet: the stronger of the two layers at each place,
/// and neither where they are as strong.
#[test]
fn a_crossing_is_the_same_of_two_walls_or_of_four() {
    let mut wrong = Vec::new();
    for (a, b) in TYPES.iter().flat_map(|a| TYPES.iter().map(move |o| (*a, *o))) {
        for four in [false, true] {
            let mut s = types();
            let o = P2(0.0, 0.0);
            let (w, e, n, south) = (P2(-3000.0, 0.0), P2(3000.0, 0.0), P2(0.0, 3000.0), P2(0.0, -3000.0));
            let (xs, ys) = if four {
                let xs = [put_wall(&mut s, a, w, o, false), put_wall(&mut s, a, o, e, false)];
                (xs, [put_wall(&mut s, b, south, o, false), put_wall(&mut s, b, o, n, false)])
            } else {
                let (x, y) = (put_wall(&mut s, a, w, e, false), put_wall(&mut s, b, south, n, false));
                ([x; 2], [y; 2])
            };
            told(&mut wrong, || {
                check(&mut s, &format!("{a} across {b}, {four}"), o, 420.0, &|s, p| {
                    let (x, y) = (xs[usize::from(p.0 > 0.0)], ys[usize::from(p.1 > 0.0)]);
                    let (own, their) = (across(s, x, P2(0.0, 1.0)), across(s, y, P2(1.0, 0.0)));
                    let (i, j) = (at(&own, p.1)?, at(&their, p.0)?);
                    let (xi, yj) = ((x, own[i].k), (y, their[j].k));
                    Some(match own[i].strong.cmp(&their[j].strong) {
                        std::cmp::Ordering::Greater => vec![xi],
                        std::cmp::Ordering::Less => vec![yj],
                        std::cmp::Ordering::Equal => vec![xi, yj],
                    })
                });
            });
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Every pair of what a plan cuts, crossed: the plan shows at each place the stronger of the two.
#[test]
fn a_plan_cuts_every_pair_as_their_materials_say() {
    const KINDS: [&str; 10] = [
        "wall",
        "concrete wall",
        "curved wall",
        "column",
        "round column",
        "steel column",
        "beam",
        "steel beam",
        "footing",
        "strip footing",
    ];
    let mut wrong = Vec::new();
    let mut shared = 0;
    for (a, b) in KINDS.iter().enumerate().flat_map(|(i, a)| KINDS[i + 1..].iter().map(move |b| (*a, *b))) {
        let mut s = session();
        put(&mut s, a);
        put(&mut s, b);
        run(&mut s, "modify", json!({"id": 100000, "view_range": {"cut": 480, "bottom": 0, "depth": 0}}));
        set(&mut s, true);
        set(&mut s, false);
        let before = pieces(&s);
        set(&mut s, true);
        let plan = Plan::of(&s);
        let winner = |p: P2| before.iter().filter(|x| x.holds([p.0, p.1, 480.01])).max_by_key(|x| strength(&s, x)).map(|x| x.owner);
        let (mut looked, mut bad) = (0, Vec::new());
        for p in about(P2(3000.0, 2000.0), 500.0) {
            let want = winner(p);
            if [P2(1.5, 1.5), P2(1.5, -1.5), P2(-1.5, 1.5), P2(-1.5, -1.5)].iter().any(|d| winner(p + *d) != want) {
                continue;
            }
            looked += 1;
            let owners: BTreeSet<Id> = before.iter().filter(|x| x.holds([p.0, p.1, 480.01])).map(|x| x.owner).collect();
            shared += usize::from(owners.len() > 1);
            let got = plan.at(p);
            if !got.iter().eq(want.iter()) {
                bad.push(format!("{p:.1?}: {got:?}, not {want:?}"));
            }
        }
        if !bad.is_empty() || looked < 1000 {
            wrong.push(format!("{a} and {b}: {} of {looked}, such as {:?}", bad.len(), &bad[..bad.len().min(3)]));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(shared > 1000, "{shared}");
}

/// A plan drawn again after an edit is the whole plan drawn again: no neighbour of what moved keeps a cut it no longer has.
#[test]
fn a_plan_cut_by_priority_drawn_again_is_the_whole_plan() {
    let mut s = types();
    let o = P2(0.0, 0.0);
    let through = put_wall(&mut s, BRICK, P2(-4000.0, 0.0), P2(4000.0, 0.0), false);
    let stem = put_wall(&mut s, "Core", o, P2(0.0, 4000.0), false);
    put_wall(&mut s, "Clad", P2(4000.0, 0.0), P2(4000.0, 4000.0), false);
    let c = id_of(&run(&mut s, "structural_column", json!({"at": [-2000, 0], "height": 3000, "type": "Concrete 300 x 300"})));
    set(&mut s, true);
    let view = render::plan_fit(&s.model, 100000, 1200, 900, false);
    let (_, mut kept) = render::draw_near_kept(&s.model, 100000, view, false, None);
    let edits: [(&str, Value); 9] = [
        ("move", json!({"ids": [c], "by": [150, 60]})),
        ("modify", json!({"id": stem, "type": "Lining"})),
        ("modify", json!({"id": through, "type": "Block"})),
        ("move", json!({"ids": [c], "by": [1800, 0]})),
        ("delete", json!({"ids": [c]})),
        ("modify", json!({"id": stem, "type": BRICK})),
        ("delete", json!({"ids": [through]})),
        ("undo", json!({})),
        ("material", json!({"name": "Brick", "priority": 990})),
    ];
    let mut again = 0;
    for (cmd, p) in edits {
        run(&mut s, cmd, p.clone());
        // (Under test each plan drawn again is held to the whole one, primitive by primitive.)
        let (d, next) = render::draw_near_kept(&s.model, 100000, view, false, Some(kept));
        let whole = render::draw_near(&s.model, 100000, view);
        assert!(render::rgba(&d, None).unwrap() == render::rgba(&whole, None).unwrap(), "after {cmd} {p}");
        again += usize::from(next.again);
        kept = next;
    }
    assert!(again >= 5, "{again} drawn again");
}
