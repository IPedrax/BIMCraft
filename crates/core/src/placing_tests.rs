//! A wall's temporary dimensions: which references they start from, and what they say between any two.

use serde_json::json;

use crate::dims::Prefer;
use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Face, Id, Reference};
use crate::placing::{Chain, Habit, Part, Placing, Stop};

fn run(s: &mut Session, id: &str, params: serde_json::Value) -> serde_json::Value {
    s.execute(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// A wall between two points turned `angle` degrees about the origin, `thick` mm of the two interior types.
fn wall(s: &mut Session, angle: f64, a: P2, b: P2, thick: u32) -> Id {
    let (sin, cos) = angle.to_radians().sin_cos();
    let turn = |p: P2| [p.0 * cos - p.1 * sin, p.0 * sin + p.1 * cos];
    let kind = if thick == 100 { "Interior - 100mm" } else { "Generic - 200mm" };
    run(s, "wall", json!({"points": [turn(a), turn(b)], "type": kind}))["ids"][0].as_u64().unwrap() as Id
}

fn grid(s: &mut Session, angle: f64, a: P2, b: P2) -> Id {
    let (sin, cos) = angle.to_radians().sin_cos();
    let turn = |p: P2| [p.0 * cos - p.1 * sin, p.0 * sin + p.1 * cos];
    run(s, "grid", json!({"start": turn(a), "end": turn(b)}))["id"].as_u64().unwrap() as Id
}

/// What the dimensions a wall opens with say, to its left and its right, and what each measures to.
fn opens(s: &Session, id: Id) -> [Option<(f64, Id)>; 2] {
    let m = &s.model;
    m.wall_placings(id, &Habit::default())
        .map(|p| p.map(|p| ((m.placed(id, &p).unwrap().distance * 1e3).round() / 1e3, m.elements.id(p.to.id).unwrap())))
}

#[test]
fn a_wall_opens_with_the_clear_distance_on_each_side_however_it_stands_and_runs() {
    for angle in [0.0, 90.0, 30.0, 137.0] {
        for back in [false, true] {
            let mut s = Session::new();
            let far = wall(&mut s, angle, P2(0.0, 0.0), P2(0.0, 5000.0), 200);
            // The middle one, drawn either way, a grid along its centre line; the last one shorter, and thinner.
            let (a, b) = (P2(3000.0, 0.0), P2(3000.0, 5000.0));
            let (a, b) = if back { (b, a) } else { (a, b) };
            let mid = wall(&mut s, angle, a, b, 100);
            let last = wall(&mut s, angle, P2(8000.0, 1000.0), P2(8000.0, 4000.0), 100);
            grid(&mut s, angle, P2(3000.0, -1000.0), P2(3000.0, 6000.0));
            // Drawn up the page, its left is west: 3000 less 100 and 50. Its right is east: 5000 less 50 and 50.
            let (west, east) = (Some((2850.0, far)), Some((4900.0, last)));
            assert_eq!(opens(&s, mid), if back { [east, west] } else { [west, east] }, "{angle} {back}");
            // From the first wall the middle one is met, not the grid in it.
            assert_eq!(opens(&s, far), [None, Some((2850.0, mid))], "{angle} {back}");
        }
    }
}

#[test]
fn the_nearest_wall_is_taken_a_grid_only_where_there_is_none_and_an_isolated_or_curved_wall_has_none() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0, P2(0.0, 0.0), P2(6000.0, 0.0), 100);
    assert_eq!(opens(&s, w), [None, None], "isolated");
    let far = wall(&mut s, 0.0, P2(0.0, 5000.0), P2(6000.0, 5000.0), 100);
    let near = wall(&mut s, 0.0, P2(6000.0, 3000.0), P2(0.0, 3000.0), 200);
    // Beside it, not across from its middle; and across it.
    wall(&mut s, 0.0, P2(7000.0, 1000.0), P2(9000.0, 1000.0), 100);
    wall(&mut s, 0.0, P2(1000.0, 0.0), P2(1000.0, 3000.0), 100);
    assert_eq!(opens(&s, w), [Some((2850.0, near)), None], "of several, the nearest; one side alone");
    assert_eq!(opens(&s, far), [None, Some((1850.0, near))]);
    // A grid between them isn't what the room is measured to; on the side with no wall it is.
    let g = grid(&mut s, 0.0, P2(-500.0, 1000.0), P2(6500.0, 1000.0));
    let out = grid(&mut s, 0.0, P2(-500.0, -1000.0), P2(6500.0, -1000.0));
    assert_eq!(opens(&s, w), [Some((2850.0, near)), Some((950.0, out))]);
    // Put on that grid, its end goes on from there to the wall it would open to: it is never left on it.
    let p = Placing { to: Reference::line(s.model.guid(g), Face::Centre), ..s.model.wall_placings(w, &Habit::default())[0].unwrap() };
    assert_eq!(goes(&s, w, p, false, true), [950.0, 2850.0]);
    // Walls that overlap: centre line to centre line.
    let over = wall(&mut s, 0.0, P2(0.0, -60.0), P2(6000.0, -60.0), 100);
    assert_eq!(opens(&s, w)[1], Some((60.0, over)));
    let bow = run(&mut s, "wall", json!({"points": [[0, 9000], [4000, 9000]], "arc": 60}));
    if let Some(id) = bow["ids"][0].as_u64() {
        assert_eq!(opens(&s, id as Id), [None, None], "curved");
    }
}

