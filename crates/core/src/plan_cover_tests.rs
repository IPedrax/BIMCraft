//! What stands higher hides what lies lower in a floor plan, by how high each is: the floor's boards under a counter, a chair's
//! seat under a table; and what shows whatever is over it.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::Id;
use crate::render::{self, Drawing, Prim, Rgb, View};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn id(said: &Value) -> Id {
    said["id"].as_u64().or_else(|| said["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {said}"))
}

fn view() -> View {
    View { angle: 0.0, scale: 0.2, cx: 3000.0, cy: 2000.0, width: 1400, height: 1000 }
}

fn level(s: &Session) -> Id {
    s.model.levels().into_iter().next().unwrap().0
}

fn plan(s: &Session) -> Drawing {
    render::draw(&s.model, level(s), view())
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Value {
    json!([[x0, y0], [x1, y0], [x1, y1], [x0, y1]])
}

/// The family `name` of boxes `[x0, y0, x1, y1, from, to]`, and what `more` says of it.
fn boxes(s: &mut Session, name: &str, forms: &[[f64; 6]], more: Value) {
    let forms: Vec<Value> =
        forms.iter().map(|[x0, y0, x1, y1, from, to]| json!({"profile": rect(*x0, *y0, *x1, *y1), "from": from, "to": to})).collect();
    let mut f = json!({"name": name, "types": {"A": {}}, "forms": forms});
    for (k, v) in more.as_object().into_iter().flatten() {
        f[k] = v.clone();
    }
    run(s, "family", f);
}

fn put(s: &mut Session, family: &str, x: f64, y: f64) -> Id {
    let said = run(s, "component", json!({"family": family, "at": [x, y]}));
    id(&said)
}

/// A 6 by 4 m floor of boards, and in its middle a counter 1000 by 600 mm, 900 high, from (2000, 1000).
fn kitchen() -> (Session, Id, Id) {
    let mut s = Session::new();
    run(&mut s, "material", json!({"name": "Boards", "color": [200, 170, 120], "surface": "horizontal"}));
    run(
        &mut s,
        "type",
        json!({"category": "floor", "name": "Boards", "layers": [{"function": "structure", "material": "Boards", "thickness": 100}]}),
    );
    let floor = id(&run(&mut s, "floor", json!({"boundary": rect(0.0, 0.0, 6000.0, 4000.0), "type": "Boards"})));
    let plan = level(&s);
    run(&mut s, "detail", json!({"view": plan, "detail": "fine"}));
    boxes(&mut s, "Counter", &[[0.0, 0.0, 1000.0, 600.0, 0.0, 900.0]], json!({"category": "casework"}));
    let counter = put(&mut s, "Counter", 2000.0, 1000.0);
    (s, floor, counter)
}

/// How long the lines `d` draws for `of` are inside the box, mm.
fn inside(d: &Drawing, of: Id, [x0, y0, x1, y1]: [f64; 4]) -> f64 {
    let mut sum = 0.0;
    for (p, _) in d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(of)) {
        let Prim::Line { pts, closed, .. } = p else { continue };
        let mm: Vec<P2> = pts.iter().map(|p| view().mm(*p)).collect();
        let close = closed.then(|| (mm[mm.len() - 1], mm[0]));
        for (a, b) in mm.windows(2).map(|w| (w[0], w[1])).chain(close) {
            // By steps of a hundredth: plenty for lines square to the box.
            let step = a.dist(b) / 100.0;
            let at = |i: usize| a + (b - a) * ((i as f64 + 0.5) / 100.0);
            sum += step * (0..100).map(at).filter(|q| x0 < q.0 && q.0 < x1 && y0 < q.1 && q.1 < y1).count() as f64;
        }
    }
    sum
}

/// Just inside the counter.
const COUNTER: [f64; 4] = [2005.0, 1005.0, 2995.0, 1595.0];
/// As much of the open floor.
const OPEN: [f64; 4] = [4005.0, 1005.0, 4995.0, 1595.0];

#[test]
fn a_counter_hides_the_floors_boards_under_it_and_nowhere_else() {
    let (s, floor, counter) = kitchen();
    let d = plan(&s);
    assert!(inside(&d, floor, OPEN) > 1000.0, "the open floor shows its boards");
    assert_eq!(inside(&d, floor, COUNTER), 0.0, "none under the counter");
    assert!(inside(&d, floor, [2005.0, 1605.0, 2995.0, 2195.0]) > 1000.0, "they go on right behind it");
    assert!(inside(&d, counter, [1990.0, 990.0, 3010.0, 1610.0]) > 3000.0, "the counter's own outline is whole");
}

