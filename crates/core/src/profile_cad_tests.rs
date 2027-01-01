//! Import CAD in a family (`import_cad` with `family`): a DXF's lines and arcs exploded into a profile family's outline,
//! which builds, or into its symbolic lines, which draw where a wall sweep of it is cut square and build nothing.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::ids::Id;

const INCH: f64 = 25.4;

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, c: &str, p: Value) -> String {
    match s.execute(c, &p) {
        Ok(r) => panic!("{c} {p} should have been refused, and did {r}"),
        Err(e) => e,
    }
}

/// A DXF in inches: a 1" by 2" board with its top corner rounded by a 1/4" arc on layer `A-DETL`, a diagonal (blocking) on
/// `BLOCKING`, and a note: written to a file of its own, its path.
fn drawing(name: &str) -> String {
    let mut t = String::from("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let line = |t: &mut String, layer: &str, a: [f64; 2], b: [f64; 2]| {
        t.push_str(&format!("0\nLINE\n8\n{layer}\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n", a[0], a[1], b[0], b[1]));
    };
    line(&mut t, "A-DETL", [0.0, 0.0], [1.0, 0.0]);
    line(&mut t, "A-DETL", [1.0, 0.0], [1.0, 1.75]);
    // From (1, 1.75) round to (0.75, 2), about (0.75, 1.75).
    t.push_str("0\nARC\n8\nA-DETL\n10\n0.75\n20\n1.75\n40\n0.25\n50\n0\n51\n90\n");
    line(&mut t, "A-DETL", [0.75, 2.0], [0.0, 2.0]);
    line(&mut t, "A-DETL", [0.0, 2.0], [0.0, 0.0]);
    line(&mut t, "BLOCKING", [0.0, 0.0], [1.0, 1.75]);
    t.push_str("0\nTEXT\n8\nA-ANNO\n10\n0\n20\n3\n40\n0.125\n1\nBOARD\n");
    t.push_str("0\nENDSEC\n0\nEOF\n");
    let dir = std::env::temp_dir().join(format!("bimcraft-profile-cad-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("board.dxf");
    std::fs::write(&path, t).unwrap();
    path.to_string_lossy().into_owned()
}

fn bounds(s: &Session, family: &str) -> [f64; 4] {
    let regions = s.model.families[family].profile_regions("A", &Default::default()).unwrap();
    regions
        .iter()
        .flat_map(|r| &r.outer)
        .fold([f64::MAX, f64::MIN, f64::MAX, f64::MIN], |b, p| [b[0].min(p.0), b[1].max(p.0), b[2].min(p.1), b[3].max(p.1)])
}

#[test]
fn a_drawing_exploded_into_a_profile_builds_its_outline_and_its_blocking_draws_as_symbolic_lines() {
    let path = drawing("explode");
    let mut s = Session::new();
    run(&mut s, "family", json!({"name": "Trim", "category": "profile", "types": {"A": {}}}));
    // Its detail layer as the profile's lines: inches read from the file, the arc kept an arc.
    let r = run(&mut s, "import_cad", json!({"family": "Trim", "path": path, "as": "profile", "layers": ["A-DETL"]}));
    assert_eq!(r["lines"], json!(5), "{r}");
    let f = &s.model.families["Trim"];
    assert!(f.profile.iter().all(|l| !l.guid.is_nil()), "each line its GUID");
    assert!(f.profile.iter().any(|l| matches!(&l.curve, crate::family::sketch::FormCurve::Line { turn: Some(_), .. })), "the arc");
    let b = bounds(&s, "Trim");
    assert!(b.iter().zip([0.0, INCH, 0.0, 2.0 * INCH]).all(|(a, b)| (a - b).abs() < 1e-6), "{b:?}");
    // Its blocking layer as symbolic lines: drawn, never built.
    let r = run(&mut s, "import_cad", json!({"family": "Trim", "path": path, "as": "symbolic", "layers": ["BLOCKING"]}));
    assert_eq!(r["lines"], json!(1), "{r}");
    assert_eq!(s.model.families["Trim"].symbols.len(), 1);
    assert_eq!(bounds(&s, "Trim"), b, "the outline as it was");
    // The whole drawing as symbolic: its note left out, counted.
    run(&mut s, "family", json!({"name": "Notes", "category": "profile", "types": {"A": {}}}));
    let r = run(&mut s, "import_cad", json!({"family": "Notes", "path": path, "as": "symbolic", "at": [100, 0]}));
    assert_eq!(r["left_out"]["text"], json!(1), "{r}");
    // A wall sweep of it: its blocking in a section square to it, from the face out and up.
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [0, 4000]], "height": 3000}))["ids"][0].as_u64().unwrap() as Id;
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Trim", "type": "A", "height": 1000}));
    let lines = crate::walls::sweeps::symbolic(&s.model, w, crate::geom::P2(-2000.0, 2000.0), crate::geom::P2(1.0, 0.0), None);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!((lines[0].pts[1].1 - lines[0].pts[0].1 - 1.75 * INCH).abs() < 1e-6, "{lines:?}");
}

