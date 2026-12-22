//! Routed runs and fittings in plan (WP12), through what the plan draws: one line or two by the detail level, rise and drop
//! marks, a lower run broken where another crosses over it, and a fitting's symbol or body.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::Id;
use crate::render::{Drawing, Prim, View, draw, png};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn ids(r: &Value) -> Vec<Id> {
    r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect()
}

fn level(s: &Session) -> Id {
    s.model.levels()[0].0
}

fn detail(s: &mut Session, d: &str) {
    let v = level(s);
    run(s, "detail", json!({"view": v, "detail": d}));
}

/// 0.2 px a mm round (2000, 0).
const VIEW: View = View { angle: 0.0, scale: 0.2, cx: 2000.0, cy: 0.0, width: 1000, height: 800 };

fn plan(s: &Session) -> Drawing {
    draw(&s.model, level(s), VIEW)
}

fn pixmap(d: &Drawing) -> tiny_skia::Pixmap {
    tiny_skia::Pixmap::decode_png(&png(d).unwrap()).unwrap()
}

fn dark(pm: &tiny_skia::Pixmap, (x, y): (f32, f32)) -> bool {
    pm.pixel(x.round() as u32, y.round() as u32).is_some_and(|c| c.red() < 200 && c.green() < 200 && c.blue() < 200)
}

/// How many dark stretches a column of pixels at model x `x` crosses, from model y `y0` up to `y1`.
fn lines_across(d: &Drawing, x: f64, y0: f64, y1: f64) -> usize {
    let pm = pixmap(d);
    let (px, top) = d.view.px(P2(x, y1));
    let (_, bottom) = d.view.px(P2(x, y0));
    let mut count = 0;
    let mut was = false;
    let mut y = top;
    while y <= bottom {
        let now = dark(&pm, (px, y));
        if now && !was {
            count += 1;
        }
        was = now;
        y += 1.0;
    }
    count
}

/// The primitives element `id` draws, with the subcategory each is in.
fn drawn(d: &Drawing, id: Id) -> Vec<(&Prim, Option<&'static str>)> {
    d.prims
        .iter()
        .enumerate()
        .filter(|(i, _)| d.owners.get(*i) == Some(&Some(id)))
        .map(|(i, p)| (p, d.subs.get(i).copied().flatten()))
        .collect()
}

#[test]
fn a_pipe_is_one_line_at_coarse_and_two_at_fine() {
    let mut s = Session::new();
    run(&mut s, "pipe", json!({"points": [[0, 0], [4000, 0]], "type": "PVC Water", "size": 110, "offset": 500}));
    detail(&mut s, "coarse");
    assert_eq!(lines_across(&plan(&s), 2000.0, -200.0, 200.0), 1, "one line along its centre");
    detail(&mut s, "medium");
    assert_eq!(lines_across(&plan(&s), 2000.0, -200.0, 200.0), 1, "a pipe is one line at medium too");
    detail(&mut s, "fine");
    assert_eq!(lines_across(&plan(&s), 2000.0, -200.0, 200.0), 2, "both its sides");
}

#[test]
fn a_duct_draws_double_at_medium() {
    let mut s = Session::new();
    run(
        &mut s,
        "duct",
        json!({"points": [[0, 0], [4000, 0]], "type": "Rectangular Duct", "size": {"width": 400, "depth": 200}, "offset": 500}),
    );
    detail(&mut s, "coarse");
    assert_eq!(lines_across(&plan(&s), 2000.0, -400.0, 400.0), 1);
    detail(&mut s, "medium");
    assert_eq!(lines_across(&plan(&s), 2000.0, -400.0, 400.0), 2, "a duct draws both its sides from medium");
}

#[test]
fn a_pipe_rising_through_the_cut_draws_a_rise_symbol() {
    let mut s = Session::new();
    run(&mut s, "pipe", json!({"points": [[0, 0], [2000, 0]], "type": "PVC Water", "size": 50, "offset": 500}));
    let up = ids(&run(
        &mut s,
        "pipe",
        json!({"points": [[2000, 0], [2000, 0]], "type": "PVC Water", "size": 50, "offset": 500, "end_offset": 3000}),
    ))[0];
    let down =
        ids(&run(&mut s, "pipe", json!({"points": [[0, 0], [0, 0]], "type": "PVC Water", "size": 50, "offset": 500, "end_offset": -800})))
            [0];
    let fills =
        |d: &Drawing, id: Id| drawn(d, id).iter().filter(|(p, sub)| matches!(p, Prim::Fill { .. }) && *sub == Some("piperisedrop")).count();
    let lines =
        |d: &Drawing, id: Id| drawn(d, id).iter().filter(|(p, sub)| matches!(p, Prim::Line { .. }) && *sub == Some("piperisedrop")).count();
    for level in ["coarse", "fine"] {
        detail(&mut s, level);
        let d = plan(&s);
        assert_eq!(fills(&d, up), 1, "{level}: a rise is its circle with a dot");
        assert_eq!(fills(&d, down), 0, "{level}: a drop has no dot");
        assert!(lines(&d, down) >= 2, "{level}: but a cross");
    }
    // The dot is where the pipe stands, on the paper.
    detail(&mut s, "coarse");
    let d = plan(&s);
    assert!(dark(&pixmap(&d), d.view.px(P2(2000.0, 0.0))));
    // The project's settings: its circle alone, then nothing.
    run(&mut s, "routing_settings", json!({"rise_drop": "outline"}));
    let d = plan(&s);
    assert_eq!(fills(&d, up), 0);
    assert!(lines(&d, up) >= 1, "its circle");
    run(&mut s, "routing_settings", json!({"rise_drop": "none"}));
    assert_eq!(lines(&plan(&s), up), 0);
    // Hidden with its subcategory.
    run(&mut s, "routing_settings", json!({"reset": true}));
    let v = level(&s);
    run(&mut s, "graphics", json!({"view": v, "hide": ["piperisedrop"]}));
    assert_eq!(fills(&plan(&s), up), 0);
    // Refused: a gap off the paper.
    assert!(s.execute("routing_settings", &json!({"gap": 500})).is_err());
    assert!(s.execute("routing_settings", &json!({"rise_drop": "spiral"})).is_err());
}

