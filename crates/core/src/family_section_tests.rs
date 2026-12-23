//! Sections cut family forms (ROADMAP 0.8): where a section's line passes through a form of a family whose category is
//! built into the building (a generic model, casework, a door, a window), the cut is poché in the form's own shape, a hole
//! in it left open; furniture and fixtures are shown beyond the line and never cut, as before.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::Id;
use crate::render::{self, POCHE, Prim};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn id_of(v: Value) -> Id {
    v["id"].as_u64().unwrap()
}

fn pixel(png: &[u8], (x, y): (f32, f32)) -> (u8, u8, u8) {
    let pm = tiny_skia::Pixmap::decode_png(png).unwrap();
    let c = pm.pixel(x as u32, y as u32).unwrap();
    (c.red(), c.green(), c.blue())
}

/// The section `sec`'s drawing at a fitted view, and whether element `id` is filled at (along, up) mm in it: a point inside
/// an odd number of its fills' rings, as the fill is drawn.
fn filled(s: &Session, sec: Id, id: Id) -> impl Fn(f64, f64) -> bool + use<> {
    let view = render::section_fit(&s.model, sec, 1000, 800);
    let d = render::section(&s.model, sec, view);
    let rings: Vec<Vec<P2>> = d
        .prims
        .iter()
        .zip(&d.owners)
        .filter(|(_, o)| **o == Some(id))
        .flat_map(|(p, _)| match p {
            Prim::Fill { rings, .. } => rings.iter().map(|r| r.iter().map(|q| view.mm(*q)).collect()).collect(),
            _ => Vec::new(),
        })
        .collect();
    move |along, up| rings.iter().any(|r| crate::geom::contains(r, P2(along, up)))
}

/// A generic model 1000 square in plan and 500 tall at (0, 0), with a 600 square hole down through it: a frame lying flat.
fn flat_frame(s: &mut Session, category: &str) -> Id {
    run(
        s,
        "family",
        json!({"name": "Frame", "category": category, "types": {"A": {}}, "forms": [
            {"profile": [[0, 0], [1000, 0], [1000, 1000], [0, 1000]], "to": 500},
            {"void": true, "profile": [[200, 200], [800, 200], [800, 800], [200, 800]], "from": -10, "to": 510}
        ]}),
    );
    id_of(run(s, "component", json!({"family": "Frame", "at": [0, 0]})))
}

#[test]
fn a_section_cuts_a_generic_models_forms_in_their_own_shape() {
    let mut s = Session::new();
    let id = flat_frame(&mut s, "generic");
    // Across the frame's middle, looking north, from x = -500: the two sides cut, the hole between them open.
    let sec = id_of(run(&mut s, "section", json!({"start": [-500, 500], "end": [1500, 500]})));
    let at = filled(&s, sec, id);
    assert!(at(600.0, 250.0), "the west side, cut");
    assert!(at(1400.0, 250.0), "the east side, cut");
    assert!(!at(1000.0, 250.0), "the hole between them");
    assert!(!at(600.0, 600.0), "over its top");
    let view = render::section_fit(&s.model, sec, 1000, 800);
    let png = render::section_png(&s.model, sec, view).unwrap();
    assert_eq!(pixel(&png, view.px(P2(600.0, 250.0))), (POCHE.0, POCHE.1, POCHE.2), "poché");
    // A line that misses it cuts nothing.
    let past = id_of(run(&mut s, "section", json!({"start": [-500, 1500], "end": [1500, 1500]})));
    assert!(!filled(&s, past, id)(1000.0, 250.0));
}

#[test]
fn a_hole_inside_a_form_is_left_open_where_the_line_passes_through_it() {
    let mut s = Session::new();
    // A box 1000 square and tall with a closed cavity 600 wide and tall in its middle, nowhere open to the outside.
    run(
        &mut s,
        "family",
        json!({"name": "Hollow", "category": "generic", "types": {"A": {}}, "forms": [
            {"profile": [[0, 0], [1000, 0], [1000, 1000], [0, 1000]], "to": 1000},
            {"void": true, "profile": [[200, 200], [800, 200], [800, 800], [200, 800]], "from": 200, "to": 800}
        ]}),
    );
    let id = id_of(run(&mut s, "component", json!({"family": "Hollow", "at": [0, 0]})));
    let sec = id_of(run(&mut s, "section", json!({"start": [0, 500], "end": [1000, 500]})));
    let at = filled(&s, sec, id);
    assert!(at(100.0, 500.0) && at(900.0, 500.0) && at(500.0, 100.0) && at(500.0, 900.0), "round the cavity");
    assert!(!at(500.0, 500.0), "the cavity, open");
}