/// What `p`, across wall `id`, says with its `own` end or the other on each of the references that end goes through, in turn.
fn goes(s: &Session, id: Id, p: Placing, own: bool, both: bool) -> Vec<f64> {
    let on = |r: Reference| if own { Placing { own: r.face, ..p } } else { Placing { to: r, ..p } };
    let read = |r| s.model.placed(id, &on(r)).unwrap().distance.round();
    s.model.placing_references(id, &p, own, both).into_iter().map(read).collect()
}

#[test]
fn an_end_goes_through_the_near_face_the_centre_line_and_the_far_face() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0, P2(0.0, 0.0), P2(6000.0, 0.0), 100);
    wall(&mut s, 0.0, P2(6000.0, 3000.0), P2(0.0, 3000.0), 200);
    let p = s.model.wall_placings(w, &Habit::default())[0].unwrap();
    assert_eq!(goes(&s, w, p, true, false), [2850.0, 2900.0, 2950.0], "its own, with nothing on its other side");
    assert_eq!(goes(&s, w, p, true, true), [2850.0, 2900.0], "no farther than its centre line, with a dimension there");
    assert_eq!(goes(&s, w, p, false, true), [2850.0, 2950.0, 3050.0], "the other wall's, always");
}

#[test]
fn under_the_pointer_are_the_lines_of_a_parallel_wall_and_a_grid_from_the_wall_outward() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0, P2(0.0, 0.0), P2(6000.0, 0.0), 100);
    let to = wall(&mut s, 0.0, P2(6000.0, 3000.0), P2(0.0, 3000.0), 200);
    let across = wall(&mut s, 0.0, P2(1000.0, 0.0), P2(1000.0, 3000.0), 100);
    let g = grid(&mut s, 0.0, P2(-500.0, 3000.0), P2(6500.0, 3000.0));
    let m = &s.model;
    // The grid is asked for first, and lies on the wall's centre line: it comes after it.
    let under = [g, w, across, to];
    let (all, nearest) = m.placings_under(w, &under, P2(3000.0, 3010.0), 50.0, Prefer::WallCentrelines);
    let of = |r: &Reference| (m.elements.id(r.id).unwrap(), m.reference_line(r).unwrap().0.1.round());
    assert_eq!(all.iter().map(of).collect::<Vec<_>>(), [(to, 2900.0), (to, 3000.0), (g, 3000.0), (to, 3100.0)]);
    assert_eq!(nearest.as_ref().map(of), Some((to, 3000.0)));
    // Off the grid, though over the wall.
    let (all, nearest) = m.placings_under(w, &under, P2(3000.0, 3090.0), 50.0, Prefer::WallFaces);
    assert_eq!((all.len(), nearest.as_ref().map(of)), (3, Some((to, 3100.0))));
    assert_eq!(
        m.placings_under(w, &[w, across], P2(1000.0, 0.0), 50.0, Prefer::WallCentrelines),
        (vec![], None),
        "neither itself nor one square to it"
    );
}

#[test]
fn a_wall_or_a_grid_within_reach_is_taken_before_what_stands_against_it() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0, P2(0.0, 0.0), P2(6000.0, 0.0), 100);
    let to = wall(&mut s, 0.0, P2(0.0, 3000.0), P2(6000.0, 3000.0), 200);
    let g = grid(&mut s, 0.0, P2(-500.0, 1500.0), P2(6500.0, 1500.0));
    // Lines 30 before the wall's face and before the grid, one between them, and one in the selected wall.
    let mut line = |y: f64| run(&mut s, "detail_line", json!({"points": [[0, y], [6000, y]]}))["id"].as_u64().unwrap() as Id;
    let (by_wall, by_grid, open, inside) = (line(2870.0), line(1470.0), line(2200.0), line(20.0));
    let m = &s.model;
    let all = [by_wall, by_grid, open, inside, to, g];
    let nearest = |y: f64| m.placings_under(w, &all, P2(3000.0, y), 50.0, Prefer::WallCentrelines).1.map(|r| m.elements.id(r.id).unwrap());
    assert_eq!(nearest(2865.0), Some(to), "the wall, though the line is nearer");
    assert_eq!(nearest(1465.0), Some(g));
    assert_eq!(nearest(2210.0), Some(open), "in the open the line is taken");
    assert_eq!(
        m.placings_under(w, &[inside], P2(3000.0, 20.0), 50.0, Prefer::WallCentrelines),
        (vec![], None),
        "nothing to measure to in the wall itself"
    );
}