#[test]
fn what_has_a_hole_or_is_glass_or_seen_through_or_over_the_cut_shows_the_floor() {
    let (mut s, floor, counter) = kitchen();
    let hole = json!({"name": "Ring", "types": {"A": {}}, "forms": [{"profile": rect(0.0, 0.0, 1000.0, 600.0),
        "from": 0, "to": 500}, {"profile": rect(200.0, 200.0, 800.0, 400.0), "from": -10, "to": 510, "void": true}]});
    run(&mut s, "family", hole);
    let glass = json!({"name": "Glass Table", "types": {"A": {}},
        "forms": [{"profile": rect(0.0, 0.0, 1000.0, 600.0), "from": 700, "to": 710, "material": "Glass"}]});
    run(&mut s, "family", glass);
    boxes(&mut s, "Wall Cabinet", &[[0.0, 0.0, 1000.0, 600.0, 1500.0, 2200.0]], json!({"category": "casework"}));
    put(&mut s, "Ring", 100.0, 100.0);
    put(&mut s, "Glass Table", 100.0, 2000.0);
    put(&mut s, "Wall Cabinet", 4500.0, 3000.0);
    let d = plan(&s);
    assert!(inside(&d, floor, [305.0, 305.0, 895.0, 495.0]) > 500.0, "through the hole");
    assert_eq!(inside(&d, floor, [105.0, 105.0, 295.0, 695.0]), 0.0, "not beside it");
    assert!(inside(&d, floor, [105.0, 2005.0, 1095.0, 2595.0]) > 1000.0, "through glass");
    assert!(inside(&d, floor, [4505.0, 3005.0, 5495.0, 3595.0]) > 1000.0, "under what hangs over the cut plane");
    let plan_ = level(&s);
    run(&mut s, "graphics", json!({"view": plan_, "elements": {(counter.to_string()): {"projection": {}, "transparency": 40}}}));
    assert!(inside(&plan(&s), floor, COUNTER) > 1000.0, "through what the view makes transparent");
}

#[test]
fn a_table_hides_the_seat_pushed_under_it_whichever_was_placed_first_and_not_the_chairs_back() {
    for chair_first in [false, true] {
        let (mut s, ..) = kitchen();
        boxes(&mut s, "Table", &[[0.0, 0.0, 1500.0, 900.0, 700.0, 750.0]], json!({}));
        boxes(&mut s, "Chair", &[[0.0, 0.0, 450.0, 400.0, 400.0, 450.0], [0.0, 0.0, 450.0, 50.0, 450.0, 900.0]], json!({}));
        // Its back 50 mm clear of the table, its seat 300 mm under it; and one put wholly under it, its back over the top.
        let place = |s: &mut Session| [put(s, "Chair", 3500.0, 1900.0), put(s, "Chair", 4200.0, 2300.0)];
        let (table, [out, under]) = if chair_first {
            let c = place(&mut s);
            (put(&mut s, "Table", 3300.0, 2000.0), c)
        } else {
            (put(&mut s, "Table", 3300.0, 2000.0), place(&mut s))
        };
        let d = plan(&s);
        assert_eq!(inside(&d, out, [3305.0, 2005.0, 4795.0, 2895.0]), 0.0, "the seat under the table");
        assert!(inside(&d, out, [3490.0, 1890.0, 3960.0, 1995.0]) > 900.0, "and what stands out of it shows");
        assert!(inside(&d, under, [4190.0, 2290.0, 4660.0, 2360.0]) > 900.0, "a back higher than the table shows");
        assert_eq!(inside(&d, under, [4195.0, 2360.0, 4660.0, 2710.0]), 0.0, "its seat doesn't");
        assert!(inside(&d, table, [3290.0, 1990.0, 4810.0, 2910.0]) > 4700.0, "the table's outline is whole");
    }
}

#[test]
fn detail_lines_rooms_symbols_and_a_sink_set_in_a_counter_show_over_it() {
    let (mut s, _, counter) = kitchen();
    let plan_ = level(&s);
    run(&mut s, "wall", json!({"points": rect(0.0, 0.0, 6000.0, 4000.0), "closed": true}));
    let room = id(&run(&mut s, "room", json!({"point": [2500, 1300], "name": "Kitchen"})));
    let line = id(&run(&mut s, "detail_line", json!({"view": plan_, "points": [[2100, 1500], [2900, 1500]]})));
    boxes(&mut s, "Sink", &[[0.0, 0.0, 400.0, 300.0, 700.0, 890.0]], json!({"category": "plumbing"}));
    let sink = put(&mut s, "Sink", 2300.0, 1100.0);
    boxes(&mut s, "Outlet", &[[0.0, 0.0, 50.0, 50.0, 300.0, 350.0]], json!({"symbols": [{"line": [[0, 100], [200, 100]]}]}));
    let outlet = put(&mut s, "Outlet", 2050.0, 1050.0);
    let d = plan(&s);
    assert!(inside(&d, line, COUNTER) > 790.0, "a detail line");
    assert!(inside(&d, sink, COUNTER) > 1390.0, "a sink a little lower than its counter");
    let marks = inside(&d, outlet, COUNTER);
    assert!((marks - 200.0).abs() < 5.0, "a family's symbolic line, not its solid's: {marks}");
    assert!(d.prims.iter().zip(&d.owners).any(|(p, o)| *o == Some(room) && matches!(p, Prim::Text { .. } | Prim::Line { .. })));
    assert!(inside(&d, counter, [1990.0, 990.0, 3010.0, 1610.0]) > 3000.0);
}

