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

/// Comment 13 on the routing pull requests: an elbow before a falling pipe was drawn with a straight across its inner side.
#[test]
fn an_elbow_before_a_sloping_pipe_keeps_its_bend_in_plan() {
    for (to, lean) in [([1500, 1900, 500], "level"), ([1500, 1900, 380], "leant a little"), ([1500, 1900, -100], "leant more")] {
        for end in [1, -1] {
            let mut s = Session::new();
            let to = json!([to[0], to[1] * end, to[2]]);
            run(&mut s, "pipe", json!({"points": [[0, 0, 500], [1500, 0, 500], to], "type": "PVC Water", "size": 110}));
            let m = &s.model;
            let (_, crate::model::Element::Component(c)) =
                m.elements.iter().find(|(_, e)| matches!(e, crate::model::Element::Component(_))).unwrap()
            else {
                panic!()
            };
            let ring = &m.component_pieces(c)[0].outline;
            let (own, hull) = (crate::geom::area(ring), crate::geom::area(&crate::geom::hull(ring.clone())));
            assert!(own > 0.0 && own < 0.95 * hull, "{lean}, {end}: {own} of its hull's {hull}");
        }
    }
}

/// Every run command with a type of its own, and a system of its carrier's that has a colour.
fn coloured(s: &Session) -> Vec<(&'static str, &'static str, String, String, [u8; 3])> {
    crate::routing::Carrier::ALL
        .into_iter()
        .map(|c| {
            let category = c.category();
            let name = s.model.default_type(category).unwrap().to_string();
            let systems = s.model.systems(c);
            let (system, colour) = systems.iter().find_map(|(n, x)| Some((n.clone(), x.colour?))).unwrap();
            (crate::commands::command_of(category), category, name, system, colour)
        })
        .collect()
}

#[test]
fn runs_and_their_fittings_are_drawn_in_their_types_system_colour_under_every_override() {
    use crate::render::Rgb;
    let fresh = Session::new();
    for (command, category, name, system, colour) in coloured(&fresh) {
        let mut s = Session::new();
        run(&mut s, "type", json!({"category": category, "name": name, "system": system}));
        let made = ids(&run(&mut s, command, json!({"points": [[0, 0], [2000, 0], [2000, 1500]], "offset": 500, "type": name})));
        let v = level(&s);
        let elbow = s.model.elements.iter().find(|(_, e)| matches!(e, crate::model::Element::Component(_))).map(|(id, _)| *id);
        assert!(elbow.is_some(), "{category}: its turn has a fitting");
        let lines = |s: &Session, id: Id| -> Vec<Rgb> {
            drawn(&plan(s), id).iter().filter_map(|(p, _)| if let Prim::Line { color, .. } = p { Some(*color) } else { None }).collect()
        };
        let of = Rgb(colour[0], colour[1], colour[2]);
        for id in made.iter().copied().chain(elbow) {
            let seen = lines(&s, id);
            assert!(!seen.is_empty() && seen.iter().all(|c| *c == of), "{category}, {system}: {seen:?} for {of:?}");
        }
        // In 3D too.
        let solids = crate::view3d::solids(&s.model);
        assert!(solids.iter().filter(|x| x.owner() == made[0]).all(|x| x.color() == of), "{category} in 3D");
        // The view's own colour for the category, or the element, wins.
        run(&mut s, "graphics", json!({"view": v, "categories": {category: {"projection": {"color": [1, 2, 3]}}}}));
        assert!(lines(&s, made[0]).iter().all(|c| *c == Rgb(1, 2, 3)), "{category}: {:?}", lines(&s, made[0]));
        run(&mut s, "graphics", json!({"view": v, "elements": {made[1].to_string(): {"projection": {"color": [9, 8, 7]}}}}));
        assert!(lines(&s, made[1]).iter().all(|c| *c == Rgb(9, 8, 7)), "{category}: {:?}", lines(&s, made[1]));
    }
}