#[test]
fn a_lower_pipe_breaks_where_an_upper_one_crosses_it() {
    let mut s = Session::new();
    let low = ids(&run(&mut s, "pipe", json!({"points": [[0, 0], [4000, 0]], "type": "PVC Water", "size": 50, "offset": 300})))[0];
    let high =
        ids(&run(&mut s, "pipe", json!({"points": [[2000, -1500], [2000, 1500]], "type": "PVC Water", "size": 50, "offset": 900})))[0];
    detail(&mut s, "coarse");
    let d = plan(&s);
    let pm = pixmap(&d);
    // 1.5 mm on paper at 1 : 100 is 150 mm either side of the upper pipe's line.
    assert!(!dark(&pm, d.view.px(P2(2080.0, 0.0))), "the lower one stops short of the upper one");
    assert!(dark(&pm, d.view.px(P2(2400.0, 0.0))), "and goes on past the gap");
    assert!(dark(&pm, d.view.px(P2(2000.0, 300.0))) && dark(&pm, d.view.px(P2(2000.0, 0.0))), "the upper one is whole");
    let strokes = |d: &Drawing, id: Id| -> Vec<bool> {
        drawn(d, id)
            .iter()
            .filter(|(_, sub)| sub.is_none())
            .filter_map(|(p, _)| match p {
                Prim::Line { dash, .. } => Some(dash.is_some()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(strokes(&d, low), [false, false], "two pieces");
    assert_eq!(strokes(&d, high), [false]);
    let v = level(&s);
    run(&mut s, "graphics", json!({"view": v, "mep_hidden": "dashed"}));
    assert_eq!(strokes(&plan(&s), low), [false, true, false], "dashed under the upper one");
    run(&mut s, "graphics", json!({"view": v, "mep_hidden": "none"}));
    assert_eq!(strokes(&plan(&s), low), [false], "drawn through");
    // At fine, its two sides break the same way.
    run(&mut s, "graphics", json!({"view": v, "mep_hidden": null}));
    detail(&mut s, "fine");
    let d = plan(&s);
    assert!(!dark(&pixmap(&d), d.view.px(P2(2080.0, 25.0))), "its side breaks too");
    assert!(s.execute("graphics", &json!({"view": v, "mep_hidden": "hatched"})).is_err());
}

#[test]
fn an_elbow_draws_its_arc_symbol_at_coarse_and_its_outline_at_fine() {
    let mut s = Session::new();
    run(&mut s, "pipe", json!({"points": [[0, 0], [3000, 0], [3000, 2000]], "type": "PVC Water", "size": 50, "offset": 500}));
    let elbow = s
        .model
        .elements
        .iter()
        .find_map(|(id, e)| matches!(e, crate::model::Element::Component(c) if c.fitting.is_some()).then_some(*id))
        .unwrap();
    detail(&mut s, "coarse");
    let d = plan(&s);
    let symbol = drawn(&d, elbow).iter().filter(|(_, sub)| *sub == Some("pipefittingsymbol")).count();
    let body = drawn(&d, elbow).iter().filter(|(_, sub)| sub.is_none()).count();
    assert!(symbol > 0 && body == 0, "its arc and no body at coarse: {symbol} {body}");
    detail(&mut s, "fine");
    let d = plan(&s);
    let symbol = drawn(&d, elbow).iter().filter(|(_, sub)| *sub == Some("pipefittingsymbol")).count();
    let body = drawn(&d, elbow).iter().filter(|(_, sub)| sub.is_none()).count();
    assert!(symbol == 0 && body > 0, "its outline and no arc at fine: {symbol} {body}");
    // Its symbols hide apart from its body.
    detail(&mut s, "coarse");
    let v = level(&s);
    run(&mut s, "graphics", json!({"view": v, "hide": ["pipefittingsymbol"]}));
    assert!(drawn(&plan(&s), elbow).is_empty());
}

#[test]
fn a_pipe_shows_its_centre_line_at_fine_only_where_the_view_asks() {
    let mut s = Session::new();
    let p = ids(&run(&mut s, "pipe", json!({"points": [[0, 0], [4000, 0]], "type": "PVC Water", "size": 110, "offset": 500})))[0];
    detail(&mut s, "fine");
    let centre = |s: &Session| drawn(&plan(s), p).iter().filter(|(_, sub)| *sub == Some("pipecenterline")).count();
    assert_eq!(centre(&s), 0, "off unless shown");
    let v = level(&s);
    run(&mut s, "graphics", json!({"view": v, "show": ["pipecenterline"]}));
    assert_eq!(centre(&s), 1);
}
