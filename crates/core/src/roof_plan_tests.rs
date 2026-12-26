//! What a roof plan sees: the roofs from above, what rises through them, and nothing of what stands under them.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::Id;
use crate::render::{self, Drawing, Prim, View};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn ids(said: &Value) -> Vec<Id> {
    said["ids"].as_array().map_or_else(|| said["id"].as_u64().into_iter().collect(), |a| a.iter().filter_map(Value::as_u64).collect())
}

/// A house of two storeys under a 35° roof, 10 m by 8 m, with a one-storey porch to its south under a lower roof, a short wall in
/// the attic, wholly under the roof, and a chimney through it; its Level 2 plan looks down on all of it.
struct House {
    s: Session,
    walls: Vec<Id>,
    porch: Vec<Id>,
    attic: Vec<Id>,
    chimney: Vec<Id>,
    roof: Id,
    porch_roof: Id,
}

fn house() -> House {
    let mut s = Session::new();
    run(&mut s, "level", json!({"elevation": 6000, "name": "Level 3"}));
    let walls =
        ids(&run(&mut s, "wall", json!({"points": [[0, 0], [10000, 0], [10000, 8000], [0, 8000]], "closed": true, "height": 6000})));
    let porch = ids(&run(&mut s, "wall", json!({"points": [[2000, -3000], [8000, -3000], [8000, 0], [2000, 0]], "closed": true})));
    let attic = ids(&run(&mut s, "wall", json!({"points": [[4000, 3000], [6000, 3000]], "level": "Level 3", "height": 1000})));
    let chimney = ids(&run(
        &mut s,
        "wall",
        json!({"points": [[7000, 5000], [7800, 5000], [7800, 5600], [7000, 5600]], "closed": true, "level": "Level 3", "height": 3500}),
    ));
    let main = json!({"boundary": [[0, 0], [10000, 0], [10000, 8000], [0, 8000]], "level": "Level 3", "slope": 35, "overhang": 300});
    let roof = ids(&run(&mut s, "roof", main))[0];
    let low = json!({"boundary": [[2000, -3000], [8000, -3000], [8000, 0], [2000, 0]], "level": "Level 2", "slope": 10, "overhang": 300});
    let porch_roof = ids(&run(&mut s, "roof", low))[0];
    let level = level(&s);
    run(&mut s, "modify", json!({"id": level, "view_range": {"top": 8000, "cut": 8000, "bottom": -3000, "depth": -3000}}));
    House { s, walls, porch, attic, chimney, roof, porch_roof }
}

fn level(s: &Session) -> Id {
    s.model.levels().into_iter().find(|(_, l)| l.name == "Level 2").unwrap().0
}

fn view() -> View {
    View { angle: 0.0, scale: 0.1, cx: 5000.0, cy: 2500.0, width: 1400, height: 1400 }
}

fn plan(s: &Session) -> Drawing {
    render::draw(&s.model, level(s), view())
}

/// The lines `d` draws for any of `ids`, in model mm.
fn lines(d: &Drawing, ids: &[Id]) -> Vec<Vec<P2>> {
    let mine = d.prims.iter().zip(&d.owners).filter(|(_, o)| o.is_some_and(|o| ids.contains(&o)));
    mine.filter_map(|(p, _)| if let Prim::Line { pts, .. } = p { Some(pts.iter().map(|p| view().mm(*p)).collect()) } else { None })
        .collect()
}

fn length(lines: &[Vec<P2>]) -> f64 {
    lines.iter().map(|l| l.iter().zip(l.iter().skip(1)).map(|(a, b)| a.dist(*b)).sum::<f64>()).sum()
}

#[test]
fn a_roof_hides_the_walls_under_it_and_a_chimney_through_it_shows() {
    let h = house();
    let d = plan(&h.s);
    assert!(!lines(&d, &[h.roof]).is_empty() && !lines(&d, &[h.porch_roof]).is_empty(), "both roofs show");
    assert_eq!(length(&lines(&d, &h.walls)), 0.0, "the walls the roof stands on");
    assert_eq!(length(&lines(&d, &h.porch)), 0.0, "the porch's walls, under the lower roof and the upper");
    assert_eq!(length(&lines(&d, &h.attic)), 0.0, "a wall in the attic, lower than the roof over it");
    assert!(length(&lines(&d, &h.chimney)) > 2_000.0, "the chimney rises through the roof");
}