#[test]
fn where_an_end_is_put_is_kept_for_its_side_of_the_plan_whichever_way_a_wall_runs() {
    let mut s = Session::new();
    let up = |s: &mut Session, x: f64, back: bool| {
        let (a, b) = (P2(x, 0.0), P2(x, 6000.0));
        if back { wall(s, 0.0, b, a, 100) } else { wall(s, 0.0, a, b, 100) }
    };
    up(&mut s, 0.0, false);
    let (one, other) = (up(&mut s, 3000.0, false), up(&mut s, 6000.0, true));
    up(&mut s, 9000.0, false);
    let m = &s.model;
    // The east dimension of the first, which runs north, put on its centre line.
    let mut habit = Habit::default();
    let east = m.wall_placings(one, &habit).into_iter().flatten().find(|p| !p.left).unwrap();
    m.keep_placing(one, &Placing { own: Face::Centre, ..east }, true, &mut habit);
    assert_eq!(habit, Habit { own: [Stop::Near, Stop::Centre], ..Habit::default() });
    // The other runs south: its east is its left.
    for (id, left) in [(one, false), (other, true)] {
        for p in m.wall_placings(id, &habit).into_iter().flatten() {
            assert_eq!(p.own == Face::Centre, p.left == left, "{p:?}");
        }
    }
}

#[test]
fn where_an_end_of_a_length_is_put_is_kept_for_that_end_and_side_whichever_way_a_wall_runs() {
    let mut s = Session::new();
    for y in [0.0, 6000.0] {
        wall(&mut s, 0.0, P2(-3000.0, y), P2(9000.0, y), 100);
    }
    // One north and one south, each with a wall that meets it from the west, so its two sides differ.
    let one = wall(&mut s, 0.0, P2(0.0, 0.0), P2(0.0, 6000.0), 100);
    let other = wall(&mut s, 0.0, P2(6000.0, 6000.0), P2(6000.0, 0.0), 100);
    wall(&mut s, 0.0, P2(-3000.0, 2000.0), P2(0.0, 2000.0), 100);
    wall(&mut s, 0.0, P2(3000.0, 2000.0), P2(6000.0, 2000.0), 100);
    let m = &s.model;
    let mut habit = Habit::default();
    let chains = m.wall_chains(one, &habit);
    let west = chains.iter().find(|c| c.left).unwrap();
    let mut north = west.ends[1];
    north.at = m.closing_references(&north).into_iter().find(|r| r.face == Face::Centre).unwrap();
    m.keep_closing(one, west, 1, &north, &mut habit);
    assert_eq!(habit, Habit { end: [[Stop::Centre, Stop::Near], [Stop::Near; 2]], ..Habit::default() });
    for (id, left, at) in [(one, true, 1), (other, false, 0)] {
        let chains = m.wall_chains(id, &habit);
        assert_eq!(chains.len(), 2);
        for c in chains {
            for (n, end) in c.ends.iter().enumerate() {
                assert_eq!(end.at.face == Face::Centre, c.left == left && n == at, "{id} {n}: {c:?}");
            }
        }
    }
}

#[test]
fn what_a_wall_is_measured_to_is_on_its_side_till_the_wall_reaches_or_passes_it_or_it_is_gone() {
    for (angle, turned) in [(0.0, false), (30.0, false), (90.0, true)] {
        let mut s = Session::new();
        let (a, b) = if turned { (P2(6000.0, 0.0), P2(0.0, 0.0)) } else { (P2(0.0, 0.0), P2(6000.0, 0.0)) };
        let w = wall(&mut s, angle, a, b, 100);
        let north = wall(&mut s, angle, P2(0.0, 3000.0), P2(6000.0, 3000.0), 100);
        wall(&mut s, angle, P2(0.0, -4000.0), P2(6000.0, -4000.0), 100);
        let [left, right] = s.model.wall_placings(w, &Habit::default()).map(Option::unwrap);
        let holds = |s: &Session| [left, right].map(|p| s.model.on_its_side(w, &p));
        let (sin, cos) = f64::to_radians(angle).sin_cos();
        let up = |s: &mut Session, by: f64| run(s, "move", json!({"ids": [w], "by": [-by * sin, by * cos]}));
        // `north` is on the left of the wall as it is drawn first, on its right drawn the other way.
        let (past, gone) = if turned { ([true, false], [true, false]) } else { ([false, true], [false, true]) };
        assert_eq!(holds(&s), [true, true], "{angle}");
        up(&mut s, 1000.0);
        assert_eq!(holds(&s), [true, true], "{angle}");
        up(&mut s, 1900.0);
        assert_eq!(holds(&s), past, "{angle}: its face on the other's");
        up(&mut s, 1000.0);
        assert_eq!(holds(&s), past, "{angle}: past it");
        up(&mut s, -3900.0);
        assert_eq!(holds(&s), [true, true], "{angle}: and back");
        run(&mut s, "delete", json!({"ids": [north]}));
        assert_eq!(holds(&s), gone, "{angle}: deleted");
    }
}

