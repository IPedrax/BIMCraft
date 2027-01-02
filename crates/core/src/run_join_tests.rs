//! Runs joining: the mitres and cuts their outlines take where they meet, the flags that turn them off, what
//! follows what when one end is dragged, and the one body and one set of snaps the plan, the 3D view, IFC and
//! the picks all take from that outline.

use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{Run, Wall};
use crate::snap::{Kind, Reach, Snaps, snap};
use serde_json::json;

fn session(script: &str) -> Session {
    let mut s = Session::new();
    // Runs that join with no fittings between them: what these tests are of.
    for c in crate::routing::Carrier::ALL.map(crate::routing::Carrier::category).into_iter().chain([crate::irrigation::PIPE]) {
        let names: Vec<String> = s.model.types.runs[c].keys().cloned().collect();
        for name in names {
            s.execute("type", &json!({"category": c, "name": name, "routing": null})).unwrap();
        }
    }
    s.script(script).unwrap();
    s
}

/// The ids of the runs of `category`, in id order (the order the script made them in).
fn runs(s: &Session, category: &str) -> Vec<u64> {
    let mut ids: Vec<u64> = s.model.elements.iter().filter(|(_, e)| e.category() == category).map(|(id, _)| *id).collect();
    ids.sort_unstable();
    ids
}

/// Run `id` as it stands in the model.
fn run(s: &Session, id: u64) -> Run {
    s.model.run_of(id).cloned().unwrap_or_else(|| panic!("run {id} is there"))
}

/// Wall `id` as it stands in the model.
fn wall(s: &Session, id: u64) -> Wall {
    s.model.wall(id).cloned().unwrap_or_else(|| panic!("wall {id} is there"))
}

/// Run `id`'s outline in plan, as every view fills and cuts it.
fn outline(s: &Session, id: u64) -> Vec<P2> {
    crate::runs::outline(&s.model, id)
}

fn near(a: P2, b: P2) -> bool {
    a.dist(b) < 1e-6
}

