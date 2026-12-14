//! A component family's `fill` symbol, a filled area its plan draws under its lines, and a symbol's own `color`: read and written,
//! worked out for a type, drawn (on screen, in SVG and in DXF) and overridden by a view.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::{Expr, Fill, Mark, Symbol};
use crate::geom::P2;
use crate::model::Id;
use crate::render::{self, Drawing, PAPER, Prim, Rgb, View};

const YELLOW: [u8; 3] = [255, 210, 0];
const INK: Rgb = Rgb(25, 25, 25);

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A plan of Level 1 round (1000, 1000): a px a mm, 800 px square.
fn view() -> View {
    View { angle: 0.0, scale: 1.0, cx: 1000.0, cy: 1000.0, width: 800, height: 800 }
}

fn plan(s: &Session) -> Drawing {
    render::draw(&s.model, 100000, view())
}

fn pixel(d: &Drawing, p: P2) -> Rgb {
    let pm = tiny_skia::Pixmap::decode_png(&render::png(d).unwrap()).unwrap();
    let (x, y) = view().px(p);
    let c = pm.pixel(x as u32, y as u32).unwrap();
    Rgb(c.red(), c.green(), c.blue())
}

/// What `id` draws: each primitive, in the order drawn.
fn owned(d: &Drawing, id: Id) -> Vec<&Prim> {
    d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(id)).map(|(p, _)| p).collect()
}

fn is_yellow(c: Rgb) -> bool {
    c.0 > 230 && (190..=225).contains(&c.1) && c.2 < 40
}

/// A quarter of a circle of radius `r` from `from` degrees, as points round from the centre: a pie slice, as a loop.
fn slice(r: f64, from: f64) -> Vec<[f64; 2]> {
    let mut pts = vec![[0.0, 0.0]];
    for k in 0..=8 {
        let a = (from + 90.0 * k as f64 / 8.0).to_radians();
        pts.push([(r * a.cos() * 1000.0).round() / 1000.0, (r * a.sin() * 1000.0).round() / 1000.0]);
    }
    pts
}

/// The luminaire of issue #472, as German electrical plans draw it: a circle with an X, the two opposite quarters between
/// its arms above and below filled solid yellow, the outline and the X black.
fn luminaire() -> Value {
    let d = 200.0 * std::f64::consts::FRAC_1_SQRT_2;
    json!({"name": "Luminaire", "category": "lighting", "types": {"Standard": {}},
    "symbols": [
        {"fill": {"rings": [slice(200.0, 45.0)]}, "color": YELLOW},
        {"fill": {"rings": [slice(200.0, 225.0)]}, "color": YELLOW},
        {"arc": {"centre": [0, 0], "radius": 200, "from": 0, "to": 360}},
        {"line": [[-d, -d], [d, d]]},
        {"line": [[-d, d], [d, -d]]}
    ]})
}

fn place(s: &mut Session, family: &str) -> Id {
    run(s, "component", json!({"family": family, "at": [1000, 1000]}))["id"].as_u64().unwrap()
}

#[test]
fn the_luminaire_fills_two_quadrants_yellow_under_black_lines() {
    let mut s = Session::new();
    run(&mut s, "family", luminaire());
    let id = place(&mut s, "Luminaire");
    let d = plan(&s);
    let prims = owned(&d, id);
    let fills: Vec<usize> = (0..prims.len()).filter(|i| matches!(prims[*i], Prim::Fill { .. })).collect();
    let lines: Vec<usize> = (0..prims.len()).filter(|i| matches!(prims[*i], Prim::Line { .. })).collect();
    assert_eq!(fills.len(), 2, "a fill for each quadrant");
    assert!(lines.len() >= 3, "the circle and the X: {}", lines.len());
    // The fills first, under every line.
    assert!(fills.iter().all(|f| lines.iter().all(|l| f < l)), "fills {fills:?} under lines {lines:?}");
    for p in &prims {
        match p {
            Prim::Fill { color, .. } => assert!(is_yellow(*color), "{color:?}"),
            Prim::Line { color, .. } => assert_eq!(*color, INK, "the outline and the X stay black"),
            _ => {}
        }
    }
    // On paper: the quarters above and below yellow, those left and right white, the X black along the yellow's edges.
    let at = |x: f64, y: f64| pixel(&d, P2(1000.0 + x, 1000.0 + y));
    assert!(is_yellow(at(0.0, 110.0)), "{:?}", at(0.0, 110.0));
    assert!(is_yellow(at(0.0, -110.0)), "{:?}", at(0.0, -110.0));
    assert_eq!(at(110.0, 0.0), PAPER);
    assert_eq!(at(-110.0, 0.0), PAPER);
    let on_x = at(100.0, 100.0);
    assert!(on_x.0 < 100 && on_x.1 < 100 && on_x.2 < 100, "the X is drawn over the fill: {on_x:?}");
    let on_circle = at(0.0, -200.0);
    assert!(on_circle.0 < 100, "the outline: {on_circle:?}");
}