#[test]
fn references_that_lie_on_each_other_are_zero_apart_and_keep_their_side() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0, P2(0.0, 0.0), P2(6000.0, 0.0), 100);
    wall(&mut s, 0.0, P2(0.0, 3000.0), P2(6000.0, 3000.0), 100);
    let g = grid(&mut s, 0.0, P2(-500.0, 0.0), P2(6500.0, 0.0));
    let m = &s.model;
    let on = |own, left| m.placed(w, &Placing { own, to: Reference::line(m.guid(g), Face::Centre), left }).unwrap();
    let (up, down) = (on(Face::Centre, true), on(Face::Centre, false));
    assert_eq!((up.distance, up.toward), (0.0, P2(0.0, 1.0)));
    assert_eq!((down.distance, down.toward.1), (0.0, -1.0));
    // From its left face, which is north, the grid is 50 to the south, whichever side the dimension was on.
    assert_eq!((on(Face::Left, true).distance, on(Face::Left, true).toward.1), (50.0, -1.0));
    // One that is square to it, or gone, is no reference.
    let across = grid(&mut s, 0.0, P2(1000.0, -500.0), P2(1000.0, 500.0));
    let m = &s.model;
    assert_eq!(m.placings_under(w, &[across], P2(1000.0, 0.0), 50.0, Prefer::WallCentrelines), (vec![], None));
    let p = Placing { own: Face::Centre, to: Reference::line(m.guid(across), Face::Centre), left: true };
    assert_eq!(m.placed(w, &p), None);
    let gone = Placing { to: Reference::line(m.guid(g), Face::Centre), ..p };
    run(&mut s, "delete", json!({"ids": [g]}));
    assert_eq!(s.model.placed(w, &gone), None);
}

/// The lengths a wall's chains say: on its left, then on its right; one that stands for both sides once.
fn lengths(s: &Session, id: Id) -> Vec<Vec<f64>> {
    let m = &s.model;
    let read = |c: &Chain| {
        let at = m.chain_stations(id, c).unwrap();
        at.iter().zip(at.iter().skip(1)).map(|(a, b)| (a.on.dist(b.on) * 1e3).round() / 1e3).collect()
    };
    m.wall_chains(id, &Habit::default()).iter().map(read).collect()
}

/// Where the stations of `c` are along wall `id`, which runs east from x 0.
fn stands(s: &Session, id: Id, c: &Chain) -> Vec<f64> {
    s.model.chain_stations(id, c).unwrap().iter().map(|x| x.on.0.round()).collect()
}

#[test]
fn a_walls_length_is_broken_on_each_side_by_the_walls_that_meet_it_there() {
    for angle in [0.0, 90.0, 30.0] {
        for back in [false, true] {
            let mut s = Session::new();
            let mut go = |a: P2, b: P2, t: u32| wall(&mut s, angle, a, b, t);
            // The sample house's rooms, its outer walls 200 thick: x 0 to 10000, y 0 to 7000.
            let south = go(P2(0.0, 0.0), P2(10000.0, 0.0), 200);
            go(P2(10000.0, 0.0), P2(10000.0, 7000.0), 200);
            go(P2(10000.0, 7000.0), P2(0.0, 7000.0), 200);
            go(P2(0.0, 7000.0), P2(0.0, 0.0), 200);
            let (a, b) = (P2(6000.0, 0.0), P2(6000.0, 7000.0));
            let mid = if back { go(b, a, 100) } else { go(a, b, 100) };
            let kitchen = go(P2(0.0, 4000.0), P2(6000.0, 4000.0), 100);
            go(P2(6000.0, 3500.0), P2(10000.0, 3500.0), 100);
            let (west, east) = (vec![3850.0, 100.0, 2850.0], vec![3350.0, 100.0, 3350.0]);
            let turned = |mut v: Vec<f64>| {
                v.reverse();
                v
            };
            let expect = if back { vec![east, turned(west)] } else { vec![west, east] };
            assert_eq!(lengths(&s, mid), expect, "{angle} {back}");
            assert_eq!(lengths(&s, kitchen), [[5850.0]], "both sides alike: once");
            assert_eq!(lengths(&s, south), [[5850.0, 100.0, 3850.0]], "an outer wall, inside alone");
        }
    }
}