/// Two 600 mm strips leaving the origin, east and north: a corner, as `walls_meet_at_any_angle_in_a_mitre`
/// makes of two walls.
fn corner() -> (Session, Vec<u64>) {
    let s = session(r#"strip_footing {"points": [[4000, 0], [0, 0], [0, 4000]]}"#);
    let ids = runs(&s, "stripfooting");
    assert_eq!(ids.len(), 2, "the chain makes two strips: {ids:?}");
    (s, ids)
}

#[test]
fn two_flats_meeting_at_a_corner_mitre_into_each_other() {
    let (s, ids) = corner();
    // The faces cross on the bisector, 300 / sin(half the angle) from the corner, both ways.
    let half = 45f64.to_radians();
    let inner = P2(half.cos(), half.sin()) * (300.0 / half.sin());
    for id in ids {
        let o = outline(&s, id);
        assert!(o.iter().any(|p| near(*p, inner)) && o.iter().any(|p| near(*p, inner * -1.0)), "{id}: {o:?}");
        // Mitred, each is as big as its length times its width: nothing overlaps, nothing's missing.
        assert!((geom::area(&o).abs() - 4000.0 * 600.0).abs() < 1e-3, "{id}: {}", geom::area(&o));
    }
    assert_eq!(s.model.check(), Ok(()));
}

#[test]
fn a_wall_over_one_of_two_joined_footings_does_not_break_their_mitre() {
    let plain = session(r#"strip_footing {"points": [[4000, 0], [0, 0], [0, 4000]]}"#);
    let overlaid = session(
        r#"strip_footing {"points": [[4000, 0], [0, 0], [0, 4000]]}
           wall {"points": [[4000, 0], [0, 0]]}"#,
    );
    let plain_ids = runs(&plain, "stripfooting");
    let overlaid_ids = runs(&overlaid, "stripfooting");
    assert_eq!(plain_ids.len(), 2);
    assert_eq!(overlaid_ids.len(), 2);
    for (plain_id, overlaid_id) in plain_ids.into_iter().zip(overlaid_ids) {
        let expected = outline(&plain, plain_id);
        let actual = outline(&overlaid, overlaid_id);
        assert_eq!(actual.len(), expected.len(), "wall above one footing must not add a spurious arm: {actual:?}");
        for (a, e) in actual.iter().zip(expected) {
            assert!(near(*a, e), "the supported footing's neighbouring mitre changed: {actual:?}");
        }
    }
}

#[test]
fn a_flat_ending_on_another_stops_at_its_face() {
    let s = session(
        r#"strip_footing {"points": [[0, 0], [6000, 0]]}
           strip_footing {"points": [[3000, 1000], [3000, 0]]}"#,
    );
    let [through, ending] = runs(&s, "stripfooting")[..] else { panic!() };
    let o = outline(&s, ending);
    // The end stops at the through strip's face: nothing of it over the body it ends on, and its end
    // face right there.
    assert!(o.iter().all(|p| p.1 >= 300.0 - 1e-6), "{o:?}");
    assert_eq!(o.iter().filter(|p| (p.1 - 300.0).abs() < 1e-9).count(), 2, "{o:?}");
    // The through strip is not changed by it: its full rectangle still.
    let t = outline(&s, through);
    assert!(t.iter().all(|p| p.1.abs() <= 300.0 + 1e-9), "{t:?}");
    assert_eq!(t.len(), 4, "{t:?}");
}

#[test]
fn two_flats_end_to_end_meet_with_no_gap_and_no_overlap() {
    let s = session(
        r#"strip_footing {"points": [[0, 0], [4000, 0]]}
           strip_footing {"points": [[4000, 0], [8000, 0]]}"#,
    );
    let [west, east] = runs(&s, "stripfooting")[..] else { panic!() };
    let (a, b) = (outline(&s, west), outline(&s, east));
    assert!((a.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max) - 4000.0).abs() < 1e-9, "{a:?}");
    assert!((b.iter().map(|p| p.0).fold(f64::INFINITY, f64::min) - 4000.0).abs() < 1e-9, "{b:?}");
    // Butt where they meet, 600 wide each way: no step out of plane.
    for o in [&a, &b] {
        assert!(o.iter().any(|p| near(*p, P2(4000.0, 300.0))) && o.iter().any(|p| near(*p, P2(4000.0, -300.0))), "{o:?}");
    }
}

#[test]
fn a_strip_footing_ending_on_a_wall_stops_at_its_face_and_the_wall_is_untouched() {
    let s = session(
        r#"wall {"points": [[0, -4000], [0, 4000]], "type": "Exterior - 300mm"}
           strip_footing {"points": [[-4000, 0], [0, 0]]}"#,
    );
    let wall = *runs(&s, "wall").first().unwrap();
    let footing = *runs(&s, "stripfooting").first().unwrap();
    let o = outline(&s, footing);
    // It stops at the wall's near face: the wall's body is not overlapped, and the node's side of its
    // face is not left square in the air either.
    assert!(o.iter().all(|p| p.0 <= -150.0 + 1e-6), "{o:?}");
    assert_eq!(o.iter().filter(|p| (p.0 + 150.0).abs() < 1e-9).count(), 2, "{o:?}");
    // The wall's own outline is exactly what it is without the footing: runs are no arms of a wall's.
    let w = crate::walls::outline(&s.model, wall);
    assert_eq!(w.len(), 4, "{w:?}");
    assert!(w.iter().all(|p| p.0.abs() - 150.0 < 1e-9), "{w:?}");
}

#[test]
fn flats_mitre_by_the_faces_they_actually_have() {
    let s = session(
        r#"beam {"points": [[4000, 0], [0, 0]], "type": "Beam 200 x 500"}
           beam {"points": [[0, 0], [0, 4000]], "type": "Beam 150 x 400"}"#,
    );
    let ids = runs(&s, "beam");
    assert_eq!(ids.len(), 2);
    // The crossing of the 150 wide beam's faces (x = ±75) with the 200 wide one's (y = ±100): each cap
    // is taken on the other's faces, not on some width they invent.
    for id in ids {
        let o = outline(&s, id);
        assert!(o.iter().any(|p| p.0.abs() - 75.0 < 1e-6 && p.1.abs() - 100.0 < 1e-6), "{id}: {o:?}");
    }
}

#[test]
fn a_pair_untouched_in_height_keeps_its_square_ends() {
    let s = session(
        r#"strip_footing {"points": [[0, 0], [6000, 0]]}
           strip_footing {"points": [[3000, 1000], [3000, 0]], "offset": -1000}"#,
    );
    let [through, ending] = runs(&s, "stripfooting")[..] else { panic!() };
    // A metre under the through strip, its heights reach nowhere near it: no cut — its own end face
    // stands right on the through strip's axis.
    let o = outline(&s, ending);
    assert!(o.iter().any(|p| p.1.abs() < 1e-9), "{o:?}");
    assert_eq!(runs(&s, "stripfooting").len(), 2);
    let _ = through;
}

#[test]
fn refusing_to_join_leaves_both_ends_of_the_pair_square_and_they_stretch_for_no_one() {
    let (mut s, ids) = corner();
    let [a, b] = ids[..] else { panic!() };
    // Off: its own end is its plain rectangle again, and so is its neighbour's — the flag acts on the pair.
    s.execute("modify", &json!({"id": a, "join": false})).unwrap();
    for id in [a, b] {
        let o = outline(&s, id);
        assert!(!o.iter().any(|p| near(*p, P2(-300.0, -300.0))), "{id}: {o:?}");
        assert_eq!(o.len(), 4, "{id}: {o:?}");
    }
    // And neither stretches behind the other: the corner end dragged, its mate left standing.
    s.execute("move", &json!({"ids": [a], "by": [0.0, 1000.0], "end": "end"})).unwrap();
    assert_eq!(run(&s, a).start, P2(4000.0, 0.0), "its own far end stays");
    assert_eq!(run(&s, a).end, P2(0.0, 1000.0), "its gripped end goes where it was told");
    assert_eq!(run(&s, b).start, P2(0.0, 0.0), "its mate stretches for no one");
    // On again, the mitre comes back where the ends meet: put the gripped end back on the corner first.
    s.execute("move", &json!({"ids": [a], "by": [0.0, -1000.0], "end": "end"})).unwrap();
    s.execute("modify", &json!({"id": a, "join": true})).unwrap();
    assert!(outline(&s, a).iter().any(|p| near(*p, P2(-300.0, -300.0))), "the mitre returned");
    assert!(outline(&s, b).iter().any(|p| near(*p, P2(-300.0, -300.0))), "on both sides of the pair");
    // Joined once more, the mate follows the dragged end.
    s.execute("move", &json!({"ids": [a], "by": [0.0, 500.0], "end": "end"})).unwrap();
    assert_eq!(run(&s, b).start, P2(0.0, 500.0), "joined again, the mate follows");
}

#[test]
fn dragging_one_end_of_a_run_takes_the_runs_joined_there_with_it() {
    let mut s = session(
        r#"strip_footing {"points": [[4000, 0], [0, 0]]}
           strip_footing {"points": [[0, 0], [0, 4000]]}
           strip_footing {"points": [[3000, -1000], [3000, 0]]}"#,
    );
    let [corner, mate, on_span] = runs(&s, "stripfooting")[..] else { panic!() };
    // The corner end pulled north: the run whose end was on it goes with it (as a wall's mate does),
    // and the one ending on its span slides along its own line onto the new one.
    s.execute("move", &json!({"ids": [corner], "by": [0.0, 1000.0], "end": "end"})).unwrap();
    assert_eq!((run(&s, corner).start, run(&s, corner).end), (P2(4000.0, 0.0), P2(0.0, 1000.0)));
    assert_eq!(run(&s, mate).start, P2(0.0, 1000.0), "the end on the end went with it");
    assert_eq!(run(&s, on_span).end, P2(3000.0, 250.0), "the end on the span slid to the crossing");
    assert_eq!(s.model.check(), Ok(()));
}

#[test]
fn dragging_one_end_of_a_wall_takes_the_footing_joined_there_with_it() {
    let mut s = session(
        r#"wall {"points": [[0, 0], [4000, 0]]}
           wall {"points": [[4000, 0], [4000, 4000]]}
           strip_footing {"points": [[0, 0], [4000, 0]]}
           strip_footing {"points": [[4000, 0], [4000, 4000]]}"#,
    );
    let [west, east] = runs(&s, "wall")[..] else { panic!("two walls") };
    let [under_west, under_east] = runs(&s, "stripfooting")[..] else { panic!("two footings") };
    // The west wall's end, where the other wall and both footings meet it, pulled north.
    s.execute("move", &json!({"ids": [west], "by": [0.0, 1000.0], "end": "end"})).unwrap();
    assert_eq!(wall(&s, west).end, P2(4000.0, 1000.0));
    assert_eq!(wall(&s, east).start, P2(4000.0, 1000.0), "the wall joined there followed");
    assert_eq!(run(&s, under_west).end, P2(4000.0, 1000.0), "the footing under the wall followed");
    assert_eq!(run(&s, under_east).start, P2(4000.0, 1000.0), "the footing joined at the corner followed");
    assert_eq!(s.model.check(), Ok(()));
}

#[test]
fn dragging_one_end_of_a_footing_takes_the_walls_joined_there_with_it() {
    let mut s = session(
        r#"wall {"points": [[0, 0], [4000, 0]]}
           wall {"points": [[4000, 0], [4000, 4000]]}
           strip_footing {"points": [[0, 0], [4000, 0]]}
           strip_footing {"points": [[4000, 0], [4000, 4000]]}"#,
    );
    let [west, east] = runs(&s, "wall")[..] else { panic!("two walls") };
    let [under_west, under_east] = runs(&s, "stripfooting")[..] else { panic!("two footings") };
    // The footing's end at the same corner pulled north: the walls follow, as they do for a wall.
    s.execute("move", &json!({"ids": [under_west], "by": [0.0, 1000.0], "end": "end"})).unwrap();
    assert_eq!(run(&s, under_west).end, P2(4000.0, 1000.0));
    assert_eq!(wall(&s, west).end, P2(4000.0, 1000.0), "the wall over it followed");
    assert_eq!(wall(&s, east).start, P2(4000.0, 1000.0), "the wall joined at the corner followed");
    assert_eq!(run(&s, under_east).start, P2(4000.0, 1000.0), "the footing joined there followed");
    assert_eq!(s.model.check(), Ok(()));
}

#[test]
fn moving_a_wall_whole_takes_the_footing_ending_on_it_with_it() {
    let mut s = session(
        r#"wall {"points": [[0, 0], [4000, 0]]}
           wall {"points": [[4000, 0], [4000, 4000]]}
           strip_footing {"points": [[0, 0], [4000, 0]]}
           strip_footing {"points": [[4000, 0], [4000, 4000]]}"#,
    );
    let west = runs(&s, "wall")[0];
    let east_wall = runs(&s, "wall")[1];
    let [_, under_east] = runs(&s, "stripfooting")[..] else { panic!("two footings") };
    // The whole west wall a metre north: the wall and footing it carries and the corner they meet move with it.
    s.execute("move", &json!({"ids": [west], "by": [0.0, 1000.0]})).unwrap();
    assert_eq!(wall(&s, west).start, P2(0.0, 1000.0));
    assert_eq!(wall(&s, west).end, P2(4000.0, 1000.0));
    assert_eq!(wall(&s, east_wall).start, P2(4000.0, 1000.0), "the wall joined there followed");
    assert_eq!(wall(&s, east_wall).end, P2(4000.0, 4000.0), "its free end stayed");
    assert_eq!(run(&s, under_east).start, P2(4000.0, 1000.0), "the footing joined at the corner followed");
    assert_eq!(run(&s, under_east).end, P2(4000.0, 4000.0), "its free end stayed, under the wall's");
    assert_eq!(s.model.check(), Ok(()));
}

#[test]
fn moving_a_run_whole_lets_an_angled_neighbour_extend_along_its_own_axis() {
    // But a curb: drawn on from its end it is one curb, bent there, and moves whole.
    for category in crate::model::RUN_CATEGORIES.into_iter().filter(|c| *c != "curb") {
        let command = crate::commands::command_of(category);
        let mut s = session(&format!(
            r#"{command} {{"points": [[0, 0], [4000, 0]]}}
               {command} {{"points": [[4000, 0], [6000, 3000]]}}"#
        ));
        let [taken, joined] = runs(&s, category)[..] else { panic!("{category}: two runs were made") };

        s.execute("move", &json!({"ids": [taken], "by": [0.0, 1000.0]})).unwrap();

        // The taken run's end slides along the neighbour's line to their new crossing, as a wall's does;
        // the neighbour keeps its own line and only stretches to that crossing.
        assert_eq!(run(&s, taken).start, P2(0.0, 1000.0), "{category}: the taken run moved");
        assert!((run(&s, taken).end.0 - 4666.667).abs() < 0.01, "{category}: its end found the crossing: {:?}", run(&s, taken).end);
        assert_eq!(run(&s, taken).end.1, 1000.0);
        assert!((run(&s, joined).start.0 - 4666.667).abs() < 0.01, "{category}: its joint slid along its own line");
        assert_eq!(run(&s, joined).start.1, 1000.0);
        assert_eq!(run(&s, joined).end, P2(6000.0, 3000.0), "{category}: its free end stayed");
    }
}

#[test]
fn moving_a_footing_whole_lets_a_wall_at_its_angle_extend_along_its_own_axis() {
    let mut s = session(
        r#"wall {"points": [[4000, 0], [4000, 4000]]}
           strip_footing {"points": [[0, 0], [4000, 0]]}"#,
    );
    let wall_id = runs(&s, "wall")[0];
    let footing = runs(&s, "stripfooting")[0];
    s.execute("move", &json!({"ids": [footing], "by": [0.0, 1000.0]})).unwrap();
    assert_eq!(run(&s, footing).start, P2(0.0, 1000.0));
    assert_eq!(run(&s, footing).end, P2(4000.0, 1000.0));
    assert_eq!(wall(&s, wall_id).start, P2(4000.0, 1000.0), "the wall's end slid along its own axis");
    assert_eq!(wall(&s, wall_id).end, P2(4000.0, 4000.0), "its free end stayed");
}

#[test]
fn moving_a_footing_whole_slides_its_end_along_an_angled_walls_line() {
    let mut s = session(
        r#"wall {"points": [[4000, 0], [6000, 3000]]}
           strip_footing {"points": [[0, 0], [4000, 0]]}"#,
    );
    let wall_id = runs(&s, "wall")[0];
    let footing = runs(&s, "stripfooting")[0];
    s.execute("move", &json!({"ids": [footing], "by": [0.0, 1000.0]})).unwrap();
    // The footing's end slides along the wall's line to their new crossing; the wall keeps its own line and only
    // stretches to that crossing.
    assert_eq!(run(&s, footing).start, P2(0.0, 1000.0));
    assert!((run(&s, footing).end.0 - 4666.667).abs() < 0.01, "its end found the crossing: {:?}", run(&s, footing).end);
    assert_eq!(run(&s, footing).end.1, 1000.0);
    assert!((wall(&s, wall_id).start.0 - 4666.667).abs() < 0.01, "the wall's end slid along its own axis: {:?}", wall(&s, wall_id).start);
    assert_eq!(wall(&s, wall_id).start.1, 1000.0);
    assert_eq!(wall(&s, wall_id).end, P2(6000.0, 3000.0), "its free end stayed");
}

#[test]
fn moving_a_wall_whole_lets_a_footing_at_its_angle_extend_along_its_own_axis() {
    let mut s = session(
        r#"wall {"points": [[0, 0], [4000, 0]]}
           strip_footing {"points": [[4000, 0], [5000, 3000]]}"#,
    );
    let wall_id = runs(&s, "wall")[0];
    let footing = runs(&s, "stripfooting")[0];
    s.execute("move", &json!({"ids": [wall_id], "by": [0.0, 1000.0]})).unwrap();
    // The moved wall runs on to the footing's own line, and the footing runs on along its line to the same crossing.
    assert_eq!(wall(&s, wall_id).start, P2(0.0, 1000.0));
    assert!((wall(&s, wall_id).end.0 - 4333.333).abs() < 0.01, "the wall found the crossing: {:?}", wall(&s, wall_id).end);
    assert_eq!(wall(&s, wall_id).end.1, 1000.0);
    assert!((run(&s, footing).start.0 - 4333.333).abs() < 0.01, "the footing's end slid along its own axis");
    assert_eq!(run(&s, footing).start.1, 1000.0);
    assert_eq!(run(&s, footing).end, P2(5000.0, 3000.0), "its free end stayed");
}

#[test]
fn moving_a_run_in_any_category_keeps_a_middle_join_on_the_new_intersection() {
    for category in crate::model::RUN_CATEGORIES {
        let command = crate::commands::command_of(category);
        let mut s = session(&format!(
            r#"{command} {{"points": [[0, 0], [6000, 0]]}}
               {command} {{"points": [[3000, 4000], [3000, 0]]}}"#
        ));
        let [taken, joined] = runs(&s, category)[..] else { panic!("{category}: two runs were made") };

        s.execute("move", &json!({"ids": [taken], "by": [0.0, 1000.0]})).unwrap();

        assert_eq!(run(&s, taken).start, P2(0.0, 1000.0), "{category}: the taken run moved");
        assert_eq!(run(&s, taken).end, P2(6000.0, 1000.0), "{category}: the taken run moved");
        assert_eq!(run(&s, joined).start, P2(3000.0, 4000.0), "{category}: the free end stays put");
        assert_eq!(run(&s, joined).end, P2(3000.0, 1000.0), "{category}: its joint follows the new intersection");
    }
}

#[test]
fn a_joined_runs_3d_body_is_cut_where_its_outline_is() {
    let s = session(
        r#"strip_footing {"points": [[0, 0], [6000, 0]]}
           strip_footing {"points": [[3000, 1000], [3000, 0]]}"#,
    );
    let [through, ending] = runs(&s, "stripfooting")[..] else { panic!() };
    let solids = crate::view3d::solids(&s.model);
    let of = |id: u64| solids.iter().filter(|x| x.owner() == id).collect::<Vec<_>>();
    // The cut run's body stands on the very outline the plan fills: no point of it under the face the
    // plan cut it at — plan and 3D can't show different joints.
    let outline = outline(&s, ending);
    let outline_min = outline.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let ring = match of(ending).as_slice() {
        [crate::view3d::Solid::Prism { ring, .. }] => (*ring).clone(),
        other => panic!("the cut run is one prism, not {} solids", other.len()),
    };
    assert!((ring.iter().map(|p| p.1).fold(f64::INFINITY, f64::min) - outline_min).abs() < 1e-9, "{ring:?}");
    assert!(
        ring.len() == outline.len() && ring.iter().all(|p| outline.contains(p)),
        "the body stands on the outline: {ring:?} vs {outline:?}"
    );
    // The through run keeps its plain rectangle: its body is not cut by anything.
    match of(through).as_slice() {
        [crate::view3d::Solid::Prism { ring, .. }] => {
            assert!(ring.iter().any(|p| near(*p, P2(0.0, -300.0))), "{ring:?}");
        }
        other => panic!("the through run is one prism, not {} solids", other.len()),
    }
}

#[test]
fn a_round_runs_body_is_cut_by_the_same_planes_as_its_outline() {
    let s = session(
        r#"pipe {"points": [[0, 0], [6000, 0]]}
           pipe {"points": [[3000, 1000], [3000, 0]]}"#,
    );
    let [through, ending] = runs(&s, "pipe")[..] else { panic!() };
    let solids = crate::view3d::solids(&s.model);
    let of = |id: u64| solids.iter().filter(|x| x.owner() == id).collect::<Vec<_>>();
    // Its hollow tube, seen at Fine, and its solid one, at the other levels: each cut at the same plane.
    let whole = 4 * crate::runs::SIDES;
    if let Some(crate::view3d::Solid::Mesh { tris, .. }) = of(ending).first() {
        let hollow = tris.iter().flatten().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        let outline_min = outline(&s, ending).iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
        assert!((hollow - outline_min).abs() < 1e-3, "hollow tube {hollow}, outline {outline_min}");
    }
    let cut = match of(ending).as_slice() {
        [_, crate::view3d::Solid::Mesh { tris, round, .. }] => {
            assert!(*round, "a pipe's body is a tube");
            assert_ne!(tris.len(), whole, "cut away from the shared tube's {whole} triangles");
            (*tris).clone()
        }
        other => panic!("the cut pipe is two meshes, not {} solids", other.len()),
    };
    // The tube ends in plan where the outline does: the through pipe's face.
    let plan_min = cut.iter().flatten().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let outline_min = outline(&s, ending).iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    assert!((plan_min - outline_min).abs() < 1e-3, "tube {plan_min}, outline {outline_min}");
    // The pipe nothing ends on stays the shared tube to the last triangle: a view still draws one shape
    // for every round run of a material.
    match of(through).as_slice() {
        [_, crate::view3d::Solid::Mesh { tris, round, .. }] => {
            assert!(*round && tris.len() == whole, "{} triangles", tris.len());
        }
        other => panic!("the through pipe is two meshes, not {} solids", other.len()),
    }
}

/// Every corner of run `id`'s 3D body, in plan: its prisms' rings and its meshes' points.
fn body_in_plan(solids: &[crate::view3d::Solid], id: u64) -> Vec<P2> {
    solids
        .iter()
        .filter(|x| x.owner() == id)
        .flat_map(|x| match x {
            crate::view3d::Solid::Prism { ring, .. } => ring.clone(),
            crate::view3d::Solid::Mesh { tris, .. } => tris.iter().flatten().map(|p| P2(p[0], p[1])).collect(),
            _ => Vec::new(),
        })
        .collect()
}

#[test]
fn two_joined_steel_beams_mitre_their_plates_where_their_outlines_do() {
    // Two IPE 300s, 150 wide, leaving the origin east and north: their flanges, web and fillets meet on the corner's
    // diagonal, as two concrete beams' prisms do, and none runs on into the other or stops short of the corner.
    let s = session(r#"beam {"points": [[4000, 0], [0, 0], [0, 4000]], "type": "IPE 300"}"#);
    let [east, north] = runs(&s, "beam")[..] else { panic!("the chain makes two beams") };
    assert!(s.model.run_type(s.model.elements.get(east).unwrap()).unwrap().profile.is_some());
    let solids = crate::view3d::solids(&s.model);
    for (id, side) in [(east, 1.0), (north, -1.0)] {
        let body = body_in_plan(&solids, id);
        assert!(body.iter().all(|p| side * (p.0 - p.1) >= -1e-6), "{id} runs past the mitre: {body:?}");
        assert!(body.iter().any(|p| near(*p, P2(-75.0, -75.0))), "{id} reaches the corner's outer point: {body:?}");
        // A flange takes the whole width, so its footprint is the beam's mitred outline.
        let o = outline(&s, id);
        let flange = solids.iter().filter(|x| x.owner() == id).any(|x| match x {
            crate::view3d::Solid::Prism { ring, .. } => {
                (geom::area(ring) - geom::area(&o)).abs() < 1e-6 && ring.iter().all(|p| o.iter().any(|q| near(*p, *q)))
            }
            _ => false,
        });
        assert!(flange, "{id}: a flange stands on the outline {o:?}");
    }
    // Refusing to join, each keeps its upright ends where its line ends.
    let mut s = s;
    s.execute("modify", &json!({"id": east, "join": false})).unwrap();
    let solids = crate::view3d::solids(&s.model);
    let body = body_in_plan(&solids, east);
    assert!(body.iter().all(|p| p.0 >= -1e-6) && body.iter().any(|p| near(*p, P2(0.0, 75.0))), "{body:?}");
}

#[test]
fn a_runs_ifc_body_is_its_section_swept_along_its_axis_whatever_its_joints() {
    let mut s = session(
        r#"beam {"points": [[0, -3000], [0, 3000]], "type": "Beam 200 x 500"}
           beam {"points": [[-4000, 0], [0, 0]], "type": "Beam 200 x 500"}"#,
    );
    let file = ifc(&mut s);
    assert_eq!(entities(&file, "IFCBEAM").len(), 2);
    let solids: Vec<&str> = entities(&file, "IFCEXTRUDEDAREASOLID");
    // The beam ending on the other keeps the body a reader comes back to: its section, 200 by 500, swept its 4000 along
    // its axis.
    assert!(solids.iter().any(|e| e.ends_with(",4000.);")), "{solids:?}");
    let swept_up = solids.iter().any(|e| e.ends_with(",500.);"));
    assert!(!swept_up, "no body swept up its section's depth: {solids:?}");
}

/// Each `IfcFooting` of an IFC `file` whose body is an outline swept up, in the order they were written: that outline in plan, and
/// its bottom and top.
fn footings_swept_up(file: &str) -> Vec<(Vec<P2>, f64, f64)> {
    use crate::step::{Entity, V};
    let f = crate::step::parse(file.as_bytes()).unwrap();
    let at = |v: &V| -> &Entity {
        let V::Ref(id) = v else { panic!("a reference: {v:?}") };
        &f.entities[id]
    };
    let list = |v: &V| -> Vec<V> {
        let V::List(l) = v else { panic!("a list: {v:?}") };
        l.clone()
    };
    let point = |e: &Entity| -> Vec<f64> {
        let numbers = list(&e.args[0]).into_iter().map(|x| match x {
            V::Real(x) => x,
            V::Int(x) => x as f64,
            other => panic!("a number: {other:?}"),
        });
        numbers.collect()
    };
    let mut footings: Vec<(&u64, &Entity)> = f.entities.iter().filter(|(_, e)| e.name == "IFCFOOTING").collect();
    footings.sort_by_key(|(id, _)| **id);
    let mut out = Vec::new();
    for (_, e) in footings {
        // Its own placement is turned no way, in a storey at the origin.
        let o = point(at(&at(&at(&e.args[5]).args[1]).args[0]));
        let body = at(&list(&at(&e.args[6]).args[2])[0]);
        assert_eq!(body.args[1], V::Str("Body".into()));
        let solid = at(&list(&body.args[3])[0]);
        let profile = at(&solid.args[0]);
        if profile.name != "IFCARBITRARYCLOSEDPROFILEDEF" {
            continue;
        }
        let bottom = o[2] + point(at(&at(&solid.args[1]).args[0]))[2];
        let V::Real(depth) = solid.args[3] else { panic!("a depth") };
        let mut ring: Vec<P2> =
            list(&at(&profile.args[2]).args[0]).iter().map(|p| point(at(p))).map(|p| P2(p[0] + o[0], p[1] + o[1])).collect();
        ring.pop();
        out.push((ring, bottom, bottom + depth));
    }
    out
}

/// The strip footings of `s` as `[start, end]`, width, depth and the height of their top, in id order.
fn strips(s: &Session) -> Vec<([P2; 2], f64, f64, f64)> {
    let strip = |id: u64| {
        let g = s.model.run_geom(s.model.elements.get(id).unwrap()).unwrap();
        ([P2(g.a[0], g.a[1]), P2(g.b[0], g.b[1])], g.width, g.depth, g.z_span().1)
    };
    runs(s, "stripfooting").into_iter().map(strip).collect()
}

/// The project read back from its own IFC `file`.
fn read_back(file: &str) -> Session {
    let mut s = Session::new();
    s.model = crate::import::ifc(file.as_bytes(), "x").unwrap().model.into();
    assert_eq!(s.model.check(), Ok(()));
    s
}

#[test]
fn a_closed_strip_footing_fills_each_corner_once_in_ifc() {
    let mut s = session(
        r#"type {"category": "stripfooting", "name": "Test", "width": 600, "depth": 250}
           strip_footing {"type": "Test", "points": [[0, 0], [5000, 0], [5000, 4000], [0, 4000]], "closed": true}"#,
    );
    let file = ifc(&mut s);
    let bodies = footings_swept_up(&file);
    assert_eq!(bodies.len(), 4, "every one of them joins");
    assert!(bodies.iter().all(|(_, lo, hi)| (lo + 250.0).abs() < 1e-6 && hi.abs() < 1e-6), "{bodies:?}");
    // A band 600 wide round the line: 5600 by 4600 outside, 4400 by 3400 inside.
    let band = 5600.0 * 4600.0 - 4400.0 * 3400.0;
    let sum: f64 = bodies.iter().map(|(r, ..)| geom::area(r).abs()).sum();
    let rings: Vec<Vec<P2>> = bodies.iter().map(|(r, ..)| r.clone()).collect();
    let union: f64 = crate::overlay::union(&rings).unwrap().iter().map(geom::Region::area).sum();
    assert!((sum - band).abs() < 1.0 && (union - band).abs() < 1.0, "the sum is {sum} and the union {union}, not {band}");
    // And no two of them share any of it, the last and the first included.
    for (i, a) in rings.iter().enumerate() {
        for b in &rings[i + 1..] {
            let both: f64 = crate::overlay::union(&[a.clone(), b.clone()]).unwrap().iter().map(geom::Region::area).sum();
            assert!((geom::area(a).abs() + geom::area(b).abs() - both).abs() < 1.0, "{a:?} and {b:?} overlap");
        }
    }
    // Each quarter of each corner is in one body: the outside one was in none, the inside one in two.
    for corner in [P2(0.0, 0.0), P2(5000.0, 0.0), P2(5000.0, 4000.0), P2(0.0, 4000.0)] {
        for by in [P2(150.0, 140.0), P2(-150.0, 140.0), P2(-150.0, -140.0), P2(150.0, -140.0)] {
            let holding = rings.iter().filter(|r| geom::contains(r, corner + by)).count();
            assert_eq!(holding, 1, "at {corner:?} + {by:?}");
        }
    }
}

#[test]
fn joined_strip_footings_come_back_from_ifc_on_their_lines() {
    // A closed loop; a corner that isn't square, of two widths; one ending on another; one ending on a wall.
    for script in [
        r#"strip_footing {"points": [[0, 0], [5000, 0], [5000, 4000], [0, 4000]], "closed": true, "offset": -700}"#,
        r#"type {"category": "stripfooting", "name": "Wide", "width": 900, "depth": 300}
           strip_footing {"points": [[0, 0], [5000, 0]]}
           strip_footing {"points": [[5000, 0], [7000, 3000]], "type": "Wide"}"#,
        r#"strip_footing {"points": [[0, 0], [6000, 0]]}
           strip_footing {"points": [[3000, 2000], [3000, 0]]}"#,
        r#"wall {"points": [[0, -4000], [0, 4000]], "type": "Exterior - 300mm"}
           strip_footing {"points": [[-4000, 0], [0, 0]]}"#,
    ] {
        let mut s = session(script);
        let file = ifc(&mut s);
        let back = read_back(&file);
        let (before, mut after) = (strips(&s), strips(&back));
        assert_eq!(before.len(), after.len(), "{script}");
        // One that joins nothing comes back running east, as it did.
        for (b, a) in before.iter().zip(&mut after) {
            assert!(near(b.0[0], a.0[0]) && near(b.0[1], a.0[1]), "{b:?} came back as {a:?}: {script}");
            assert!((b.1 - a.1).abs() < 0.01 && (b.2 - a.2).abs() < 0.01 && (b.3 - a.3).abs() < 0.01, "{b:?} came back as {a:?}: {script}");
        }
        // And joined as they were.
        for (b, a) in runs(&s, "stripfooting").into_iter().zip(runs(&back, "stripfooting")) {
            let (b, a) = (outline(&s, b), outline(&back, a));
            assert!((geom::area(&b) - geom::area(&a)).abs() < 1.0, "{b:?} came back as {a:?}: {script}");
        }
    }
}

#[test]
fn a_strip_footing_with_square_ends_is_its_section_swept_in_ifc() {
    // Alone, straight on from another, or refusing to join: nothing shapes its ends.
    for (script, count) in
        [(r#"strip_footing {"points": [[0, 0], [4000, 0]]}"#, 1), (r#"strip_footing {"points": [[0, 0], [4000, 0], [9000, 0]]}"#, 2)]
    {
        let mut s = session(script);
        let file = ifc(&mut s);
        assert_eq!(entities(&file, "IFCFOOTING").len(), count, "{script}");
        assert!(footings_swept_up(&file).is_empty(), "{script}");
    }
    let (mut s, ids) = corner();
    s.execute("modify", &json!({"id": ids[0], "join": false})).unwrap();
    assert!(footings_swept_up(&ifc(&mut s)).is_empty());
}

#[test]
fn a_strip_footing_too_short_for_its_two_corners_keeps_a_sound_body_in_ifc() {
    // 500 between two corners turning the same way, 600 wide: its mitres cross before they reach the inside face.
    let mut s = session(r#"strip_footing {"points": [[0, 3000], [0, 0], [500, 0], [500, 3000]]}"#);
    let file = ifc(&mut s);
    assert_eq!(entities(&file, "IFCFOOTING").len(), 3);
    assert_eq!(footings_swept_up(&file).len(), 2, "the short one is its section swept");
    assert!(entities(&file, "IFCEXTRUDEDAREASOLID").iter().any(|e| e.ends_with(",500.);")));
}

/// The ids of the walls, in id order.
fn walls(s: &Session) -> Vec<u64> {
    let mut ids: Vec<u64> = s.model.elements.iter().filter(|(_, e)| e.category() == "wall").map(|(id, _)| *id).collect();
    ids.sort_unstable();
    ids
}

#[test]
fn a_wall_refusing_to_join_leaves_its_corner_square_and_stretches_for_no_one() {
    let mut s = session(
        r#"wall {"points": [[4000, 0], [0, 0]]}
           wall {"points": [[0, 0], [0, 4000]]}"#,
    );
    let ids = walls(&s);
    let [a, b] = ids[..] else { panic!() };
    // Joining, the corner is mitred: each outline reaches a point outside its own rectangle.
    assert!(crate::walls::outline(&s.model, a).iter().any(|p| p.0 < -1e-9), "mitred");
    s.execute("modify", &json!({"id": a, "join": false})).unwrap();
    // Refused: each end stands square in its own rectangle, on both sides of the pair.
    for (id, inside) in [(a, 0), (b, 1)] {
        let o = crate::walls::outline(&s.model, id);
        assert!(o.iter().all(|p| [p.0, p.1][inside] >= -1e-9), "{id}: {o:?}");
    }
    // And neither stretches behind the other's dragged end.
    s.execute("move", &json!({"ids": [a], "by": [0.0, 1000.0], "end": "end"})).unwrap();
    let b_start = s.model.wall(b).map(|w| w.start).unwrap();
    assert_eq!(b_start, P2(0.0, 0.0), "its mate stretches for no one");
    // Taken up again, the corner mitres once more.
    s.execute("modify", &json!({"id": a, "join": true})).unwrap();
    s.execute("move", &json!({"ids": [a], "by": [0.0, -1000.0], "end": "end"})).unwrap();
    assert!(crate::walls::outline(&s.model, a).iter().any(|p| p.0 < -1e-9), "the mitre returned");
    assert_eq!(s.model.check(), Ok(()));
}

#[test]
fn snaps_take_the_corners_of_a_runs_joined_outline() {
    let (s, ids) = corner();
    let _ = ids;
    // By the mitre corner, where the plain rectangle had nothing: the crossing of the faces, as an
    // endpoint of the outline every view draws.
    let reach = Reach { point: 100.0, line: 60.0 };
    let found = snap(&s.model, 100000, P2(350.0, 350.0), reach, &[], false, &Snaps::default());
    assert_eq!((found.at, found.kind), (P2(300.0, 300.0), Kind::Endpoint), "{found:?}");
    // The axis keeps its line and its own points: a run is still picked and turned by them.
    let end = snap(&s.model, 100000, P2(4040.0, 30.0), reach, &[], false, &Snaps::default());
    assert_eq!((end.at, end.kind), (P2(4000.0, 0.0), Kind::Endpoint), "{end:?}");
}

/// The IFC4 file of the project, and the entities of one kind in it: `#n=NAME(...);`.
fn ifc(s: &mut Session) -> String {
    let path = std::env::temp_dir().join(format!("bimcraft-run-join-{}-{}.ifc", std::process::id(), s.model.uid));
    s.execute("save", &json!({"path": path})).unwrap();
    let text = crate::bimc::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(path);
    text
}

fn entities<'a>(file: &'a str, name: &str) -> Vec<&'a str> {
    let head = format!("={name}(");
    file.lines().filter(|l| l.contains(&head)).collect()
}

#[test]
fn beam_start_and_end_extensions_shift_physical_ends_without_moving_analytical_line() {
    let mut s = session(r#"beam {"points": [[0, 0], [4000, 0]], "start_extension": 150, "end_extension": -250}"#);
    let id = runs(&s, "beam")[0];
    let r = run(&s, id);
    // Analytical line stays unchanged.
    assert_eq!((r.start, r.end), (P2(0.0, 0.0), P2(4000.0, 0.0)));
    assert_eq!((r.start_extension, r.end_extension), (150.0, -250.0));
    let out = crate::runs::outline(&s.model, id);
    let min_x = out.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let max_x = out.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
    assert!((min_x - (-150.0)).abs() < 1e-6, "start extended by 150 mm: {out:?}");
    assert!((max_x - 3750.0).abs() < 1e-6, "end cut back by 250 mm: {out:?}");

    // Modify updates extensions cleanly while preserving analytical start/end.
    s.execute("modify", &json!({"id": id, "start_extension": -50, "end_extension": 100})).unwrap();
    let r2 = run(&s, id);
    assert_eq!((r2.start, r2.end), (P2(0.0, 0.0), P2(4000.0, 0.0)));
    let out2 = crate::runs::outline(&s.model, id);
    let min_x2 = out2.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let max_x2 = out2.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
    assert!((min_x2 - 50.0).abs() < 1e-6, "start cut back by 50 mm: {out2:?}");
    assert!((max_x2 - 4100.0).abs() < 1e-6, "end extended by 100 mm: {out2:?}");
    assert_eq!(s.model.check(), Ok(()));
}

#[test]
fn beam_extension_at_framing_junction_is_measured_from_the_trimmed_flange_face() {
    // Primary girder along y = 0 (default beam width = 200 mm -> flange faces at y = +/- 100 mm).
    // Secondary beam frames into the girder at (3000, 0) from (3000, 4000).
    let mut s = session(
        r#"beam {"points": [[0, 0], [6000, 0]]}
           beam {"points": [[3000, 4000], [3000, 0]], "end_extension": -12.7}"#,
    );
    let bs = runs(&s, "beam");
    let secondary = bs[1];
    let r = run(&s, secondary);
    // Analytical end still sits on the girder centreline (3000, 0).
    assert_eq!(r.end, P2(3000.0, 0.0));
    // Trimmed face is at y = 100 mm; -12.7 mm cutback pulls it back to y = 112.7 mm.
    let out = crate::runs::outline(&s.model, secondary);
    let min_y = out.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    assert!((min_y - 112.7).abs() < 1e-6, "expected 112.7 mm from girder centreline, got {min_y}: {out:?}");

    // Positive extension pushes past the trimmed face toward the web.
    s.execute("modify", &json!({"id": secondary, "end_extension": 25.0})).unwrap();
    let out_pos = crate::runs::outline(&s.model, secondary);
    let min_y_pos = out_pos.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    assert!((min_y_pos - 75.0).abs() < 1e-6, "expected 75.0 mm from girder centreline, got {min_y_pos}: {out_pos:?}");
    assert_eq!(s.model.check(), Ok(()));
}

#[test]
fn beam_extensions_validate_non_beams_short_cutbacks_and_pinned_beams() {
    let mut s = session(r#"beam {"points": [[0, 0], [2000, 0]]}"#);
    let b = runs(&s, "beam")[0];
    // Non-beam categories reject start_extension / end_extension on creation.
    assert!(s.execute("pipe", &json!({"points": [[0, 1000], [2000, 1000]], "start_extension": 50})).is_err());
    assert!(s.execute("strip_footing", &json!({"points": [[0, 2000], [2000, 2000]], "end_extension": 50})).is_err());
    // Multi-segment beam chain rejects start_extension / end_extension.
    assert!(s.execute("beam", &json!({"points": [[0, 3000], [2000, 3000], [4000, 3000]], "start_extension": 50})).is_err());
    // Cutbacks that collapse the physical beam below 1 mm are refused by Model::check.
    assert!(s.execute("modify", &json!({"id": b, "start_extension": -1500, "end_extension": -600})).is_err());
    // Pinned beams refuse start_extension / end_extension changes.
    s.execute("pin", &json!({"ids": [b]})).unwrap();
    assert!(s.execute("modify", &json!({"id": b, "start_extension": 50})).is_err());
}

#[test]
fn sloped_and_steel_profile_beams_extend_in_3d() {
    let s = session(
        r#"beam {"points": [[0, 0], [4000, 0]], "type": "IPE 300", "start_extension": 100, "end_extension": -50}
           beam {"points": [[0, 2000], [4000, 2000]], "offset": 0, "end_offset": 1000, "start_extension": 100, "end_extension": -100}"#,
    );
    let bs = runs(&s, "beam");
    assert_eq!(bs.len(), 2);
    assert_eq!(s.model.check(), Ok(()));
    // Sloped beam outline extends along its plan projection.
    let sloped_out = crate::runs::outline(&s.model, bs[1]);
    let min_x = sloped_out.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    assert!(min_x < -90.0, "sloped beam start extended: {sloped_out:?}");
    // 3D scene builds cleanly for both steel swept profile and sloped beam, and swept steel reaches -100..3950 mm.
    let solids = crate::view3d::solids(&s.model);
    let mut steel_min_x = f64::INFINITY;
    let mut steel_max_x = f64::NEG_INFINITY;
    for sol in solids.iter().filter(|sol| sol.owner() == bs[0]) {
        match sol {
            crate::view3d::Solid::Prism { ring, .. } => {
                for p in ring {
                    steel_min_x = steel_min_x.min(p.0);
                    steel_max_x = steel_max_x.max(p.0);
                }
            }
            crate::view3d::Solid::Mesh { tris, .. } => {
                for tri in tris {
                    for p in tri {
                        steel_min_x = steel_min_x.min(p[0]);
                        steel_max_x = steel_max_x.max(p[0]);
                    }
                }
            }
            _ => {}
        }
    }
    assert!((steel_min_x - (-100.0)).abs() < 1e-6, "swept steel start_extension must reach -100 mm, got {steel_min_x}");
    assert!((steel_max_x - 3950.0).abs() < 1e-6, "swept steel end_extension must cut back to 3950 mm, got {steel_max_x}");
    assert!(solids.iter().any(|sol| sol.owner() == bs[1]));
    // Primitive bounds enclose the extended start of the steel beam (-100 mm).
    let crate::bounds::Bounds::Box([lo, _hi]) = crate::bounds::primitive(&s.model, bs[0]) else {
        panic!("expected Box bounds for extended beam");
    };
    assert!(lo[0] <= -100.0 + 1e-6, "bounds must enclose start_extension: lo={lo:?}");
}

#[test]
fn round_beam_extensions_undo_and_serde_defaults_work() {
    let mut s = session(
        r#"type {"category": "beam", "name": "Round 200", "width": 200, "depth": 200, "round": true}
           beam {"points": [[0, 0], [3000, 0]], "type": "Round 200", "start_extension": 120, "end_extension": -80}"#,
    );
    let b = runs(&s, "beam")[0];
    assert_eq!(s.model.check(), Ok(()));
    let solids = crate::view3d::solids(&s.model);
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    for sol in solids.iter().filter(|sol| sol.owner() == b) {
        if let crate::view3d::Solid::Mesh { tris, .. } = sol {
            for tri in tris {
                for p in tri {
                    min_x = min_x.min(p[0]);
                    max_x = max_x.max(p[0]);
                }
            }
        }
    }
    assert!((min_x - (-120.0)).abs() < 1e-3, "round beam start_extension must reach -120 mm, got {min_x}");
    assert!((max_x - 2920.0).abs() < 1e-3, "round beam end_extension must cut back to 2920 mm, got {max_x}");

    // Modify back to 0, verify serde omits zero fields, and verify undo restores extensions.
    s.execute("modify", &json!({"id": b, "start_extension": 0, "end_extension": 0})).unwrap();
    let zero_json = serde_json::to_string(&run(&s, b)).unwrap();
    assert!(!zero_json.contains("start_extension"), "zero start_extension omitted: {zero_json}");
    assert!(!zero_json.contains("end_extension"), "zero end_extension omitted: {zero_json}");
    s.execute("undo", &json!({})).unwrap();
    let restored = run(&s, b);
    assert_eq!((restored.start_extension, restored.end_extension), (120.0, -80.0));
}
