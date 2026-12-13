//! The IEC 60617 / AREI symbol set: every family loads through the real command, in each language, and draws where its data says.

use serde_json::{Value, json};

use super::*;
use crate::engine::Session;
use crate::family::{MAX_PROFILE, MAX_SYMBOLS};
use crate::geom::P2;

const EXPECTED_FAMILIES: usize = 54;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn names(n: Names) -> Vec<String> {
    families("iec60617", n).into_iter().map(|(name, _)| name).collect()
}

#[test]
fn the_set_has_fifty_four_families_with_3d_forms_where_modeled() {
    let all = families("iec60617", Names::English);
    assert_eq!(all.len(), EXPECTED_FAMILIES);
    let modeled = ["Socket (IEC 60617)", "Dishwasher", "Washing machine", "Tumble dryer", "Refrigerator", "Freezer"];
    for (name, f) in &all {
        if modeled.contains(&name.as_str()) {
            assert!(!f.forms.is_empty(), "{name}: has 3D forms");
        } else {
            assert!(f.forms.is_empty(), "{name}: a flat plan symbol");
        }
        assert!(!f.types.is_empty(), "{name}: at least one type");
        assert!(!f.symbols.is_empty() && f.symbols.len() <= MAX_SYMBOLS, "{name}");
        assert!(f.symbols.iter().all(|s| s.line.len() <= MAX_PROFILE), "{name}");
        assert!(f.parameters.iter().any(|p| p.name == "Circuit" && p.instance), "{name}: Circuit instance parameter");
        assert!(f.parameters.iter().any(|p| p.name == "Label Position" && p.instance), "{name}: Label Position parameter");
    }
    assert_eq!(families("arei", Names::English).len(), EXPECTED_FAMILIES, "arei alias");
    assert!(families("nothing", Names::English).is_empty());
}

#[test]
fn every_family_loads_through_the_family_command_and_the_model_still_checks() {
    for n in [Names::English, Names::Dutch, Names::French] {
        let mut s = Session::new();
        let before = s.model.families.len();
        let r = run(
            &mut s,
            "symbol_set",
            json!({"set": "iec60617", "names": match n { Names::English => "en", Names::Dutch => "nl", Names::French => "fr" }}),
        );
        assert_eq!(r["loaded"].as_array().map(Vec::len), Some(EXPECTED_FAMILIES), "{n:?}");
        assert_eq!(s.model.families.len(), before + EXPECTED_FAMILIES, "{n:?}");
        assert_eq!(s.model.check(), Ok(()), "{n:?}");
        // The same through the plain `family` command, one at a time, as a user's file would load.
        let mut t = Session::new();
        for (name, f) in families("iec60617", n) {
            let mut v = serde_json::to_value(&f).unwrap();
            v["name"] = json!(name);
            run(&mut t, "family", v);
        }
        assert_eq!(t.model.check(), Ok(()), "{n:?}");
    }
}

#[test]
fn names_exist_in_each_language_and_are_unique_in_it_and_against_the_starter_families() {
    use crate::language::Language;
    for n in [Names::English, Names::Dutch, Names::French] {
        let list = names(n);
        let unique: std::collections::BTreeSet<&String> = list.iter().collect();
        assert_eq!(unique.len(), EXPECTED_FAMILIES, "{n:?}");
        assert!(list.iter().all(|x| !x.trim().is_empty()), "{n:?}");
    }
    assert_ne!(names(Names::English), names(Names::Dutch));
    assert_ne!(names(Names::English), names(Names::French));
    // None collides with a family a new project has, so loading never skips one.
    for language in Language::ALL {
        let m = crate::model::Model::new_in("x", language);
        for n in [Names::English, Names::of(language)] {
            for name in names(n) {
                assert!(!m.families.contains_key(&name), "{language:?}: {name}");
            }
        }
    }
}