#[test]
fn a_region_and_a_colour_are_read_and_written_and_left_out_when_unset() {
    let y = Symbol {
        fill: Some(Fill {
            rings: vec![vec![
                [Expr::Number(0.0), Expr::Number(0.0)],
                [Expr::Formula("W".into()), Expr::Number(0.0)],
                [Expr::Formula("W".into()), Expr::Formula("W / 2".into())],
            ]],
            type_name: None,
            pattern: Some("Diagonal Up".into()),
        }),
        color: Some([1, 2, 3]),
        ..Symbol::default()
    };
    let v = serde_json::to_value(&y).unwrap();
    assert_eq!(v, json!({"fill": {"rings": [[[0.0, 0.0], ["W", 0.0], ["W", "W / 2"]]], "pattern": "Diagonal Up"}, "color": [1, 2, 3]}));
    assert_eq!(serde_json::from_value::<Symbol>(v).unwrap(), y);
    // Solid (no pattern) and no colour: neither key written, so a symbol without them is as it always was.
    let plain = Symbol { fill: Some(Fill { pattern: None, ..y.fill.clone().unwrap() }), color: None, ..Symbol::default() };
    let v = serde_json::to_value(&plain).unwrap();
    assert!(v.get("color").is_none() && v["fill"].get("pattern").is_none(), "{v}");
    let line = serde_json::to_value(Symbol { line: vec![[Expr::Number(0.0), Expr::Number(0.0)]], ..Symbol::default() }).unwrap();
    assert_eq!(line, json!({"line": [[0.0, 0.0]]}));
    // A family with them goes through a project file and back.
    let mut s = Session::new();
    run(&mut s, "family", luminaire());
    let text = serde_json::to_string(&s.model).unwrap();
    let (back, left_out) = crate::model::Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.families["Luminaire"].symbols, s.model.families["Luminaire"].symbols);
    assert_eq!(back.families["Luminaire"].symbols[0].color, Some(YELLOW));
}

#[test]
fn a_region_is_worked_out_from_its_formulas_for_each_type() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Plate", "category": "generic", "parameters": [{"name": "W", "value": 300}],
        "types": {"Small": {}, "Large": {"W": 500}},
        "symbols": [{"fill": {"rings": [[[0, 0], ["W", 0], ["W", "W / 2"], [0, "W / 2"]]]}, "color": [0, 128, 255], "subcategory": null}]}),
    );
    let f = &s.model.families["Plate"];
    let marks = |t: &str| f.values(t, &Default::default()).and_then(|v| f.marks_tagged(&v)).unwrap();
    let small = marks("Small");
    assert_eq!(small.len(), 1);
    let (Mark::Fill { rings, pattern, .. }, sub, color) = &small[0] else { panic!("a fill: {small:?}") };
    assert_eq!(rings, &vec![vec![P2(0.0, 0.0), P2(300.0, 0.0), P2(300.0, 150.0), P2(0.0, 150.0)]]);
    assert_eq!((pattern, sub, color), (&None, &None, &Some([0, 128, 255])));
    let (Mark::Fill { rings, .. }, ..) = &marks("Large")[0] else { panic!() };
    assert_eq!(rings[0][2], P2(500.0, 250.0));
}

#[test]
fn a_region_nests_its_loops_as_a_filled_regions_sketch_does() {
    let mut s = Session::new();
    // A 400 square with a 200 square hole, and a 100 island in the hole.
    let sq = |h: f64| json!([[-h, -h], [h, -h], [h, h], [-h, h]]);
    run(
        &mut s,
        "family",
        json!({"name": "Ring", "category": "generic", "types": {"A": {}},
        "symbols": [{"fill": {"rings": [sq(200.0), sq(100.0), sq(50.0)]}, "color": YELLOW}]}),
    );
    place(&mut s, "Ring");
    let d = plan(&s);
    let at = |x: f64, y: f64| pixel(&d, P2(1000.0 + x, 1000.0 + y));
    assert!(is_yellow(at(150.0, 0.0)), "the outline less its hole: {:?}", at(150.0, 0.0));
    assert_eq!(at(75.0, 0.0), PAPER, "the hole");
    assert!(is_yellow(at(0.0, 0.0)), "the island in it: {:?}", at(0.0, 0.0));
    assert_eq!(at(300.0, 0.0), PAPER, "outside");
}

