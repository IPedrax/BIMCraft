//! A family's symbols on upright planes (`family/elevation.rs`): elevations and sections draw them where they stand, in front of
//! their own element and behind what hides it; plans and 3D never.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::{CENTER_FRONT_BACK, CENTER_LEFT_RIGHT};
use crate::model::{Element, Id};
use crate::render::{self, Rgb, View};
use crate::view3d::Image;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn id_of(v: Value) -> Id {
    v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
}

fn on(g: crate::ids::Guid) -> Value {
    json!({"plane": g.to_string()})
}

/// A panel 1000 wide, 1000 tall and 100 thick round its origin, `Swing` a yes/no parameter, with `symbols`.
fn panel(s: &mut Session, symbols: Value) {
    run(
        s,
        "family",
        json!({"name": "Panel", "category": "generic",
               "parameters": [{"name": "Width", "value": 1000, "instance": true}, {"name": "Swing", "kind": "yesno", "value": true, "instance": true}],
               "types": {"A": {}},
               "forms": [{"profile": [["-Width/2", -50], ["Width/2", -50], ["Width/2", 50], ["-Width/2", 50]], "to": 1000}],
               "symbols": symbols}),
    );
}

/// Its diagonal, from its foot on the left to its head on the right, on Center (Front/Back): inside the panel.
fn diagonal() -> Value {
    json!({"line": [["-Width/2", 0], ["Width/2", 1000]], "host": on(CENTER_FRONT_BACK), "visible": "Swing"})
}

/// The elevation of the building's side `facing`, from 4 m out.
fn look_from(s: &mut Session, facing: &str) -> (Id, View) {
    let (start, end) = match facing {
        "south" => ([-3000, -4000], [3000, -4000]),
        "north" => ([3000, 4000], [-3000, 4000]),
        "east" => ([4000, -3000], [4000, 3000]),
        _ => ([-4000, 3000], [-4000, -3000]),
    };
    let id = id_of(run(s, "elevation", json!({"start": start, "end": end})));
    (id, render::section_fit(&s.model, id, 600, 600))
}

fn picture(s: &Session, (id, view): (Id, View)) -> Image {
    render::section_picture(&s.model, id, view, &[]).unwrap()
}

/// Whether a line of colour `color` is drawn within 2 pixels of model point `p`, picking `owner`.
fn line_at(s: &Session, v: (Id, View), p: [f64; 3], owner: Id, color: Rgb) -> bool {
    let img = picture(s, v);
    let (x, y) = render::section_px(&s.model, v.0, v.1, p).unwrap();
    let mut around = (-2..=2).flat_map(|dx| (-2..=2).map(move |dy| (f64::from(x) + f64::from(dx), f64::from(y) + f64::from(dy))));
    around.any(|(x, y)| img.pick(x, y) == Some(owner) && img.color(x, y) == color)
}

const EDGE: Rgb = crate::view3d::EDGE;

#[test]
fn an_elevation_draws_a_symbol_on_an_upright_plane_over_its_own_solids_and_a_plan_and_3d_dont() {
    let mut s = Session::new();
    panel(&mut s, json!([diagonal()]));
    let c = id_of(run(&mut s, "component", json!({"family": "Panel", "at": [0, 0]})));
    for facing in ["south", "north"] {
        let v = look_from(&mut s, facing);
        assert!(line_at(&s, v, [250.0, 0.0, 750.0], c, EDGE), "{facing}: on the diagonal");
        assert!(!line_at(&s, v, [-250.0, 0.0, 750.0], c, EDGE), "{facing}: not off it");
    }
    let side = look_from(&mut s, "east");
    assert!(!line_at(&s, side, [0.0, 0.0, 500.0], c, EDGE), "a view along its plane draws none of it");
    let Element::Component(e) = &s.model.elements[&c] else { panic!() };
    assert!(s.model.component_marks(e).is_empty(), "no plan mark");
    assert!(crate::view3d::strokes_of(&s.model).is_empty(), "nothing in 3D");
    run(&mut s, "modify", json!({"id": c, "params": {"Swing": false}}));
    let v = look_from(&mut s, "south");
    assert!(!line_at(&s, v, [250.0, 0.0, 750.0], c, EDGE), "off with its parameter");
}