#[test]
fn loading_twice_changes_nothing_and_never_overwrites_an_edited_family() {
    let mut s = Session::new();
    run(&mut s, "symbol_set", json!({"set": "iec60617"}));
    let once = serde_json::to_string(&s.model.families).unwrap();
    run(&mut s, "family", json!({"name": "Bell", "symbols": [{"dot": {"centre": [0, 0], "radius": 10}}]}));
    let edited = serde_json::to_string(&s.model.families).unwrap();
    let r = run(&mut s, "symbol_set", json!({"set": "iec60617"}));
    assert_eq!(r["loaded"], json!([]));
    assert_eq!(r["kept"].as_array().map(Vec::len), Some(EXPECTED_FAMILIES));
    assert_eq!(serde_json::to_string(&s.model.families).unwrap(), edited);
    assert_ne!(once, edited);
    let mut t = Session::new();
    run(&mut t, "symbol_set", json!({"set": "iec60617"}));
    let first = serde_json::to_string(&t.model.to_json()).unwrap();
    run(&mut t, "symbol_set", json!({"set": "iec60617"}));
    assert_eq!(serde_json::to_string(&t.model.to_json()).unwrap(), first, "ids and GUIDs too");
}

#[test]
fn a_french_project_gets_french_names_and_a_dutch_one_dutch() {
    let mut s = Session::new();
    run(&mut s, "language", json!({"code": "fr"}));
    run(&mut s, "symbol_set", json!({"set": "iec60617"}));
    assert!(s.model.families.contains_key("Interrupteur (IEC 60617)"));
    assert!(!s.model.families.contains_key("Switch (IEC 60617)"));
    let mut d = Session::new();
    run(&mut d, "language", json!({"code": "nl"}));
    run(&mut d, "symbol_set", json!({"set": "iec60617"}));
    assert!(d.model.families.contains_key("Schakelaar (IEC 60617)"));
    assert_eq!(d.model.families["Schakelaar (IEC 60617)"].category, Category::Switch);
    assert!(!d.model.families.contains_key("Switch (IEC 60617)"));
    // Asked for by name, Dutch comes in a project of any language.
    let mut e = Session::new();
    run(&mut e, "symbol_set", json!({"set": "iec60617", "names": "nl"}));
    assert!(e.model.families.contains_key("Schakelaar (IEC 60617)"));
    // Another language falls back to English.
    let mut p = Session::new();
    run(&mut p, "language", json!({"code": "pt"}));
    run(&mut p, "symbol_set", json!({"set": "iec60617"}));
    assert!(p.model.families.contains_key("Switch (IEC 60617)"));
}

#[test]
fn bad_asks_are_refused_saying_what_to_ask() {
    let mut s = Session::new();
    for p in [
        json!({}),
        json!({"set": "nope"}),
        json!({"set": "iec60617", "names": "xx"}),
        json!({"set": 5}),
        json!({"set": "iec60617", "names": []}),
    ] {
        let e = s.execute("symbol_set", &p).unwrap_err();
        assert!(e.contains("symbol_set"), "{p}: {e}");
    }
    assert_eq!(s.model.check(), Ok(()));
}

#[test]
fn the_categories_follow_the_kind_of_device() {
    let all: std::collections::BTreeMap<String, Family> = families("iec60617", Names::English).into_iter().collect();
    let cat = |n: &str| all[n].category;
    assert_eq!(cat("Switch (IEC 60617)"), Category::Switch);
    assert_eq!(cat("Push button"), Category::Switch);
    assert_eq!(cat("Socket (IEC 60617)"), Category::Outlet);
    assert_eq!(cat("Data socket"), Category::DataOutlet);
    assert_eq!(cat("Light point"), Category::Lighting);
    assert_eq!(cat("Cooker"), Category::Generic);
    assert_eq!(cat("Circuit breaker, 20 A curve C"), Category::Generic);
}

/// What component `id` draws in the plan of Level 1: open lines and filled rings, in model mm.
fn ink(s: &Session, id: u64) -> (Vec<Vec<P2>>, Vec<Vec<P2>>) {
    let view = crate::render::View { angle: 0.0, scale: 0.5, cx: 1000.0, cy: 1000.0, width: 1000, height: 800 };
    let d = crate::render::draw(&s.model, 100000, view);
    let (mut lines, mut fills) = (Vec::new(), Vec::new());
    for (p, _) in d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(id)) {
        match p {
            crate::render::Prim::Line { pts, .. } => lines.push(pts.iter().map(|q| view.mm(*q)).collect()),
            crate::render::Prim::Fill { rings, .. } => fills.extend(rings.iter().map(|r| r.iter().map(|q| view.mm(*q)).collect())),
            _ => {}
        }
    }
    (lines, fills)
}

fn place(s: &mut Session, family: &str, at: [f64; 2]) -> u64 {
    run(s, "component", json!({"family": family, "at": at}))["id"].as_u64().unwrap()
}