#[test]
fn a_chain_ends_at_a_free_end_goes_through_a_crossing_and_leaves_openings_and_walls_beside_it_out() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0, P2(0.0, 0.0), P2(6000.0, 0.0), 100);
    assert_eq!(lengths(&s, w), [[6000.0]], "on its own, end to end");
    run(&mut s, "door", json!({"at": [1000, 0]}));
    run(&mut s, "window", json!({"at": [5000, 0]}));
    // Not reaching it, past its end, and askew.
    wall(&mut s, 0.0, P2(2000.0, 200.0), P2(2000.0, 3000.0), 100);
    wall(&mut s, 0.0, P2(7000.0, -1000.0), P2(7000.0, 3000.0), 100);
    assert_eq!(lengths(&s, w), [[6000.0]]);
    // Crossing it, it breaks both sides alike; one that stops at its south face breaks the south one, its right.
    wall(&mut s, 0.0, P2(4000.0, -1000.0), P2(4000.0, 1000.0), 200);
    assert_eq!(lengths(&s, w), [[3900.0, 200.0, 1900.0]]);
    wall(&mut s, 0.0, P2(1500.0, -50.0), P2(1500.0, -2000.0), 100);
    assert_eq!(lengths(&s, w), [vec![3900.0, 200.0, 1900.0], vec![1450.0, 100.0, 2350.0, 200.0, 1900.0]]);
}

#[test]
fn a_wall_between_is_measured_by_its_two_faces_or_by_its_centre_line_alone() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0, P2(0.0, 0.0), P2(6000.0, 0.0), 100);
    wall(&mut s, 0.0, P2(4000.0, 0.0), P2(4000.0, 1000.0), 200);
    let m = &s.model;
    let mut c = m.wall_chains(w, &Habit::default()).remove(0);
    assert!(c.ends.iter().all(|end| m.closing_references(end).is_empty() && m.closing_stop(end).is_none()), "its own ends stay");
    assert_eq!(m.between_stops(&c.between[0]), [Stop::Near, Stop::Centre]);
    assert_eq!(stands(&s, w, &c), [0.0, 3900.0, 4100.0, 6000.0]);
    c.between[0].stop = Stop::Centre;
    assert_eq!(stands(&s, w, &c), [0.0, 4000.0, 6000.0]);
    let parts: Vec<Part> = m.chain_stations(w, &c).unwrap().iter().map(|x| x.part).collect();
    assert_eq!(parts, [Part::End(0), Part::Between(0), Part::End(1)]);
    // Nothing but its faces and its centre line opens there: a settings file may say anything.
    let c = m.wall_chains(w, &Habit { between: Stop::Far, ..Habit::default() }).remove(0);
    assert_eq!(c.between[0].stop, Stop::Near);
}

/// A wall 300 thick: from its left, 20 of finish, 80 of insulation, the core's 190, 10 of finish. Its centre line is 150 in,
/// inside the core.
fn cored(s: &mut Session, a: P2, b: P2) -> Id {
    let layers = json!([
        {"function": "finish", "thickness": 20},
        {"function": "thermal", "thickness": 80},
        {"function": "structure", "thickness": 190},
        {"function": "finish", "thickness": 10}
    ]);
    run(s, "type", json!({"category": "wall", "name": "Cored", "layers": layers}));
    run(s, "wall", json!({"points": [[a.0, a.1], [b.0, b.1]], "type": "Cored"}))["ids"][0].as_u64().unwrap() as Id
}