#[test]
fn a_symbol_goes_with_its_family_size_turn_and_mirror() {
    let mut s = Session::new();
    // In a colour of its own, which none of the panel's edges has.
    let (mut line, red) = (diagonal(), Rgb(200, 0, 0));
    line["color"] = json!([200, 0, 0]);
    panel(&mut s, json!([line]));
    let c = id_of(run(&mut s, "component", json!({"family": "Panel", "at": [0, 0], "params": {"Width": 2000}})));
    let v = look_from(&mut s, "south");
    assert!(line_at(&s, v, [500.0, 0.0, 750.0], c, red), "as wide as it is");
    run(&mut s, "rotate", json!({"ids": [c], "about": [0, 0], "angle": 30}));
    let (sin, cos) = 30.0_f64.to_radians().sin_cos();
    assert!(line_at(&s, v, [500.0 * cos, 500.0 * sin, 750.0], c, red), "foreshortened in a view 30 degrees off its plane");
    // A bay's side light at 45 degrees and a hair either way, and at 60: drawn alike.
    let mut turned = 30.0_f64;
    for angle in [45.0 - 1e-7, 45.0, 45.0 + 1e-7, 60.0] {
        run(&mut s, "rotate", json!({"ids": [c], "about": [0, 0], "angle": angle - turned}));
        turned = angle;
        let (sin, cos) = angle.to_radians().sin_cos();
        assert!(line_at(&s, v, [500.0 * cos, 500.0 * sin, 750.0], c, red), "{angle} degrees off");
    }
    run(&mut s, "rotate", json!({"ids": [c], "about": [0, 0], "angle": 87.0 - turned}));
    let (sin, cos) = 87.0_f64.to_radians().sin_cos();
    assert!(!line_at(&s, v, [500.0 * cos, 500.0 * sin, 750.0], c, red), "none nearly edge on");
}

#[test]
fn a_symbol_seen_from_one_side_is_drawn_from_that_side_alone() {
    let mut s = Session::new();
    let mut line = diagonal();
    line["seen_from"] = json!("front");
    panel(&mut s, json!([line]));
    let c = id_of(run(&mut s, "component", json!({"family": "Panel", "at": [0, 0]})));
    let (south, north) = (look_from(&mut s, "south"), look_from(&mut s, "north"));
    let drawn = |s: &Session| [south, north].map(|v| line_at(s, v, [250.0, 0.0, 750.0], c, EDGE));
    assert_eq!(drawn(&s), [true, false], "Center (Front/Back) faces the front");
    let id = s.model.families["Panel"].symbols[0].id;
    run(&mut s, "family", json!({"name": "Panel", "symbol": {"id": id, "seen_from": "back"}}));
    assert_eq!(drawn(&s), [false, true]);
    // Only what has a side takes one.
    let plan = json!([{"line": [[0, 0], [10, 10]], "seen_from": "front"}]);
    let e = s.execute("family", &json!({"name": "T", "category": "generic", "types": {"A": {}}, "symbols": plan})).unwrap_err();
    assert!(e.to_string().contains("symbol 1") && e.to_string().contains("upright `host`"), "{e}");
}

#[test]
fn what_stands_in_a_notch_of_its_element_hides_a_symbol_behind_it() {
    let mut s = Session::new();
    // A corner cabinet: a leg 1000 wide along the back and one 300 wide coming 1000 forward, a door panel line on the back leg.
    let ell = json!([[-500, -50], [200, -50], [200, -1000], [500, -1000], [500, 50], [-500, 50]]);
    run(
        &mut s,
        "family",
        json!({"name": "Corner", "category": "generic", "types": {"A": {}}, "forms": [{"profile": ell, "to": 1000}],
               "symbols": [{"line": [[-400, 100], [100, 900]], "host": on(CENTER_FRONT_BACK)}]}),
    );
    let c = id_of(run(&mut s, "component", json!({"family": "Corner", "at": [0, 0]})));
    let v = look_from(&mut s, "south");
    assert!(line_at(&s, v, [-150.0, 0.0, 500.0], c, EDGE), "on the back leg");
    // An appliance in the notch, behind the front of the other leg.
    run(&mut s, "wall", json!({"points": [[-500, -500], [150, -500]], "height": 2500}));
    assert!(!line_at(&s, v, [-150.0, 0.0, 500.0], c, EDGE), "hidden by what stands in the notch");
}