#[test]
fn a_component_region_draws_both_layers_of_its_type() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({
            "name": "Layers", "category": "generic", "types": {"A": {}},
            "region_types": {"Tile on blue": {
                "foreground": "Tile 300", "foreground_color": YELLOW,
                "background": "Solid fill", "background_color": [0, 0, 150]
            }},
            "symbols": [{"fill": {
                "rings": [[[-350, -350], [350, -350], [350, 350], [-350, 350]]],
                "type": "Tile on blue"
            }}]
        }),
    );
    let id = place(&mut s, "Layers");
    let d = plan(&s);
    let prims = owned(&d, id);
    let backing = prims.iter().position(|p| matches!(p, Prim::Fill { color: Rgb(0, 0, 150), .. })).expect("the background fill");
    let hatch = prims.iter().position(|p| matches!(p, Prim::Line { color: Rgb(255, 210, 0), .. })).expect("the foreground hatch");
    assert!(backing < hatch);
}

#[test]
fn copying_a_family_remaps_dimensions_and_groups_to_its_new_symbol_guids() {
    use crate::family::DimRef;
    let mut s = Session::new();
    let symbol = "73f4da1f-5917-4e27-b207-4176116fb016";
    let group = "73f4da1f-5917-4e27-b207-4176116fb017";
    let mut family = json!({
        "name": "Original", "category": "annotation", "types": {"A": {}},
        "symbols": [{"guid": symbol, "line": [[10, 20], [60, 20]]}],
        "groups": [{"guid": group, "name": "Edges", "symbols": [symbol]}],
        "arrays": [{"group": group, "count": 2, "to": [0, 15]}],
        "dimensions": [{"refs": [
            {"symbol": symbol, "edge": 0}, {"symbol": symbol, "edge": 0, "item": 1}
        ], "at": [70, 25, 0]}]
    });
    run(&mut s, "family", family.clone());
    family["name"] = json!("Copy");
    run(&mut s, "family", family);
    let original = &s.model.families["Original"];
    let copied = &s.model.families["Copy"];
    let g = copied.symbols[0].guid;
    assert_ne!(g, original.symbols[0].guid);
    assert_eq!(copied.groups[0].symbols, vec![g]);
    assert_eq!(copied.dimensions[0].refs, vec![DimRef::Symbol(g, None, 0, 0), DimRef::Symbol(g, None, 0, 1)]);
}

#[test]
fn a_region_that_crosses_itself_or_has_too_few_points_is_refused() {
    let mut s = Session::new();
    let family = |rings: Value| json!({"name": "Bad", "category": "generic", "types": {"A": {}}, "symbols": [{"fill": {"rings": rings}}]});
    let e = s.execute("family", &family(json!([[[0, 0], [100, 100], [100, 0], [0, 100]]]))).unwrap_err();
    assert!(e.contains("symbol 1") && e.contains("fill"), "{e}");
    let e = s.execute("family", &family(json!([[[0, 0], [100, 0]]]))).unwrap_err();
    assert!(e.contains("3 to"), "{e}");
    let e = s.execute("family", &family(json!([]))).unwrap_err();
    assert!(e.contains("1 to"), "{e}");
    // A region and a line together are two parts of one symbol.
    let both = json!({"name": "Bad", "category": "generic", "types": {"A": {}},
        "symbols": [{"line": [[0, 0], [1, 1]], "fill": {"rings": [[[0, 0], [100, 0], [0, 100]]]}}]});
    let e = s.execute("family", &both).unwrap_err();
    assert!(e.contains("one of them"), "{e}");
    let named = json!({"name": "Bad", "category": "generic", "types": {"A": {}},
        "symbols": [{"fill": {"rings": [[[0, 0], [100, 0], [0, 100]]], "pattern": " "}}]});
    let e = s.execute("family", &named).unwrap_err();
    assert!(e.contains("pattern"), "{e}");
    assert!(!s.model.families.contains_key("Bad"));
}