#[test]
fn a_solid_floor_is_cut_out_under_a_counter_and_a_rooms_colour_is_not() {
    let (mut s, floor, _) = kitchen();
    let plan_ = level(&s);
    run(
        &mut s,
        "graphics",
        json!({"view": plan_, "elements": {(floor.to_string()): {"projection": {"foreground": {"pattern": "Solid fill", "color": [128, 128, 128]}}}}}),
    );
    let at = |d: &Drawing, x: f64, y: f64| {
        let pm = render::rgba(d, None).unwrap();
        let (px, py) = d.view.px(P2(x, y));
        let i = (py as usize * d.view.width as usize + px as usize) * 4;
        Rgb(pm[i], pm[i + 1], pm[i + 2])
    };
    let d = plan(&s);
    assert_eq!(at(&d, 4500.0, 1300.0), Rgb(128, 128, 128), "the floor");
    assert_eq!(at(&d, 2500.0, 1300.0), Rgb(255, 255, 255), "the counter over it");
}

#[test]
fn a_platform_a_stair_and_a_low_wall_hide_the_floor_under_them() {
    let (mut s, floor, _) = kitchen();
    let platform = json!({"boundary": rect(4000.0, 2000.0, 5500.0, 3500.0), "type": "Boards", "offset": 300});
    let platform = id(&run(&mut s, "floor", platform));
    let low = id(&run(&mut s, "wall", json!({"points": [[500, 3000], [2500, 3000]], "height": 1000, "type": "Interior - 100mm"})));
    run(&mut s, "level", json!({"elevation": 3000, "name": "Up"}));
    let on = plan_name(&s);
    run(&mut s, "stair", json!({"start": [200, 500], "direction": [1, 0], "width": 900, "level": on, "top_level": "Up"}));
    let d = plan(&s);
    assert_eq!(inside(&d, floor, [4005.0, 2005.0, 5495.0, 3495.0]), 0.0, "the platform");
    assert!(inside(&d, platform, [4005.0, 2005.0, 5495.0, 3495.0]) > 1000.0, "whose own boards show");
    assert_eq!(inside(&d, floor, [505.0, 2955.0, 2495.0, 3045.0]), 0.0, "the low wall");
    assert!(inside(&d, low, [490.0, 2940.0, 2510.0, 3060.0]) > 3900.0);
    assert_eq!(inside(&d, floor, [210.0, 100.0, 900.0, 900.0]), 0.0, "the stair's first steps");
}

/// Where the view shows hidden lines, the edges one thing hides of another are dashed, and the floor's boards, which are no
/// edges, stay hidden. A thing drawn as its outline alone hides nothing.
#[test]
fn hidden_edges_are_dashed_where_the_view_shows_them() {
    let (mut s, floor, counter) = kitchen();
    boxes(&mut s, "Box", &[[0.0, 0.0, 300.0, 300.0, 0.0, 200.0]], json!({}));
    // Half out of the counter's front.
    let low = put(&mut s, "Box", 2300.0, 850.0);
    let (under, out) = ([2290.0, 1005.0, 2610.0, 1160.0], [2290.0, 840.0, 2610.0, 995.0]);
    let on = level(&s);
    let d = plan(&s);
    assert!(inside(&d, low, under) == 0.0 && inside(&d, low, out) > 500.0);
    run(&mut s, "graphics", json!({"view": on, "show_hidden_lines": "all"}));
    let (d, kept) = render::draw_near_kept(&s.model, on, view(), false, None);
    assert!(inside(&d, low, under) > 500.0 && inside(&d, low, out) > 500.0);
    let dashed = |d: &Drawing, of: Id| {
        let own = d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(of));
        own.filter(|(p, _)| matches!(p, Prim::Line { dash: Some(_), .. })).count()
    };
    assert!(dashed(&d, low) == 3 && dashed(&d, counter) == 0 && dashed(&d, floor) == 0);
    assert_eq!(inside(&d, floor, COUNTER), 0.0, "the boards are no hidden edges");
    run(&mut s, "move", json!({"ids": [counter], "by": [2000, 0]}));
    let (d, _) = render::draw_near_kept(&Arc::clone(&s.model), on, view(), false, Some(kept));
    assert_eq!(dashed(&d, low), 0, "nothing is over it now");
    run(&mut s, "undo", json!({}));
    run(
        &mut s,
        "graphics",
        json!({"view": on, "show_hidden_lines": "none", "categories": {"casework": {"projection": {"no_fill": true}}}}),
    );
    let d = plan(&s);
    assert!(inside(&d, low, under) > 500.0 && inside(&d, floor, COUNTER) > 1000.0, "an outline alone hides nothing");
}