#[test]
fn a_placed_cooker_draws_its_box_and_rings_with_configurable_lead() {
    let mut s = Session::new();
    run(&mut s, "symbol_set", json!({"set": "iec60617"}));
    let id = place(&mut s, "Cooker", [1000.0, 1000.0]);
    let (lines, fills) = ink(&s, id);
    let near = |a: P2, x: f64, y: f64| a.dist(P2(x, y)) < 2.0;
    // By default (Lead = 0), the horizontal lead on the left is omitted.
    assert!(!lines.iter().any(|l| l.len() == 2 && l[0].0 < 900.0), "lead omitted by default");
    assert!(
        lines.iter().any(|l| l.len() == 5 && l.iter().any(|p| near(*p, 1432.9, 1214.5)) && l.iter().any(|p| near(*p, 1000.0, 785.5))),
        "the box"
    );
    assert_eq!(fills.len(), 3, "three solid dots");
    let centres: Vec<P2> = fills
        .iter()
        .map(|r| P2(r.iter().map(|p| p.0).sum::<f64>() / r.len() as f64, r.iter().map(|p| p.1).sum::<f64>() / r.len() as f64))
        .collect();
    for (x, y) in [(1101.4, 1113.1), (1308.1, 1113.1), (1308.1, 894.7)] {
        assert!(centres.iter().any(|c| near(*c, x, y)), "a dot at {x}, {y}: {centres:?}");
    }
    // Setting Lead = 1 adds the left lead.
    run(&mut s, "modify", json!({"id": id, "params": {"Lead": 1}}));
    let (with_lead, _) = ink(&s, id);
    assert!(with_lead.iter().any(|l| l.len() == 2 && near(l[0], 1000.0 - 350.0, 1000.0) && near(l[1], 1000.0, 1000.0)), "left lead");
}

#[test]
fn a_circuit_breaker_draws_its_blades_dot_and_label() {
    let mut s = Session::new();
    run(&mut s, "symbol_set", json!({"set": "arei"}));
    let id = place(&mut s, "Circuit breaker, 20 A curve C", [1000.0, 1000.0]);
    let (lines, fills) = ink(&s, id);
    assert_eq!(fills.len(), 1);
    // "C20" is capitals 117 tall, started 85.8 right of the origin, centred on its height.
    let label: Vec<&P2> = lines.iter().filter(|l| l.iter().all(|p| p.0 > 1080.0)).flatten().collect();
    assert!(!label.is_empty(), "the label's strokes");
    assert!(label.iter().all(|p| (941.0..=1060.0).contains(&p.1)), "{label:?}");
    assert!(label.iter().any(|p| p.0 > 1150.0), "three characters wide");
}

#[test]
fn every_symbol_leaves_ink_on_the_plan_inside_a_metre_of_its_origin() {
    let mut s = Session::new();
    run(&mut s, "symbol_set", json!({"set": "arei"}));
    for (name, _) in families("arei", Names::English) {
        let id = place(&mut s, &name, [1000.0, 1000.0]);
        let (lines, fills) = ink(&s, id);
        let pts: Vec<&P2> = lines.iter().chain(fills.iter()).flatten().collect();
        assert!(!pts.is_empty(), "{name}: no ink");
        assert!(pts.iter().all(|p| p.dist(P2(1000.0, 1000.0)) < 1000.0), "{name}: strays");
    }
    assert_eq!(s.model.check(), Ok(()));
}

#[test]
fn loading_the_set_adds_no_warnings() {
    let mut s = Session::new();
    let before = run(&mut s, "inspect", json!({}))["warnings"].clone();
    run(&mut s, "symbol_set", json!({"set": "iec60617"}));
    for (name, _) in families("iec60617", Names::English) {
        place(&mut s, &name, [1000.0, 1000.0]);
    }
    assert_eq!(s.model.families["Dishwasher"].default_elevation, 20.0);
    assert!(s.model.families["Refrigerator"].types.contains_key("Two doors (freezer below)"));
    assert!(s.model.families["Refrigerator"].types.contains_key("Two doors (freezer on top)"));
    assert!(s.model.families["Freezer"].types.contains_key("Horizontal (chest)"));
    assert_eq!(run(&mut s, "inspect", json!({}))["warnings"], before);
}