#[test]
fn what_stands_in_front_hides_a_symbol_and_what_stands_behind_doesnt() {
    let mut s = Session::new();
    panel(&mut s, json!([diagonal()]));
    let c = id_of(run(&mut s, "component", json!({"family": "Panel", "at": [0, 0]})));
    run(&mut s, "wall", json!({"points": [[-2000, 1500], [2000, 1500]], "height": 2500}));
    let v = look_from(&mut s, "south");
    assert!(line_at(&s, v, [250.0, 0.0, 750.0], c, EDGE), "the wall is behind it");
    run(&mut s, "wall", json!({"points": [[-2000, -1500], [2000, -1500]], "height": 2500}));
    assert!(!line_at(&s, v, [250.0, 0.0, 750.0], c, EDGE), "a wall in front");
}

#[test]
fn a_section_through_an_element_draws_the_symbols_beyond_its_line_only() {
    let mut s = Session::new();
    panel(&mut s, json!([diagonal()]));
    let c = id_of(run(&mut s, "component", json!({"family": "Panel", "at": [0, 0]})));
    // Looking north from inside the panel, before its middle and after it.
    let mut seen = |y: f64| {
        let id = id_of(run(&mut s, "section", json!({"start": [-2000, y], "end": [2000, y]})));
        let v = (id, render::section_fit(&s.model, id, 600, 600));
        line_at(&s, v, [250.0, 0.0, 750.0], c, EDGE)
    };
    assert_ne!(seen(-20.0), seen(20.0), "drawn from the side of the line it looks to alone");
}

#[test]
fn a_window_draws_its_opening_lines_in_their_subcategory_at_its_detail_levels() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Casement", "category": "window",
               "parameters": [{"name": "Width", "value": 1000}, {"name": "Height", "value": 1200}],
               "types": {"A": {}},
               "forms": [{"profile": [["-Width/2", -10], ["Width/2", -10], ["Width/2", 10], ["-Width/2", 10]], "to": "Height"}],
               "symbols": [{"line": [["Width/2", 0], ["-Width/2", "Height/2"], ["Width/2", "Height"]], "host": on(CENTER_FRONT_BACK),
                            "subcategory": "Opening", "color": [200, 0, 0]}]}),
    );
    let wall = id_of(run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "height": 3000})));
    let w = id_of(run(&mut s, "window", json!({"wall": wall, "offset": 2000, "sill": 900, "family": "Casement", "type": "A"})));
    let v = look_from(&mut s, "south");
    let red = Rgb(200, 0, 0);
    // Its hinge on the left as seen from outside: the lines meet halfway up the left jamb or the right one, as it stands.
    let hinged = |s: &Session| (line_at(s, v, [1510.0, 0.0, 1500.0], w, red), line_at(s, v, [2490.0, 0.0, 1500.0], w, red));
    let first = hinged(&s);
    assert!(first == (true, false) || first == (false, true), "{first:?}");
    run(&mut s, "modify", json!({"id": w, "flip_hand": true}));
    assert_eq!(hinged(&s), (first.1, first.0), "turned over with its hand");
    run(&mut s, "modify", json!({"id": w, "flip_hand": false, "flip_facing": true}));
    let faced = hinged(&s);
    assert!(faced.0 != faced.1, "still drawn, its other face out: {faced:?}");
    run(&mut s, "modify", json!({"id": w, "flip_facing": false}));
    run(&mut s, "detail", json!({"view": v.0, "detail": "coarse"}));
    assert_eq!(hinged(&s), (false, false), "not at Coarse, as a plan's");
    run(&mut s, "detail", json!({"view": v.0, "detail": "medium"}));
    assert_eq!(hinged(&s), first);
    run(&mut s, "graphics", json!({"view": v.0, "hide": ["windowopening"]}));
    assert_eq!(hinged(&s), (false, false), "hidden with Windows > Opening");
}

