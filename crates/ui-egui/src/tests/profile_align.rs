//! Align (AL) on a profile family's outline in the Family Editor, by clicks as a user aligns: a line of the outline onto a
//! reference plane, the padlock clicked, and the lock carrying the line with the plane once the family is loaded into the
//! project and a labelled dimension flexes it. A 1x board's profile, in inches; and a cornice drawn in a CAD program, read
//! from a file only when `BIMCRAFT_CORNICE` names it (the drawing is a user's, so it isn't kept here).
use super::family_align_forms::lines_of;
use super::family_views::{click_family, editor, open, view};
use super::*;
use bimcraft_core::family::views::Which;
use bimcraft_core::family::{CENTER_FRONT_BACK, CENTER_LEFT_RIGHT, DimRef, Family, PROFILE_SKETCH};
use bimcraft_core::ids::Guid;
use serde_json::{Value, json};

const INCH: f64 = 25.4;

fn g(s: &str) -> Guid {
    serde_json::from_value(json!(s)).unwrap()
}

fn plane(guid: &str, name: &str, start: [f64; 2], end: [f64; 2]) -> Value {
    json!({"guid": guid, "name": name, "start": [start[0], start[1], 0], "end": [end[0], end[1], 0], "up": [0, 0, 1]})
}

/// The family `f` of the project open in its document, in its plan, zoomed in until an inch is `px` pixels or more.
fn opened(f: &Value, px: f32) -> Harness<'static, BimApp> {
    let name = f["name"].as_str().unwrap().to_string();
    let (mut h, _) = open(&format!("family {f}"), &name);
    view(&mut h, Some(Which::Plan));
    for _ in 0..12 {
        let (Some(a), Some(b)) = (editor(&h).views.screen_of([0.0, 0.0, 0.0]), editor(&h).views.screen_of([INCH, 0.0, 0.0])) else {
            panic!("the plan shown")
        };
        if (b - a).length() >= px {
            return h;
        }
        let mid = editor(&h).views.screen_of([4.0 * INCH, 5.0 * INCH, 0.0]).unwrap();
        h.hover_at(mid);
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, 120.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
            source: egui::MouseWheelSource::Unknown,
        });
        h.run();
    }
    panic!("the plan didn't zoom in")
}

/// Align (AL): a click at `reference`, then at `target` (family points), and the padlock it offers clicked.
fn align(h: &mut Harness<BimApp>, reference: [f64; 2], target: [f64; 2]) {
    let status = |h: &Harness<BimApp>| format!("{} / {:?}", h.state().status.text, editor(h).views.status);
    shortcut(h, "AL");
    assert!(editor(h).views.aligning.is_some(), "Align is on");
    click_family(h, [reference[0], reference[1], 0.0]);
    assert!(matches!(editor(h).views.aligning, Some(Some(_))), "a reference at {reference:?}: {}", status(h));
    click_family(h, [target[0], target[1], 0.0]);
    assert!(editor(h).views.align_lock.is_some(), "{target:?} aligned, the padlock offered: {}", status(h));
    h.run();
    let at = editor(h).views.offer_shown.expect("the padlock shown");
    click_at(h, at);
    key(h, Key::Escape);
}

/// The draft's Align locks: their two references.
fn locks(h: &Harness<BimApp>) -> Vec<Vec<DimRef>> {
    editor(h).dimensions.iter().filter(|d| d.alignment).map(|d| d.refs.clone()).collect()
}

/// The outline's line `l` in the editor, as the type previewed flexes it: its ends.
fn line(h: &Harness<BimApp>, l: Guid) -> ([f64; 2], [f64; 2]) {
    let f = editor(h).draft_family().unwrap();
    let flexed = f.flexed(&editor(h).values()).unwrap().into_owned();
    let i = flexed.forms.iter().position(|f| f.guid == PROFILE_SKETCH).expect("the outline, edited as a form");
    lines_of(&flexed, &editor(h).values(), i).into_iter().find(|(g, ..)| *g == l).map(|(_, a, b)| (a, b)).expect("the line")
}