#[test]
fn import_cad_into_a_family_is_refused_saying_why() {
    let path = drawing("refused");
    let mut s = Session::new();
    run(&mut s, "family", json!({"name": "Box", "category": "generic", "types": {"A": {}}}));
    run(&mut s, "family", json!({"name": "Trim", "category": "profile", "types": {"A": {}}}));
    assert!(err(&mut s, "import_cad", json!({"family": "Box", "path": path, "as": "profile"})).contains("isn't a profile family"));
    assert!(err(&mut s, "import_cad", json!({"family": "Trim", "path": path, "as": "solid"})).contains("`as`"));
    assert!(err(&mut s, "import_cad", json!({"family": "Trim", "path": path, "as": "profile", "level": 1})).contains("`level`"));
    assert!(err(&mut s, "import_cad", json!({"family": "Nope", "path": path, "as": "profile"})).contains("no family"));
    assert!(err(&mut s, "import_cad", json!({"family": "Trim", "path": path, "as": "profile", "layers": ["NONE"]})).contains("no lines"));
    // Every layer as the outline: the blocking's diagonal crosses it, so it can't be one; nothing is kept.
    let before = s.model.families["Trim"].clone();
    assert!(!err(&mut s, "import_cad", json!({"family": "Trim", "path": path, "as": "profile"})).is_empty());
    assert_eq!(s.model.families["Trim"], before);
    for bad in [
        json!({"family": "Trim", "path": path, "as": "symbolic", "scale": f64::MAX}),
        json!({"family": "Trim", "path": path, "as": "symbolic", "at": [f64::NAN, 0]}),
        json!({"family": "Trim", "path": "/nowhere/x.dxf", "as": "symbolic"}),
        json!({"family": "Trim", "path": path, "as": "symbolic", "layers": "A"}),
    ] {
        assert!(s.execute("import_cad", &bad).is_err(), "{bad}");
    }
}

/// A cornice drawn in a CAD program (`BIMCRAFT_CORNICE_DXF`; the drawing is a user's, so it isn't kept here), its detail layer
/// exploded into a profile family's outline: its splines read as runs of lines, its arcs kept arcs, and the void behind its
/// bed mould a hole. It is drawn with its back 11-1/2" left of its origin and its bottom 11-1/4" below, so `at` puts that
/// corner on the profile's origin.
#[test]
#[ignore = "reads a user's drawing: BIMCRAFT_CORNICE_DXF=cornice.dxf"]
fn a_cornice_drawn_in_cad_explodes_into_a_profile_that_builds() {
    let Ok(path) = std::env::var("BIMCRAFT_CORNICE_DXF") else { return };
    let mut s = Session::new();
    run(&mut s, "family", json!({"name": "Cornice", "category": "profile", "types": {"A": {}}}));
    let r = run(
        &mut s,
        "import_cad",
        json!({"family": "Cornice", "path": path, "as": "profile", "layers": ["A-DETL"], "at": [11.5 * INCH, 11.25 * INCH]}),
    );
    let b = bounds(&s, "Cornice");
    assert!(b.iter().zip([0.0, 8.5 * INCH, 0.0, 11.25 * INCH]).all(|(a, b)| (a - b).abs() < 1e-3), "{b:?} {r}");
    let regions = s.model.families["Cornice"].profile_regions("A", &Default::default()).unwrap();
    assert_eq!(regions.iter().map(|r| r.holes.len()).sum::<usize>(), 1, "the void behind the bed mould");
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "height": 3000}))["ids"][0].as_u64().unwrap() as Id;
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Cornice", "type": "A", "height": 2400}));
}