#[test]
fn a_section_draws_what_it_sees_past_its_line_in_the_systems_colour_too() {
    let mut s = Session::new();
    let made: Vec<Id> = [("pipe", 500), ("duct", 1200), ("cable_tray", 1900), ("conduit", 2500)]
        .into_iter()
        .map(|(command, offset)| ids(&run(&mut s, command, json!({"points": [[0, 2000], [3000, 2000]], "offset": offset})))[0])
        .collect();
    let v = run(&mut s, "section", json!({"name": "S", "start": [-500, 0], "end": [4000, 0], "depth": 5000}))["id"].as_u64().unwrap();
    for detail in ["coarse", "medium", "fine"] {
        run(&mut s, "detail", json!({"view": v, "detail": detail}));
        let view = crate::render::section_fit(&s.model, v, 900, 700);
        let picture = crate::render::section_picture(&s.model, v, view, &[]).unwrap();
        let inked: std::collections::BTreeSet<[u8; 3]> =
            picture.rgba.chunks(4).map(|c| [c[0], c[1], c[2]]).filter(|c| *c != [255; 3]).collect();
        let systems: std::collections::BTreeSet<[u8; 3]> = made.iter().filter_map(|id| s.model.system_colour_of(*id)).collect();
        assert!(systems.len() > 1);
        assert_eq!(inked, systems, "at {detail}");
    }
    // The view's own colour for a category wins.
    run(&mut s, "graphics", json!({"view": v, "categories": {"duct": {"projection": {"color": [1, 2, 3]}}}}));
    let view = crate::render::section_fit(&s.model, v, 900, 700);
    let picture = crate::render::section_picture(&s.model, v, view, &[]).unwrap();
    assert!(picture.rgba.chunks(4).any(|c| c[..3] == [1, 2, 3]));
}

/// How much the triangles of `id` seen in 3D at `detail` hold, mm³, and how many solids they are.
fn held(s: &mut Session, id: Id, to: &str) -> (f64, usize) {
    run(s, "detail", json!({"view": "{3D}", "detail": to}));
    let look = crate::graphics::Look::of_3d(&s.model);
    let all = crate::view3d::solids(&s.model);
    let mut tris = Vec::new();
    let mut n = 0;
    for x in all.iter().filter(|x| x.owner() == id && look.forms_show(x.vis(), false)) {
        n += 1;
        x.tris(&mut tris);
    }
    let volume: f64 = tris.iter().map(|t| crate::view3d::dot(t.p[0], crate::view3d::cross(t.p[1], t.p[2])) / 6.0).sum();
    (volume.abs(), n)
}

#[test]
fn a_pipe_a_duct_and_a_conduit_are_hollow_at_fine_and_solid_at_medium() {
    for (command, category) in [("pipe", "pipe"), ("duct", "duct"), ("conduit", "conduit")] {
        let mut s = Session::new();
        let id = ids(&run(&mut s, command, json!({"points": [[0, 0], [3000, 0]], "offset": 500})))[0];
        let g = s.model.run_geom(s.model.elements.get(id).unwrap()).unwrap();
        let section = if g.round { std::f64::consts::PI / 4.0 * g.width * g.width } else { g.width * g.depth };
        let (solid, _) = held(&mut s, id, "medium");
        assert!((solid / (section * 3000.0) - 1.0).abs() < 0.05, "{category} at Medium: {solid} of {}", section * 3000.0);
        let (hollow, _) = held(&mut s, id, "fine");
        assert!(hollow > 0.0 && hollow < 0.6 * solid, "{category} at Fine: {hollow} of {solid}");
    }
}

#[test]
fn a_cable_tray_is_a_ladder_at_fine_a_box_at_medium_and_a_line_at_coarse() {
    let mut s = Session::new();
    let p = json!({"points": [[0, 0], [3000, 0]], "type": "Ladder Tray", "size": {"width": 300, "depth": 100}, "offset": 500});
    let id = ids(&run(&mut s, "cable_tray", p))[0];
    let (fine, parts) = held(&mut s, id, "fine");
    let (box_, one) = held(&mut s, id, "medium");
    assert!((box_ - 300.0 * 100.0 * 3000.0).abs() < 1.0 && one == 1, "a box at Medium: {box_}, {one}");
    assert!(parts > 5 && fine < 0.2 * box_, "two sides and rungs at Fine: {parts} parts, {fine}");
    assert_eq!(held(&mut s, id, "coarse").1, 0, "no solid at Coarse");
    let e = s.model.elements.get(id).unwrap();
    assert_eq!(crate::routing::shape::lines(&s.model, id, e).len(), 1, "a line there");
}