#[test]
fn furniture_is_shown_beyond_a_section_and_never_cut() {
    let mut s = Session::new();
    let id = flat_frame(&mut s, "furniture");
    let sec = id_of(run(&mut s, "section", json!({"start": [-500, 500], "end": [1500, 500]})));
    assert!(!filled(&s, sec, id)(600.0, 250.0), "furniture isn't cut");
    // Made a generic model, the same frame is.
    let mut s2 = Session::new();
    let generic = flat_frame(&mut s2, "generic");
    let sec2 = id_of(run(&mut s2, "section", json!({"start": [-500, 500], "end": [1500, 500]})));
    assert!(filled(&s2, sec2, generic)(600.0, 250.0));
}

#[test]
fn a_section_through_a_family_window_cuts_its_frame() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]]}));
    let family = s.model.families.iter().find(|(_, f)| f.category == crate::family::Category::Window).map(|(n, _)| n.clone()).unwrap();
    let window = id_of(run(&mut s, "window", json!({"at": [3000, 0], "family": family})));
    // Across the wall through the window's middle, looking east.
    let sec = id_of(run(&mut s, "section", json!({"start": [3000, -1500], "end": [3000, 1500]})));
    let view = render::section_fit(&s.model, sec, 1000, 800);
    let d = render::section(&s.model, sec, view);
    let cut = d.prims.iter().zip(&d.owners).any(|(p, o)| *o == Some(window) && matches!(p, Prim::Fill { .. }));
    assert!(cut, "the window's forms are cut where the line passes through them");
}

/// The rings element `id` fills in section `sec` drawn through `view`, mm.
fn fills(s: &Session, sec: Id, id: Id, view: render::View) -> Vec<Vec<P2>> {
    let d = render::section(&s.model, sec, view);
    d.prims
        .iter()
        .zip(&d.owners)
        .filter(|(_, o)| **o == Some(id))
        .flat_map(|(p, _)| match p {
            Prim::Fill { rings, .. } => rings.iter().map(|r| r.iter().map(|q| view.mm(*q)).collect()).collect(),
            _ => Vec::new(),
        })
        .collect()
}

/// The middle of the box round `rings`, and half its width and its height.
fn middle(rings: &[Vec<P2>]) -> (P2, P2) {
    let (lo, hi) =
        rings.iter().flatten().fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), q| {
            (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1)))
        });
    ((lo + hi) * 0.5, (hi - lo) * 0.5)
}

/// A generic model of `forms`, named `name`, and a copy of it at the origin.
fn generic(s: &mut Session, name: &str, forms: Value) -> Id {
    run(s, "family", json!({"name": name, "category": "generic", "types": {"A": {}}, "forms": forms}));
    id_of(run(s, "component", json!({"family": name, "at": [0, 0]})))
}