/// A picture of a section cut square to a wall sweep of the cornice (`BIMCRAFT_CORNICE_DXF`) exploded into its profile, the
/// frieze's blocking crossed by two symbolic lines, written to `BIMCRAFT_SHOTS` as `cornice-section.png`.
#[test]
#[ignore = "writes a picture of a user's drawing: BIMCRAFT_SHOTS=dir BIMCRAFT_CORNICE_DXF=cornice.dxf"]
fn cornice_section_shot() {
    let (Ok(path), Ok(folder)) = (std::env::var("BIMCRAFT_CORNICE_DXF"), std::env::var("BIMCRAFT_SHOTS")) else { return };
    let mut s = Session::new();
    run(&mut s, "units", json!({"length": "ft-in", "area": "ft2"}));
    run(&mut s, "family", json!({"name": "Cornice", "category": "profile", "types": {"A": {}}}));
    let at = [11.5 * INCH, 11.25 * INCH];
    run(&mut s, "import_cad", json!({"family": "Cornice", "path": path, "as": "profile", "layers": ["A-DETL"], "at": at}));
    // The 2x frieze's blocking, crossed as a section draws blocking.
    let (w, h) = (1.5 * INCH, 6.75 * INCH);
    run(&mut s, "family", json!({"name": "Cornice", "symbols": [{"line": [[0, 0], [w, h]]}, {"line": [[w, 0], [0, h]]}]}));
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "height": 3000}))["ids"][0].as_u64().unwrap() as Id;
    run(&mut s, "wall_sweep", json!({"walls": [wall], "profile": "Cornice", "type": "A", "height": 2700}));
    let id = run(&mut s, "section", json!({"start": [2000, -1500], "end": [2000, 1500]}))["id"].as_u64().unwrap() as Id;
    // Drawn as a detail is, at 1 : 5.
    run(&mut s, "scale", json!({"view": id, "scale": 5}));
    let fit = crate::render::section_fit(&s.model, id, 1200, 900);
    let lines = crate::walls::sweeps::symbolic(&s.model, wall, crate::geom::P2(2000.0, -1500.0), crate::geom::P2(0.0, 1.0), None);
    assert_eq!(lines.len(), 2, "{lines:?}");
    let png = crate::render::section_png(&s.model, id, fit).unwrap();
    std::fs::write(std::path::Path::new(&folder).join("cornice-section-whole.png"), png).unwrap();
    // Close in on the cornice: about 2' across.
    let pts: Vec<crate::geom::P2> = lines.iter().flat_map(|l| &l.pts).copied().collect();
    let n = pts.len() as f64;
    let (cx, cy) = (pts.iter().map(|p| p.0).sum::<f64>() / n, pts.iter().map(|p| p.1).sum::<f64>() / n + 100.0);
    let near = crate::render::View { scale: 1200.0 / 600.0, cx, cy, ..fit };
    let png = crate::render::section_png(&s.model, id, near).unwrap();
    std::fs::write(std::path::Path::new(&folder).join("cornice-section.png"), png).unwrap();
}

/// The profile lines' GUIDs, in order, and the symbols'.
fn guids(s: &Session, family: &str) -> (Vec<String>, Vec<String>) {
    let f = &s.model.families[family];
    (f.profile.iter().map(|l| l.guid.to_string()).collect(), f.symbols.iter().map(|y| y.guid.to_string()).collect())
}