#[test]
fn a_hidden_region_or_one_left_out_at_the_views_detail_level_is_not_drawn() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Lamp", "category": "lighting", "parameters": [{"name": "Lit", "kind": "yesno", "value": 1, "instance": true}],
        "types": {"A": {}},
        "symbols": [
            {"fill": {"rings": [[[0, 0], [200, 0], [200, 200], [0, 200]]]}, "color": YELLOW, "visible": "Lit"},
            {"fill": {"rings": [[[-200, -200], [0, -200], [0, 0], [-200, 0]]]}, "color": YELLOW, "visibility": {"coarse": true, "medium": false, "fine": false}}
        ]}),
    );
    let id = place(&mut s, "Lamp");
    let fills = |s: &Session| owned(&plan(s), id).iter().filter(|p| matches!(p, Prim::Fill { .. })).count();
    assert_eq!(fills(&s), 1, "the first at Medium; the second only at Coarse");
    run(&mut s, "modify", json!({"id": id, "params": {"Lit": 0}}));
    assert_eq!(fills(&s), 0, "Visible off");
    run(&mut s, "detail", json!({"view": "Level 1", "detail": "coarse"}));
    assert_eq!(fills(&s), 1, "the Coarse one");
}

#[test]
fn a_views_override_that_sets_a_colour_wins_over_a_symbols_colour() {
    let mut s = Session::new();
    run(&mut s, "family", luminaire());
    let id = place(&mut s, "Luminaire");
    let colours = |s: &Session| {
        let d = plan(s);
        let (mut lines, mut fills) = (Vec::new(), Vec::new());
        for p in owned(&d, id) {
            match p {
                Prim::Line { color, .. } => lines.push(*color),
                Prim::Fill { color, .. } => fills.push(*color),
                _ => {}
            }
        }
        (lines, fills)
    };
    // Lines red: the outline and the X turn red, the fills keep the symbol's yellow.
    run(&mut s, "graphics", json!({"view": "Level 1", "elements": {id.to_string(): {"projection": {"color": [200, 0, 0]}}}}));
    let (lines, fills) = colours(&s);
    assert!(lines.iter().all(|c| *c == Rgb(200, 0, 0)), "{lines:?}");
    assert!(fills.iter().all(|c| is_yellow(*c)), "{fills:?}");
    // A fill colour too: the regions take it.
    run(
        &mut s,
        "graphics",
        json!({"view": "Level 1", "elements": {id.to_string(): {"projection": {"color": [200, 0, 0], "fill": [0, 0, 200]}}}}),
    );
    let (_, fills) = colours(&s);
    assert!(fills.iter().all(|c| *c == Rgb(0, 0, 200)), "{fills:?}");
    // Its category's halftone fades the symbol's yellow as it fades the rest.
    run(&mut s, "graphics", json!({"view": "Level 1", "elements": {id.to_string(): null}, "categories": {"lighting": {"halftone": true}}}));
    let (_, fills) = colours(&s);
    assert!(fills.iter().all(|c| !is_yellow(*c) && c.2 > 40), "faded toward the paper: {fills:?}");
}

#[test]
fn a_symbols_colour_draws_its_lines_dots_and_text_too() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Socket", "category": "outlet", "types": {"A": {}},
        "symbols": [
            {"line": [[0, 0], [100, 0]], "color": [220, 0, 0]},
            {"dot": {"centre": [0, 100], "radius": 20}, "color": [220, 0, 0]},
            {"text": {"at": [0, -100], "height": 60, "value": "S"}, "color": [220, 0, 0]},
            {"line": [[0, 0], [0, 100]]}
        ]}),
    );
    let id = place(&mut s, "Socket");
    let d = plan(&s);
    let red: Vec<Rgb> = owned(&d, id)
        .into_iter()
        .filter_map(|p| match p {
            Prim::Line { color, .. } | Prim::Fill { color, .. } => Some(*color),
            _ => None,
        })
        .collect();
    assert_eq!(red.iter().filter(|c| **c == Rgb(220, 0, 0)).count(), red.len() - 1, "all but the last line: {red:?}");
    assert!(red.contains(&INK));
}

#[test]
fn a_patterned_region_is_hatched_in_its_colour_and_an_unknown_pattern_fills_solid() {
    let mut s = Session::new();
    let fam = |pattern: &str| {
        json!({"name": "Hatch", "category": "generic", "types": {"A": {}},
        "symbols": [{"fill": {"rings": [[[0, 0], [300, 0], [300, 300], [0, 300]]], "pattern": pattern}, "color": [0, 150, 0]}]})
    };
    run(&mut s, "family", fam("Diagonal Up"));
    let id = place(&mut s, "Hatch");
    let d = plan(&s);
    let prims = owned(&d, id);
    assert!(!prims.iter().any(|p| matches!(p, Prim::Fill { .. })), "hatched, not filled");
    assert!(prims.iter().filter(|p| matches!(p, Prim::Line { color: Rgb(0, 150, 0), .. })).count() >= 2, "its lines in green");
    run(&mut s, "family", fam("No Such Pattern"));
    let d = plan(&s);
    assert!(owned(&d, id).iter().any(|p| matches!(p, Prim::Fill { color: Rgb(0, 150, 0), .. })), "filled solid");
    assert!(d.notes.iter().any(|n| n.contains("No Such Pattern")), "{:?}", d.notes);
}