#[test]
fn a_section_cuts_a_round_form_from_its_recipe_its_circle_within_a_quarter_pixel() {
    let mut s = Session::new();
    // A pipe of radius 150 lying along the family's x, 2 m long.
    let pipe = json!([{"host": {"plane": crate::family::CENTER_LEFT_RIGHT}, "sketch": [{"centre": [0, 500], "radius": 150}],
                       "from": -1000, "to": 1000}]);
    let id = generic(&mut s, "Pipe", pipe);
    // Across it, square to it: a circle.
    let sec = id_of(run(&mut s, "section", json!({"start": [300, -1000], "end": [300, 1000]})));
    let fit = render::section_fit(&s.model, sec, 800, 600);
    let rings = fills(&s, sec, id, fit);
    let (c, half) = middle(&rings);
    let view = render::View { scale: fit.scale * 8.0, cx: c.0, cy: c.1, ..fit };
    let rings = fills(&s, sec, id, view);
    let (c, half) = (middle(&rings).0, half);
    assert!((half.0 - 150.0).abs() < 2.0 && (half.1 - 150.0).abs() < 2.0, "{half:?}");
    // Every corner on the circle, every side within a quarter pixel of it (the default 32 chords a turn stray 0.72 mm).
    let sag = 0.25 / view.scale;
    let ring = rings.iter().max_by_key(|r| r.len()).unwrap();
    assert!(ring.len() as f64 >= std::f64::consts::PI / (1.0 - sag / 150.0).acos() - 1.0, "{} corners", ring.len());
    for (a, b) in crate::geom::ring_edges(ring) {
        let (r, mid) = (a.dist(c), ((a + b) * 0.5).dist(c));
        assert!((r - 150.0).abs() < 1e-3 && mid > 150.0 - sag - 1e-3, "a corner {r} out, a side's middle {mid}");
    }
    // Drawn from its mesh, refined at this zoom to about half a pixel, the same cut has corners on the circle too, but its
    // sides stray further than a quarter pixel.
    let meshed = crate::component_geometry::meshed(|| fills(&s, sec, id, view));
    let ring = meshed.iter().max_by_key(|r| r.len()).unwrap();
    let worst = crate::geom::ring_edges(ring).map(|(a, b)| 150.0 - ((a + b) * 0.5).dist(c)).fold(0.0, f64::max);
    assert!(worst > sag, "{worst} vs {sag}");
}

#[test]
fn a_form_with_no_exact_solid_is_cut_from_its_mesh_as_before() {
    let mut s = Session::new();
    // A Blend, square to round: no exact solid. And beside it, a box cut by a Blend void, which has none either.
    let blend = json!([{"sketch": [{"start": [0, 0], "end": [600, 0]}, {"start": [600, 0], "end": [600, 600]},
                                   {"start": [600, 600], "end": [0, 600]}, {"start": [0, 600], "end": [0, 0]}],
                        "top": [{"centre": [300, 300], "radius": 200}], "from": 0, "to": 900},
                       {"profile": [[1000, 0], [1600, 0], [1600, 600], [1000, 600]], "to": 900},
                       {"void": true, "sketch": [{"start": [1100, 100], "end": [1500, 100]}, {"start": [1500, 100], "end": [1500, 500]},
                                                 {"start": [1500, 500], "end": [1100, 500]}, {"start": [1100, 500], "end": [1100, 100]}],
                        "top": [{"centre": [1300, 300], "radius": 100}], "from": 400, "to": 1000}]);
    let id = generic(&mut s, "Blended", blend);
    let sec = id_of(run(&mut s, "section", json!({"start": [-500, 310], "end": [2000, 310]})));
    let view = render::section_fit(&s.model, sec, 800, 600);
    let rings = fills(&s, sec, id, view);
    assert!(!rings.is_empty());
    assert_eq!(rings, crate::component_geometry::meshed(|| fills(&s, sec, id, view)));
}