#[test]
fn convert_lines_turns_a_profiles_lines_symbolic_and_back_keeping_their_formulas() {
    let mut s = Session::new();
    // A board W by H, its sides formulas; a diagonal drawn as a symbolic line; and a lock on its right side.
    let side = |a: [Value; 2], b: [Value; 2]| json!({"start": a, "end": b});
    run(
        &mut s,
        "family",
        json!({"name": "Board", "category": "profile",
            "parameters": [{"name": "W", "kind": "length", "value": 25}, {"name": "H", "kind": "length", "value": 50}],
            "types": {"A": {}},
            "profile": [side([json!(0), json!(0)], [json!("W"), json!(0)]), side([json!("W"), json!(0)], [json!("W"), json!("H")]),
                side([json!("W"), json!("H")], [json!(0), json!("H")]), side([json!(0), json!("H")], [json!(0), json!(0)])],
            "symbols": [{"line": [[0, 0], ["W", "H"]]}]}),
    );
    let (outline, symbols) = guids(&s, "Board");
    assert_eq!((outline.len(), symbols.len()), (4, 1));
    // The diagonal into the outline is refused: the outline would not close, so the family is as it was.
    let e = err(&mut s, "convert_lines", json!({"family": "Board", "lines": [symbols[0]]}));
    assert!(e.contains("Board"), "{e}");
    assert_eq!(guids(&s, "Board"), (outline.clone(), symbols.clone()));
    // The whole outline made symbolic: drawn and never built, its formulas kept.
    let r = run(&mut s, "convert_lines", json!({"family": "Board", "lines": outline}));
    assert_eq!((r["symbolic"].clone(), r["profile"].clone()), (json!(4), json!(0)), "{r}");
    let f = &s.model.families["Board"];
    assert!(f.profile.is_empty());
    assert_eq!(f.symbols.len(), 5);
    assert_eq!(serde_json::to_value(&f.symbols[2].line).unwrap(), json!([["W", 0.0], ["W", "H"]]), "{:?}", f.symbols[2]);
    // And back: the board builds again, W by H.
    let back: Vec<String> = guids(&s, "Board").1[1..].to_vec();
    let r = run(&mut s, "convert_lines", json!({"family": "Board", "lines": back}));
    assert_eq!((r["symbolic"].clone(), r["profile"].clone()), (json!(0), json!(4)), "{r}");
    assert_eq!(bounds(&s, "Board"), [0.0, 25.0, 0.0, 50.0]);
    assert_eq!(s.model.families["Board"].symbols.len(), 1, "the diagonal stays symbolic");
}

#[test]
fn convert_lines_on_one_line_of_a_closed_outline_says_the_outline_would_open_and_changes_nothing() {
    let mut s = Session::new();
    // A board's outline, its top missing, drawn as a symbolic line.
    let side = |a: [f64; 2], b: [f64; 2]| json!({"start": a, "end": b});
    run(
        &mut s,
        "family",
        json!({"name": "Board", "category": "profile", "types": {"A": {}},
            "profile": [side([0.0, 0.0], [25.0, 0.0]), side([25.0, 0.0], [25.0, 50.0]), side([25.0, 50.0], [0.0, 50.0]),
                side([0.0, 50.0], [0.0, 0.0])],
            "symbols": [{"line": [[0, 60], [25, 60]]}]}),
    );
    let (outline, symbols) = guids(&s, "Board");
    // One side of the outline made symbolic: the outline would no longer close, said plainly, and nothing changes.
    for lines in [vec![outline[1].clone()], vec![symbols[0].clone()]] {
        let e = err(&mut s, "convert_lines", json!({"family": "Board", "lines": lines}));
        assert!(e.contains("would leave its outline open"), "{e}");
        assert!(e.contains("Convert every line of a loop together"), "{e}");
        assert_eq!(guids(&s, "Board"), (outline.clone(), symbols.clone()));
    }
    // A view picks one line of the outline, as its twin draws it: the right side by a click beside it, nothing inside.
    let twin = s.model.families["Board"].profile_twin().unwrap();
    let v = twin.values("A", &Default::default()).unwrap();
    let at = |x: f64, y: f64| twin.profile_line_at(&v, crate::geom::P2(x, y), 1.0).map(|g| g.to_string());
    assert_eq!(at(25.5, 20.0), Some(outline[1].clone()));
    assert_eq!(at(12.0, 20.0), None);
}