#[test]
fn insulation_is_a_shell_round_a_pipe_and_a_duct_and_their_fittings_and_hides_apart() {
    for (command, category, sub) in [("pipe", "pipe", "pipeinsulation"), ("duct", "duct", "ductinsulation")] {
        let mut s = Session::new();
        let name = s.model.default_type(category).unwrap().to_string();
        let made = ids(&run(&mut s, command, json!({"points": [[0, 0], [3000, 0], [3000, 2000]], "offset": 900})));
        let v = level(&s);
        let bare = held(&mut s, made[0], "medium").0;
        let shells = |s: &Session| {
            let look = crate::graphics::Look::of_3d(&s.model);
            let mut of: Vec<Id> = crate::view3d::solids(&s.model)
                .iter()
                .filter(|x| crate::family::visibility::insulation(x.vis()).is_some() && look.forms_show(x.vis(), false))
                .map(|x| x.owner())
                .collect();
            of.sort_unstable();
            of.dedup();
            of.len()
        };
        assert_eq!(shells(&s), 0, "{category}: none by default");
        run(&mut s, "type", json!({"category": category, "name": name, "insulation": {"thickness": 50, "material": ""}}));
        assert_eq!(shells(&s), 3, "{category}: two runs and their elbow");
        assert!(held(&mut s, made[0], "medium").0 > 1.2 * bare, "{category}: thicker");
        let in_plan = |s: &Session| drawn(&plan(s), made[0]).iter().filter(|(_, x)| *x == Some(sub)).count();
        detail(&mut s, "fine");
        assert!(in_plan(&s) > 0, "{category}: its lines in plan");
        run(&mut s, "graphics", json!({"view": v, "hide": [sub]}));
        assert_eq!(in_plan(&s), 0, "{category}: hidden apart");
        run(&mut s, "graphics", json!({"view": "{3D}", "hide": [sub]}));
        assert_eq!(shells(&s), 0, "{category}: in 3D too");
        // A schedule says it, and too thick a one or one of no material the project has is refused.
        assert_eq!(crate::schedule::field_text(&s.model, made[0], "Insulation Thickness").as_deref(), Some("50"), "{category}");
        for bad in [json!({"thickness": 1e9}), json!({"thickness": -5}), json!({"thickness": 10, "material": "Unobtainium"})] {
            assert!(s.execute("type", &json!({"category": category, "name": name, "insulation": bad})).is_err(), "{bad}");
        }
    }
    let mut s = Session::new();
    let e = s
        .execute("type", &json!({"category": "conduit", "name": s.model.default_type("conduit").unwrap(), "insulation": {"thickness": 5}}));
    assert!(e.unwrap_err().contains("insulation"), "only a pipe and a duct");
}

#[test]
fn a_pipes_slope_arrow_is_its_own_to_show() {
    let mut s = Session::new();
    let id = ids(&run(&mut s, "pipe", json!({"points": [[0, 0], [4000, 0]], "offset": 500, "slope": 2})))[0];
    let arrows = |s: &Session| drawn(&plan(s), id).iter().filter(|(_, x)| *x == Some("pipeslope")).count();
    assert!(arrows(&s) > 0);
    run(&mut s, "modify", json!({"id": id, "slope_arrow": false}));
    assert_eq!(arrows(&s), 0);
    run(&mut s, "modify", json!({"id": id, "slope_arrow": true}));
    assert!(arrows(&s) > 0);
}

#[test]
fn every_type_of_every_carrier_has_the_standard_fittings_and_joins_with_them() {
    let s = Session::new();
    for c in crate::routing::Carrier::ALL {
        for (name, t) in &s.model.types.runs[c.category()] {
            let p = t.routing.as_ref().unwrap_or_else(|| panic!("{} {name} has no fittings", c.category()));
            assert!(!p.elbow.is_empty() && !p.junction.is_empty() && !p.cross.is_empty() && !p.cap.is_empty(), "{} {name}", c.category());
            assert!(!p.transition.is_empty() && !p.union.is_empty(), "{} {name}", c.category());
            assert!(!t.system.is_empty(), "{} {name} is of no system", c.category());
        }
    }
}