#[test]
fn a_wall_partly_past_the_roof_shows_where_it_is_clear_of_it() {
    let mut h = house();
    // A garden wall out of the east side: 1 m of it is under the eaves, as the roof's 300 mm of overhang and the wall it meets.
    let garden = ids(&run(&mut h.s, "wall", json!({"points": [[9000, 4000], [15000, 4000]], "height": 2000})));
    let seen = lines(&plan(&h.s), &garden);
    assert!(!seen.is_empty());
    let least = seen.iter().flatten().map(|p| p.0).fold(f64::INFINITY, f64::min);
    assert!((least - 10_300.0).abs() < 2.0, "it comes out from under the eaves at 10300: {least}");
}

#[test]
fn a_higher_roof_hides_the_part_of_a_lower_one_under_its_eaves() {
    let h = house();
    let d = plan(&h.s);
    // The porch's roof reaches 300 mm in, past the upper roof's eaves: from y = -300 up it is under them.
    let over = lines(&d, &[h.porch_roof]).into_iter().flatten().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    assert!((over + 300.0).abs() < 2.0, "the lower roof is seen up to the upper one's eaves: {over}");
    let upper = lines(&d, &[h.roof]);
    assert!(upper.iter().flatten().any(|p| (p.1 + 300.0).abs() < 1.0), "whose own line is whole");
}

#[test]
fn a_roof_the_view_hides_or_a_hole_in_it_hides_nothing() {
    let mut h = house();
    let level = level(&h.s);
    run(&mut h.s, "graphics", json!({"view": level, "hide": ["roofs"]}));
    let d = plan(&h.s);
    assert!(length(&lines(&d, &h.walls)) > 35_000.0, "with no roof in the view its walls show: {}", length(&lines(&d, &h.walls)));
    assert!(length(&lines(&d, &h.attic)) > 2_000.0);
    // An opening through the roof over the attic's wall.
    let mut h = house();
    run(&mut h.s, "modify", json!({"id": h.roof, "openings": [[[4500, 2500], [5500, 2500], [5500, 3500], [4500, 3500]]]}));
    let seen = lines(&plan(&h.s), &h.attic);
    let hole = [P2(4500.0, 2500.0), P2(5500.0, 2500.0), P2(5500.0, 3500.0), P2(4500.0, 3500.0)];
    assert!(length(&seen) > 1_900.0, "the wall shows through the opening: {}", length(&seen));
    for l in &seen {
        let mid = l.iter().fold(P2(0.0, 0.0), |s, p| s + *p) * (1.0 / l.len() as f64);
        assert!(geom::contains(&hole, mid), "and only there: {l:?}");
    }
}

/// A plan drawn again after an edit from the draw before is the whole plan drawn again, which its twin in `draw_near_kept` holds it to.
#[test]
fn what_a_roof_hides_follows_edits() {
    let mut h = house();
    let level = level(&h.s);
    let (d, mut kept) = render::draw_near_kept(&h.s.model, level, view(), false, None);
    assert_eq!(length(&lines(&d, &h.walls)), 0.0);
    let steps = [
        ("move", json!({"ids": [h.roof], "by": [20000, 0]}), true),
        ("undo", json!({}), false),
        ("delete", json!({"ids": [h.roof]}), true),
        ("undo", json!({}), false),
        ("move", json!({"ids": [h.chimney[0]], "by": [0, -200]}), false),
    ];
    for (command, params, walls_show) in steps {
        h.s.execute(command, &params).unwrap_or_else(|e| panic!("{command}: {e}"));
        let (d, k) = render::draw_near_kept(&Arc::clone(&h.s.model), level, view(), false, Some(kept));
        assert_eq!(length(&lines(&d, &h.walls)) > 0.0, walls_show, "after {command} {params}");
        kept = k;
    }
}

#[test]
fn a_stair_a_ramp_a_railing_and_a_shaped_floor_under_a_roof_are_hidden_and_show_past_it() {
    let mut h = house();
    let up = json!({"start": [1500, 6000], "direction": [1, 0], "width": 1000, "level": "Level 1", "top_level": "Level 2"});
    let stair = ids(&run(&mut h.s, "stair", up));
    let outside = json!({"start": [12000, 2000], "direction": [0, 1], "width": 1000, "level": "Level 1", "top_level": "Level 2"});
    let fire = ids(&run(&mut h.s, "stair", outside));
    let ramp = ids(&run(&mut h.s, "ramp", json!({"start": [1500, 1500], "direction": [1, 0], "width": 1200, "height": 300})));
    let line = json!({"path": [[2000, 4500], [12000, 4500]], "level": "Level 1"});
    let railing = ids(&run(&mut h.s, "railing", line));
    let floor = ids(&run(&mut h.s, "floor", json!({"boundary": [[500, 500], [9500, 500], [9500, 7500], [500, 7500]], "level": "Level 2"})));
    run(&mut h.s, "edit_shape", json!({"id": floor[0], "points": [{"at": [5000, 4000], "z": 50}]}));
    let d = plan(&h.s);
    for (what, id) in [("stair", &stair), ("ramp", &ramp), ("shaped floor", &floor)] {
        assert_eq!(length(&lines(&d, id)), 0.0, "a {what} under the roof");
    }
    assert!(length(&lines(&d, &fire)) > 5_000.0, "a stair outside shows");
    let least = lines(&d, &railing).iter().flatten().map(|p| p.0).fold(f64::INFINITY, f64::min);
    assert!((least - 10_300.0).abs() < 2.0, "a railing comes out from under the eaves: {least}");
}