#[test]
fn switch_types_toggle_poles_and_options_and_circuit_parameter_draws_a_label() {
    let mut s = Session::new();
    run(&mut s, "symbol_set", json!({"set": "iec60617"}));
    let single = run(&mut s, "component", json!({"family": "Switch (IEC 60617)", "type": "Single-pole", "at": [1000, 1000]}))["id"]
        .as_u64()
        .unwrap();
    let two_pole =
        run(&mut s, "component", json!({"family": "Switch (IEC 60617)", "type": "Two-pole", "at": [3000, 1000]}))["id"].as_u64().unwrap();
    let (single_lines, _) = ink(&s, single);
    let (two_lines, _) = ink(&s, two_pole);
    assert!(two_lines.len() > single_lines.len(), "two-pole adds the extra pole tick");

    let with_circuit = run(
        &mut s,
        "component",
        json!({
            "family": "Switch (IEC 60617)",
            "type": "Single-pole",
            "at": [5000, 1000],
            "params": {"Show Circuit": true, "Circuit": "C1"}
        }),
    )["id"]
        .as_u64()
        .unwrap();
    let (circuit_lines, _) = ink(&s, with_circuit);
    assert!(circuit_lines.len() > single_lines.len(), "Circuit parameter draws the label strokes");
    run(&mut s, "modify", json!({"id": with_circuit, "params": {"Show Circuit 2": true, "Circuit 2": "C2"}}));
    let (two_circuits_lines, _) = ink(&s, with_circuit);
    assert!(two_circuits_lines.len() > circuit_lines.len(), "Switch supports a second circuit label for 2 light fixtures");
    let right_x: f64 = circuit_lines.iter().flatten().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
    run(&mut s, "modify", json!({"id": with_circuit, "params": {"Label Position": 2}}));
    let (left_lines, _) = ink(&s, with_circuit);
    let left_x: f64 = left_lines.iter().flatten().map(|p| p.0).fold(f64::INFINITY, f64::min);
    assert!(left_x < 5000.0 - 200.0 && right_x > 5000.0 + 200.0, "Label Position moves label from right ({right_x}) to left ({left_x})");
}

#[test]
fn the_old_name_arei_still_loads_the_same_set() {
    let mut s = Session::new();
    let r = run(&mut s, "symbol_set", json!({"set": "arei"}));
    assert_eq!(r["loaded"].as_array().map(Vec::len), Some(EXPECTED_FAMILIES));
    assert!(s.model.families.contains_key("Switch (IEC 60617)"));
    let r = run(&mut s, "symbol_set", json!({"set": "iec60617"}));
    assert_eq!(r["loaded"], json!([]), "the same families under either name");
    assert_eq!(SETS, ["iec60617"]);
}

#[test]
fn appliances_have_a_form_and_a_power_connector_and_switches_a_second_circuit_label() {
    let all: std::collections::BTreeMap<String, Family> = families("iec60617", Names::English).into_iter().collect();
    for name in ["Dishwasher", "Washing machine", "Tumble dryer", "Refrigerator", "Freezer"] {
        assert!(!all[name].forms.is_empty(), "{name}");
        assert!(!all[name].connectors.is_empty(), "{name}: a power connector");
    }
    // Single-phase, phase to neutral at 230 V, as in Belgium: the whole load on its one pole.
    for name in ["Socket (IEC 60617)", "Dishwasher", "Washing machine", "Tumble dryer", "Refrigerator", "Freezer"] {
        assert!(
            all[name].connectors.iter().any(|c| c.voltage == crate::family::Expr::Number(230.0)
                && c.poles == 1
                && c.system == Some(crate::family::ConnectorSystem::PowerBalanced)),
            "{name}: a 230 V single-pole power-balanced connector"
        );
    }
    let switch = &all["Switch (IEC 60617)"];
    for p in ["Circuit", "Show Circuit", "Circuit 2", "Show Circuit 2", "Label Position"] {
        assert!(switch.parameters.iter().any(|x| x.name == p && x.instance), "{p}");
    }
    assert!(!all["Cooker"].parameters.iter().any(|x| x.name == "Circuit 2"), "only switches have two");
    // Every symbol can be moved off the component's point on the plan, at no distance until asked.
    for (name, f) in &all {
        for p in [crate::family::SYMBOL_OFFSET_X, crate::family::SYMBOL_OFFSET_Y] {
            assert!(
                f.parameters.iter().any(|x| x.name == p
                    && x.instance
                    && x.kind == crate::family::Kind::Length
                    && x.value.as_f64() == Some(0.0)
                    && x.formula.is_none()),
                "{name}: {p}"
            );
        }
    }
}