/// The cut lines component `id` draws in its family's plan of level `level` through `view`, mm.
fn plan_cut_lines(s: &Session, level: Id, id: Id, view: render::View) -> Vec<Vec<P2>> {
    let d = render::family_plan(&s.model, level, view, None);
    (0..d.prims.len())
        .filter(|i| d.owners[*i] == Some(id) && d.parts[*i] == render::Part::Cut)
        .filter_map(|i| match &d.prims[i] {
            Prim::Line { pts, .. } => Some(pts.iter().map(|q| view.mm(*q)).collect()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_family_plan_cuts_a_round_form_from_its_recipe_and_a_bite_taken_of_it_as_what_is_left() {
    let mut s = Session::new();
    // A column of radius 200, 2 m tall, a bite out of one side from 1 m up.
    let column = json!([{"sketch": [{"centre": [0, 0], "radius": 200}], "from": 0, "to": 2000},
                        {"void": true, "profile": [[100, -50], [300, -50], [300, 50], [100, 50]], "from": 1000, "to": 2100}]);
    let id = generic(&mut s, "Column", column);
    let level = s.model.elements.iter().find_map(|(id, e)| matches!(e, crate::model::Element::Level(_)).then_some(*id)).unwrap();
    let view = render::View { scale: 2.0, cx: 0.0, cy: 0.0, width: 1000, height: 1000, angle: 0.0 };
    let sag = 0.25 / view.scale;
    let lines = plan_cut_lines(&s, level, id, view);
    assert!(!lines.is_empty(), "the plane at the cut height cuts it");
    // Round where the bite isn't: each corner and each side's middle within a quarter pixel inside the circle. (Where the
    // bite's sides, carried on, split the circle's sides, a corner falls on a side rather than on the circle.)
    let mut round = 0;
    for line in &lines {
        for w in line.windows(2) {
            let (a, b) = (w[0], w[1]);
            if a.0 > 100.0 - 1e-3 && b.0 > 100.0 - 1e-3 {
                continue;
            }
            for q in [a, (a + b) * 0.5] {
                let r = q.dist(P2(0.0, 0.0));
                assert!(r < 200.0 + 1e-3 && r > 200.0 - sag - 1e-3, "{q:?} is {r} out");
            }
            round += 1;
        }
    }
    // Two thirds of the circle lie west of x = 100.
    assert!(round as f64 >= 0.9 * 2.0 / 3.0 * std::f64::consts::PI / (1.0 - sag / 200.0).acos(), "{round} sides");
    // The bite's sides are drawn, and nothing across where it took the circle away.
    let near = |q: P2| lines.iter().flat_map(|l| l.windows(2)).any(|w| crate::geom::dist_to_segment(q, w[0], w[1]) < 0.5);
    assert!(near(P2(150.0, 50.0)) && near(P2(150.0, -50.0)) && near(P2(100.0, 0.0)), "the bite's sides");
    assert!(!near(P2(200.0, 0.0)), "the circle where the bite took it");
}

/// A family of an extrusion and a Blend: in a section and in its plan, the extrusion is cut from its recipe and the Blend from
/// its mesh, each piece paired with its own; the Blend's rings are the mesh's, to the bit.
#[test]
fn a_component_of_exact_and_mesh_pieces_cuts_each_its_own_way() {
    let mut s = Session::new();
    let rect = |x0: f64, y0: f64, x1: f64, y1: f64| {
        json!([{"start": [x0, y0], "end": [x1, y0]}, {"start": [x1, y0], "end": [x1, y1]},
               {"start": [x1, y1], "end": [x0, y1]}, {"start": [x0, y1], "end": [x0, y0]}])
    };
    // A Blend first, then a column of radius 200 round (300, 300): the exact piece comes second, after a mesh one.
    let forms = json!([{"sketch": rect(1000.0, 0.0, 1600.0, 600.0), "top": [{"centre": [1300, 300], "radius": 200}], "from": 0, "to": 2000},
                       {"sketch": [{"centre": [300, 300], "radius": 200}], "from": 0, "to": 2000}]);
    let id = generic(&mut s, "Mixed", forms);
    // A section across both, 10 off the column's middle.
    let sec = id_of(run(&mut s, "section", json!({"start": [-500, 310], "end": [2500, 310]})));
    let view = render::section_fit(&s.model, sec, 1000, 800);
    let (exact, mesh) = (fills(&s, sec, id, view), crate::component_geometry::meshed(|| fills(&s, sec, id, view)));
    let beyond = |rings: &[Vec<P2>]| -> Vec<Vec<P2>> { rings.iter().filter(|r| r.iter().all(|q| q.0 > 1400.0)).cloned().collect() };
    assert!(!beyond(&mesh).is_empty());
    assert_eq!(beyond(&exact), beyond(&mesh), "the Blend's cut is its mesh's");
    // The column's, along the section from x = -500: as wide as the circle is 10 off its middle.
    let column: Vec<Vec<P2>> = exact.iter().filter(|r| r.iter().all(|q| q.0 < 1400.0)).cloned().collect();
    let (_, half) = middle(&column);
    let truth = (200.0f64 * 200.0 - 10.0 * 10.0).sqrt();
    assert!((half.0 - truth).abs() < 0.01, "{} vs {truth}", half.0);
    // In the family plan: the Blend's cut lines are the mesh's; the column's within a quarter pixel of its circle.
    let level = s.model.elements.iter().find_map(|(id, e)| matches!(e, crate::model::Element::Level(_)).then_some(*id)).unwrap();
    let plan = render::View { scale: 2.0, cx: 800.0, cy: 300.0, width: 4000, height: 1600, angle: 0.0 };
    let (exact, mesh) = (plan_cut_lines(&s, level, id, plan), crate::component_geometry::meshed(|| plan_cut_lines(&s, level, id, plan)));
    let east = |lines: &[Vec<P2>]| -> Vec<Vec<P2>> { lines.iter().filter(|l| l.iter().all(|q| q.0 > 900.0)).cloned().collect() };
    assert!(!east(&mesh).is_empty());
    assert_eq!(east(&exact), east(&mesh));
    let sag = 0.25 / plan.scale;
    for q in exact.iter().filter(|l| l.iter().all(|q| q.0 < 900.0)).flatten() {
        let r = q.dist(P2(300.0, 300.0));
        assert!(r < 200.0 + 1e-3 && r > 200.0 - sag - 1e-3, "{q:?} is {r} out");
    }
}

/// A rod lying at the plan's cut height, turned about its axis there: cut through its axis, its two halves meet along it, and
/// the plan outlines their union, with no line along the axis.
#[test]
fn a_family_plan_through_a_lying_rods_axis_draws_no_line_along_it() {
    let mut s = Session::new();
    let front = crate::family::CENTER_FRONT_BACK;
    // On Center (Front/Back): x across, z up. Radius 50 against an axis along x at 1200, the plan's cut height.
    let rod = json!([{"host": {"plane": front}, "sketch": [{"start": [0, 1200], "end": [800, 1200]}, {"start": [800, 1200], "end": [800, 1250]},
                                                         {"start": [800, 1250], "end": [0, 1250]}, {"start": [0, 1250], "end": [0, 1200]},
                                                         {"start": [0, 1200], "end": [1, 1200], "axis": true}],
                      "from": 0, "to": 360}]);
    let id = generic(&mut s, "Rod", rod);
    let level = s.model.elements.iter().find_map(|(id, e)| matches!(e, crate::model::Element::Level(_)).then_some(*id)).unwrap();
    let view = render::View { scale: 1.0, cx: 400.0, cy: 0.0, width: 1200, height: 400, angle: 0.0 };
    let lines = plan_cut_lines(&s, level, id, view);
    let near = |q: P2| lines.iter().flat_map(|l| l.windows(2)).any(|w| crate::geom::dist_to_segment(q, w[0], w[1]) < 0.5);
    assert!(near(P2(400.0, 50.0)) && near(P2(400.0, -50.0)), "its sides: {lines:?}");
    assert!(!near(P2(400.0, 0.0)), "a line along its axis");
}

/// The exact solids are built once a shape: drawn again, for a mirrored copy, and after an edit of something else, not
/// again; after an edit of its family, again.
#[test]
fn a_shapes_exact_solids_are_built_once_and_again_after_its_family_changes() {
    let mut s = Session::new();
    let column = json!([{"sketch": [{"centre": [0, 0], "radius": 200}], "from": 0, "to": 2000}]);
    generic(&mut s, "Column", column);
    let sec = id_of(run(&mut s, "section", json!({"start": [-1000, 10], "end": [4000, 10]})));
    let draw = |s: &Session| {
        let before = crate::component_geometry::exact_builds();
        render::section(&s.model, sec, render::section_fit(&s.model, sec, 800, 600));
        crate::component_geometry::exact_builds() - before
    };
    assert_eq!(draw(&s), 1, "the first drawing builds it");
    assert_eq!(draw(&s), 0, "drawn again");
    run(&mut s, "component", json!({"family": "Column", "at": [2000, 0], "mirrored": true}));
    assert_eq!(draw(&s), 0, "a mirrored copy shares it");
    run(&mut s, "family", json!({"name": "Column", "forms": [{"sketch": [{"centre": [0, 0], "radius": 250}], "from": 0, "to": 2000}]}));
    assert_eq!(draw(&s), 1, "its family changed");
    // A family with nothing to cut exactly builds nothing.
    run(
        &mut s,
        "family",
        json!({"name": "Column", "forms": [{"sketch": [{"start": [-200, -200], "end": [200, -200]},
        {"start": [200, -200], "end": [200, 200]}, {"start": [200, 200], "end": [-200, 200]}, {"start": [-200, 200], "end": [-200, -200]}],
        "top": [{"centre": [0, 0], "radius": 100}], "from": 0, "to": 2000}]}),
    );
    assert_eq!(draw(&s), 0, "a Blend has no exact solid to build");
}

/// Times plans' and sections' regeneration, exact against mesh, on synthetic models: run with `--ignored --nocapture`.
#[test]
#[ignore = "times drawings: run alone, --ignored --nocapture"]
fn time_exact_cuts_against_mesh_cuts() {
    use crate::family::CENTER_LEFT_RIGHT;
    let rect = |x0: f64, y0: f64, x1: f64, y1: f64| {
        json!([{"start": [x0, y0], "end": [x1, y0]}, {"start": [x1, y0], "end": [x1, y1]},
               {"start": [x1, y1], "end": [x0, y1]}, {"start": [x0, y1], "end": [x0, y0]}])
    };
    // Each model: its family's forms (`W`, an instance parameter, so copies come in 20 shapes), and how many copies.
    let models: Vec<(&str, Value)> = vec![
        (
            "panels: slot, hole through, blind void",
            json!([{"sketch": [{"start": [0, -100], "end": ["W", -100]}, {"start": ["W", -100], "end": ["W", 100], "turn": 180},
                                {"start": ["W", 100], "end": [0, 100]}, {"start": [0, 100], "end": [0, -100], "turn": 180}],
                    "from": 0, "to": 1500},
                   {"void": true, "sketch": [{"centre": [100, 0], "radius": 40}], "from": -10, "to": 1510},
                   {"void": true, "sketch": [{"centre": ["W - 100", 0], "radius": 40}], "from": 800, "to": 1510}]),
        ),
        (
            "posts: base, part-turn revolve with an arc",
            json!([{"profile": [[-150, -150], [150, -150], [150, 150], [-150, 150]], "to": 200},
                   {"sketch": [{"start": [20, 200], "end": ["W / 4", 200]}, {"start": ["W / 4", 200], "end": ["W / 4", 1400], "turn": 40},
                               {"start": ["W / 4", 1400], "end": [20, 1400]}, {"start": [20, 1400], "end": [20, 200]},
                               {"start": [0, 0], "end": [0, 1], "axis": true}],
                    "host": {"plane": CENTER_LEFT_RIGHT}, "from": 0, "to": 300}]),
        ),
        (
            "mixed: a box, a pipe and a blend (mesh)",
            json!([{"sketch": rect(0.0, 0.0, 600.0, 400.0), "from": 0, "to": 900},
                   {"host": {"plane": CENTER_LEFT_RIGHT}, "sketch": [{"centre": [200, 1100], "radius": 80}], "from": -100, "to": "W"},
                   {"sketch": rect(0.0, 0.0, 300.0, 300.0), "top": [{"centre": [150, 150], "radius": 100}], "from": 900, "to": 1600}]),
        ),
    ];
    let build = |forms: &Value| {
        let mut s = Session::new();
        run(
            &mut s,
            "family",
            json!({"name": "Bench", "category": "generic", "parameters": [{"name": "W", "value": 600, "instance": true}],
                                     "types": {"A": {}}, "forms": forms}),
        );
        for k in 0..200 {
            let (x, y) = ((k % 20) as f64 * 1500.0, (k / 20) as f64 * 1500.0);
            run(
                &mut s,
                "component",
                json!({"family": "Bench", "at": [x, y], "angle": (k * 37) % 360,
                                             "params": {"W": 400 + (k % 20) * 25}}),
            );
        }
        let sec = id_of(run(&mut s, "section", json!({"start": [-1000, 6000.37], "end": [31000, 6000.37]})));
        let level = s.model.elements.iter().find_map(|(id, e)| matches!(e, crate::model::Element::Level(_)).then_some(*id)).unwrap();
        (s, sec, level)
    };
    let time = |f: &dyn Fn()| {
        let t = std::time::Instant::now();
        f();
        t.elapsed().as_secs_f64() * 1e3
    };
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    println!("| model | drawing | mesh cold | exact cold | mesh warm | exact warm |");
    println!("|---|---|---|---|---|---|");
    for (name, forms) in &models {
        type Draw = fn(&Session, Id, Id) -> usize;
        let draws: [(&str, Draw); 3] = [
            ("section, fitted", |s, sec, _| render::section(&s.model, sec, render::section_fit(&s.model, sec, 1600, 1000)).prims.len()),
            ("section, 8x in", |s, sec, _| {
                let fit = render::section_fit(&s.model, sec, 1600, 1000);
                render::section(&s.model, sec, render::View { scale: fit.scale * 8.0, ..fit }).prims.len()
            }),
            ("family plan", |s, _, level| {
                let view = render::View { scale: 0.05, cx: 15000.0, cy: 7000.0, width: 1600, height: 1000, angle: 0.0 };
                render::family_plan(&s.model, level, view, None).prims.len()
            }),
        ];
        for (what, draw) in draws {
            let (mut cold, mut warm) = ([Vec::new(), Vec::new()], [Vec::new(), Vec::new()]);
            for _ in 0..3 {
                for (k, exact) in [false, true].into_iter().enumerate() {
                    let (s, sec, level) = build(forms);
                    let run = || {
                        if exact {
                            draw(&s, sec, level);
                        } else {
                            crate::component_geometry::meshed(|| draw(&s, sec, level));
                        }
                    };
                    cold[k].push(time(&run));
                    warm[k].extend((0..3).map(|_| time(&run)));
                }
            }
            let [mc, ec] = cold.map(median);
            let [mw, ew] = warm.map(median);
            println!("| {name} | {what} | {mc:.1} ms | {ec:.1} ms | {mw:.1} ms | {ew:.1} ms |");
        }
    }
    // The cut stage alone, at the default chords: each component the plane crosses (the section's row of 20, or all 200
    // for the plan), cut from its mesh or from its recipe, its exact arcs drawn within 0.1 mm. Cold: its shapes not yet built.
    println!();
    println!("| model | cut | mesh cold | exact cold | mesh warm | exact warm |");
    println!("|---|---|---|---|---|---|");
    for (name, forms) in &models {
        for (what, level) in [("section's row", false), ("plan, 200", true)] {
            let (p, u) = (P2(-1000.0, 6000.37), P2(1.0, 0.0));
            let plane = if level {
                crate::family::exact_cut::Plane { origin: [0.0, 0.0, 1200.0], x: [1.0, 0.0, 0.0], y: [0.0, 1.0, 0.0] }
            } else {
                crate::family::exact_cut::Plane { origin: [p.0, p.1, 0.0], x: [1.0, 0.0, 0.0], y: [0.0, 0.0, 1.0] }
            };
            let cut = |s: &Session, exact: bool| {
                let m = &*s.model;
                let mut components = crate::component_geometry::Components::new(m);
                let mut rings = 0;
                for e in m.elements.values() {
                    let crate::model::Element::Component(c) = e else { continue };
                    if !level && (c.at.1 - 6000.0).abs() > 1.0 {
                        continue;
                    }
                    let ours = if exact { components.exact_cuts(c, &plane) } else { None };
                    let pieces = if ours.as_ref().is_some_and(|x| x.iter().all(|(_, cut)| cut.is_some())) {
                        Vec::new()
                    } else {
                        components.pieces(c)
                    };
                    let count = ours.as_ref().map_or(pieces.len(), Vec::len);
                    for i in 0..count {
                        rings += match ours.as_ref().and_then(|x| x[i].1.as_ref()) {
                            Some(cut) => cut.regions(0.1).len(),
                            None if level => crate::view3d::level_outlines(&pieces[i].tris, 1200.0).len(),
                            None => crate::view3d::slice(&pieces[i].tris, p, u, 40_000.0).map_or(0, |r| r.len()),
                        };
                    }
                }
                rings
            };
            let (mut cold, mut warm) = ([Vec::new(), Vec::new()], [Vec::new(), Vec::new()]);
            for _ in 0..3 {
                for (k, exact) in [false, true].into_iter().enumerate() {
                    let (s, ..) = build(forms);
                    cold[k].push(time(&|| {
                        cut(&s, exact);
                    }));
                    warm[k].extend((0..5).map(|_| {
                        time(&|| {
                            cut(&s, exact);
                        })
                    }));
                }
            }
            let [mc, ec] = cold.map(median);
            let [mw, ew] = warm.map(median);
            println!("| {name} | {what} | {mc:.2} ms | {ec:.2} ms | {mw:.2} ms | {ew:.2} ms |");
        }
    }
}
