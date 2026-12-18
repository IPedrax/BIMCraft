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
    assert!((lines[0][1].1 - lines[0][0].1 - 1.75 * INCH).abs() < 1e-6, "{lines:?}");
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
    let pts: Vec<crate::geom::P2> = lines.iter().flatten().copied().collect();
    let n = pts.len() as f64;
    let (cx, cy) = (pts.iter().map(|p| p.0).sum::<f64>() / n, pts.iter().map(|p| p.1).sum::<f64>() / n + 100.0);
    let near = crate::render::View { scale: 1200.0 / 600.0, cx, cy, ..fit };
    let png = crate::render::section_png(&s.model, id, near).unwrap();
    std::fs::write(std::path::Path::new(&folder).join("cornice-section.png"), png).unwrap();
}
