//! A family's forms drawn in a subcategory, as its symbols are (#472): a solid form names one of its category's built-in
//! subcategories or one of the family's own, the family refuses any other and a void's, and its lines are drawn in that
//! subcategory's object style (plan, a section's cut, the family's own plan cut) under a view's row of it. A view that hides
//! the subcategory leaves that form out (plan, section, 3D) and keeps the rest of the component.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::Family;
use crate::graphics::Look;
use crate::model::{Id, Model};
use crate::pen::Pen;
use crate::render::{self, Drawing, Part, Prim, Rgb, View};
use crate::view3d::Scene;

const RED: [u8; 3] = [220, 0, 0];
const BLUE: [u8; 3] = [0, 0, 230];
const INK: Rgb = Rgb(25, 25, 25);
const GLASS: &str = "generic:glass";

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A cabinet 1000 wide and 2000 tall: a body 400 deep in its category, and in front of it a glass panel 100 thick drawn in
/// the family's own subcategory Glass (pen 5 seen, 7 cut, red, Dash), named in its own case.
fn cabinet() -> Value {
    json!({"name": "Cabinet", "category": "generic", "types": {"A": {}}, "cut_in_views": true,
    "line_patterns": {"Dash": [{"dash": 6}, {"space": 2}]},
    "subcategories": [{"name": "Glass", "projection": 5, "cut": 7, "color": RED, "pattern": "Dash"}],
    "forms": [
        {"profile": [[0, 0], [1000, 0], [1000, 400], [0, 400]], "to": 2000},
        {"profile": [[0, 500], [1000, 500], [1000, 600], [0, 600]], "to": 2000, "subcategory": "GLASS"}
    ]})
}

fn place(s: &mut Session) -> Id {
    run(s, "family", cabinet());
    run(s, "component", json!({"family": "Cabinet", "at": [0, 0]}))["id"].as_u64().unwrap()
}

/// A view of 800 px a side round (500, 300), a px a mm.
fn view() -> View {
    View { angle: 0.0, scale: 1.0, cx: 500.0, cy: 300.0, width: 800, height: 800 }
}

/// The lines `id` draws in subcategory `sub` (none: its category), each with its part, colour, pen and whether it is dashed.
fn lines(d: &Drawing, id: Id, sub: Option<&str>) -> Vec<(Part, Rgb, Option<Pen>, bool)> {
    (0..d.prims.len())
        .filter(|i| d.owners[*i] == Some(id) && d.subs.get(*i).copied().flatten() == sub)
        .filter_map(|i| match &d.prims[i] {
            Prim::Line { color, dash, .. } => Some((d.parts[i], *color, d.pens.get(i).copied().flatten(), dash.is_some())),
            _ => None,
        })
        .collect()
}

/// A section across the cabinet, through its body and its glass, looking along x.
fn section(s: &mut Session) -> Id {
    run(s, "section", json!({"start": [500, -500], "end": [500, 1500]}))["id"].as_u64().unwrap()
}

fn section_drawing(m: &Model, sec: Id) -> Drawing {
    render::section(m, sec, render::section_fit(m, sec, 1000, 800))
}