#[test]
fn an_end_goes_through_a_walls_core_and_its_layers_too_in_the_order_they_lie() {
    for back in [false, true] {
        let mut s = Session::new();
        let w = wall(&mut s, 0.0, P2(0.0, 0.0), P2(6000.0, 0.0), 100);
        // Run east, its left, the insulated side, is north, away from the first wall; run west, it looks at it.
        let (a, b) = (P2(0.0, 3000.0), P2(6000.0, 3000.0));
        let to = if back { cored(&mut s, b, a) } else { cored(&mut s, a, b) };
        let opens = |id: Id| s.model.wall_placings(id, &Habit::default()).into_iter().flatten().next().unwrap();
        // Behind the face that looks at the first wall: the core's nearer face, the centre line, the core's other face, and by
        // the insulation's outer side, or the other way round.
        let behind = if back { [0.0, 20.0, 100.0, 150.0, 290.0, 300.0] } else { [0.0, 10.0, 150.0, 200.0, 280.0, 300.0] };
        let all = behind.map(|off| 2800.0 + off);
        let half = if back { 4 } else { 3 };
        assert_eq!(goes(&s, w, opens(w), false, true), all, "the wall measured to, {back}");
        assert_eq!(goes(&s, to, opens(to), true, false), all, "its own, {back}");
        assert_eq!(goes(&s, to, opens(to), true, true), all[..half], "no farther than its centre line, {back}");
        assert_eq!(goes(&s, w, opens(w), true, false).len(), 3, "a wall that is all core has its faces and its centre line");
        // Each is the like of another wall's, but the insulation's outer side, which is this wall's own.
        let p = opens(w);
        let on = s.model.placing_references(w, &p, false, false);
        let stops: Vec<_> = on.into_iter().map(|to| s.model.placing_stop(w, &Placing { to, ..p }, false)).collect();
        let mut like = vec![Some(Stop::Near), Some(Stop::CoreNear), Some(Stop::Centre), Some(Stop::CoreFar), Some(Stop::Far)];
        like.insert(if back { 1 } else { 4 }, None);
        assert_eq!(stops, like, "{back}");
        // Whoever measures to cores has the core of the one, and the face of the other.
        let near = if back { 100.0 } else { 10.0 };
        let says = |id: Id, habit: Habit| {
            let p = s.model.wall_placings(id, &habit).into_iter().flatten().next().unwrap();
            s.model.placed(id, &p).unwrap().distance.round()
        };
        assert_eq!(says(w, Habit { own: [Stop::CoreNear; 2], far: [Stop::CoreNear; 2], ..Habit::default() }), 2800.0 + near, "{back}");
        assert_eq!(
            says(to, Habit { far: [Stop::CoreFar; 2], ..Habit::default() }),
            2900.0,
            "the far face of a wall that is all core, {back}"
        );
    }
}

#[test]
fn a_length_is_broken_at_the_cores_of_the_walls_that_meet_it_where_they_were_last_put_there() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0, P2(0.0, 0.0), P2(6000.0, 0.0), 100);
    // Run north, its left is west: 3000 less 150 to 3150, its core 2950 to 3140.
    cored(&mut s, P2(3000.0, 0.0), P2(3000.0, 3000.0));
    // One closes the end, run south: its left is east, its core 5860 to 6050.
    cored(&mut s, P2(6000.0, 3000.0), P2(6000.0, 0.0));
    let m = &s.model;
    let opens = |habit: Habit| m.wall_chains(w, &habit).remove(0);
    let c = opens(Habit::default());
    assert_eq!(m.between_stops(&c.between[0]), [Stop::Near, Stop::CoreNear, Stop::Centre]);
    assert_eq!(stands(&s, w, &c), [0.0, 2850.0, 3150.0, 5850.0]);
    assert_eq!(stands(&s, w, &opens(Habit { between: Stop::CoreNear, ..Habit::default() })), [0.0, 2950.0, 3140.0, 5850.0]);
    assert_eq!(stands(&s, w, &opens(Habit { end: [[Stop::CoreNear; 2]; 2], ..Habit::default() })), [0.0, 2850.0, 3150.0, 5860.0]);
    // The wall that closes it is gone through from the face that looks along it, its layers and all.
    let through: Vec<f64> = m.closing_references(&c.ends[1]).iter().map(|r| m.reference_line(r).unwrap().0.0.round()).collect();
    assert_eq!(through, [5850.0, 5860.0, 6000.0, 6050.0, 6130.0, 6150.0]);
}