#[test]
fn a_nested_familys_symbols_draw_where_it_stands() {
    let mut s = Session::new();
    panel(&mut s, json!([diagonal()]));
    let nested = serde_json::to_value(&s.model.families["Panel"]).unwrap();
    run(
        &mut s,
        "family",
        json!({"name": "Pair", "category": "generic", "types": {"A": {}}, "nested": [{"name": "Panel", "family": nested}],
               "nested_instances": [{"family": "Panel", "type": "A", "at": [-600, 0]}, {"family": "Panel", "type": "A", "at": [600, 0], "angle": 180}]}),
    );
    let c = id_of(run(&mut s, "component", json!({"family": "Pair", "at": [0, 0]})));
    let v = look_from(&mut s, "south");
    assert!(line_at(&s, v, [-350.0, 0.0, 750.0], c, EDGE), "the left one's");
    assert!(line_at(&s, v, [350.0, 0.0, 750.0], c, EDGE), "the right one's, turned round");
    assert!(!line_at(&s, v, [850.0, 0.0, 750.0], c, EDGE));
}

#[test]
fn only_a_line_or_an_arc_of_a_model_family_takes_a_plane_and_the_plane_stays_while_it_does() {
    let mut s = Session::new();
    let text = json!([{"text": {"at": [0, 0], "height": 100, "value": "A"}, "host": on(CENTER_FRONT_BACK)}]);
    let e = s.execute("family", &json!({"name": "T", "category": "generic", "types": {"A": {}}, "symbols": text})).unwrap_err();
    assert!(e.to_string().contains("symbol 1") && e.to_string().contains("`arc`"), "{e}");
    let line = json!([{"line": [[0, 0], [10, 10]], "host": on(CENTER_FRONT_BACK)}]);
    let e = s.execute("family", &json!({"name": "T", "category": "annotation", "types": {"A": {}}, "symbols": line})).unwrap_err();
    assert!(e.to_string().contains("drawn flat"), "{e}");
    let gone = json!([{"line": [[0, 0], [10, 10]], "host": {"plane": "fe700000-0000-4000-8000-0000000000b9"}}]);
    let e = s.execute("family", &json!({"name": "T", "category": "generic", "types": {"A": {}}, "symbols": gone})).unwrap_err();
    assert!(e.to_string().contains("isn't one of its planes"), "{e}");
    // A plane it is drawn on can't go from under it, and a copy made of ids reads as GUIDs.
    let face = "fe700000-0000-4000-8000-0000000000b1";
    run(
        &mut s,
        "family",
        json!({"name": "F", "category": "generic", "types": {"A": {}},
               "ref_planes": [{"guid": face, "name": "Face", "start": [0, -300, 0], "end": [100, -300, 0], "up": [0, 0, 1]}],
               "symbols": [{"arc": {"centre": [0, 500], "radius": 400, "to": 360}, "host": {"plane": face}}, {"line": [[0, 0], [100, 0]]}]}),
    );
    let e = s.execute("family", &json!({"name": "F", "delete_ref_plane": [face]})).unwrap_err();
    assert!(e.to_string().contains("symbol 1"), "{e}");
    let written = serde_json::to_value(&s.model.families["F"].symbols).unwrap();
    assert_eq!(written[0]["host"]["plane"], face);
    assert!(written[1].get("host").is_none(), "a plan's symbol is written as it always was: {written}");
    let c = id_of(run(&mut s, "component", json!({"family": "F", "at": [0, 0]})));
    let v = look_from(&mut s, "south");
    assert!(line_at(&s, v, [0.0, -300.0, 900.0], c, EDGE), "a round line's top, of a family with no solids");
    let Element::Component(e) = &s.model.elements[&c] else { panic!() };
    assert_eq!(s.model.component_marks(e).len(), 1, "its other symbol in plan");
}

#[test]
fn a_shapes_symbols_are_worked_out_once_and_a_side_plane_is_a_side_views() {
    let mut s = Session::new();
    let side = json!({"line": [[-40, 100], [40, 900]], "host": on(CENTER_LEFT_RIGHT)});
    panel(&mut s, json!([side]));
    let c = id_of(run(&mut s, "component", json!({"family": "Panel", "at": [0, 0]})));
    let v = look_from(&mut s, "east");
    assert!(line_at(&s, v, [0.0, 0.0, 500.0], c, EDGE));
    let Element::Component(e) = &s.model.elements[&c] else { panic!() };
    let key = s.model.shape_key(e);
    // Kept: not made again.
    let kept = s.model.derived.facing_lines(&s.model.families, &key, || panic!("made again"));
    assert_eq!(kept.lines.len(), 1);
}