#[test]
fn a_solid_form_names_a_subcategory_and_a_void_or_an_unknown_one_is_refused() {
    let mut v = cabinet();
    v.as_object_mut().unwrap().remove("name");
    let f: Family = serde_json::from_value(v).unwrap();
    f.check(&|_| true).unwrap();
    assert_eq!(f.forms[1].subcategory.as_deref(), Some("GLASS"));
    // Its pieces carry the key, in any case; the body's none.
    let pieces = f.pieces(&f.values("A", &Default::default()).unwrap()).unwrap();
    assert_eq!(pieces.iter().map(|p| p.sub).collect::<Vec<_>>(), [None, Some(GLASS)]);
    // Written only where it has one.
    let back = serde_json::to_value(&f).unwrap();
    assert_eq!(back["forms"][1]["subcategory"], json!("GLASS"));
    assert!(back["forms"][0].get("subcategory").is_none());
    assert_eq!(serde_json::from_value::<Family>(back).unwrap(), f);
    // A name neither its category nor the family has, and a void's, are refused saying why; nothing changes.
    let mut s = Session::new();
    let before = s.model.clone();
    for (form, says) in [
        (
            json!({"profile": [[0, 0], [100, 0], [100, 100]], "to": 100, "subcategory": "Lens"}),
            "form 1: its subcategory `Lens` isn't one of its category's (Glass)",
        ),
        (
            json!({"profile": [[0, 0], [100, 0], [100, 100]], "to": 100, "void": true, "subcategory": "Glass"}),
            "form 1: a void is never drawn, so it has no subcategory",
        ),
    ] {
        let p = json!({"name": "Bad", "category": "generic", "types": {"A": {}}, "subcategories": [{"name": "Glass"}], "forms": [form]});
        let e = s.execute("family", &p).unwrap_err();
        assert!(e.contains(says), "{e}");
    }
    assert_eq!(s.model.families, before.families);
    // A door's form may be drawn in its category's built-in Opening, its key the built-in one's.
    let door: Family = serde_json::from_value(json!({"category": "door", "types": {"A": {}},
        "forms": [{"profile": [[0, 0], [100, 0], [100, 50], [0, 50]], "to": 2000, "subcategory": "opening"}]}))
    .unwrap();
    assert_eq!(door.pieces(&door.values("A", &Default::default()).unwrap()).unwrap()[0].sub, Some("dooropening"));
}