#[test]
fn a_doors_region_in_opening_goes_with_doors_opening() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Marked Door", "category": "door", "types": {"A": {}},
        "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 2100}],
        "forms": [{"profile": [["-Width / 2", -40], ["Width / 2", -40], ["Width / 2", 40], ["-Width / 2", 40]], "from": 0, "to": "Height"}],
        "symbols": [{"fill": {"rings": [[[-300, 200], [300, 200], [300, 600], [-300, 600]]]}, "color": YELLOW, "subcategory": "Opening"}]}),
    );
    run(&mut s, "wall", json!({"points": [[0, 1000], [2000, 1000]]}));
    let id = run(&mut s, "door", json!({"at": [1000, 1000], "family": "Marked Door"}))["id"].as_u64().unwrap();
    let marks = s.model.opening_marks(&s.model.elements[&id]);
    assert!(marks.iter().any(|(m, sub, c)| matches!(m, Mark::Fill { .. }) && *sub == Some("dooropening") && *c == Some(YELLOW)));
    let fills = |s: &Session| owned(&plan(s), id).iter().filter(|p| matches!(p, Prim::Fill { color, .. } if is_yellow(*color))).count();
    assert_eq!(fills(&s), 1);
    run(&mut s, "graphics", json!({"view": "Level 1", "hide": ["dooropening"]}));
    assert_eq!(fills(&s), 0, "hidden with Doors > Opening");
}

/// A symbol's colour draws its fill. Both families accept region types, and component families can also use legacy patterns.
#[test]
fn an_annotations_fill_draws_in_its_colour_and_components_also_accept_region_types() {
    let mut s = Session::new();
    let ring = json!([[[-2, -2], [2, -2], [2, 2], [-2, 2]]]);
    let family = |category: &str, fill: Value| json!({"name": category, "category": category, "types": {"A": {}}, "symbols": [{"fill": fill, "color": YELLOW}]});
    run(&mut s, "family", family("annotation", json!({"rings": ring})));
    let placed = run(&mut s, "annotation", json!({"family": "annotation", "view": "Level 1", "at": [1000, 1000]}));
    let id = placed["id"].as_u64().unwrap();
    assert!(owned(&plan(&s), id).iter().any(|p| matches!(p, Prim::Fill { color, .. } if is_yellow(*color))));
    let e = s.execute("family", &family("annotation", json!({"rings": ring, "pattern": "Diagonal Up"}))).unwrap_err();
    assert!(e.contains("pattern"), "{e}");
    run(&mut s, "family", family("generic", json!({"rings": ring, "type": "Masking"})));
    let e = s.execute("family", &family("generic", json!({"rings": ring, "type": "Masking", "pattern": "Diagonal Up"}))).unwrap_err();
    assert!(e.contains("either a region type or a fill pattern"), "{e}");
}

/// A folder of its own for a test's files.
fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bimcraft-region-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn the_luminaires_fill_is_exported_to_svg_and_dxf() {
    let mut s = Session::new();
    run(&mut s, "family", luminaire());
    place(&mut s, "Luminaire");
    let dir = folder("export");
    let svg = dir.join("plan.svg");
    run(&mut s, "export", json!({"format": "svg", "view": "Level 1", "path": svg}));
    let text = std::fs::read_to_string(&svg).unwrap();
    assert!(text.to_lowercase().contains("fill=\"#ffd200\""), "the yellow fill in the SVG");
    let dxf = dir.join("plan.dxf");
    run(&mut s, "export", json!({"format": "dxf", "view": "Level 1", "path": dxf}));
    let text = std::fs::read_to_string(&dxf).unwrap();
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let yellow = (255u32 << 16 | 210 << 8).to_string();
    let hatches_in_yellow = lines.windows(2).filter(|w| w[0] == "420" && w[1] == yellow).count();
    assert!(lines.contains(&"HATCH") && hatches_in_yellow >= 2, "two yellow hatches: {hatches_in_yellow}");
    let _ = std::fs::remove_dir_all(dir);
}
