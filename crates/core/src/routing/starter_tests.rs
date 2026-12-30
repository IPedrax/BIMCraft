//! The built-in fittings (WP8): each keeps the fitting contract and builds, a new project has them in its language, an
//! elbow takes off R·tan(θ/2), and a coarse plan draws their single line.

use serde_json::{Value, json};

use super::starters;
use crate::engine::Session;
use crate::family::Family;
use crate::geom::P2;
use crate::language::Language;
use crate::render::{self, PAPER, Rgb, View};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

#[test]
fn every_built_in_fitting_keeps_the_contract() {
    let s = Session::new();
    for language in [Language::English, Language::Portuguese] {
        let library = starters::library(language);
        assert!(library.len() >= 30, "{}", library.len());
        for (name, definition) in library {
            let f: Family = serde_json::from_value(definition).unwrap_or_else(|e| panic!("{name}: {e}"));
            // The swing-joint riser keeps none: the solver never places one, a sprinkler is set on it.
            let riser = name == language.word("Swing Joint Riser");
            match f.routing.clone() {
                Some(role) => assert_eq!(f.category.fitting_of(), Some(role.carrier), "{name}"),
                None => assert!(riser, "{name} has a contract"),
            }
            f.check(&|m| s.model.materials.contains_key(m)).unwrap_or_else(|e| panic!("{name}: {e}"));
            // Every type builds its forms, and they are something.
            for ty in f.types.keys() {
                let values = f.values(ty, &Default::default()).unwrap_or_else(|e| panic!("{name} {ty}: {e}"));
                let pieces = f.pieces(&values).unwrap_or_else(|e| panic!("{name} {ty}: {e}"));
                assert!(!pieces.is_empty(), "{name} {ty} builds a body");
            }
        }
    }
    // A new project starts with every one of them.
    for (name, _) in starters::library(Language::English) {
        let riser = name == "Swing Joint Riser";
        assert!(s.model.families.get(&name).is_some_and(|f| f.routing.is_some() || riser), "a new project has {name}");
    }
}

#[test]
fn built_in_fittings_are_named_in_the_projects_language() {
    let mut s = Session::new();
    run(&mut s, "new", json!({"language": "pt"}));
    let f = s.model.families.get("Curva de Tubo").expect("the pipe elbow, in Portuguese");
    assert!(f.parameters.iter().any(|p| p.name == "Diâmetro Nominal"), "{:?}", f.parameters);
    let role = f.routing.as_ref().unwrap();
    assert_eq!(role.sizes[0], vec!["Diâmetro Nominal".to_string()], "the contract names its parameters in the same words");
    assert_eq!(role.angle.as_deref(), Some("Ângulo"));
    assert!(s.model.families.contains_key("Tê de Tubo"));
    assert!(!s.model.families.contains_key("Pipe Elbow"));
}

#[test]
fn an_elbow_at_45_degrees_takes_off_r_tan_22_5() {
    let mut s = Session::new();
    // A round duct elbow of 200 at 45°: its centre line's radius is 1.5 × 200.
    let id =
        run(&mut s, "component", json!({"family": "Round Duct Elbow", "at": [1000, 2000], "offset": 2700, "params": {"Angle": 45}}))["id"]
            .as_u64()
            .unwrap();
    let take_off = 300.0 * 22.5_f64.to_radians().tan();
    let ports = s.model.ports().of(id).to_vec();
    assert_eq!(ports.len(), 2);
    for p in &ports {
        let d = ((p.at[0] - 1000.0).powi(2) + (p.at[1] - 2000.0).powi(2) + (p.at[2] - 2700.0).powi(2)).sqrt();
        assert!((d - take_off).abs() < 1e-6, "{d} against {take_off}: {ports:?}");
    }
    // The outlet turns 45° from the way in (+x, out of the inlet at −x).
    let out = ports[1].dir;
    assert!((out[0] - 45_f64.to_radians().cos()).abs() < 1e-9 && (out[1] - 45_f64.to_radians().sin()).abs() < 1e-9, "{out:?}");
}

/// The pixels that aren't paper round model point `at`, `r` mm each way, of `pm` drawn through `view`.
fn ink(pm: &tiny_skia::Pixmap, view: View, at: P2, r: f64) -> usize {
    let (a, b) = (view.px(at - P2(r, r)), view.px(at + P2(r, r)));
    let (x0, x1) = (a.0.min(b.0) as u32, a.0.max(b.0) as u32);
    let (y0, y1) = (a.1.min(b.1) as u32, a.1.max(b.1) as u32);
    (x0..=x1)
        .flat_map(|x| (y0..=y1).map(move |y| (x, y)))
        .filter(|&(x, y)| pm.pixel(x, y).is_some_and(|c| Rgb(c.red(), c.green(), c.blue()) != PAPER))
        .count()
}

#[test]
fn built_in_fittings_draw_a_single_line_symbol_at_coarse() {
    let mut s = Session::new();
    // A 110 pipe elbow of 90°, low under Level 1's cut: its centre line's arc has radius 165, its middle 45° round.
    run(&mut s, "component", json!({"family": "Pipe Elbow", "at": [2000, 0], "offset": 300, "params": {"Nominal Diameter": 110}}));
    let r = 165.0;
    let mid = P2(2000.0 - r + r * 45_f64.to_radians().sin(), r * (1.0 - 45_f64.to_radians().cos()));
    let view = View { angle: 0.0, scale: 2.0, cx: 2000.0, cy: 0.0, width: 1200, height: 1200 };
    let mut plan = |detail: &str| {
        run(&mut s, "detail", json!({"view": "Level 1", "detail": detail}));
        tiny_skia::Pixmap::decode_png(&render::png(&render::draw(&s.model, 100000, view)).unwrap_or_default()).unwrap()
    };
    let coarse = plan("coarse");
    assert!(ink(&coarse, view, mid, 3.0) > 0, "Coarse: the elbow's centre line through the middle of its arc");
    let fine = plan("fine");
    assert_eq!(ink(&fine, view, mid, 3.0), 0, "Fine: no single line, and its body's outline is well off its centre line");
    // Its body's outer side, a socket's wall (110 × 0.06 + 2) past the pipe's 55, out from the arc's centre.
    let (centre, u) = (P2(2000.0 - r, r), P2(45_f64.to_radians().sin(), -45_f64.to_radians().cos()));
    let outer = r + 55.0 + 8.6;
    assert!(ink(&fine, view, P2(centre.0 + u.0 * outer, centre.1 + u.1 * outer), 3.0) > 0, "Fine: its body's outline");
}