#[test]
fn convert_lines_keeps_an_arc_an_arc_and_refuses_what_isnt_a_line() {
    let path = drawing("convert");
    let mut s = Session::new();
    run(&mut s, "family", json!({"name": "Trim", "category": "profile", "types": {"A": {}}}));
    run(&mut s, "import_cad", json!({"family": "Trim", "path": path, "as": "profile", "layers": ["A-DETL"]}));
    let b = bounds(&s, "Trim");
    // The outline made symbolic: its corner's arc an arc, not a line.
    let (outline, _) = guids(&s, "Trim");
    assert_eq!(outline.len(), 5);
    run(&mut s, "convert_lines", json!({"family": "Trim", "lines": outline}));
    let f = &s.model.families["Trim"];
    assert!(f.profile.is_empty());
    assert_eq!(f.symbols.iter().filter(|y| y.arc.is_some()).count(), 1, "{:?}", f.symbols);
    // And back: the same board, its corner an arc again.
    let (_, symbols) = guids(&s, "Trim");
    run(&mut s, "convert_lines", json!({"family": "Trim", "lines": symbols}));
    let back = bounds(&s, "Trim");
    assert!(back.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6), "{back:?} {b:?}");
    let f = &s.model.families["Trim"];
    let arc = f
        .profile
        .iter()
        .find(|l| matches!(&l.curve, crate::family::sketch::FormCurve::Line { turn: Some(_), .. }))
        .map(|l| l.guid.to_string());
    assert!(arc.is_some(), "the board's corner is an arc");
    run(&mut s, "family", json!({"name": "Spare", "category": "profile", "types": {"A": {}}, "symbols": [{"line": [[0, 0], [9, 9]]}]}));
    let e = err(&mut s, "convert_lines", json!({"family": "Trim", "lines": [arc.clone().unwrap(), "not-a-guid"]}));
    assert!(e.contains("not-a-guid"), "{e}");
    // A text isn't a line; another family's line isn't this one's; a family that isn't a profile has no outline.
    run(
        &mut s,
        "family",
        json!({"name": "Noted", "category": "profile", "types": {"A": {}},
        "symbols": [{"text": {"at": [0, 0], "height": 3, "value": "BOARD"}}]}),
    );
    let text = guids(&s, "Noted").1[0].clone();
    let e = err(&mut s, "convert_lines", json!({"family": "Noted", "lines": [text]}));
    assert!(e.contains("text"), "{e}");
    let spare = guids(&s, "Spare").1[0].clone();
    let e = err(&mut s, "convert_lines", json!({"family": "Trim", "lines": [spare]}));
    assert!(e.contains("Trim"), "{e}");
    run(&mut s, "family", json!({"name": "Box", "category": "generic", "types": {"A": {}}, "symbols": [{"line": [[0, 0], [9, 9]]}]}));
    let boxed = guids(&s, "Box").1[0].clone();
    let e = err(&mut s, "convert_lines", json!({"family": "Box", "lines": [boxed]}));
    assert!(e.contains("profile"), "{e}");
    // The arc alone made symbolic: the outline no longer closes, refused; hostile input never panics.
    assert!(s.execute("convert_lines", &json!({"family": "Trim", "lines": [arc.unwrap()]})).is_err());
    for p in [
        json!({}),
        json!({"family": 3}),
        json!({"family": "Trim", "lines": "x"}),
        json!({"family": "Trim", "lines": []}),
        json!({"family": "Trim", "lines": [1e300]}),
        json!({"family": "Nope", "lines": ["a"]}),
        json!({"family": "Trim", "lines": [], "to": 1}),
    ] {
        assert!(s.execute("convert_lines", &p).is_err(), "{p}");
    }
    assert!(s.model.families["Trim"].profile_regions("A", &Default::default()).is_ok());
}

#[test]
fn dxf_layers_lists_a_drawings_layers_and_what_each_holds_bringing_nothing_in() {
    let path = drawing("layers");
    let mut s = Session::new();
    let before = s.model.clone();
    let r = run(&mut s, "dxf_layers", json!({"path": path}));
    assert_eq!(r["unit"], json!("in"), "{r}");
    let layers = r["layers"].as_array().unwrap();
    let of = |name: &str| layers.iter().find(|l| l["name"] == json!(name)).cloned().unwrap_or_else(|| panic!("{name} in {r}"));
    assert_eq!((of("A-DETL")["entities"].clone(), of("A-DETL")["lines"].clone()), (json!(5), json!(5)));
    assert_eq!(of("BLOCKING")["lines"], json!(1));
    assert_eq!((of("A-ANNO")["entities"].clone(), of("A-ANNO")["lines"].clone()), (json!(1), json!(0)), "a note is no line");
    assert_eq!(of("A-DETL")["shown"], json!(true));
    assert!(std::sync::Arc::ptr_eq(&before, &s.model) || *before == *s.model, "nothing brought in");
    for p in [json!({}), json!({"path": 3}), json!({"path": "nowhere.dxf"}), json!({"path": path, "as": "profile"})] {
        assert!(s.execute("dxf_layers", &p).is_err(), "{p}");
    }
}