/// A beam under the cut plane hides what is under it, and not where the plan draws it as its centre line.
#[test]
fn a_beam_drawn_as_one_line_hides_nothing() {
    let (mut s, ..) = kitchen();
    boxes(&mut s, "Box", &[[0.0, 0.0, 300.0, 300.0, 0.0, 200.0]], json!({}));
    let low = put(&mut s, "Box", 4300.0, 2050.0);
    run(&mut s, "type", json!({"category": "beam", "name": "Wide", "width": 400, "depth": 200}));
    run(&mut s, "beam", json!({"points": [[3500, 2200], [5500, 2200]], "offset": 1000, "type": "Wide"}));
    let (on, whole) = (level(&s), [4290.0, 2040.0, 4610.0, 2360.0]);
    assert_eq!(inside(&plan(&s), low, whole), 0.0);
    run(&mut s, "detail", json!({"view": on, "detail": "coarse"}));
    assert!(inside(&plan(&s), low, whole) > 1000.0);
}

fn plan_name(s: &Session) -> String {
    s.model.levels().into_iter().next().unwrap().1.name.clone()
}

/// A plan drawn again after an edit from the draw before is the whole plan drawn again, which its twin in `draw_near_kept` holds it
/// to; what was wholly hidden shows once what hid it moves.
#[test]
fn what_is_hidden_follows_edits() {
    let (mut s, floor, counter) = kitchen();
    boxes(&mut s, "Box", &[[0.0, 0.0, 300.0, 300.0, 0.0, 200.0]], json!({}));
    let hidden = put(&mut s, "Box", 2300.0, 1150.0);
    let whole = [2290.0, 1140.0, 2610.0, 1460.0];
    let level = level(&s);
    let (d, mut kept) = render::draw_near_kept(&s.model, level, view(), false, None);
    assert_eq!(inside(&d, hidden, whole), 0.0);
    for (command, params, shows) in [
        ("move", json!({"ids": [counter], "by": [2500, 0]}), true),
        ("undo", json!({}), false),
        ("delete", json!({"ids": [counter]}), true),
        ("undo", json!({}), false),
        ("move", json!({"ids": [hidden], "by": [20, 20]}), false),
    ] {
        s.execute(command, &params).unwrap_or_else(|e| panic!("{command}: {e}"));
        let (d, k) = render::draw_near_kept(&Arc::clone(&s.model), level, view(), false, Some(kept));
        assert_eq!(inside(&d, hidden, whole) > 1000.0, shows, "after {command} {params}");
        assert_eq!(inside(&d, floor, COUNTER) > 1000.0, shows, "the boards, after {command} {params}");
        kept = k;
    }
}

/// What a thing covers is worked out only where something lies under it: a plan with nothing under anything works out none, and
/// one drawn again after an edit only those by it.
#[test]
fn only_what_has_something_under_it_is_asked_what_it_covers() {
    let mut s = Session::new();
    boxes(&mut s, "Top", &[[0.0, 0.0, 1000.0, 600.0, 700.0, 750.0]], json!({}));
    boxes(&mut s, "Stool", &[[0.0, 0.0, 300.0, 300.0, 0.0, 400.0]], json!({}));
    for i in 0..4 {
        put(&mut s, "Top", f64::from(i) * 1500.0, 0.0);
    }
    let stool = put(&mut s, "Stool", 0.0, 1000.0);
    let level = level(&s);
    render::covers_made();
    let (_, kept) = render::draw_near_kept(&s.model, level, view(), false, None);
    assert_eq!(render::covers_made(), [0], "nothing is under anything");
    run(&mut s, "move", json!({"ids": [stool], "by": [100, -900]}));
    let (_, kept) = render::draw_near_kept(&Arc::clone(&s.model), level, view(), false, Some(kept));
    assert_eq!(render::covers_made().first(), Some(&1), "the top it is under now");
    // Boards under all of them.
    run(&mut s, "material", json!({"name": "Boards", "color": [200, 170, 120], "surface": "horizontal"}));
    run(
        &mut s,
        "type",
        json!({"category": "floor", "name": "Boards", "layers": [{"function": "structure", "material": "Boards", "thickness": 100}]}),
    );
    run(&mut s, "floor", json!({"boundary": rect(0.0, 0.0, 6000.0, 4000.0), "type": "Boards"}));
    drop(kept);
    render::draw(&s.model, level, view());
    assert_eq!(render::covers_made().first(), Some(&5), "the floor is under each of them");
}