#[test]
fn a_core_that_starts_at_the_centre_line_is_that_line_once() {
    // Brick 100, insulation 50, block 140, plaster 10: the block's outer face is the wall's centre line.
    for back in [false, true] {
        let mut s = Session::new();
        let w = wall(&mut s, 0.0, P2(0.0, 0.0), P2(6000.0, 0.0), 100);
        let (a, b) = (json!([0, 3000]), json!([6000, 3000]));
        let points = if back { json!([b, a]) } else { json!([a, b]) };
        let to = run(&mut s, "wall", json!({"points": points, "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap() as Id;
        let habit = Habit { own: [Stop::CoreNear; 2], far: [Stop::CoreNear; 2], ..Habit::default() };
        let opens = |id: Id| s.model.wall_placings(id, &habit).into_iter().flatten().next().unwrap();
        // Run west, the brick looks at the first wall, and the core is 150 behind it; run east, the plaster does.
        let clear = if back { 150.0 } else { 10.0 };
        for id in [w, to] {
            assert_eq!(s.model.placed(id, &opens(id)).unwrap().distance.round(), 2800.0 + clear, "{back}");
        }
        let behind = if back { [0.0, 100.0, 150.0, 290.0, 300.0] } else { [0.0, 10.0, 150.0, 200.0, 300.0] };
        assert_eq!(goes(&s, w, opens(w), false, false), behind.map(|off| 2800.0 + off), "{back}");
        assert_eq!(goes(&s, to, opens(to), true, true).last(), Some(&2950.0), "its own stop at its centre line, {back}");
        let faces: Vec<Face> = s.model.placing_references(w, &opens(w), false, false).iter().map(|r| r.face).collect();
        assert_eq!(faces[2], Face::Centre, "called by the line every wall has");
    }
}

#[test]
fn a_dimension_made_permanent_stands_clear_of_the_walls_that_meet_the_wall_on_its_side() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0, P2(0.0, 0.0), P2(6000.0, 0.0), 100);
    // To its left, from 200 to 400 past its middle.
    wall(&mut s, 0.0, P2(3300.0, 0.0), P2(3300.0, 2000.0), 200);
    let at = |left: bool, off: f64, room: (f64, f64)| s.model.clear_along(w, left, off, room);
    assert_eq!(at(true, 0.0, (100.0, 150.0)), 0.0, "clear where it is");
    assert_eq!(at(true, 100.0, (100.0, 150.0)), 50.0, "back, as far as it takes");
    assert_eq!(at(true, 350.0, (100.0, 150.0)), 500.0, "or on, past the wall");
    assert_eq!(at(false, 100.0, (100.0, 150.0)), 100.0, "nothing meets it there");
    assert_eq!(at(true, -2950.0, (100.0, 150.0)), -2900.0, "nor past its end");
    assert_eq!(at(true, 100.0, (4000.0, 4000.0)), 100.0, "where no place is, as it was");
}

#[test]
fn a_plans_dimension_between_two_references_is_found_either_way_round_and_no_other() {
    let mut s = Session::new();
    let ids = [0.0, 3000.0, 5000.0].map(|y| wall(&mut s, 0.0, P2(0.0, y), P2(6000.0, y), 100));
    let refs = ids.map(|id| Reference::line(s.model.guid(id), Face::Centre));
    run(&mut s, "dimension", json!({"refs": refs, "at": [1000, 0]}));
    let m = &s.model;
    let level = m.wall(ids[0]).unwrap().level;
    let [a, b, c] = refs;
    assert_eq!(m.dimension_between(level, false, &a, &b), Some(P2(1000.0, 0.0)));
    assert_eq!(m.dimension_between(level, false, &c, &b), Some(P2(1000.0, 0.0)));
    assert_eq!(m.dimension_between(level, false, &a, &c), None, "not from one to the next");
    assert_eq!(m.dimension_between(level, true, &a, &b), None, "in the floor plan alone");
    let face = Reference { face: Face::Left, ..a };
    assert_eq!(m.dimension_between(level, false, &face, &b), None);
}

#[test]
fn a_permanent_dimension_has_room_for_its_numbers_on_the_left_of_its_line_run_east_or_north() {
    let s = Session::new();
    let (east, north) = (P2(1.0, 0.0), P2(0.0, 1.0));
    let (line, text) = s.model.dimension_room(east, north, 100.0);
    assert!(line == 300.0 && text > line, "{line} {text}");
    for (u, n, room) in [
        (east * -1.0, north, (line, text)),
        (east, north * -1.0, (text, line)),
        (north, east, (text, line)),
        (north * -1.0, east * -1.0, (line, text)),
    ] {
        assert_eq!(s.model.dimension_room(u, n, 100.0), room, "{u:?} {n:?}");
    }
}

#[test]
fn a_far_end_goes_to_the_line_prefer_names_wherever_the_pointer_is_over_the_wall() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0, P2(0.0, 0.0), P2(6000.0, 0.0), 100);
    let to =
        run(&mut s, "wall", json!({"points": [[0, 3000], [6000, 3000]], "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap() as Id;
    let m = &s.model;
    let depth = |face| m.reference_line(&Reference::line(m.guid(to), face)).unwrap().0.1;
    for prefer in Prefer::ALL {
        let named: Vec<f64> = prefer.faces().iter().map(|f| depth(*f)).collect();
        for y in [2860.0, 2930.0, 3000.0, 3070.0, 3140.0] {
            let (all, nearest) = m.placings_under(w, &[to], P2(3000.0, y), 50.0, prefer);
            let r = nearest.unwrap();
            let least = named.iter().map(|x| (x - y).abs()).fold(f64::MAX, f64::min);
            assert!(((m.reference_line(&r).unwrap().0.1 - y).abs() - least).abs() < 1e-6, "{prefer:?} at {y}: {r:?}");
            // Tab goes on from it, among the wall's lines in the order they stand.
            let at: Vec<f64> = all.iter().map(|r| m.reference_line(r).unwrap().0.1).collect();
            assert!(all.contains(&r) && at.windows(2).all(|x| x[1] - x[0] > 1e-6), "{prefer:?}: {at:?}");
        }
    }
}

#[test]
fn of_two_lines_in_one_place_the_one_prefer_names_is_taken() {
    let mut s = Session::new();
    let made = s.execute("wall", &json!({"points": [[0, 0], [0, 4000]], "type": "Exterior - 300mm"})).unwrap();
    let wall = made["ids"][0].as_u64().unwrap() as Id;
    let line = |face| Reference::line(s.model.guid(wall), face);
    // The core's outer face lies on this wall's centre line.
    let cores = s.model.as_preferred(line(Face::Centre), Prefer::CoreFaces);
    assert!(matches!(cores.face, Face::CoreLeft | Face::CoreRight), "{cores:?}");
    assert_eq!(s.model.as_preferred(cores, Prefer::WallCentrelines), line(Face::Centre));
    assert_eq!(s.model.as_preferred(line(Face::Left), Prefer::CoreFaces), line(Face::Left), "nothing else lies there");
}

#[test]
fn set_to_location_lines_a_walls_two_open_between_those_and_not_between_the_faces() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Cored", "layers": [{"function": "finish", "thickness": 100},
            {"function": "structure", "thickness": 190}, {"function": "finish", "thickness": 10}]}),
    );
    // Both run east, so their exterior is on the north: 300 thick, their location lines 3000 apart whatever they are.
    let mut pair = |at: f64, location: &str| {
        let mut one = |y: f64| {
            let p = json!({"points": [[0, y], [6000, y]], "type": "Cored", "location": location});
            run(&mut s, "wall", p)["ids"][0].as_u64().unwrap() as Id
        };
        (one(at), one(at + 3000.0))
    };
    let pairs: Vec<(Id, Id)> = ["centre", "core-centre", "exterior-finish", "interior-finish", "exterior-core", "interior-core"]
        .iter()
        .enumerate()
        .map(|(i, l)| pair(i as f64 * 20_000.0, l))
        .collect();
    let on = Habit { location_lines: true, ..Habit::default() };
    let read =
        |id: Id, habit: &Habit| s.model.wall_placings(id, habit).map(|p| p.map(|p| s.model.placed(id, &p).unwrap().distance.round()));
    for (a, b) in pairs {
        assert_eq!(read(a, &on)[0], Some(3000.0));
        assert_eq!(read(b, &on)[1], Some(3000.0));
        assert_eq!(read(a, &Habit::default())[0], Some(2700.0), "as it starts, between the faces");
        // Its grip goes on from there: the line is one of those it stops at, but the middle of a core that isn't the wall's,
        // which no grip stops at and which it goes back to the first from.
        let p = s.model.wall_placings(a, &on)[0].unwrap();
        let stops = |own| s.model.placing_references(a, &p, own, false);
        assert!(p.own == Face::CoreCentre || stops(true).iter().any(|r| r.face == p.own), "{p:?}");
        assert!(p.to.face == Face::CoreCentre || stops(false).contains(&p.to), "{p:?}");
        // What is picked is this wall's alone.
        let mut habit = on;
        s.model.keep_placing(a, &Placing { own: Face::Left, ..p }, true, &mut habit);
        assert_eq!(habit, on);
    }
}

#[test]
fn set_to_location_lines_a_grid_and_a_wall_it_overlaps_are_measured_to_as_they_were() {
    let on = Habit { location_lines: true, ..Habit::default() };
    let mut s = Session::new();
    let w = wall(&mut s, 0.0, P2(0.0, 0.0), P2(6000.0, 0.0), 100);
    grid(&mut s, 0.0, P2(-500.0, 1000.0), P2(6500.0, 1000.0));
    wall(&mut s, 0.0, P2(0.0, -60.0), P2(6000.0, -60.0), 100);
    let read = s.model.wall_placings(w, &on).map(|p| s.model.placed(w, &p.unwrap()).unwrap().distance.round());
    assert_eq!(read, [1000.0, 60.0], "from its location line to the grid; centre line to centre line");
    // A settings file of before says nothing of it, and one that doesn't use it says nothing either.
    assert!(!serde_json::from_value::<Habit>(json!({"between": "centre"})).unwrap().location_lines);
    assert!(serde_json::to_value(Habit::default()).unwrap().get("location_lines").is_none());
}