/// An ell's gable roof run into the main one, its eaves level with, under or over the main roof's: the main roof's eave goes on
/// under it and isn't seen across it, and the ell's own ridge and eaves are seen up to the valleys.
#[test]
fn a_roof_joined_into_another_hides_its_eave() {
    for offset in [0, -400, 400] {
        let mut h = house();
        let ell = json!({"boundary": [[7000, 2500], [14000, 2500], [14000, 5500], [7000, 5500]], "level": "Level 3", "offset": offset,
            "slope": 30, "gables": [1, 3], "overhang": 300, "join": h.roof});
        let ell = ids(&run(&mut h.s, "roof", ell));
        let d = plan(&h.s);
        let eave: Vec<Vec<P2>> = lines(&d, &[h.roof]);
        // How much of the main roof's east eave, at x = 10300, is seen across the ell's 3.6 m.
        let mut across = 0.0;
        for l in &eave {
            for (a, b) in l.iter().zip(l.iter().skip(1)) {
                if (a.0 - 10_300.0).abs() < 2.0 && (b.0 - 10_300.0).abs() < 2.0 {
                    let (lo, hi) = (a.1.min(b.1).max(2_300.0), a.1.max(b.1).min(5_700.0));
                    across += (hi - lo).max(0.0);
                }
            }
        }
        let most = if offset < 0 { 1_400.0 } else { 20.0 };
        assert!(across <= most, "offset {offset}: {across} mm of the main eave show across the ell");
        let ridge = lines(&d, &ell);
        assert!(ridge.iter().flatten().any(|p| p.0 < 10_300.0), "offset {offset}: the ell runs up the main roof to its valleys");
    }
}

/// Roofs are worked out once and kept from draw to draw: an edit works out again the roofs it changes, and no other.
#[test]
fn a_plan_drawn_after_an_edit_works_out_only_the_roofs_it_changes() {
    let mut h = house();
    let level = level(&h.s);
    let dormer = json!({"boundary": [[4000, 1000], [6000, 1000], [6000, 3500], [4000, 3500]], "level": "Level 3", "offset": 800,
        "slope": 40, "gables": [0, 2], "join": h.roof});
    let dormer = ids(&run(&mut h.s, "roof", dormer))[0];
    let made = crate::model::roof_prisms_made;
    // How many roofs the plan drawn after a command works out (the command itself measures the roof it changes).
    let after = |s: &mut Session, id: &str, p: Value| {
        run(s, id, p);
        let before = made();
        plan(s);
        made() - before
    };
    plan(&h.s);
    assert_eq!(after(&mut h.s, "text", json!({"view": level, "at": [12000, 9000], "text": "SLATE"})), 0, "a note");
    assert_eq!(after(&mut h.s, "move", json!({"ids": [h.attic[0]], "by": [0, 100]})), 0, "a wall moved");
    assert_eq!(after(&mut h.s, "undo", json!({})), 0, "undone");
    assert_eq!(after(&mut h.s, "modify", json!({"id": h.porch_roof, "slope": 12})), 1, "the porch roof's slope");
    assert_eq!(after(&mut h.s, "modify", json!({"id": dormer, "offset": 900})), 1, "the dormer's height");
    assert_eq!(after(&mut h.s, "modify", json!({"id": h.roof, "slope": 36})), 2, "the main roof's slope, and the dormer that runs into it");
    let top = h.s.model.levels().into_iter().find(|(_, l)| l.name == "Level 3").unwrap().0;
    assert_eq!(after(&mut h.s, "modify", json!({"id": top, "elevation": 6100})), 2, "the level of the main roof and the dormer");
    // A thicker type: every roof, by the state of the types.
    let name = h.s.model.types.roof.keys().next().unwrap().clone();
    let before = h.s.model.roof_prisms_kept(h.roof);
    std::sync::Arc::make_mut(&mut h.s.model).types.roof.get_mut(&name).unwrap().thickness += 50.0;
    let now = h.s.model.roof_prisms_kept(h.roof);
    assert!(now[0].2.z > before[0].2.z + 50.0);
}