/// A copied tee is as the one it was copied from, whichever GUIDs its runs got: solved again, the way a fitting stands is kept.
#[test]
fn a_copied_tee_stands_as_its_original() {
    for _ in 0..6 {
        let mut s = Session::new();
        let mut of = ids(&run(&mut s, "pipe", json!({"points": [[0, 0], [2000, 0]], "type": "PVC Water", "size": 50, "offset": 500})));
        of.extend(ids(&run(&mut s, "pipe", json!({"points": [[1000, 0], [1000, 1000]], "type": "PVC Water", "size": 50, "offset": 500}))));
        let all: Vec<Id> = s
            .model
            .elements
            .iter()
            .filter(|(_, e)| matches!(e.category(), "pipe") || matches!(e, crate::model::Element::Component(_)))
            .map(|(id, _)| *id)
            .collect();
        run(&mut s, "copy", json!({"ids": all, "by": [0, 3000]}));
        let n = s.model.elements.values().filter(|e| matches!(e, crate::model::Element::Component(_))).count();
        assert_eq!(n, 2, "copied once");
        let pipes: Vec<Id> = s.model.elements.iter().filter(|(_, e)| e.category() == "pipe").map(|(id, _)| *id).collect();
        run(&mut s, "fittings", json!({"ids": pipes}));
        let tees: Vec<(f64, bool)> = s
            .model
            .elements
            .values()
            .filter_map(|e| {
                if let crate::model::Element::Component(c) = e { Some(((c.angle * 10.0).round() / 10.0, c.mirrored)) } else { None }
            })
            .collect();
        assert_eq!(tees.len(), 2, "{tees:?}");
        assert_eq!(tees[0], tees[1], "the copy turned round");
        // Alone, a copied tee is no longer the original's.
        let tee = *all.iter().find(|id| matches!(s.model.elements.get(**id), Some(crate::model::Element::Component(_)))).unwrap();
        run(&mut s, "copy", json!({"ids": [tee], "by": [0, 9000]}));
        // Pasted, it is as copied with its runs.
        run(&mut s, "copy_to_clipboard", json!({"ids": all}));
        let v = level(&s);
        run(&mut s, "paste", json!({"view": v, "at": [0, -9000]}));
        let mut at: Vec<_> = Vec::new();
        for e in s.model.elements.values() {
            if let crate::model::Element::Component(c) = e {
                at.push((c.at.0.round() as i64, c.at.1.round() as i64));
            }
        }
        let n = at.len();
        at.sort_unstable();
        at.dedup();
        assert_eq!((n, at.len()), (4, 4), "one fitting at each joint: {at:?}");
    }
}

/// The pictures looked at by hand: `BIMCRAFT_LOOK=<folder> cargo test look_at`.
#[test]
fn look_at() {
    let Ok(dir) = std::env::var("BIMCRAFT_LOOK") else { return };
    let mut s = Session::new();
    let v = level(&s);
    run(&mut s, "pipe", json!({"points": [[0, 0, 500], [1500, 0, 500], [3000, 0, 300]], "type": "PVC Water", "size": 110}));
    run(&mut s, "pipe", json!({"points": [[0, 700, 500], [1500, 700, 500], [1500, 1900, 380]], "type": "PVC Water", "size": 110}));
    run(&mut s, "pipe", json!({"points": [[2200, 700, 500], [2200, 700, 900], [3600, 700, 700]], "type": "PVC Water", "size": 110}));
    run(&mut s, "type", json!({"category": "duct", "name": "Rectangular Duct", "insulation": {"thickness": 50, "material": ""}}));
    run(
        &mut s,
        "duct",
        json!({"points": [[0, 2600], [3000, 2600], [3000, 4200]], "type": "Rectangular Duct", "size": {"width": 400, "depth": 200}, "offset": 600}),
    );
    run(
        &mut s,
        "cable_tray",
        json!({"points": [[4500, 0], [6500, 0], [6500, 2000]], "type": "Ladder Tray", "size": {"width": 300, "depth": 100}, "offset": 600}),
    );
    run(
        &mut s,
        "cable_tray",
        json!({"points": [[4500, 1000, 600], [5500, 1000, 600], [5500, 1000, 1100]], "type": "Perforated 300 x 100"}),
    );
    run(&mut s, "conduit", json!({"points": [[4500, 3000], [5500, 3000], [5500, 4000]], "type": "PVC 32", "offset": 600}));
    let view = View { angle: 0.0, scale: 0.22, cx: 3300.0, cy: 2000.0, width: 1700, height: 1100 };
    for d in ["coarse", "medium", "fine"] {
        detail(&mut s, d);
        std::fs::write(format!("{dir}/plan-{d}.png"), png(&draw(&s.model, v, view)).unwrap()).unwrap();
        run(&mut s, "detail", json!({"view": "{3D}", "detail": d}));
        run(&mut s, "export", json!({"path": format!("{dir}/3d-{d}.png"), "format": "png", "view": "{3D}", "page": {"dpi": 300}}));
    }
}
