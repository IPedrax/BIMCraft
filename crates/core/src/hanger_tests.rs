//! Hangers, through the commands every front end drives: what holds one, what moves it, and what schedules, a saved file and IFC
//! make of it.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::Element;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn refused(s: &mut Session, id: &str, p: Value, says: &str) {
    let before = s.model.to_json().unwrap();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} is refused"));
    assert!(e.contains(says), "{id} {p}: `{e}` doesn't say `{says}`");
    assert_eq!(s.model.to_json().unwrap(), before, "a refused {id} leaves the model");
}

fn id(v: &Value) -> u64 {
    v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
}

fn duct(s: &mut Session, points: Value, more: Value) -> u64 {
    let mut p = json!({"points": points, "offset": 2700});
    p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    id(&run(s, "duct", p))
}

fn rect(s: &mut Session, w: f64, h: f64) -> String {
    let name = format!("{w} x {h}");
    run(s, "type", json!({"category": "duct", "name": name, "width": w, "depth": h, "round": false}));
    name
}

/// A unit hung in a ceiling, 1000 x 600 x 300.
fn unit(s: &mut Session) {
    let form = json!({"profile": [[-500, -300], [500, -300], [500, 300], [-500, 300]], "from": 0, "to": 300});
    run(s, "family", json!({"name": "Fan Coil", "category": "mechanical", "types": {"A": {}}, "forms": [form]}));
}