/// Every pixel of `color` in the picture, in fractions of the wall's plane: where along the wall it is and how high, mm.
fn colored(s: &Session, v: (Id, View), color: Rgb, along: impl Fn(f64) -> [f64; 3]) -> Vec<(f64, f64)> {
    let img = picture(s, v);
    let px = |at: [f64; 3]| render::section_px(&s.model, v.0, v.1, at).map(|(x, y)| (f64::from(x), f64::from(y))).unwrap();
    let ((x0, y0), (x1, _), (_, y1)) = (px(along(0.0)), px(along(1000.0)), px(add_up(along(0.0), 1000.0)));
    let mut out = Vec::new();
    for y in 0..600 {
        for x in 0..600 {
            let (x, y) = (f64::from(x), f64::from(y));
            if img.color(x, y) == color {
                out.push(((x - x0) / (x1 - x0) * 1000.0, (y - y0) / (y1 - y0) * 1000.0));
            }
        }
    }
    out
}

fn add_up(p: [f64; 3], by: f64) -> [f64; 3] {
    [p[0], p[1], p[2] + by]
}

/// A bay's side window whose sill stands proud of the wall, under the end of its opening lines: at 45 degrees neither line comes
/// out over the wall beside the window, the lower one no more than the upper; nearly edge on, where the wall hides both, none.
#[test]
fn a_sill_nose_doesnt_bring_an_angled_windows_opening_lines_out_over_the_wall() {
    for (angle, drawn) in [(45.0_f64, true), (84.0, false)] {
        let mut s = Session::new();
        run(
            &mut s,
            "family",
            json!({"name": "Casement", "category": "window",
                   "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 1200}], "types": {"A": {}},
                   "forms": [{"profile": [["-Width/2", -10], ["Width/2", -10], ["Width/2", 10], ["-Width/2", 10]], "to": "Height"},
                             {"profile": [["-Width/2", -140], ["Width/2", -140], ["Width/2", 0], ["-Width/2", 0]], "to": 50}],
                   "symbols": [{"line": [["Width/2", 0], ["-Width/2", "Height/2"], ["Width/2", "Height"]], "host": on(CENTER_FRONT_BACK),
                                "color": [200, 0, 0]}]}),
        );
        let (sin, cos) = angle.to_radians().sin_cos();
        let wall = id_of(run(&mut s, "wall", json!({"points": [[0, 0], [2000.0 * cos, 2000.0 * sin]], "height": 2600})));
        run(&mut s, "window", json!({"wall": wall, "offset": 1000, "sill": 800, "family": "Casement", "type": "A"}));
        for facing in ["south", "north"] {
            for hand in [false, true] {
                let w = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Window(_))).unwrap().0;
                run(&mut s, "modify", json!({"id": w, "flip_hand": hand}));
                let (id, _) = look_from(&mut s, facing);
                let v = (id, render::section_fit(&s.model, id, 600, 600));
                // The wall's face the view sees: the window's opening shows between its jambs, 550 and 1450 along.
                let Element::Wall(of) = &s.model.elements[&wall] else { panic!() };
                let half = s.model.thickness(of) / 2.0;
                let side = if facing == "south" { half } else { -half };
                let red = colored(&s, v, Rgb(200, 0, 0), |d| [d * cos + side * sin, d * sin - side * cos, 0.0]);
                // A pixel or two of the 6 m picture, 10 mm each, as the view foreshortens them.
                let slack = 25.0 / cos;
                let out: Vec<_> = red.iter().filter(|(d, _)| *d < 550.0 - slack || *d > 1450.0 + slack).collect();
                assert!(out.is_empty(), "{angle} {facing} {hand}: {} over the wall, as {:?}", out.len(), out[0]);
                assert_eq!(!red.is_empty(), drawn, "{angle} {facing} {hand}: {} drawn", red.len());
            }
        }
    }
}