/// A CAD detail's small radii (1/16" to 1/4" eased edges, a 1/8" bolt hole) make a profile that builds: an arc's chords are
/// never cut shorter than a sketch can tell apart, so a small arc isn't refused as a polyline with points too close.
#[test]
fn a_profile_with_small_radii_and_a_small_hole_builds_and_sweeps() {
    let mut s = Session::new();
    let r = INCH / 16.0;
    let (w, h) = (INCH, 2.0 * INCH);
    // A 1" by 2" board, its top corners eased 1/16" and 1/4", and a 1/8" hole.
    let big = INCH / 4.0;
    let outline = json!([
        {"start": [0, 0], "end": [w, 0]},
        {"start": [w, 0], "end": [w, h - r]},
        {"start": [w, h - r], "end": [w - r, h], "turn": 90},
        {"start": [w - r, h], "end": [big, h]},
        {"start": [big, h], "end": [0, h - big], "turn": 90},
        {"start": [0, h - big], "end": [0, 0]},
        {"centre": [w / 2.0, h / 2.0], "radius": INCH / 16.0},
    ]);
    run(&mut s, "family", json!({"name": "Eased", "category": "profile", "types": {"A": {}}, "profile": outline}));
    let regions = s.model.families["Eased"].profile_regions("A", &Default::default()).unwrap();
    assert_eq!(regions.len(), 1, "one board");
    assert_eq!(regions[0].holes.len(), 1, "its hole kept");
    let b = bounds(&s, "Eased");
    assert!(b.iter().zip([0.0, w, 0.0, h]).all(|(a, b)| (a - b).abs() < 1e-6), "{b:?}");
    // Every chord longer than what a sketch joins.
    for ring in regions.iter().flat_map(|r| std::iter::once(&r.outer).chain(r.holes.iter())) {
        let shortest = ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| a.dist(*b)).fold(f64::MAX, f64::min);
        assert!(shortest > crate::sketch::JOIN, "{shortest} mm");
    }
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [0, 4000]], "height": 3000}))["ids"][0].as_u64().unwrap() as Id;
    run(&mut s, "wall_sweep", json!({"walls": [wall], "profile": "Eased", "type": "A", "height": 1000}));
    assert_eq!(s.model.wall(wall).unwrap().sweeps.len(), 1);
}