/// The least and greatest corners of the project's profile `name` of type `t`, and its holes.
fn extent(h: &Harness<BimApp>, name: &str, t: &str) -> ([f64; 4], usize) {
    let f = &h.state().session.model.families[name];
    let regions = f.profile_regions(t, &Default::default()).unwrap_or_else(|e| panic!("{t}: {e}"));
    let mut b = [f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY];
    for p in regions.iter().flat_map(|r| &r.outer) {
        b = [b[0].min(p.0), b[1].max(p.0), b[2].min(p.1), b[3].max(p.1)];
    }
    (b, regions.iter().map(|r| r.holes.len()).sum())
}

/// Line `l`'s ends are `a` and `b`, to a millionth of a millimetre.
fn at(h: &Harness<BimApp>, l: &str, a: [f64; 2], b: [f64; 2]) {
    let got = line(h, g(l));
    let close = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).abs() < 1e-6 && (p[1] - q[1]).abs() < 1e-6;
    assert!(close(got.0, a) && close(got.1, b), "{l}: {got:?}, not {a:?} to {b:?}");
}

fn near(a: [f64; 4], b: [f64; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
}

/// Load into Project, over the family it was opened from.
fn load(h: &mut Harness<BimApp>) {
    press(h, "Load into Project");
    press(h, "Overwrite the existing version");
    let said = format!("{} / {:?}", h.state().status.text, h.state().active_family().and_then(|e| e.views.status.clone()));
    assert!(!said.contains("can't") && !said.contains("error"), "loaded: {said}");
}

fn run(h: &mut Harness<BimApp>, c: &str, p: Value) {
    h.state_mut().session.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"));
    h.run();
}

const FACE: &str = "44444444-4444-4444-8444-0000000000f1";
const OUT: &str = "55555555-5555-4555-8555-0000000000f2";
const BACK: &str = "55555555-5555-4555-8555-0000000000f4";

/// A 1x4's profile, 3/4" by 3-1/2", drawn with nothing locked, and a plane Face drawn an inch out from its back.
fn board() -> Value {
    let (t, w) = (0.75 * INCH, 3.5 * INCH);
    json!({"name": "Board", "category": "profile", "types": {"1x4": {}},
    "ref_planes": [plane(FACE, "Face", [INCH, -0.75 * INCH], [INCH, 4.5 * INCH])],
    "profile": [
        {"guid": "55555555-5555-4555-8555-0000000000f1", "start": [0, 0], "end": [t, 0]},
        {"guid": OUT, "start": [t, 0], "end": [t, w]},
        {"guid": "55555555-5555-4555-8555-0000000000f3", "start": [t, w], "end": [0, w]},
        {"guid": BACK, "start": [0, w], "end": [0, 0]}
    ]})
}

#[test]
fn a_profiles_line_aligns_onto_a_plane_by_clicks_and_its_padlock_keeps_it_there_as_the_plane_moves() {
    let mut h = opened(&board(), 24.0);
    // Its back onto Center (Left/Right), where it lies already: it stays, and is locked there.
    align(&mut h, [0.0, -0.5 * INCH], [0.0, 1.75 * INCH]);
    at(&h, BACK, [0.0, 3.5 * INCH], [0.0, 0.0]);
    // Its face onto Face, an inch out: the face moves, its back stays.
    align(&mut h, [INCH, -0.5 * INCH], [0.75 * INCH, 1.75 * INCH]);
    at(&h, OUT, [INCH, 0.0], [INCH, 3.5 * INCH]);
    let (lr, face) = (DimRef::Plane(CENTER_LEFT_RIGHT), DimRef::Plane(g(FACE)));
    assert_eq!(locks(&h), vec![vec![lr, DimRef::Sketch(PROFILE_SKETCH, g(BACK))], vec![face, DimRef::Sketch(PROFILE_SKETCH, g(OUT))]]);
    // Loaded, it is a profile still: its outline an inch thick, the locks on its lines.
    load(&mut h);
    let f: &Family = &h.state().session.model.families["Board"];
    assert!(f.is_profile() && f.forms.is_empty(), "a profile, not a form: {:?}", f.forms.len());
    assert_eq!(f.dimensions.iter().filter(|d| d.alignment).count(), 2);
    assert!(near(extent(&h, "Board", "1x4").0, [0.0, INCH, 0.0, 3.5 * INCH]));
    // Thickness labelled from Center (Left/Right) to Face: a 5/4 type moves Face, and the locked face with it.
    run(
        &mut h,
        "family",
        json!({"name": "Board", "parameter": {"name": "Thickness", "kind": "length", "value": INCH},
               "dimension": {"view": "plan", "refs": [{"plane": CENTER_LEFT_RIGHT}, {"plane": FACE}], "at": [0, -20, 0], "label": "Thickness"},
               "types": {"1x4": {"Thickness": 0.75 * INCH}, "5/4x4": {"Thickness": INCH}}}),
    );
    assert!(near(extent(&h, "Board", "1x4").0, [0.0, 0.75 * INCH, 0.0, 3.5 * INCH]), "{:?}", extent(&h, "Board", "1x4"));
    assert!(near(extent(&h, "Board", "5/4x4").0, [0.0, INCH, 0.0, 3.5 * INCH]));
}

#[test]
fn align_refuses_a_profiles_line_onto_a_plane_it_crosses_and_moves_nothing() {
    let mut h = opened(&board(), 24.0);
    let was = editor(&h).draft_family().unwrap();
    // Center (Front/Back) runs across the board's face: a line can't be both on it and upright.
    shortcut(&mut h, "AL");
    click_family(&mut h, [-0.5 * INCH, 0.0, 0.0]);
    click_family(&mut h, [0.75 * INCH, 1.75 * INCH, 0.0]);
    assert!(editor(&h).views.align_lock.is_none(), "no padlock: nothing aligned");
    let now = editor(&h).draft_family().unwrap();
    assert_eq!(now.forms[0].sketch.len(), was.forms[0].sketch.len());
    at(&h, OUT, [0.75 * INCH, 0.0], [0.75 * INCH, 3.5 * INCH]);
}

/// The cornice's profile as `BIMCRAFT_CORNICE` gives it: its outline's lines, with GUIDs, drawn from its back at x = 0 and
/// its bottom at y = 0, 8-1/2" out and 11-1/4" tall.
fn cornice() -> Option<Value> {
    let path = std::env::var("BIMCRAFT_CORNICE").ok()?;
    let lines: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    Some(json!({"name": "Cornice", "category": "profile", "types": {"11-1/4\"": {}},
        "ref_planes": [
            plane("44444444-4444-4444-8444-0000000000c1", "Face", [9.0 * INCH, -INCH], [9.0 * INCH, 13.0 * INCH]),
            plane("44444444-4444-4444-8444-0000000000c2", "Top", [-INCH, 12.0 * INCH], [10.0 * INCH, 12.0 * INCH])
        ],
        "profile": lines}))
}

/// The cornice's line through family point `q` (mm).
fn through(h: &Harness<BimApp>, q: [f64; 2]) -> Guid {
    let f = editor(h).draft_family().unwrap();
    lines_of(&f, &editor(h).values(), 0)
        .into_iter()
        .find(|(_, a, b)| {
            let (d, e) = ([b[0] - a[0], b[1] - a[1]], [q[0] - a[0], q[1] - a[1]]);
            let len = d[0].hypot(d[1]);
            let t = (d[0] * e[0] + d[1] * e[1]) / (len * len);
            (d[0] * e[1] - d[1] * e[0]).abs() / len < 1e-3 && (0.0..=1.0).contains(&t)
        })
        .map(|(g, ..)| g)
        .expect("a line through the point")
}

/// A cornice drawn in a CAD program (a 2x6 frieze, a bed mould and a fascia moulding, 42 lines in two loops: the void behind
/// the bed mould is a hole), aligned by clicks: its back and bottom onto the centre planes, its fascia's face onto a plane
/// 9" out, its top onto one 12" up. Each lock carries its line when a labelled dimension moves the plane.
#[test]
#[ignore = "reads a user's drawing: BIMCRAFT_CORNICE=profile.json"]
fn a_cornice_from_a_drawing_aligns_and_locks_to_its_planes() {
    let Some(family) = cornice() else { return };
    let mut h = opened(&family, 14.0);
    let (back, bottom) = (through(&h, [0.0, 3.0 * INCH]), through(&h, [0.75 * INCH, 0.0]));
    let (face, top) = (through(&h, [8.5 * INCH, 11.0 * INCH]), through(&h, [8.275 * INCH, 11.25 * INCH]));
    align(&mut h, [0.0, -0.5 * INCH], [0.0, 3.0 * INCH]);
    align(&mut h, [-0.5 * INCH, 0.0], [0.75 * INCH, 0.0]);
    // The fascia's face, 8-1/2" out, onto Face at 9": it moves 1/2", the lines meeting it following.
    align(&mut h, [9.0 * INCH, 0.0], [8.5 * INCH, 11.0 * INCH]);
    let (a, b) = line(&h, face);
    assert!((a[0] - 9.0 * INCH).abs() < 1e-6 && (b[0] - 9.0 * INCH).abs() < 1e-6, "{a:?} {b:?}");
    // Its top, 11-1/4" up, onto Top at 12".
    align(&mut h, [-0.5 * INCH, 12.0 * INCH], [8.75 * INCH, 11.25 * INCH]);
    let (a, b) = line(&h, top);
    assert!((a[1] - 12.0 * INCH).abs() < 1e-6 && (b[1] - 12.0 * INCH).abs() < 1e-6, "{a:?} {b:?}");
    assert_eq!(locks(&h).len(), 4, "{:?}", locks(&h));
    for l in [back, bottom, face, top] {
        assert!(locks(&h).iter().any(|r| r[1] == DimRef::Sketch(PROFILE_SKETCH, l)), "{l} locked");
    }
    load(&mut h);
    let (b, holes) = extent(&h, "Cornice", "11-1/4\"");
    assert!(near(b, [0.0, 9.0 * INCH, 0.0, 12.0 * INCH]), "{b:?}");
    assert_eq!(holes, 1, "the void behind the bed mould");
    // Projection and Height labelled: each type sizes the cornice by its planes.
    let (face_plane, top_plane) = ("44444444-4444-4444-8444-0000000000c1", "44444444-4444-4444-8444-0000000000c2");
    run(
        &mut h,
        "family",
        json!({"name": "Cornice",
               "parameters": [{"name": "Projection", "kind": "length", "value": 9.0 * INCH}, {"name": "Height", "kind": "length", "value": 12.0 * INCH}],
               "dimension": {"view": "plan", "refs": [{"plane": CENTER_LEFT_RIGHT}, {"plane": face_plane}], "at": [0, -40, 0], "label": "Projection"}}),
    );
    run(
        &mut h,
        "family",
        json!({"name": "Cornice",
               "dimension": {"view": "plan", "refs": [{"plane": CENTER_FRONT_BACK}, {"plane": top_plane}], "at": [-40, 0, 0], "label": "Height"},
               "types": {"11-1/4\"": {"Projection": 8.5 * INCH, "Height": 11.25 * INCH}, "12\"": {}}}),
    );
    let f = &h.state().session.model.families["Cornice"];
    assert_eq!(f.dimensions.len(), 6, "the four locks kept: {:?}", f.dimensions.len());
    let (b, holes) = extent(&h, "Cornice", "11-1/4\"");
    assert!(near(b, [0.0, 8.5 * INCH, 0.0, 11.25 * INCH]), "as drawn again: {b:?}");
    assert_eq!(holes, 1);
    assert!(near(extent(&h, "Cornice", "12\"").0, [0.0, 9.0 * INCH, 0.0, 12.0 * INCH]));
    // A wall sweep of each type builds (how tall a sweep of a locked profile stands is the core's test).
    run(&mut h, "wall", json!({"points": [[0, 0], [4000, 0]], "height": 3000}));
    let w = h
        .state()
        .session
        .model
        .elements
        .iter()
        .find_map(|(id, e)| matches!(e, bimcraft_core::model::Element::Wall(_)).then_some(*id))
        .unwrap();
    for t in ["11-1/4\"", "12\""] {
        run(&mut h, "wall_sweep", json!({"walls": [w], "profile": "Cornice", "type": t, "height": 2400}));
    }
}

/// A DXF in inches, written to a file of its own: a 1" by 2" board on `A-DETL` and a diagonal (blocking) on `BLOCKING`.
fn board_dxf(name: &str) -> std::path::PathBuf {
    let mut t = String::from("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    for (layer, a, b) in [
        ("A-DETL", [0.0, 0.0], [1.0, 0.0]),
        ("A-DETL", [1.0, 0.0], [1.0, 2.0]),
        ("A-DETL", [1.0, 2.0], [0.0, 2.0]),
        ("A-DETL", [0.0, 2.0], [0.0, 0.0]),
        ("BLOCKING", [0.0, 0.0], [1.0, 2.0]),
    ] {
        t.push_str(&format!("0\nLINE\n8\n{layer}\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n", a[0], a[1], b[0], b[1]));
    }
    t.push_str("0\nENDSEC\n0\nEOF\n");
    let dir = std::env::temp_dir().join(format!("bimcraft-ui-profile-cad-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("board.dxf");
    std::fs::write(&path, t).unwrap();
    path
}

/// Import CAD on the drawing at `path`, its every layer brought in as profile lines (`profile`) or as symbolic lines, OK
/// pressed.
fn import_all(h: &mut Harness<BimApp>, doc: crate::editor::tabs::DocId, path: &std::path::Path, profile: bool) {
    use crate::editor::cad_dialog::LayerAs;
    h.state_mut().open_cad_dialog(doc, path.to_path_buf());
    h.run();
    for l in &mut editor_mut(h).cad_dialog.as_mut().expect("the dialog open").layers {
        l.into = if profile { LayerAs::Profile } else { LayerAs::Symbolic };
    }
    h.run();
    press(h, "OK");
}

#[test]
fn import_cad_in_a_profile_brings_a_drawing_in_as_its_outline_or_its_symbolic_lines_and_loads_with_them() {
    let (mut h, _) = open(r#"family {"name": "Trim", "category": "profile", "types": {"A": {}}}"#, "Trim");
    assert!(editor(&h).draft_family().unwrap().forms.is_empty(), "an empty profile has no outline yet");
    // Insert's buttons for a profile.
    h.state_mut().active_family_mut().unwrap().doc_tab = crate::editor::DocTab::Insert;
    h.run();
    assert!(h.query_by_label("Import CAD").is_some(), "Revit's one Import CAD, its layers chosen in its dialog");
    let doc = h.state().active_doc().unwrap();
    // The whole drawing as the outline would cross itself (the diagonal): refused, said, the draft as it was.
    let path = board_dxf("editor");
    import_all(&mut h, doc, &path, true);
    h.run();
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert!(editor(&h).draft_family().unwrap().forms.is_empty());
    // Its board alone, written out without the blocking, as the outline; then the blocking as symbolic lines.
    let text = std::fs::read_to_string(&path).unwrap();
    let cut = text.find("0\nLINE\n8\nBLOCKING").unwrap();
    let board = path.with_file_name("board-only.dxf");
    std::fs::write(&board, format!("{}0\nENDSEC\n0\nEOF\n", &text[..cut])).unwrap();
    import_all(&mut h, doc, &board, true);
    h.run();
    assert!(!h.state().status.error, "{}", h.state().status.text);
    assert_eq!(editor(&h).draft_family().unwrap().forms.len(), 1, "the outline, edited as its form");
    import_all(&mut h, doc, &path, false);
    h.run();
    assert!(!h.state().status.error, "{}", h.state().status.text);
    load(&mut h);
    let f = &h.state().session.model.families["Trim"];
    assert_eq!((f.profile.len(), f.symbols.len(), f.forms.len()), (4, 5, 0), "the outline, the drawing's five lines as symbolic");
    assert!(near(extent(&h, "Trim", "A").0, [0.0, INCH, 0.0, 2.0 * INCH]));
}

/// The Create tab shown, as a profile's ribbon has it.
fn create_tab(h: &mut Harness<BimApp>) {
    h.state_mut().active_family_mut().unwrap().doc_tab = crate::editor::DocTab::Create;
    h.run();
}

#[test]
fn a_profiles_create_tab_is_revits_line_detail_component_dimension_and_datum_with_no_forms() {
    let mut h = opened(&board(), 24.0);
    create_tab(&mut h);
    for label in
        ["Line", "Detail Component", "Detail Group", "Reference Plane", "Aligned Dimension", "Angular", "Radial", "Diameter", "Text"]
    {
        assert!(h.query_by_label(label).is_some(), "{label} on a profile's Create tab");
    }
    assert!(h.query_by_role_and_label(Role::ComboBox, "Subcategory:").is_some(), "the Subcategory Line draws in");
    for label in ["Extrusion", "Blend", "Revolve", "Void Forms", "Model Text"] {
        assert!(h.query_by_label(label).is_none(), "no {label}: a profile is lines alone");
    }
    // Text: a note clicked into the plan.
    press(&mut h, "Text");
    click_family(&mut h, [2.0 * INCH, 2.0 * INCH, 0.0]);
    let f = editor(&h).draft_family().unwrap();
    assert_eq!(f.symbols.iter().filter(|y| y.text.is_some()).count(), 1, "{}", h.state().status.text);
}

#[test]
fn line_draws_a_profiles_outline_or_its_symbolic_lines_by_the_subcategory_chosen() {
    let (mut h, _) = open(r#"family {"name": "Trim", "category": "profile", "types": {"A": {}}}"#, "Trim");
    view(&mut h, Some(Which::Plan));
    create_tab(&mut h);
    // Profiles: Line opens the outline's sketch, drawn as a form's is; Finish makes it the outline.
    press(&mut h, "Line");
    assert!(editor(&h).sketching(), "the outline's sketch");
    for q in [[0.0, 0.0], [300.0, 0.0], [300.0, 500.0], [0.0, 500.0], [0.0, 0.0]] {
        click_family(&mut h, [q[0], q[1], 0.0]);
    }
    press(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching(), "{}", h.state().status.text);
    let f = editor(&h).draft_family().unwrap();
    assert_eq!((f.forms.len(), f.forms[0].guid), (1, PROFILE_SKETCH), "the outline, its twin's one form");
    // Symbolic Profile Lines: Line draws a symbolic line in the plan, clicks then Enter.
    create_tab(&mut h);
    choose(&mut h, "Subcategory:", "Symbolic Profile Lines");
    press(&mut h, "Line");
    assert!(!editor(&h).sketching(), "no sketch: a symbolic line");
    click_family(&mut h, [0.0, 0.0, 0.0]);
    click_family(&mut h, [300.0, 500.0, 0.0]);
    key(&mut h, Key::Enter);
    assert_eq!(editor(&h).draft_family().unwrap().symbols.len(), 1, "{}", h.state().status.text);
    load(&mut h);
    let f = &h.state().session.model.families["Trim"];
    assert_eq!((f.profile.len(), f.symbols.len(), f.forms.len()), (4, 1, 0), "the outline and the blocking");
    let (b, _) = extent(&h, "Trim", "A");
    assert!(b.iter().zip([0.0, 300.0, 0.0, 500.0]).all(|(x, y)| (x - y).abs() < 5.0), "{b:?}");
}

#[test]
fn modify_lines_converts_a_profiles_outline_to_symbolic_lines_and_back_by_its_subcategory_or_convert_lines() {
    let mut h = opened(&board(), 24.0);
    let context = |h: &mut Harness<BimApp>| {
        h.state_mut().active_family_mut().unwrap().doc_tab = crate::editor::DocTab::Context;
        h.run();
    };
    // The outline selected: Modify | Lines, its Subcategory Profiles.
    editor_mut(&mut h).select_form(0);
    context(&mut h);
    assert!(h.query_all_by_label("Modify | Lines").count() > 0, "Revit's tab for lines");
    assert!(h.query_by_label("Convert Lines").is_some());
    press(&mut h, "Convert Lines");
    assert!(!h.state().status.error, "{}", h.state().status.text);
    let f = editor(&h).draft_family().unwrap();
    assert_eq!((f.forms.len(), f.symbols.len()), (0, 4), "the outline's four lines symbolic");
    // One symbolic line back alone wouldn't close: refused, said, the draft as it was.
    editor_mut(&mut h).select_symbol(0);
    context(&mut h);
    assert!(h.query_all_by_label("Modify | Lines").count() > 0);
    let was = editor(&h).draft_family().unwrap();
    choose(&mut h, "Subcategory:", "Profiles");
    assert!(h.state().status.error, "an outline of one line: {}", h.state().status.text);
    assert_eq!(editor(&h).draft_family().unwrap(), was);
    // Loaded, the board is symbolic lines alone: drawn where a sweep is cut, built nowhere.
    load(&mut h);
    let f = &h.state().session.model.families["Board"];
    assert_eq!((f.profile.len(), f.symbols.len()), (0, 4));
}

fn editor_mut<'a>(h: &'a mut Harness<'_, BimApp>) -> &'a mut crate::editor::FamilyEditor {
    h.state_mut().active_family_mut().expect("a family open")
}

#[test]
fn import_cads_dialog_brings_each_layer_in_as_profile_lines_symbolic_lines_or_not_at_all() {
    let (mut h, _) = open(r#"family {"name": "Trim", "category": "profile", "types": {"A": {}}}"#, "Trim");
    let doc = h.state().active_doc().unwrap();
    let path = board_dxf("dialog");
    h.state_mut().open_cad_dialog(doc, path);
    h.run();
    // Its layers listed: a layer with lines comes in symbolic unless told, the note's layer is left out.
    let d = editor(&h).cad_dialog.clone().expect("the dialog open");
    let into = |d: &crate::editor::cad_dialog::CadDialog, name: &str| d.layers.iter().find(|l| l.name == name).map(|l| l.into);
    use crate::editor::cad_dialog::LayerAs;
    assert_eq!(into(&d, "BLOCKING"), Some(LayerAs::Symbolic));
    assert_eq!(into(&d, "A-DETL"), Some(LayerAs::Symbolic));
    assert!(h.query_by_label("Import units:").is_some());
    // The board's layer as the outline, by its drop-down; OK brings both in at once.
    choose(&mut h, "A-DETL", "Profile Lines");
    assert_eq!(into(editor(&h).cad_dialog.as_ref().unwrap(), "A-DETL"), Some(LayerAs::Profile));
    press(&mut h, "OK");
    assert!(editor(&h).cad_dialog.is_none(), "closed");
    assert!(!h.state().status.error, "{}", h.state().status.text);
    let f = editor(&h).draft_family().unwrap();
    assert_eq!((f.forms.len(), f.symbols.len()), (1, 1), "the outline and the blocking");
    // Every layer left out: said in the status bar, nothing brought in.
    let path = board_dxf("dialog-none");
    h.state_mut().open_cad_dialog(doc, path);
    h.run();
    for l in &mut editor_mut(&mut h).cad_dialog.as_mut().unwrap().layers {
        l.into = LayerAs::Skip;
    }
    h.run();
    press(&mut h, "OK");
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert_eq!(editor(&h).draft_family().unwrap().symbols.len(), 1);
}

/// A click at family point `p` with `modifiers` held, as a user Ctrl-clicks to add to the selection.
fn click_with(h: &mut Harness<BimApp>, p: [f64; 2], modifiers: egui::Modifiers) {
    let at = editor(h).views.screen_of([p[0], p[1], 0.0]).expect("a view shown");
    h.event(egui::Event::ModifiersChanged(modifiers));
    h.hover_at(at);
    h.run();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers });
    }
    h.run();
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run();
}

#[test]
fn a_click_picks_one_line_of_a_profiles_outline_and_convert_lines_takes_the_lines_picked() {
    let mut h = opened(&board(), 24.0);
    let (t, w) = (0.75 * INCH, 3.5 * INCH);
    let context = |h: &mut Harness<BimApp>| {
        h.state_mut().active_family_mut().unwrap().doc_tab = crate::editor::DocTab::Context;
        h.run();
    };
    // A click on the board's outer side picks that line alone: Modify | Lines, Lines (1) in Properties.
    click_family(&mut h, [t, w / 2.0, 0.0]);
    assert_eq!(editor(&h).picked_outline_lines(), vec![g(OUT)], "the side clicked, alone");
    assert_eq!(editor(&h).views.shapes_shown.len(), 1, "the arrow of the line picked alone");
    // The back lies on the centre plane: a click there picks the outline's line, not the plane.
    click_family(&mut h, [0.0, w / 2.0, 0.0]);
    assert_eq!(editor(&h).picked_outline_lines(), vec![g(BACK)], "{:?}", editor(&h).selection.items());
    click_family(&mut h, [t, w / 2.0, 0.0]);
    context(&mut h);
    assert!(h.query_all_by_label("Modify | Lines").count() > 0);
    assert!(painted_text(&h).contains(&"Lines (1)".to_string()), "Properties counts the lines picked");
    // Convert Lines on it alone: the outline would open, said plainly, the draft as it was.
    let was = editor(&h).draft_family().unwrap();
    press(&mut h, "Convert Lines");
    let said = h.state().status.text.clone();
    assert!(h.state().status.error && said.contains("would leave its outline open"), "{said}");
    assert!(!said.contains("loop is open"), "not the sketch's own words: {said}");
    assert_eq!(editor(&h).draft_family().unwrap(), was);
    // Ctrl adds the top (away from the middle, where its shape handle is), Shift takes it away again.
    click_with(&mut h, [0.2 * t, w], egui::Modifiers::CTRL);
    assert_eq!(editor(&h).picked_outline_lines(), vec![g(OUT), g("55555555-5555-4555-8555-0000000000f3")], "two lines picked");
    context(&mut h);
    assert!(painted_text(&h).contains(&"Lines (2)".to_string()));
    click_with(&mut h, [0.2 * t, w], egui::Modifiers::SHIFT);
    assert_eq!(editor(&h).picked_outline_lines(), vec![g(OUT)], "the top let go");
    // The whole outline (as the browser selects it) converts.
    editor_mut(&mut h).select_form(0);
    context(&mut h);
    press(&mut h, "Convert Lines");
    assert!(!h.state().status.error, "{}", h.state().status.text);
    let f = editor(&h).draft_family().unwrap();
    assert_eq!((f.forms.len(), f.symbols.len()), (0, 4), "the board's four lines symbolic");
    // A symbolic line is picked by a click on it too.
    click_family(&mut h, [t, w / 2.0, 0.0]);
    assert!(editor(&h).selected_symbol().is_some(), "a click on a symbolic line selects it");
}

#[test]
fn a_profile_shows_lines_never_an_extrusions_parts() {
    let mut h = opened(&board(), 24.0);
    editor_mut(&mut h).select_form(0);
    h.state_mut().active_family_mut().unwrap().doc_tab = crate::editor::DocTab::Context;
    h.run();
    for label in [
        "Extrusion",
        "Extrusion Start",
        "Extrusion End",
        "Depth",
        "Edit Extrusion",
        "Join Geometry",
        "Paint",
        "Edit Work Plane",
        "Material",
        "Solid/Void",
    ] {
        assert!(h.query_by_label(label).is_none(), "no {label} on a profile's outline");
    }
    assert!(painted_text(&h).contains(&"Lines (4)".to_string()), "Properties: its lines");
    assert!(h.query_by_label("Edit Lines").is_some(), "its lines drawn again");
    assert!(h.query_by_label("Profile Lines").is_some(), "the browser lists its lines");
    assert!(h.query_by_label("Forms").is_none(), "never forms");
    // Its Create tab has no Connector, and nothing selected, Properties none of a component's placement rows.
    editor_mut(&mut h).selection.clear();
    create_tab(&mut h);
    for label in ["Connector", "Work Plane-Based", "Cut with Voids When Loaded", "Always Vertical"] {
        assert!(h.query_by_label(label).is_none(), "no {label} in a profile");
    }
    // Edit Lines: the outline's sketch, Modify | Place Lines, with no depth or material.
    editor_mut(&mut h).select_form(0);
    h.state_mut().active_family_mut().unwrap().doc_tab = crate::editor::DocTab::Context;
    h.run();
    press(&mut h, "Edit Lines");
    assert!(editor(&h).sketching());
    assert_eq!(editor(&h).sketch_title(), Some("Modify | Place Lines"));
    for label in ["Depth", "Extrusion Start", "Material", "Solid/Void", "Void Extrusion"] {
        assert!(h.query_by_label(label).is_none(), "no {label} while its lines are drawn");
    }
}

#[test]
fn a_small_profile_opens_fitted_to_its_lines_not_to_a_components_room() {
    let f = board();
    let (mut h, _) = open(&format!("family {f}"), "Board");
    view(&mut h, Some(Which::Plan));
    let (a, b) = (editor(&h).views.screen_of([0.0, 0.0, 0.0]).unwrap(), editor(&h).views.screen_of([INCH, 0.0, 0.0]).unwrap());
    // A 3/4" by 3-1/2" board fills the plan: an inch is tens of pixels, not the few of a room two metres round.
    assert!((b - a).length() >= 40.0, "an inch is {} pixels", (b - a).length());
}