#[test]
fn a_level_plane_has_no_sides() {
    let mut s = Session::new();
    let e = s
        .execute(
            "family",
            &json!({"name": "T", "category": "generic", "types": {"A": {}},
                   "ref_planes": [{"guid": "fe700000-0000-4000-8000-0000000000b2", "name": "Shelf", "start": [0, 0, 900], "end": [100, 0, 900], "up": [0, 1, 0]}],
                   "symbols": [{"line": [[0, 0], [10, 10]], "host": {"plane": "fe700000-0000-4000-8000-0000000000b2"}, "seen_from": "back"}]}),
        )
        .unwrap_err();
    assert!(e.to_string().contains("symbol 1") && e.to_string().contains("no sides"), "{e}");
}

/// A line style's dashes, as long on paper at any zoom, in its colour, running on round a panel's corners.
#[test]
fn a_symbol_draws_in_its_line_styles_dashes_and_colour() {
    let mut s = Session::new();
    run(&mut s, "line_pattern", json!({"name": "Swing", "segments": [{"dash": 6}, {"space": 4}]}));
    run(&mut s, "line_style", json!({"name": "Swing", "pen": 1, "color": [200, 0, 0], "pattern": "Swing"}));
    panel(&mut s, json!([{"line": [[-450, 500], [450, 500]], "host": on(CENTER_FRONT_BACK), "style": "Swing"}]));
    run(&mut s, "component", json!({"family": "Panel", "at": [0, 0]}));
    let (id, _) = look_from(&mut s, "south");
    // At 1 : 50 its dashes are 300 of the model and its gaps 200: on for 6 parts of 10. At 1 : 1 they are
    // too small to see in this picture, so it is one long run.
    for (scale, px, parts) in [(50, 600, 2), (50, 1200, 2), (1, 600, 1)] {
        run(&mut s, "scale", json!({"view": id, "scale": scale}));
        let v = render::section_fit(&s.model, id, px, px);
        let img = render::section_picture(&s.model, id, v, &[]).unwrap();
        let at = |x: f64| render::section_px(&s.model, id, v, [x, 0.0, 500.0]).unwrap();
        let ((x0, y), (x1, _)) = (at(-450.0), at(450.0));
        let red = |x: i64| (-1..=1).any(|dy| img.color(x as f64 + 0.5, f64::from(y) + f64::from(dy)) == Rgb(200, 0, 0));
        let row: Vec<bool> = (x0 as i64 + 1..x1 as i64).map(red).collect();
        let runs = row.iter().zip([false].iter().chain(&row)).filter(|(now, before)| **now && !**before).count();
        let on = row.iter().filter(|r| **r).count() as f64 / row.len() as f64;
        assert_eq!(runs, parts, "1 : {scale}, {px} px: {row:?}");
        assert!(if parts == 1 { on > 0.99 } else { (on - 0.667).abs() < 0.05 }, "1 : {scale}, {px} px: {on}");
    }
}

#[test]
fn dashes_run_on_from_one_line_to_the_next_that_starts_where_it_ends() {
    let mut d = crate::family::elevation::Dashes::default();
    let back = [0.0, -1.0, 0.0];
    let pattern = Some(&[60.0, 40.0][..]);
    let close = |a: Vec<[f64; 2]>, b: &[[f64; 2]]| {
        assert!(a.len() == b.len() && a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-9), "{a:?} {b:?}");
    };
    close(d.along([[0.0; 3], [130.0, 0.0, 0.0]], back, pattern), &[[0.0, 60.0 / 130.0], [100.0 / 130.0, 1.0]]);
    // 30 of a dash left, round the corner; then a line somewhere else begins again.
    close(d.along([[130.0, 0.0, 0.0], [130.0, 0.0, 100.0]], back, pattern), &[[0.0, 0.3], [0.7, 1.0]]);
    close(d.along([[500.0, 0.0, 0.0], [500.0, 0.0, 100.0]], back, pattern), &[[0.0, 0.6]]);
    close(d.along([[0.0; 3], [1e9, 0.0, 0.0]], back, pattern), &[[0.0, 1.0]]);
}