/// Every point component `id` draws in the plan, in order: its lines' and its fills'.
fn points(s: &Session, id: u64) -> Vec<P2> {
    let (lines, fills) = ink(s, id);
    lines.into_iter().chain(fills).flatten().collect()
}

/// A switch with its circuit label shown, placed at (1000, 1000) as `extra` says, and the same with `offset` as its Symbol Offset.
fn switch_pair(extra: Value, offset: [f64; 2]) -> (Session, u64, u64) {
    let mut s = Session::new();
    run(&mut s, "symbol_set", json!({"set": "iec60617"}));
    let mut ask = json!({"family": "Switch (IEC 60617)", "at": [1000, 1000], "params": {"Show Circuit": true, "Circuit": "C1"}});
    for (k, v) in extra.as_object().unwrap() {
        ask[k] = v.clone();
    }
    let plain = run(&mut s, "component", ask.clone())["id"].as_u64().unwrap();
    ask["params"]["Symbol Offset X"] = json!(offset[0]);
    ask["params"]["Symbol Offset Y"] = json!(offset[1]);
    let moved = run(&mut s, "component", ask)["id"].as_u64().unwrap();
    (s, plain, moved)
}

/// That every point `moved` draws is where `plain` draws it, moved by `by`, the circuit label's strokes among them.
fn moved_by(s: &Session, plain: u64, moved: u64, by: P2) {
    let (a, b) = (points(s, plain), points(s, moved));
    assert!(a.len() > 20, "the symbol and its label: {}", a.len());
    assert_eq!(a.len(), b.len());
    for (p, q) in a.iter().zip(&b) {
        assert!(q.dist(*p + by) < 3.0, "{q:?} isn't {p:?} moved by {by:?}");
    }
}

#[test]
fn a_symbol_offset_moves_the_plan_symbol_and_its_label_in_the_components_own_axes() {
    // Unturned: along plan x and y.
    let (s, plain, moved) = switch_pair(json!({}), [300.0, 200.0]);
    moved_by(&s, plain, moved, P2(300.0, 200.0));
    // Turned a quarter: its own x is north, its own y west.
    let (s, plain, moved) = switch_pair(json!({"angle": 90}), [300.0, 200.0]);
    moved_by(&s, plain, moved, P2(-200.0, 300.0));
    // Mirrored: its y flips, as its symbol does.
    let (s, plain, moved) = switch_pair(json!({"mirrored": true}), [300.0, 200.0]);
    moved_by(&s, plain, moved, P2(300.0, -200.0));
    let (s, plain, moved) = switch_pair(json!({"angle": 90, "mirrored": true}), [300.0, 200.0]);
    moved_by(&s, plain, moved, P2(200.0, 300.0));
    // The label is among what moved: its strokes, right of the symbol, are drawn that far on too.
    let (s, plain, moved) = switch_pair(json!({}), [0.0, 500.0]);
    let label: Vec<P2> = points(&s, plain).into_iter().filter(|p| p.0 > 1330.0).collect();
    assert!(label.len() > 4, "the label's strokes: {label:?}");
    let shifted = points(&s, moved);
    assert!(label.iter().all(|p| shifted.iter().any(|q| q.dist(*p + P2(0.0, 500.0)) < 3.0)));
}