/// A symbolic line made a profile line leaves the group it was in, the group's array with it, and the dimension measuring to
/// it goes; one that stays keeps its own.
#[test]
fn a_grouped_and_dimensioned_symbolic_line_converts_leaving_its_group_its_array_and_its_dimension() {
    let mut s = Session::new();
    let line = |a: [f64; 2], b: [f64; 2]| json!({"line": [a, b]});
    run(
        &mut s,
        "family",
        json!({"name": "Board", "category": "profile", "types": {"A": {}},
            "symbols": [line([0.0, 0.0], [25.0, 0.0]), line([25.0, 0.0], [25.0, 50.0]), line([25.0, 50.0], [0.0, 50.0]),
                line([0.0, 50.0], [0.0, 0.0]), line([60.0, 0.0], [60.0, 50.0]), line([70.0, 0.0], [70.0, 50.0])]}),
    );
    let (_, y) = guids(&s, "Board");
    let (one, two) = (crate::ids::Guid::new().to_string(), crate::ids::Guid::new().to_string());
    let across = |a: &str, b: &str| json!({"kind": "aligned", "view": "plan", "at": [0, 80, 0], "refs": [{"symbol": a, "edge": 0}, {"symbol": b, "edge": 0}]});
    run(
        &mut s,
        "family",
        json!({"name": "Board", "groups": [{"guid": one, "name": "Box", "symbols": y[..4]}, {"guid": two, "name": "Marks", "symbols": y[4..]}],
            "arrays": [{"group": one, "count": 2, "to": [200, 0]}, {"group": two, "count": 2, "to": [0, 200]}],
            "dimensions": [across(&y[3], &y[1]), across(&y[4], &y[5])]}),
    );
    let r = run(&mut s, "convert_lines", json!({"family": "Board", "lines": y[..4]}));
    assert_eq!((r["profile"].clone(), r["dimensions_dropped"].clone()), (json!(4), json!(1)), "{r}");
    let f = &s.model.families["Board"];
    assert_eq!((f.profile.len(), f.symbols.len()), (4, 2));
    assert_eq!(f.groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Marks"]);
    assert_eq!((f.arrays.len(), f.dimensions.len()), (1, 1), "the other group's array and dimension stay");
}

/// A drawing's arc comes in as a symbolic arc, and its long polyline as lines a symbol holds, end to end.
#[test]
fn a_drawings_arcs_and_long_polylines_come_in_as_symbols_the_family_takes() {
    let path = drawing("symbolic");
    let mut s = Session::new();
    run(&mut s, "family", json!({"name": "Trim", "category": "profile", "types": {"A": {}}}));
    run(&mut s, "import_cad", json!({"family": "Trim", "path": path, "as": "symbolic", "layers": ["A-DETL"], "angle": 90}));
    let f = &s.model.families["Trim"];
    assert_eq!((f.symbols.len(), f.symbols.iter().filter(|y| y.arc.is_some()).count()), (5, 1), "{:?}", f.symbols);
    // Turned with the drawing: the box round it is the board's lying on its side.
    let b = crate::family::annotation::bounds(&s.model, f, &Default::default()).unwrap().unwrap();
    assert!((b[0].0 + 2.0 * INCH).abs() < 1e-3 && (b[1].1 - INCH).abs() < 1e-3, "{b:?}");
    // 150 points in one polyline: more than a symbol's line holds.
    let mut t = String::from("0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n0\n90\n150\n70\n0\n");
    (0..150).for_each(|k| t.push_str(&format!("10\n{}\n20\n{}\n", k, k % 2)));
    t.push_str("0\nENDSEC\n0\nEOF\n");
    let long = std::path::Path::new(&path).with_file_name("long.dxf");
    std::fs::write(&long, t).unwrap();
    run(&mut s, "family", json!({"name": "Long", "category": "profile", "types": {"A": {}}}));
    run(&mut s, "import_cad", json!({"family": "Long", "path": long.to_string_lossy(), "as": "symbolic", "scale": 1}));
    let f = &s.model.families["Long"];
    assert_eq!(f.symbols.iter().map(|y| y.line.len()).collect::<Vec<_>>(), [64, 64, 24]);
    assert!(f.symbols.windows(2).all(|w| w[0].line.last() == w[1].line.first()), "each starts where the last ended");
}

/// A drawing of more short lines than a family holds has those that meet joined; one of fewer comes in line by line.
#[test]
fn a_drawing_of_many_short_lines_comes_in_joined_where_they_meet() {
    let mut s = Session::new();
    for (name, lines, symbols) in [("Few", 200, 200), ("Many", 300, 5)] {
        let mut t = String::from("0\nSECTION\n2\nENTITIES\n");
        let y = |k: usize| 40.0 * (k as f64 / 50.0).sin();
        (0..lines).for_each(|k| t.push_str(&format!("0\nLINE\n8\n0\n10\n{k}\n20\n{}\n11\n{}\n21\n{}\n", y(k), k + 1, y(k + 1))));
        t.push_str("0\nENDSEC\n0\nEOF\n");
        let path = std::path::PathBuf::from(drawing(name)).with_file_name(format!("{name}.dxf"));
        std::fs::write(&path, t).unwrap();
        run(&mut s, "family", json!({"name": name, "category": "annotation", "types": {"A": {}}}));
        let r = run(&mut s, "import_cad", json!({"family": name, "path": path.to_string_lossy(), "as": "symbolic", "scale": 1}));
        assert_eq!((r["lines"].as_u64(), r["joined"].as_u64()), (Some(lines as u64), Some((lines - symbols) as u64)), "{r}");
        assert_eq!(s.model.families[name].symbols.len(), symbols);
    }
}