fn list(v: &Value) -> Vec<u64> {
    v["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect()
}

/// A room with a slab over it, its underside at 3000 - its thickness, and a duct in it at 2700 to its top.
fn under_slab(s: &mut Session) -> (u64, f64) {
    let slab = id(&run(s, "floor", json!({"boundary": [[-1000, -1000], [9000, -1000], [9000, 5000], [-1000, 5000]], "offset": 4000})));
    let under = 4000.0 - s.model.slab_thickness_for_test(slab);
    (slab, under)
}

impl crate::model::Model {
    fn slab_thickness_for_test(&self, id: u64) -> f64 {
        let Some(e) = self.elements.get(id) else { panic!() };
        let (_, under, top) = self.slab_pieces(e).remove(0);
        top.z - under.z
    }
}

fn hanger(s: &Session, id: u64) -> crate::model::Component {
    let Some(Element::Component(c)) = s.model.elements.get(id) else { panic!("no hanger {id}") };
    c.clone()
}

#[test]
fn a_hangers_rod_reaches_the_lowest_structure_over_it() {
    let mut s = Session::new();
    let (slab, under) = under_slab(&mut s);
    let w = rect(&mut s, 400.0, 200.0);
    let d = duct(&mut s, json!([[0, 0], [8000, 0]]), json!({"type": w, "justify": "top"}));
    let made = run(&mut s, "hanger", json!({"ids": [d], "spacing": 3000}));
    let ids: Vec<u64> = made["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    assert_eq!(ids.len(), 3, "8 m in stretches of up to 3 m");
    assert!(made.get("warnings").is_none(), "{made}");
    // A trapeze takes hold of the duct's underside, 200 under its top.
    let rod = under - 2500.0;
    for h in made["hangers"].as_array().unwrap() {
        assert_eq!([&h["support"], &h["rod_length"]], [&json!(slab), &json!(rod)], "{made}");
    }
    let c = hanger(&s, ids[1]);
    assert_eq!((c.at, c.offset), (crate::geom::P2(4000.0, 0.0), 2500.0));
    assert_eq!(c.params["Width"], json!(400.0));
    // Its solid reaches from its bar to the slab.
    let z = s.model.component_pieces(&c).into_iter().flat_map(|p| p.tris).flatten().map(|p| p[2]).fold(f64::MIN, f64::max);
    assert!((z - under).abs() < 0.01, "{z}");

    // A beam lower than the slab takes the one under it; deleted, the slab does again.
    let beam = id(&run(&mut s, "beam", json!({"points": [[4000, -1000], [4000, 1000]], "offset": 3500})));
    assert_eq!(s.model.hanger_support(ids[1]), Some(beam));
    assert_eq!(s.model.hanger_support(ids[0]), Some(slab));
    assert!(s.model.hanger_rod(ids[1]).unwrap() < rod);
    run(&mut s, "delete", json!({"ids": [beam]}));
    assert_eq!(s.model.hanger_rod(ids[1]), Some(rod));

    // The duct lowered, its hangers go with it, their rods longer.
    run(&mut s, "move", json!({"ids": [d], "by": [0, 500]}));
    assert_eq!(hanger(&s, ids[0]).at.1, 500.0);
    run(&mut s, "modify", json!({"id": d, "offset": 2600}));
    assert_eq!(s.model.hanger_rod(ids[0]), Some(rod + 100.0));

    // Without the slab: no rod to say, no support, and a warning that names it.
    run(&mut s, "delete", json!({"ids": [slab]}));
    let c = hanger(&s, ids[0]);
    assert_eq!((c.params.get("Rod Length"), &c.params["Supported"]), (None, &json!(false)));
    let words = s.model.hanger_warnings();
    assert_eq!(words.len(), 3);
    assert!(words[0].contains(&format!("hanger {}", ids[0])) && words[0].contains("no structure"), "{words:?}");
    run(&mut s, "undo", json!({}));
    assert_eq!(s.model.hanger_rod(ids[0]), Some(rod + 100.0));

    // And they go with their duct.
    run(&mut s, "delete", json!({"ids": [d]}));
    assert!(ids.iter().all(|i| !s.model.elements.contains_key(i)));
}

#[test]
fn an_opening_a_ceiling_and_what_is_lower_hold_no_hanger() {
    let mut s = Session::new();
    let w = rect(&mut s, 400.0, 200.0);
    let d = duct(&mut s, json!([[0, 0], [8000, 0]]), json!({"type": w}));
    run(&mut s, "ceiling", json!({"boundary": [[-1000, -1000], [9000, -1000], [9000, 1000], [-1000, 1000]], "offset": 3200}));
    run(&mut s, "floor", json!({"boundary": [[-1000, -1000], [9000, -1000], [9000, 1000], [-1000, 1000]], "offset": 0}));
    let made = run(&mut s, "hanger", json!({"ids": [d]}));
    assert_eq!(made["hangers"][0]["support"], Value::Null);
    assert_eq!(made["hangers"][0]["rod_length"], Value::Null);
    assert!(made["warnings"][0].as_str().unwrap().contains("no structure"), "{made}");
    // A slab with a hole over its middle.
    let hole = json!([[[3500, -500], [4500, -500], [4500, 500], [3500, 500]]]);
    let f = run(
        &mut s,
        "floor",
        json!({"boundary": [[-1000, -1000], [9000, -1000], [9000, 1000], [-1000, 1000]], "offset": 4000, "openings": hole}),
    );
    assert_eq!(s.model.hanger_support(id(&made)), None);
    let more = run(&mut s, "hanger", json!({"ids": [d], "at": [[2000, 100]]}));
    assert_eq!(more["hangers"][0]["support"], f["id"]);
}

#[test]
fn a_unit_hangs_by_its_corners_and_a_pipe_by_a_clevis() {
    let mut s = Session::new();
    let (_, under) = under_slab(&mut s);
    unit(&mut s);
    let unit = id(&run(&mut s, "component", json!({"family": "Fan Coil", "at": [4000, 2000], "angle": 30, "offset": 2500})));
    let made = run(&mut s, "hanger", json!({"ids": [unit]}));
    assert_eq!(made["ids"].as_array().unwrap().len(), 4, "{made}");
    assert!(made.get("warnings").is_none(), "{made}");
    let first = hanger(&s, id(&made));
    run(&mut s, "rotate", json!({"ids": [unit], "about": [4000, 2000], "angle": 60}));
    let turned = hanger(&s, id(&made));
    assert!(first.at.dist(turned.at) > 1.0, "the rods turn with the unit");
    refused(&mut s, "hanger", json!({"ids": [unit], "count": 2}), "a run's");
    refused(&mut s, "hanger", json!({"ids": [id(&made)]}), "a hanger itself");

    let p = id(&run(
        &mut s,
        "pipe",
        json!({"points": [[0, 0], [4000, 0]], "offset": 2800, "end_offset": 2720, "justify": "bottom", "type": "PVC 50"}),
    ));
    let h = run(&mut s, "hanger", json!({"ids": [p], "count": 2}));
    let ids: Vec<u64> = h["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    assert_eq!(hanger(&s, ids[0]).family, "Clevis Hanger");
    let rods: Vec<f64> = ids.iter().map(|i| s.model.hanger_rod(*i).unwrap()).collect();
    // 1 m and 3 m along a fall of 20 mm a metre: from the pipe's top.
    assert!((rods[0] - (under - 2830.0)).abs() < 0.01 && (rods[1] - rods[0] - 40.0).abs() < 0.01, "{rods:?} {under}");
    // Copied with its host, a hanger holds the copy.
    let copies = run(&mut s, "copy", json!({"ids": [p, ids[0]], "by": [0, 1000]}));
    let copied: Vec<u64> = copies["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    let (np, nh) =
        if s.model.run_geom(s.model.elements.get(copied[0]).unwrap()).is_some() { (copied[0], copied[1]) } else { (copied[1], copied[0]) };
    assert_eq!(hanger(&s, nh).hangs.unwrap().host, s.model.guid(np));
    assert_eq!(hanger(&s, nh).at.1, 1000.0);
    // Upright, it can't be held so.
    let riser = id(&run(&mut s, "pipe", json!({"points": [[0, 0], [0, 0]], "offset": 0, "end_offset": 2000})));
    refused(&mut s, "hanger", json!({"ids": [riser]}), "upright");
    refused(&mut s, "hanger", json!({"ids": [p], "at": [[9000, 0]]}), "off the end");
}

#[test]
fn a_hanger_carries_the_insulation_and_measures_to_the_structure_without_it() {
    let mut s = Session::new();
    let (slab, under) = under_slab(&mut s);
    let w = rect(&mut s, 400.0, 200.0);
    let d = duct(&mut s, json!([[0, 0], [8000, 0]]), json!({"type": w, "justify": "top"}));
    let h = id(&run(&mut s, "hanger", json!({"ids": [d]})));
    let bare = s.model.hanger_rod(h).unwrap();
    run(&mut s, "type", json!({"category": "duct", "name": w, "insulation": {"thickness": 50, "material": ""}}));
    let c = hanger(&s, h);
    assert_eq!((s.model.hanger_rod(h), &c.params["Width"], &c.params["Height"]), (Some(bare + 50.0), &json!(500.0), &json!(300.0)));
    // Its bare top 30 under the slab: the insulation is squeezed, and the slab holds it still.
    run(&mut s, "modify", json!({"id": d, "offset": under - 30.0}));
    assert_eq!(s.model.hanger_support(h), Some(slab));
}

#[test]
fn a_run_split_by_a_branch_leaves_each_hanger_on_the_piece_under_it() {
    let mut s = Session::new();
    under_slab(&mut s);
    let lay = |s: &mut Session, pts: Value| {
        id(&run(s, "duct", json!({"points": pts, "type": "Rectangular Duct", "size": {"width": 400, "depth": 200}, "offset": 2700})))
    };
    let main = lay(&mut s, json!([[0, 0], [8000, 0]]));
    let hangers = list(&run(&mut s, "hanger", json!({"ids": [main], "at": [[1000, 0], [7000, 0]]})));
    let before: Vec<_> = hangers.iter().map(|h| hanger(&s, *h).at).collect();
    lay(&mut s, json!([[4000, 0], [4000, 3000]]));
    let runs = s.model.elements.values().filter(|e| matches!(e, Element::Duct(_))).count();
    assert_eq!(runs, 3, "the branch parted the main at its tee");
    let hosts: Vec<_> = hangers.iter().map(|h| hanger(&s, *h).hangs.unwrap().host).collect();
    assert!(hosts[0] == s.model.guid(main) && hosts[1] != hosts[0], "{hosts:?}");
    assert_eq!(hangers.iter().map(|h| hanger(&s, *h).at).collect::<Vec<_>>(), before, "neither moved");
    assert!(s.model.hanger_warnings().is_empty(), "{:?}", s.model.hanger_warnings());
    run(&mut s, "undo", json!({}));
    assert_eq!(hanger(&s, hangers[1]).hangs.unwrap().host, s.model.guid(main));
}

#[test]
fn a_hanger_pasted_without_what_it_holds_keeps_to_it_and_a_group_takes_none() {
    let mut s = Session::new();
    under_slab(&mut s);
    let w = rect(&mut s, 400.0, 200.0);
    let d = duct(&mut s, json!([[0, 0], [8000, 0]]), json!({"type": w}));
    let h = id(&run(&mut s, "hanger", json!({"ids": [d], "at": [[1000, 0]]})));
    let copy = list(&run(&mut s, "copy", json!({"ids": [h], "by": [2000, 0]})))[0];
    let c = hanger(&s, copy);
    assert_eq!((c.at.0, c.hangs.unwrap()), (3000.0, crate::hangers::Hangs { host: s.model.guid(d), at: [3000.0, 0.0] }));
    refused(&mut s, "create_group", json!({"ids": [d, h]}), "a hanger is placed by what it holds");
}

#[test]
fn a_project_from_before_hangers_gets_the_starters_family_and_keeps_its_own() {
    let mut s = Session::new();
    let names = ["Trapeze Hanger", "Clevis Hanger", "Rod Hanger"];
    let m = s.model_mut();
    names.iter().for_each(|n| drop(m.families.remove(*n)));
    under_slab(&mut s);
    let w = rect(&mut s, 400.0, 200.0);
    let d = duct(&mut s, json!([[0, 0], [8000, 0]]), json!({"type": w}));
    let first = run(&mut s, "hanger", json!({"ids": [d], "at": [[1000, 0]]}));
    assert_eq!(hanger(&s, id(&first)).family, names[0], "{first}");
    assert!(first["hangers"][0]["rod_length"].is_number(), "{first}");
    // One undo step takes back the hanger and its family.
    run(&mut s, "undo", json!({}));
    assert!(!s.model.families.contains_key(names[0]));
}

#[test]
fn a_hanger_schedule_lists_what_each_holds_and_its_rod() {
    let mut s = Session::new();
    let (_, under) = under_slab(&mut s);
    let w = rect(&mut s, 400.0, 200.0);
    let d = duct(&mut s, json!([[0, 0], [8000, 0]]), json!({"type": w, "justify": "top"}));
    run(&mut s, "hanger", json!({"ids": [d]}));
    unit(&mut s);
    run(&mut s, "component", json!({"family": "Fan Coil", "at": [0, 3000]}));
    let t = run(&mut s, "schedule", json!({"category": "hanger", "fields": ["Family", "Host", "Rod Length", "Supported"]}));
    assert_eq!(t["rows"], json!([["Trapeze Hanger", d as f64, under - 2500.0, true]]), "{t}");
}

#[test]
fn a_saved_project_comes_back_as_it_was() {
    let mut s = Session::new();
    under_slab(&mut s);
    let w = rect(&mut s, 400.0, 200.0);
    let d = duct(&mut s, json!([[0, 0], [8000, 0]]), json!({"type": w}));
    run(&mut s, "hanger", json!({"ids": [d], "count": 2}));
    unit(&mut s);
    run(&mut s, "component", json!({"family": "Fan Coil", "at": [2000, 3000]}));
    let file = s.model.to_json().unwrap();
    let back = crate::model::Model::from_json(&file).unwrap();
    assert_eq!(back.to_json().unwrap(), file);
    assert!(back.unsettled_hangers(None).is_empty());
}

fn entities<'a>(ifc: &'a str, class: &str) -> Vec<&'a str> {
    ifc.lines().filter(|l| l.contains(&format!("={class}("))).collect()
}

#[test]
fn ifc_writes_hangers_with_their_rods_and_reads_them_back_as_hangers() {
    let mut s = Session::new();
    under_slab(&mut s);
    let w = rect(&mut s, 400.0, 200.0);
    let d = duct(&mut s, json!([[0, 0], [8000, 0]]), json!({"type": w}));
    run(&mut s, "hanger", json!({"ids": [d]}));
    let ifc = crate::ifc::export(&s.model);
    let hangers = entities(&ifc, "IFCDISCRETEACCESSORY");
    assert!(hangers.len() == 1 && hangers[0].contains("'Hanger'") && hangers[0].contains(".USERDEFINED."), "{hangers:?}");
    assert!(ifc.contains("'Rod Length',$,IFCLENGTHMEASURE(") && ifc.contains("'Supported',$,IFCBOOLEAN(.T.)"));

    let back = crate::import::ifc(ifc.as_bytes(), "back").unwrap().model;
    let hung = |e: &&Element| matches!(e, Element::Component(x) if back.families[&x.family].category == crate::family::Category::Hanger);
    let made: Vec<&Element> = back.elements.values().filter(hung).collect();
    assert!(matches!(made[..], [Element::Component(c)] if c.hangs.is_none()), "a hanger is a hanger again, holding nothing");
}

#[test]
fn a_run_is_found_anywhere_across_it_and_the_uppermost_of_two() {
    let mut s = Session::new();
    let w = rect(&mut s, 400.0, 200.0);
    let low = duct(&mut s, json!([[0, 0], [8000, 0]]), json!({"type": w, "offset": 2000}));
    let high = duct(&mut s, json!([[4000, -2000], [4000, 2000]]), json!({"type": w, "offset": 2700}));
    run(&mut s, "beam", json!({"points": [[0, 100], [8000, 100]], "offset": 3500}));
    let at = |x: f64, y: f64| s.model.run_to_hang_at(crate::geom::P2(x, y), &|_| true);
    assert_eq!((at(1000.0, 150.0), at(4000.0, 0.0), at(1000.0, 300.0)), (Some(low), Some(high), None));
    let hidden = s.model.run_to_hang_at(crate::geom::P2(4000.0, 0.0), &|id| id != high);
    assert_eq!(hidden, Some(low), "one the view doesn't show isn't clicked");
}

/// A slab over everything, 4 m up, and a unit 1000 x 600 x 300 under it at `at`; the slab and the unit.
fn unit_under_slab(s: &mut Session, at: [f64; 2]) -> (u64, u64) {
    let slab = id(&run(s, "floor", json!({"boundary": [[-5000, -5000], [9000, -5000], [9000, 5000], [-5000, 5000]], "offset": 4000})));
    unit(s);
    (slab, id(&run(s, "component", json!({"family": "Fan Coil", "at": at, "offset": 2500}))))
}

/// A family of one void, 400 x 400 about its point from `from` to `to`, that cuts what it is told to.
fn cutter(s: &mut Session, name: &str, from: f64, to: f64) {
    let form = json!({"void": true, "profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]], "from": from, "to": to});
    let options = json!({"cut_with_voids_when_loaded": true});
    run(s, "family", json!({"name": name, "category": "generic", "types": {"A": {}}, "options": options, "forms": [form]}));
}

#[test]
fn more_hangers_than_one_command_makes_are_refused_before_any_is_placed() {
    let mut s = Session::new();
    let ducts: Vec<u64> = (0..2).map(|i| duct(&mut s, json!([[0, i * 1000], [8000, i * 1000]]), json!({}))).collect();
    let at: Vec<Value> = (0..600).map(|i| json!([i * 10, 0])).collect();
    refused(&mut s, "hanger", json!({"ids": ducts, "at": at}), "fewer points in `at`");
}

#[test]
fn a_unit_with_no_shape_takes_no_hanger() {
    let mut s = Session::new();
    run(&mut s, "family", json!({"name": "Nothing", "category": "mechanical", "types": {"A": {}}, "forms": []}));
    let c = id(&run(&mut s, "component", json!({"family": "Nothing", "at": [1000, 1000]})));
    refused(&mut s, "hanger", json!({"ids": [c], "at": [[1000, 1000]]}), "no shape");
}

#[test]
fn of_two_runs_that_cross_the_uppermost_there_is_clicked_however_high_one_goes_elsewhere() {
    let mut s = Session::new();
    let w = rect(&mut s, 400.0, 200.0);
    let rising = duct(&mut s, json!([[0, 0], [8000, 0]]), json!({"type": w, "offset": 2000, "end_offset": 5000}));
    let level = duct(&mut s, json!([[1000, -2000], [1000, 2000]]), json!({"type": w, "offset": 2700}));
    let at = |x: f64, y: f64| s.model.run_to_hang_at(crate::geom::P2(x, y), &|_| true);
    assert_eq!((at(1000.0, 0.0), at(6000.0, 0.0)), (Some(level), Some(rising)));
}

#[test]
fn a_hanger_on_the_mirror_line_goes_to_the_other_side_of_its_duct() {
    let mut s = Session::new();
    let w = rect(&mut s, 400.0, 200.0);
    let d = duct(&mut s, json!([[0, 0], [8000, 0]]), json!({"type": w}));
    let h = id(&run(&mut s, "hanger", json!({"ids": [d], "at": [[1000, 0]]})));
    run(&mut s, "move", json!({"ids": [h], "by": [0, 100]}));
    run(&mut s, "mirror", json!({"ids": [d, h], "axis": [[0, 100], [1000, 100]], "copy": false}));
    let at = hanger(&s, h).at;
    assert!(at.dist(crate::geom::P2(1000.0, 100.0)) < 0.01, "{at:?}");
}

#[test]
fn a_unit_mirrored_takes_its_hangers_to_the_other_side_with_it_alone_or_together() {
    for together in [false, true] {
        let mut s = Session::new();
        let form = json!({"profile": [[0, 0], [1000, 0], [1000, 120], [0, 120]], "from": 0, "to": 300});
        unit_under_slab(&mut s, [5000.0, 3000.0]);
        run(&mut s, "family", json!({"name": "Lopsided", "category": "mechanical", "types": {"A": {}}, "forms": [form]}));
        let c = id(&run(&mut s, "component", json!({"family": "Lopsided", "at": [0, 0], "offset": 2500})));
        let h = id(&run(&mut s, "hanger", json!({"ids": [c], "at": [[300, 100]]})));
        let ids = if together { vec![c, h] } else { vec![c] };
        run(&mut s, "mirror", json!({"ids": ids, "axis": [[0, 0], [1000, 0]], "copy": false}));
        let at = hanger(&s, h).at;
        assert!(at.dist(crate::geom::P2(300.0, -100.0)) < 0.01 && s.model.hanger_support(h).is_some(), "{together}: {at:?}");
        assert!(s.model.hanger_warnings().is_empty(), "{:?}", s.model.hanger_warnings());
        // One made on it as it is now is where it is asked for too.
        let more = id(&run(&mut s, "hanger", json!({"ids": [c], "at": [[600, -50]]})));
        let at = hanger(&s, more).at;
        assert!(at.dist(crate::geom::P2(600.0, -50.0)) < 0.01, "{at:?}");
    }
}

#[test]
fn a_tilted_unit_is_held_at_the_point_asked_for_and_one_on_edge_by_its_corners() {
    let mut s = Session::new();
    let (_, c) = unit_under_slab(&mut s, [1000.0, 1000.0]);
    let tilt = |s: &mut Session, degrees: f64| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let Some(Element::Component(unit)) = s.model_mut().elements.get_mut(c) else { panic!() };
        unit.tilt = Some([[1.0, 0.0, 0.0], [0.0, -sin, cos]]);
    };
    tilt(&mut s, 30.0);
    let h = id(&run(&mut s, "hanger", json!({"ids": [c], "at": [[1100, 1100]]})));
    let at = hanger(&s, h).at;
    assert!(at.dist(crate::geom::P2(1100.0, 1100.0)) < 0.01, "{at:?}");
    run(&mut s, "delete", json!({"ids": [h]}));
    tilt(&mut s, 90.0);
    refused(&mut s, "hanger", json!({"ids": [c], "at": [[1100, 1000]]}), "on edge");
    assert_eq!(list(&run(&mut s, "hanger", json!({"ids": [c]}))).len(), 4);
}

#[test]
fn a_shaft_or_what_a_component_cuts_out_of_a_slab_holds_no_hanger() {
    let mut s = Session::new();
    let (slab, under) = under_slab(&mut s);
    let w = rect(&mut s, 400.0, 200.0);
    let d = duct(&mut s, json!([[0, 0], [8000, 0]]), json!({"type": w}));
    let ids = list(&run(&mut s, "hanger", json!({"ids": [d], "at": [[1000, 0], [3000, 0], [5000, 0]]})));
    let held = |s: &Session| ids.iter().map(|h| s.model.hanger_support(*h).is_some()).collect::<Vec<_>>();
    let rod = s.model.hanger_rod(ids[1]).unwrap();
    assert_eq!(held(&s), [true, true, true]);

    let hole = json!([[500, -500], [1500, -500], [1500, 500], [500, 500]]);
    let shaft = id(&run(&mut s, "shaft", json!({"boundary": hole, "level": "Level 1", "height": 6000})));
    assert_eq!(held(&s), [false, true, true], "under the shaft");
    run(&mut s, "delete", json!({"ids": [shaft]}));
    assert_eq!(held(&s), [true, true, true]);

    // Cut through over the second; moved over the third; a recess 50 mm deep from below lengthens the rod by as much.
    cutter(&mut s, "Through", 3000.0, 5000.0);
    let c = id(&run(&mut s, "component", json!({"family": "Through", "at": [3000, 0]})));
    run(&mut s, "cut_geometry", json!({"target": slab, "cutter": c}));
    assert_eq!(held(&s), [true, false, true], "under the cut");
    assert_eq!(s.model.hanger_rod(ids[1]), None);
    run(&mut s, "move", json!({"ids": [c], "by": [2000, 0]}));
    assert_eq!((held(&s), s.model.hanger_rod(ids[1])), (vec![true, true, false], Some(rod)), "the cut moved");
    run(&mut s, "delete", json!({"ids": [c]}));
    assert_eq!(held(&s), [true, true, true], "the cut is gone");
    cutter(&mut s, "Recess", 3000.0, under + 50.0);
    let c = id(&run(&mut s, "component", json!({"family": "Recess", "at": [3000, 0]})));
    run(&mut s, "cut_geometry", json!({"target": slab, "cutter": c}));
    assert!((s.model.hanger_rod(ids[1]).unwrap() - rod - 50.0).abs() < 0.01, "{:?} {rod}", s.model.hanger_rod(ids[1]));
}

#[test]
fn a_hangers_rod_follows_the_top_of_a_unit_that_another_component_cuts() {
    let mut s = Session::new();
    let (_, c) = unit_under_slab(&mut s, [1000.0, 1000.0]);
    let h = id(&run(&mut s, "hanger", json!({"ids": [c], "at": [[1000, 1000]]})));
    let rod = s.model.hanger_rod(h).unwrap();
    // The unit's upper 100 mm, all of it.
    let form = json!({"void": true, "profile": [[-600, -400], [600, -400], [600, 400], [-600, 400]], "from": 2700, "to": 2900});
    let options = json!({"cut_with_voids_when_loaded": true});
    run(&mut s, "family", json!({"name": "Shave", "category": "generic", "types": {"A": {}}, "options": options, "forms": [form]}));
    let cut = id(&run(&mut s, "component", json!({"family": "Shave", "at": [1000, 1000]})));
    run(&mut s, "cut_geometry", json!({"target": c, "cutter": cut}));
    assert!((s.model.hanger_rod(h).unwrap() - rod - 100.0).abs() < 0.01, "cut: {:?} {rod}", s.model.hanger_rod(h));
    run(&mut s, "move", json!({"ids": [cut], "by": [5000, 0]}));
    assert!((s.model.hanger_rod(h).unwrap() - rod).abs() < 0.01, "whole again: {:?} {rod}", s.model.hanger_rod(h));
}

#[test]
fn a_clevis_and_a_rod_against_the_structure_have_no_rod_to_draw() {
    let mut s = Session::new();
    let (slab, under) = under_slab(&mut s);
    unit(&mut s);
    let p = id(&run(&mut s, "pipe", json!({"points": [[0, 0], [4000, 0]], "offset": 2500, "type": "PVC 50"})));
    let u = id(&run(&mut s, "component", json!({"family": "Fan Coil", "at": [4000, 2000], "offset": 2500})));
    let on_pipe = id(&run(&mut s, "hanger", json!({"ids": [p], "count": 1})));
    let on_unit = id(&run(&mut s, "hanger", json!({"ids": [u], "at": [[4000, 2000]]})));
    for h in [on_pipe, on_unit] {
        let rod = s.model.hanger_rod(h).unwrap();
        run(&mut s, "modify", json!({"id": slab, "offset": 4000.0 - rod}));
        assert_eq!(s.model.hanger_rod(h), Some(0.0), "{under}");
        run(&mut s, "modify", json!({"id": slab, "offset": 4000}));
        assert_eq!(s.model.hanger_rod(h), Some(rod));
    }
}

#[test]
fn a_persons_own_undo_of_a_slab_brings_someone_elses_hanger_with_it() {
    let mut s = Session::new();
    let (slab, _) = under_slab(&mut s);
    let w = rect(&mut s, 400.0, 200.0);
    let d = duct(&mut s, json!([[0, 0], [8000, 0]]), json!({"type": w}));
    s.author = Some("Ana".into());
    run(&mut s, "modify", json!({"id": slab, "offset": 4500}));
    s.author = Some("Bo".into());
    let h = id(&run(&mut s, "hanger", json!({"ids": [d]})));
    let rod = s.model.hanger_rod(h).unwrap();
    s.author = Some("Ana".into());
    run(&mut s, "undo", json!({}));
    assert!((s.model.hanger_rod(h).unwrap() - rod + 500.0).abs() < 0.01, "{:?} {rod}", s.model.hanger_rod(h));
    run(&mut s, "redo", json!({}));
    assert_eq!(s.model.hanger_rod(h), Some(rod));
}

/// Every kind of hanger is written alike, so a file read says none.
#[test]
fn an_imported_hanger_is_of_no_kind() {
    let mut s = Session::new();
    under_slab(&mut s);
    let p = id(&run(&mut s, "pipe", json!({"points": [[0, 0], [4000, 0]], "offset": 2500, "type": "PVC 50"})));
    run(&mut s, "hanger", json!({"ids": [p], "count": 1}));
    let back = crate::import::ifc(crate::ifc::export(&s.model).as_bytes(), "back").unwrap().model;
    let kinds: Vec<Option<&str>> = back.elements.values().filter_map(|e| family_of(&back, e)).map(|f| f.kind.as_deref()).collect();
    assert_eq!(kinds, [None]);
}

/// The family of `e`, a hanger.
fn family_of<'a>(m: &'a crate::model::Model, e: &Element) -> Option<&'a crate::family::Family> {
    let Element::Component(c) = e else { return None };
    m.families.get(&c.family).filter(|f| f.category == crate::family::Category::Hanger)
}

/// A set of values shared with a hanger still reaches the others it is of.
#[test]
fn a_set_an_imported_hanger_shares_is_left_out_of_it_alone() {
    let mut s = Session::new();
    under_slab(&mut s);
    let form = json!({"profile": [[-500, -300], [500, -300], [500, 300], [-500, 300]], "from": 0, "to": 300});
    let power = json!([{"name": "Cooling Capacity", "kind": "power", "value": 5000}]);
    run(&mut s, "family", json!({"name": "Unit", "category": "mechanical", "parameters": power, "types": {"A": {}}, "forms": [form]}));
    let c = id(&run(&mut s, "component", json!({"family": "Unit", "at": [4000, 2000], "offset": 2500})));
    run(&mut s, "hanger", json!({"ids": [c], "at": [[4000, 2000]]}));
    let ifc = crate::ifc::export(&s.model);
    let number = |line: &str| line[1..].split('=').next().unwrap().to_string();
    let hung = number(entities(&ifc, "IFCDISCRETEACCESSORY")[0]);
    let property = number(ifc.lines().find(|l| l.contains("'Cooling Capacity',$,IFCPOWERMEASURE(")).unwrap());
    let set = number(entities(&ifc, "IFCPROPERTYSET").into_iter().find(|l| l.contains(&format!("#{property}"))).unwrap());
    let rel = entities(&ifc, "IFCRELDEFINESBYPROPERTIES").into_iter().find(|l| l.ends_with(&format!(",#{set});"))).unwrap();
    let shared = ifc.replace(rel, &rel.replace("$,$,$,(", &format!("$,$,$,(#{hung},")));
    assert_ne!(shared, ifc);
    let back = crate::import::ifc(shared.as_bytes(), "back").unwrap().model;
    let says = |f: &crate::family::Family| f.parameters.iter().any(|p| p.name == "Cooling Capacity");
    let placed: Vec<(bool, bool)> = back
        .elements
        .values()
        .filter_map(|e| {
            if let Element::Component(c) = e { Some((family_of(&back, e).is_some(), says(back.families.get(&c.family)?))) } else { None }
        })
        .collect();
    assert_eq!(placed.len(), 2, "{placed:?}");
    assert!(placed.contains(&(true, false)) && placed.contains(&(false, true)), "a hanger, and whether it says a capacity: {placed:?}");
}

/// For the hostile sweep (`tests::hostile_params_never_panic_or_break_the_model`): a duct under a slab with a hanger on it, made
/// in `base`; and payloads for hangers and for what they hold.
pub(crate) fn sweep_payloads(base: &mut Session) -> Vec<(&'static str, Value)> {
    let slab = json!([[-20000, -20000], [-12000, -20000], [-12000, -17000], [-20000, -17000]]);
    run(base, "floor", json!({"boundary": slab, "offset": 4000}));
    let mut made = |what: &str, p: Value| id(&run(base, what, p));
    let duct = made("duct", json!({"points": [[-20000, -18000], [-12000, -18000]], "offset": 2700}));
    let hanger = made("hanger", json!({"ids": [duct], "at": [[-14000, -18000]]}));
    vec![
        ("hanger", json!({"ids": [duct], "count": 1e300})),
        ("hanger", json!({"ids": [duct], "count": -1})),
        ("hanger", json!({"ids": [duct], "count": u64::MAX})),
        ("hanger", json!({"ids": [duct], "spacing": 0})),
        ("hanger", json!({"ids": [duct], "spacing": 1e-300})),
        ("hanger", json!({"ids": [duct], "spacing": f64::MAX})),
        ("hanger", json!({"ids": [duct], "spacing": 1000, "count": 3})),
        ("hanger", json!({"ids": [duct], "at": [[1e300, -1e300]]})),
        ("hanger", json!({"ids": [duct], "at": [[-15000, -18000], "x"]})),
        ("hanger", json!({"ids": [duct, hanger, 100002, u64::MAX]})),
        ("hanger", json!({"ids": [duct], "family": "Trapeze Hanger", "type": "x"})),
        ("hanger", json!({"ids": [duct], "family": "Washbasin"})),
        ("hanger", json!({"ids": []})),
        ("modify", json!({"id": hanger, "at": [1e300, 0]})),
        ("modify", json!({"id": hanger, "params": {"Rod Length": -1e300, "Supported": "x"}})),
        ("modify", json!({"id": hanger, "params": {"Rod Length": 0, "Width": 0}})),
        ("modify", json!({"id": hanger, "family": "Washbasin"})),
        ("modify", json!({"id": duct, "offset": 1e8})),
        ("modify", json!({"id": duct, "end_offset": 9000})),
        ("modify", json!({"id": duct, "end": [-20000, -18000]})),
        ("move", json!({"ids": [hanger], "by": [1e8, 0]})),
        ("move", json!({"ids": [duct], "by": [0, 5000]})),
        ("rotate", json!({"ids": [duct, hanger], "about": [0, 0], "angle": 33})),
        ("copy", json!({"ids": [hanger], "by": [50000, 0]})),
        ("copy", json!({"ids": [duct, hanger], "by": [0, 1000]})),
        ("create_group", json!({"ids": [duct, hanger]})),
        ("delete", json!({"ids": [duct]})),
        ("duct", json!({"points": [[-16000, -18000], [-16000, -14000]], "offset": 2700})),
        ("schedule", json!({"category": "hanger", "fields": ["Host", "Rod Length", "Supported"], "grand_total": true})),
    ]
}

/// Under a beam of two sizes, each hanger's rod ends at the underside of the segment over it.
#[test]
fn a_hanger_under_a_stacked_beam_reaches_the_segment_over_it() {
    let mut s = Session::new();
    let segments = json!([
        {"width": 300, "depth": 600, "length": 4000, "material": "Concrete"},
        {"width": 300, "depth": 300, "material": "Concrete"},
    ]);
    run(&mut s, "type", json!({"category": "beam", "name": "Two", "segments": segments}));
    let beam = id(&run(&mut s, "beam", json!({"points": [[0, 0], [8000, 0]], "type": "Two", "offset": 4000})));
    let w = rect(&mut s, 200.0, 200.0);
    let d = duct(&mut s, json!([[0, 0], [8000, 0]]), json!({"type": w, "justify": "top"}));
    let ids = list(&run(&mut s, "hanger", json!({"ids": [d], "spacing": 3000})));
    let (first, last) = (ids[0], ids[ids.len() - 1]);
    assert_eq!([s.model.hanger_support(first), s.model.hanger_support(last)], [Some(beam); 2]);
    let (deep, shallow) = (s.model.hanger_rod(first).unwrap(), s.model.hanger_rod(last).unwrap());
    assert!((shallow - deep - 300.0).abs() < 0.01, "{deep} and {shallow}");
}

/// Under a beam that bows, a hanger is held where the beam is, not on the straight line between its ends; under one that
/// arches, its rod is as much longer as the arch is higher there.
#[test]
fn a_hanger_under_a_curved_beam_reaches_it_where_it_runs() {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "beam", "name": "B", "width": 300, "depth": 300, "material": "Concrete"}));
    let beam = |curve: Value, y: f64| json!({"points": [[0, y], [8000, y]], "type": "B", "offset": 4000, "curve": curve});
    let w = rect(&mut s, 200.0, 200.0);
    let hung = |s: &mut Session, y: f64| {
        let d = duct(s, json!([[3900, y], [4100, y]]), json!({"type": w, "justify": "top"}));
        list(&run(s, "hanger", json!({"ids": [d], "spacing": 3000})))[0]
    };
    // A half circle in plan: its middle is 4 m to one side of the line between its ends.
    let bowed = id(&run(&mut s, "beam", beam(json!({"bow": 180}), 0.0)));
    let (at_line, left, right) = (hung(&mut s, 0.0), hung(&mut s, 4000.0), hung(&mut s, -4000.0));
    assert_eq!(s.model.hanger_support(at_line), None);
    let sides = [s.model.hanger_support(left), s.model.hanger_support(right)];
    assert!(sides == [Some(bowed), None] || sides == [None, Some(bowed)], "{sides:?}");
    let rod = s.model.hanger_rod(if sides[0].is_some() { left } else { right }).unwrap();

    // An arch of 90 degrees over 8 m rises 1657 mm at its middle.
    let arched = id(&run(&mut s, "beam", beam(json!({"bow": {"turn": 90, "upright": true}}), 20000.0)));
    let under = hung(&mut s, 20000.0);
    assert_eq!(s.model.hanger_support(under), Some(arched));
    let rise = 4000.0 * (45.0_f64.to_radians() / 2.0).tan();
    assert!((s.model.hanger_rod(under).unwrap() - rod - rise).abs() < 10.0, "{:?} {rod} {rise}", s.model.hanger_rod(under));
}