#[test]
fn a_moved_symbol_is_picked_and_snapped_to_where_it_is_drawn_and_the_component_stays() {
    use crate::snap::{Reach, Snaps};
    let mut s = Session::new();
    run(&mut s, "symbol_set", json!({"set": "iec60617"}));
    let id = run(&mut s, "component", json!({"family": "Socket (IEC 60617)", "at": [1000, 1000]}))["id"].as_u64().unwrap();
    let Some(crate::model::Element::Component(before)) = s.model.elements.get(id).cloned() else { panic!() };
    let pieces = format!("{:?}", s.model.component_pieces(&before));
    let connectors = format!("{:?}", s.model.component_connectors(&before));
    let old = points(&s, id);
    let by = P2(0.0, 600.0);
    run(&mut s, "modify", json!({"id": id, "params": {"Symbol Offset X": by.0, "Symbol Offset Y": by.1}}));
    let Some(crate::model::Element::Component(after)) = s.model.elements.get(id).cloned() else { panic!() };
    // Its point, its 3D forms and its connectors are where they were: only the plan symbol moved.
    assert_eq!((after.at, after.angle, after.level, after.offset), (before.at, before.angle, before.level, before.offset));
    assert_eq!(format!("{:?}", s.model.component_pieces(&after)), pieces);
    assert_eq!(format!("{:?}", s.model.component_connectors(&after)), connectors);
    // A click on the symbol where it is now picks it; on where it was, nothing.
    let view = crate::render::View { angle: 0.0, scale: 0.5, cx: 1000.0, cy: 1000.0, width: 1000, height: 800 };
    let d = crate::render::draw(&s.model, 100000, view);
    let lone = old.iter().copied().find(|p| p.dist(P2(1000.0, 1000.0)) > 60.0).unwrap();
    assert_eq!(d.pick(view.px(lone + by), 3.0), Some(id));
    assert_eq!(d.pick(view.px(lone), 3.0), None);
    // A snap finds the symbol's lines where they are drawn, far from the component's point.
    let reach = Reach { point: 60.0, line: 30.0 };
    let found = crate::snap::snap(&s.model, 100000, lone + by + P2(5.0, 5.0), reach, &[], false, &Snaps::default());
    assert_eq!(found.source, Some(id), "{found:?}");
}

#[test]
fn a_family_without_the_offset_draws_its_symbol_where_it_did() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Tick", "category": "generic", "types": {"Standard": {}}, "symbols": [{"line": [[0, 0], [100, 0]]}]}),
    );
    let id = run(&mut s, "component", json!({"family": "Tick", "at": [1000, 1000], "angle": 90}))["id"].as_u64().unwrap();
    let Some(crate::model::Element::Component(c)) = s.model.elements.get(id).cloned() else { panic!() };
    let marks: Vec<_> = s.model.component_marks(&c).into_iter().map(|(m, _)| m).collect();
    assert_eq!(marks, [crate::family::Mark::Line(vec![P2(1000.0, 1000.0), P2(1000.0, 1100.0)])]);
    // A value by the name means nothing to a family that has no such parameter: it is refused, as any other unknown one.
    assert!(s.execute("modify", &json!({"id": id, "params": {"Symbol Offset X": 500}})).is_err());
}

#[test]
fn an_unusable_symbol_offset_is_refused_and_never_breaks_the_plan() {
    let mut s = Session::new();
    run(&mut s, "symbol_set", json!({"set": "iec60617"}));
    let id = run(&mut s, "component", json!({"family": "Switch (IEC 60617)", "at": [1000, 1000]}))["id"].as_u64().unwrap();
    let before = s.model.clone();
    for bad in [json!(1e308), json!(-1e12), json!("NaN"), json!("far"), json!([1, 2]), json!({"x": 1})] {
        for p in ["Symbol Offset X", "Symbol Offset Y"] {
            let r = s.execute("modify", &json!({"id": id, "params": {p: bad}}));
            assert!(r.is_err(), "{p} = {bad}");
            assert_eq!(s.model, before, "{p} = {bad}: rolled back");
        }
    }
    let r = s.execute("component", &json!({"family": "Switch (IEC 60617)", "at": [0, 0], "params": {"Symbol Offset Y": 1e308}}));
    assert!(r.unwrap_err().contains("Symbol Offset Y"));
    // One the checks never saw (a tool's preview, say) draws where an unmoved one does.
    let Some(crate::model::Element::Component(mut c)) = s.model.elements.get(id).cloned() else { panic!() };
    let plain = s.model.component_marks(&c);
    let Some(on) = plain.iter().find_map(|(m, _)| match m {
        crate::family::Mark::Line(pts) => pts.first().copied(),
        _ => None,
    }) else {
        panic!("{plain:?}")
    };
    c.params.insert("Symbol Offset X".into(), json!(1e308));
    c.params.insert("Symbol Offset Y".into(), json!(-1e308));
    assert_eq!(s.model.component_marks(&c), plain);
    let mut m = (*s.model).clone();
    m.elements.insert(id, crate::model::Element::Component(c));
    let view = crate::render::View { angle: 0.0, scale: 0.5, cx: 1000.0, cy: 1000.0, width: 1000, height: 800 };
    assert_eq!(crate::render::draw(&m, 100000, view).pick(view.px(on), 3.0), Some(id));
}