#[test]
fn a_plan_draws_the_forms_outline_in_its_subcategorys_style_and_the_rest_in_the_category() {
    let mut s = Session::new();
    let id = place(&mut s);
    let d = render::draw(&s.model, 100000, view());
    let glass = lines(&d, id, Some(GLASS));
    assert!(!glass.is_empty() && glass.iter().all(|(_, c, p, dashed)| *c == Rgb(RED[0], RED[1], RED[2]) && *p == Some(Pen(5)) && *dashed));
    let body = lines(&d, id, None);
    let pen = s.model.object_style("generic").projection;
    assert!(!body.is_empty() && body.iter().all(|(_, c, p, dashed)| *c == INK && *p == Some(pen) && !dashed), "{body:?}");
    // A view's row of it is laid over its style, and leaves the body as it is.
    run(&mut s, "graphics", json!({"view": "Level 1", "categories": {GLASS: {"projection": {"color": BLUE, "weight": 2}}}}));
    let d = render::draw(&s.model, 100000, view());
    assert!(lines(&d, id, Some(GLASS)).iter().all(|(_, c, p, _)| *c == Rgb(BLUE[0], BLUE[1], BLUE[2]) && *p == Some(Pen(2))));
    assert!(lines(&d, id, None).iter().all(|(_, c, ..)| *c == INK));
    // The element's own override is laid over both.
    run(&mut s, "graphics", json!({"view": "Level 1", "elements": {id.to_string(): {"projection": {"color": [0, 160, 0]}}}}));
    let d = render::draw(&s.model, 100000, view());
    assert!(lines(&d, id, Some(GLASS)).iter().all(|(_, c, ..)| *c == Rgb(0, 160, 0)));
    // On paper, as SVG: the red glass.
    run(&mut s, "graphics", json!({"view": "Level 1", "elements": {id.to_string(): null}, "categories": {GLASS: null}}));
    let dir = std::env::temp_dir().join(format!("bimcraft-form-subcat-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let svg = dir.join("plan.svg");
    run(&mut s, "export", json!({"format": "svg", "view": "Level 1", "path": svg}));
    let text = std::fs::read_to_string(&svg).unwrap().to_lowercase();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(text.contains("#dc0000"), "the red glass in the SVG");
}

#[test]
fn a_view_hiding_the_subcategory_leaves_out_that_form_alone_in_plan_section_and_3d() {
    let mut s = Session::new();
    let id = place(&mut s);
    let sec = section(&mut s);
    let shown_3d = |m: &Model| Scene::new(m).shown(&Look::of_3d(m));
    let all_3d = shown_3d(&s.model);
    run(&mut s, "graphics", json!({"view": "Level 1", "hide": [GLASS]}));
    let d = render::draw(&s.model, 100000, view());
    assert!(lines(&d, id, Some(GLASS)).is_empty(), "no glass in plan");
    assert!(!lines(&d, id, None).is_empty(), "the body stays");
    // Hidden in the plan alone: the section and 3D still have it.
    assert!(!lines(&section_drawing(&s.model, sec), id, Some(GLASS)).is_empty());
    assert_eq!(shown_3d(&s.model), all_3d);
    run(&mut s, "graphics", json!({"view": sec, "hide": [GLASS]}));
    let d = section_drawing(&s.model, sec);
    assert!(lines(&d, id, Some(GLASS)).is_empty(), "no glass cut in the section");
    assert!(lines(&d, id, None).iter().any(|(part, ..)| *part == Part::Cut), "the body is cut");
    run(&mut s, "graphics", json!({"view": "{3D}", "hide": [GLASS]}));
    let fewer = shown_3d(&s.model);
    assert!(fewer > 0 && fewer < all_3d, "{fewer} of {all_3d}");
    // Its category hidden hides the whole cabinet.
    run(&mut s, "graphics", json!({"view": "{3D}", "show": [GLASS], "hide": ["generic"]}));
    assert_eq!(shown_3d(&s.model), 0);
}

#[test]
fn a_section_cuts_the_form_in_its_subcategorys_cut_pen_and_a_3d_view_edges_it_in_its_rows_colour() {
    let mut s = Session::new();
    let id = place(&mut s);
    let sec = section(&mut s);
    let d = section_drawing(&s.model, sec);
    let glass: Vec<_> = lines(&d, id, Some(GLASS)).into_iter().filter(|(part, ..)| *part == Part::Cut).collect();
    assert!(!glass.is_empty(), "the glass is cut");
    assert!(glass.iter().all(|(_, c, p, _)| *c == Rgb(RED[0], RED[1], RED[2]) && *p == Some(Pen(7))), "{glass:?}");
    let cut = s.model.object_style("generic").cut;
    let body: Vec<_> = lines(&d, id, None).into_iter().filter(|(part, ..)| *part == Part::Cut).collect();
    assert!(!body.is_empty() && body.iter().all(|(_, c, p, _)| *c == INK && *p == Some(cut)), "{body:?}");
    // In 3D, where hidden line draws no pens, its edges take its row's line colour.
    run(&mut s, "graphics", json!({"view": "{3D}", "categories": {GLASS: {"projection": {"color": BLUE}}}}));
    let look = Look::of_3d(&s.model);
    let tag = crate::subcategory::tag(GLASS);
    assert_eq!(look.sub_edge(id, tag), Some(Rgb(BLUE[0], BLUE[1], BLUE[2])));
    assert_eq!(look.sub_edge(id, 0), None, "the body's as its element's");
}

#[test]
fn the_familys_own_plan_cuts_the_form_in_its_subcategorys_cut_pen() {
    let mut s = Session::new();
    let id = place(&mut s);
    let d = render::family_plan(&s.model, 100000, view(), None).0;
    let glass: Vec<_> = lines(&d, id, Some(GLASS)).into_iter().filter(|(part, ..)| *part == Part::Cut).collect();
    assert!(!glass.is_empty() && glass.iter().all(|(_, c, p, _)| *c == Rgb(RED[0], RED[1], RED[2]) && *p == Some(Pen(7))), "{glass:?}");
    let body: Vec<_> = lines(&d, id, None).into_iter().filter(|(part, ..)| *part == Part::Cut).collect();
    assert!(!body.is_empty() && body.iter().all(|(_, _, p, _)| *p == Some(Pen::CUT)), "{body:?}");
}

#[test]
fn the_family_plan_cuts_a_hollow_form_in_two_loops_with_its_subcategory_pen() {
    let mut s = Session::new();
    let mut ring = cabinet();
    let corners = [[100, 0], [300, 0], [300, 2000], [100, 2000], [100, 0]];
    let mut sketch: Vec<_> = corners.windows(2).map(|w| json!({"start": w[0], "end": w[1]})).collect();
    sketch.push(json!({"start": [0, 0], "end": [0, 1], "axis": true}));
    ring["forms"] = json!([{
        "host": {"plane": crate::family::CENTER_FRONT_BACK}, "sketch": sketch, "to": 360, "subcategory": "Glass"
    }]);
    run(&mut s, "family", ring);
    let id = run(&mut s, "component", json!({"family": "Cabinet", "at": [500, 300]}))["id"].as_u64().unwrap();
    let d = render::family_plan(&s.model, 100000, view(), None).0;
    let cut: Vec<_> = lines(&d, id, Some(GLASS)).into_iter().filter(|(part, ..)| *part == Part::Cut).collect();
    assert_eq!(cut.len(), 2, "one inner and one outer outline, with no seams across the ring");
    assert!(cut.iter().all(|(_, c, p, _)| *c == Rgb(RED[0], RED[1], RED[2]) && *p == Some(Pen(7))), "{cut:?}");
}

#[test]
fn a_project_with_a_form_in_a_subcategory_round_trips_and_migrates_from_format_21() {
    let mut s = Session::new();
    place(&mut s);
    let text = s.model.to_json().unwrap();
    let mut v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["format"], json!(crate::model::FORMAT));
    assert_eq!(v["families"]["Cabinet"]["forms"][1]["subcategory"], json!("GLASS"));
    v["format"] = json!(21);
    for input in [text, v.to_string()] {
        let (m, warnings) = Model::read(&input).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(m.format, crate::model::FORMAT);
        assert_eq!(m.families["Cabinet"], s.model.families["Cabinet"]);
        assert_eq!(m.check(), Ok(()));
    }
}

#[test]
fn a_column_familys_form_in_a_hidden_subcategory_is_neither_cut_nor_seen_and_its_shaft_still_is() {
    let mut s = Session::new();
    let square = |r: i32| json!([[-r, -r], [r, -r], [r, r], [-r, r]]);
    run(
        &mut s,
        "family",
        json!({"name": "Post", "category": "column", "types": {"A": {}}, "subcategories": [{"name": "Cladding", "projection": 2, "cut": 3}],
            "parameters": [{"name": "Height", "kind": "length", "value": 2400, "instance": true}],
            "forms": [{"profile": square(100), "to": "Height"}, {"profile": square(200), "to": "Height", "subcategory": "Cladding"}]}),
    );
    let id = run(&mut s, "column", json!({"family": "Post", "at": [500, 300]}))["id"].as_u64().unwrap();
    let level = s.model.levels()[0].0;
    let wide = |s: &Session| {
        let d = render::draw(&s.model, level, view());
        let xs = (0..d.prims.len()).filter(|i| d.owners[*i] == Some(id)).filter_map(|i| match &d.prims[i] {
            Prim::Line { pts, .. } => Some(pts.iter().map(|p| p.0).collect::<Vec<_>>()),
            _ => None,
        });
        let xs: Vec<f64> = xs.flatten().map(f64::from).collect();
        (xs.iter().copied().fold(f64::MIN, f64::max) - xs.iter().copied().fold(f64::MAX, f64::min)).round() as i64
    };
    assert_eq!(wide(&s), 400, "its cladding");
    run(&mut s, "graphics", json!({"view": level, "hide": ["column:cladding"]}));
    assert_eq!(wide(&s), 200, "its shaft alone");
}
