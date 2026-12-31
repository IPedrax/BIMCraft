//! FE-16: what cuts what among a family's forms beyond the list's order (`family/cutting.rs`): `cut_by`, `uncut_by` and
//! `joined_by`, how they build, what refuses them, and how removing and copying forms treat them.

mod nested_cut_host;

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::constraints::Copying;
use crate::family::{Family, Piece};
use crate::ids::Guid;

fn gs(n: u32) -> String {
    format!("fe160000-0000-4000-8000-{n:012}")
}

fn g(n: u32) -> Guid {
    serde_json::from_value(json!(gs(n))).unwrap()
}

const SLAB: u32 = 1;
const HOLE: u32 = 2;
const BLOCK: u32 = 3;

/// 1000 x 1000 x 100, from the floor.
fn slab(n: u32) -> Value {
    json!({"guid": gs(n), "profile": [[0, 0], [1000, 0], [1000, 1000], [0, 1000]], "from": 0, "to": 100, "material": "Timber"})
}

/// 200 x 200 through the middle of the slab, past its top and bottom.
fn hole(n: u32) -> Value {
    json!({"guid": gs(n), "profile": [[400, 400], [600, 400], [600, 600], [400, 600]], "from": -10, "to": 110, "void": true})
}

/// 200 x 200 x 100 in the middle of the slab, from half way up it.
fn block(n: u32) -> Value {
    json!({"guid": gs(n), "profile": [[400, 400], [600, 400], [600, 600], [400, 600]], "from": 50, "to": 150, "material": "Steel"})
}

fn family(forms: Vec<Value>) -> Family {
    serde_json::from_value(json!({"types": {"A": {}}, "forms": forms})).unwrap()
}

fn volumes(f: &Family) -> Vec<f64> {
    let pieces: Vec<Piece> = f.pieces(&f.values("A", &BTreeMap::new()).unwrap()).unwrap();
    pieces.iter().map(|p| crate::ifc_geometry_tests::volume(&p.tris).round()).collect()
}

fn with(mut form: Value, key: &str, list: &[u32]) -> Value {
    form[key] = json!(list.iter().map(|n| gs(*n)).collect::<Vec<_>>());
    form
}

#[test]
fn loading_the_same_definition_twice_keeps_each_familys_cutter_relationships() {
    let ignored = 4;
    let mut early = hole(HOLE);
    early["profile"] = json!([[150, 150], [250, 150], [250, 250], [150, 250]]);
    let mut later = hole(ignored);
    later["profile"] = json!([[700, 700], [800, 700], [800, 800], [700, 800]]);
    let target = with(with(with(slab(SLAB), "cut_by", &[HOLE]), "uncut_by", &[ignored]), "joined_by", &[BLOCK]);
    let definition = json!({"category": "generic", "types": {"A": {}}, "forms": [early, target, later, block(BLOCK)]});

    let mut s = Session::new();
    for name in ["Timber", "Steel"] {
        s.execute("material", &json!({"name": name, "color": [180, 140, 80]})).unwrap();
    }
    for name in ["Z Original", "A Copy"] {
        s.execute("family", &json!({"name": name, "definition": &definition})).unwrap_or_else(|e| panic!("{name}: {e}"));
    }

    let original = &s.model.families["Z Original"];
    let copied = &s.model.families["A Copy"];
    assert_eq!(original.forms.iter().map(|form| form.guid).collect::<Vec<_>>(), [g(HOLE), g(SLAB), g(ignored), g(BLOCK)]);
    for (first, second) in original.forms.iter().zip(&copied.forms) {
        assert_ne!(first.guid, second.guid);
    }
    for family in [original, copied] {
        let [early, target, later, block] = family.forms.as_slice() else { panic!("four forms") };
        assert_eq!(target.cut_by, [early.guid]);
        assert_eq!(target.uncut_by, [later.guid]);
        assert_eq!(target.joined_by, [block.guid]);
        assert_eq!(family.cutters(1), [0, 3]);
    }
    s.model.check().unwrap();
}

const WHOLE: f64 = 1e8;
const HOLED: f64 = 1e8 - 200.0 * 200.0 * 100.0;

fn nested_cutter() -> Value {
    json!({"types": {"A": {}}, "forms": [slab(SLAB)],
        "nested": [{"name": "Cutter", "family": {"types": {"V": {}}, "forms": [hole(HOLE)]}}],
        "nested_instances": [{"guid": gs(4), "family": "Cutter", "type": "V"}]})
}

#[test]
fn nested_cut_host_does_not_spend_projection_budget_after_the_first_cut_consumes_the_host() {
    let build = |x: i32, work| {
        let mut raw = nested_cutter();
        raw["nested"][0]["cut_host"] = json!(true);
        let mut tools = vec![json!({"void":true, "profile":[[-10,-10],[1010,-10],[1010,1010],[-10,1010]], "from":-10, "to":110})];
        for i in 0..8 {
            let left = x + i * 20;
            tools.push(json!({"void":true, "profile":[[left,100],[left+10,100],[left+10,110],[left,110]], "from":-10, "to":110}));
        }
        raw["nested"][0]["family"]["forms"] = json!(tools);
        let host: Family = serde_json::from_value(raw).unwrap();
        let values = host.values("A", &BTreeMap::new()).unwrap();
        let mut cuts = crate::csg::Meter::poor(work);
        let pieces = host.build_with_nested(&values, &mut Default::default(), &mut cuts, &mut Default::default()).unwrap();
        assert!(pieces.is_empty(), "the enclosing tool removes the whole host");
        work - cuts.left()
    };
    // Moving the eight later tools inside the original footprint cannot cost more once the host is gone.
    let budget = build(2000, 100_000);
    assert!(budget > 0);
    let spent = build(100, budget);
    assert_eq!(spent, budget, "tools after the enclosing cut must cost the same inside and outside the original bounds");
    println!("one enclosing cut plus eight later tools: {budget} work units with outside tools, {spent} with inside tools");
}

#[test]
fn nested_cut_host_invalid_nest_names_the_load_and_entry_edit_forms() {
    let mut s = session(vec![slab(SLAB)]);
    let error = s.execute("family", &json!({"name": "F", "nest": true})).unwrap_err();
    let forms = "{path | definition, name?, overwrite?, shared_nested?, cut_host?} or {name, cut_host}";
    assert!(crate::engine::find("family").unwrap().params.contains(forms));
    assert!(error.contains(forms), "{error}");
}

#[test]
fn nested_cut_host_dry_run_reports_each_switch_without_editing_the_entry() {
    let mut raw = nested_cutter();
    raw["forms"][0].as_object_mut().unwrap().remove("material");
    let mut s = Session::new();
    s.execute("family", &json!({"name": "Host", "definition": raw})).unwrap();
    for (before, after) in [(false, true), (true, false)] {
        let preview = |s: &mut Session, value| {
            s.execute("family", &json!({"name": "Host", "nest": {"name": "Cutter", "cut_host": value}, "dry_run": true})).unwrap()
        };
        let reply = preview(&mut s, after);
        let changed = &reply["changes"]["nested"];
        assert_eq!(changed["loaded"], json!([]));
        assert_eq!(changed["deleted"], json!([]));
        assert_eq!(changed["cut_host"], json!([{"name": "Cutter", "from": before, "to": after}]));
        assert_eq!(preview(&mut s, before)["changes"]["nested"]["cut_host"], json!([]));
        assert_eq!(s.model.families["Host"].nested[0].cut_host, before);
        s.execute("family", &json!({"name": "Host", "nest": {"name": "Cutter", "cut_host": after}})).unwrap();
    }
}

#[test]
fn nested_cut_host_round_trips_only_when_enabled() {
    let mut raw = nested_cutter();
    let legacy: Family = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(volumes(&legacy), [WHOLE]);
    assert!(serde_json::to_value(&legacy).unwrap()["nested"][0].get("cut_host").is_none());
    for enabled in [false, true] {
        raw["nested"][0]["cut_host"] = json!(enabled);
        let f: Family = serde_json::from_value(raw.clone()).unwrap();
        let saved = serde_json::to_value(&f).unwrap();
        assert_eq!(saved["nested"][0].get("cut_host").and_then(Value::as_bool), enabled.then_some(true));
        assert_eq!(serde_json::from_value::<Family>(saved).unwrap(), f);
    }
}

#[test]
fn nested_cut_host_keeps_the_host_whole_when_upgrading_a_format_58_project() {
    use crate::model::{FORMAT, Model};

    let mut raw = nested_cutter();
    raw["forms"][0].as_object_mut().unwrap().remove("material");
    let mut s = Session::new();
    s.execute("family", &json!({"name": "Host", "definition": raw})).unwrap();
    let mut old: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    old["format"] = json!(58);
    let (opened, left_out) = Model::read(&old.to_string()).unwrap();
    assert!(left_out.is_empty());
    assert_eq!(opened.format, FORMAT);
    assert!(!opened.families["Host"].nested[0].cut_host);
    assert_eq!(volumes(&opened.families["Host"]), [WHOLE]);
    old["format"] = json!(FORMAT);
    assert_eq!(serde_json::from_str::<Value>(&opened.to_json().unwrap()).unwrap(), old);
}

#[test]
fn nested_cut_host_saves_the_opening_in_a_format_a_reader_through_58_will_refuse() {
    use crate::model::{FORMAT, Model};

    let mut raw = nested_cutter();
    raw["forms"][0].as_object_mut().unwrap().remove("material");
    let mut s = Session::new();
    s.execute("family", &json!({"name": "Host", "definition": raw})).unwrap();
    s.execute("family", &json!({"name": "Host", "nest": {"name": "Cutter", "cut_host": true}})).unwrap();
    let saved = s.model.to_json().unwrap();
    let file: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(file["format"], FORMAT);
    assert!(file["format"].as_u64().unwrap() > 58);
    let (opened, left_out) = Model::read(&saved).unwrap();
    assert!(left_out.is_empty());
    assert!(opened.families["Host"].nested[0].cut_host);
    assert_eq!(volumes(&opened.families["Host"]), [HOLED]);
}

#[test]
fn nested_cut_host_subtracts_only_visible_host_cutting_voids() {
    let mut raw = nested_cutter();
    raw["nested"][0]["cut_host"] = json!(true);
    for (cuts, visible, expected) in [("both", 1, HOLED), ("host", 1, HOLED), ("forms", 1, WHOLE), ("host", 0, WHOLE)] {
        raw["nested"][0]["family"]["forms"][0]["cuts"] = json!(cuts);
        raw["nested_instances"][0]["visible"] = json!(visible);
        let f: Family = serde_json::from_value(raw.clone()).unwrap();
        f.check(&|_| true).unwrap();
        assert_eq!(volumes(&f), [expected], "nested void mode {cuts}, instance visibility {visible}");
    }
}

#[test]
fn a_void_listed_before_a_solid_cuts_it_only_through_cut_by() {
    let mut f = family(vec![slab(SLAB), hole(HOLE)]);
    assert_eq!(volumes(&f), [HOLED], "a void cuts what is listed before it, as it always did");
    let mut f2 = family(vec![hole(HOLE), slab(SLAB)]);
    assert_eq!(volumes(&f2), [WHOLE], "listed before the slab, it leaves it whole");
    f2.cut(1, 0).unwrap();
    assert_eq!(f2.forms[1].cut_by, [g(HOLE)]);
    assert!(f2.check(&|_| true).is_ok());
    assert_eq!(volumes(&f2), [HOLED]);
    f2.uncut(1, 0).unwrap();
    assert!(f2.forms[1].cut_by.is_empty());
    assert_eq!(volumes(&f2), [WHOLE]);
    f.forms.swap(0, 1);
    assert_eq!(volumes(&f), [WHOLE]);
}

#[test]
fn uncut_by_stops_a_void_listed_after_the_solid_from_cutting_it() {
    let mut f = family(vec![slab(SLAB), hole(HOLE)]);
    f.uncut(0, 1).unwrap();
    assert_eq!(f.forms[0].uncut_by, [g(HOLE)]);
    f.check(&|_| true).unwrap();
    assert_eq!(volumes(&f), [WHOLE], "restored");
    f.cut(0, 1).unwrap();
    assert!(f.forms[0].uncut_by.is_empty());
    assert_eq!(volumes(&f), [HOLED]);
    assert!(f.cut(0, 1).unwrap_err().contains("already"));
    assert!(f.uncut(0, 1).is_ok() && f.uncut(0, 1).unwrap_err().contains("doesn't cut"));
}

#[test]
fn a_solid_cuts_a_solid_and_a_join_cuts_and_draws_both() {
    let mut f = family(vec![slab(SLAB), block(BLOCK)]);
    assert_eq!(volumes(&f), [WHOLE, 4e6], "no cutting");
    f.cut(0, 1).unwrap();
    assert_eq!(volumes(&f), [WHOLE - 200.0 * 200.0 * 50.0, 4e6], "the slab is cut, the block whole");
    f.uncut(0, 1).unwrap();
    f.join(0, 1).unwrap();
    assert_eq!(f.forms[0].joined_by, [g(BLOCK)]);
    let joined = volumes(&f);
    assert_eq!(joined, [WHOLE - 200.0 * 200.0 * 50.0, 4e6]);
    let pieces = f.pieces(&f.values("A", &BTreeMap::new()).unwrap()).unwrap();
    assert_eq!((pieces[0].material.as_str(), pieces[1].material.as_str()), ("Timber", "Steel"), "both are drawn");
    // Switched, the slab cuts the block: the overlap keeps the slab's material.
    f.switch_join_order(0, 1).unwrap();
    assert_eq!(f.forms[1].joined_by, [g(SLAB)]);
    assert!(f.forms[0].joined_by.is_empty());
    assert_eq!(volumes(&f), [WHOLE, 2e6]);
    f.unjoin(1, 0).unwrap();
    assert_eq!(volumes(&f), [WHOLE, 4e6], "unjoined, as they were");
    assert!(f.unjoin(0, 1).unwrap_err().contains("aren't joined"));
}

#[test]
fn a_host_void_still_cuts_no_form() {
    let mut host = hole(HOLE);
    host["cuts"] = json!("host");
    let f = family(vec![slab(SLAB), host.clone()]);
    assert_eq!(volumes(&f), [WHOLE]);
    let mut f = family(vec![host, slab(SLAB)]);
    assert!(f.cut(1, 0).unwrap_err().contains("host alone"));
    f.forms[1].cut_by = vec![g(HOLE)];
    assert!(f.check(&|_| true).unwrap_err().contains("host alone"));
    assert_eq!(volumes(&f), [WHOLE], "and a family that holds it builds as before");
}

#[test]
fn a_hidden_form_before_the_target_does_not_shift_what_cuts_what() {
    let mut hidden = block(10);
    hidden["visible"] = json!(0);
    // Hidden, then the slab, then the hole that cuts it by the order: one piece, though the slab is the second form.
    let mut f = family(vec![hidden.clone(), slab(SLAB), hole(HOLE)]);
    assert_eq!(volumes(&f), [HOLED]);
    // The hole before the slab, named by it: the slab is the third form and the first piece.
    f = family(vec![hidden.clone(), hole(HOLE), with(slab(SLAB), "cut_by", &[HOLE])]);
    assert_eq!(volumes(&f), [HOLED]);
    // `uncut_by` is by GUID too.
    f = family(vec![hidden.clone(), with(slab(SLAB), "uncut_by", &[HOLE]), hole(HOLE)]);
    assert_eq!(volumes(&f), [WHOLE]);
    // A solid cutter hidden cuts nothing; shown, it does, whatever shifts the pieces.
    let mut cutter = block(BLOCK);
    cutter["visible"] = json!(0);
    f = family(vec![hidden, with(slab(SLAB), "joined_by", &[BLOCK]), cutter]);
    assert_eq!(volumes(&f), [WHOLE], "the hidden cutter cuts nothing");
    f.forms[2].visible = None;
    assert_eq!(volumes(&f), [WHOLE - 2e6, 4e6]);
}

#[test]
fn every_family_builds_as_it_did_with_the_lists_empty() {
    use crate::language::Language;
    let mut families: Vec<(String, Family)> = crate::family::library(Language::English).into_iter().collect();
    for (name, def) in crate::fixtures::library(Language::English) {
        if let Ok(f) = serde_json::from_value::<Family>(def) {
            families.push((name, f));
        }
    }
    families.push(("slab".into(), family(vec![slab(SLAB), hole(HOLE), block(BLOCK), hole(7)])));
    let mut host = hole(8);
    host["cuts"] = json!("host");
    let mut hidden = hole(9);
    hidden["visible"] = json!(0);
    let mut both = hole(10);
    both["cuts"] = json!("both");
    families.push(("host void between solids".into(), family(vec![slab(SLAB), host, block(BLOCK)])));
    families.push(("hidden void".into(), family(vec![slab(SLAB), hidden, block(BLOCK)])));
    families.push(("void first".into(), family(vec![hole(HOLE), slab(SLAB), block(BLOCK)])));
    families.push(("void cuts both".into(), family(vec![slab(SLAB), both])));
    families.push(("a void two solids".into(), family(vec![slab(SLAB), block(BLOCK), hole(HOLE)])));
    assert!(families.len() > 10);
    let mut with_voids = 0;
    for (name, f) in &families {
        if f.forms.is_empty() || !f.nested_instances.is_empty() || f.adaptive.is_some() {
            continue;
        }
        with_voids += usize::from(f.forms.iter().any(|x| x.void));
        for t in f.types.keys() {
            let Ok(values) = f.values(t, &BTreeMap::new()) else { continue };
            // The rule it had: a void cuts the visible solids listed before it.
            let mut read = std::collections::HashMap::new();
            let mut cuts = crate::csg::Meter::default();
            let mut want: Vec<(usize, Vec<[crate::view3d::P3; 3]>)> = Vec::new();
            let mut voids = Vec::new();
            for i in 0..f.forms.len() {
                let Ok(Some(p)) = f.solid(i, &values, &mut read) else { continue };
                if f.forms[i].void {
                    if f.forms[i].cuts().forms() {
                        voids.push((want.len(), p.tris));
                    }
                } else {
                    want.push((i, p.tris));
                }
            }
            for (before, void) in &voids {
                for (_, tris) in want.iter_mut().take(*before) {
                    *tris = crate::csg::subtract(tris, void, &mut cuts).unwrap();
                }
            }
            let want: Vec<_> = want.into_iter().map(|(_, t)| t).filter(|t| !t.is_empty()).collect();
            // The fallback still performs exactly those mesh subtractions, in order.
            let fallback = crate::family::with_drill_budget(0, || f.pieces(&values)).unwrap();
            let tris: Vec<_> = fallback.into_iter().map(|p| p.tris).collect();
            assert_eq!(tris, want, "{name}: type {t}");

            // A profile hole triangulates the caps differently. Check each resulting solid in the same order.
            let pieces = f.pieces(&values).unwrap();
            assert_eq!(pieces.len(), want.len(), "{name}: type {t}");
            for (p, expected) in pieces.iter().zip(&want) {
                if p.tris == *expected {
                    continue;
                }
                let volume = crate::ifc_geometry_tests::volume;
                let (a, b) = (volume(&p.tris), volume(expected));
                assert!((a - b).abs() <= 1e-8 * b.abs().max(1.), "{name}: type {t}, volume {a} versus {b}");
                let (lo, hi) = crate::csg::bounds(&p.tris);
                let (min, max) = crate::csg::bounds(expected);
                for (a, b) in lo.into_iter().chain(hi).zip(min.into_iter().chain(max)) {
                    assert!((a - b).abs() < 1e-6, "{name}: type {t}, bound {a} versus {b}");
                }
            }
        }
    }
    assert!(with_voids > 0, "some of them hold voids");
}

#[test]
fn each_rule_refuses_with_a_reason() {
    let base = |forms: Vec<Value>| family(forms).check(&|_| true);
    let said = |r: Result<(), String>, word: &str| {
        let e = r.unwrap_err();
        assert!(e.contains(word), "{e} lacks {word}");
    };
    said(base(vec![with(slab(SLAB), "cut_by", &[99]), hole(HOLE)]), "isn't a form");
    said(base(vec![with(slab(SLAB), "cut_by", &[SLAB]), hole(HOLE)]), "itself");
    said(base(vec![with(slab(SLAB), "cut_by", &[BLOCK, BLOCK]), block(BLOCK)]), "twice");
    said(base(vec![with(slab(SLAB), "cut_by", &[HOLE]), hole(HOLE)]), "cuts it already");
    said(base(vec![with(hole(HOLE), "cut_by", &[BLOCK]), block(BLOCK)]), "never cut");
    said(base(vec![with(hole(HOLE), "joined_by", &[BLOCK]), block(BLOCK)]), "never cut");
    said(base(vec![with(slab(SLAB), "joined_by", &[HOLE]), hole(HOLE)]), "a void");
    said(base(vec![with(slab(SLAB), "uncut_by", &[BLOCK]), block(BLOCK)]), "isn't a void");
    // A void listed before the form, or that cuts the host alone, wouldn't cut it anyway.
    said(base(vec![hole(HOLE), with(slab(SLAB), "uncut_by", &[HOLE])]), "anyway");
    let mut host = hole(HOLE);
    host["cuts"] = json!("host");
    said(base(vec![with(slab(SLAB), "uncut_by", &[HOLE]), host]), "anyway");
    // Loops: two, and a longer one.
    let two = vec![with(slab(SLAB), "joined_by", &[BLOCK]), with(block(BLOCK), "joined_by", &[SLAB])];
    said(base(two), "loop");
    let three = vec![with(slab(SLAB), "joined_by", &[BLOCK]), with(block(BLOCK), "cut_by", &[4]), with(block(4), "joined_by", &[SLAB])];
    said(base(three), "loop");
    // A chain is no loop.
    assert!(base(vec![with(slab(SLAB), "joined_by", &[BLOCK]), with(block(BLOCK), "joined_by", &[4]), block(4)]).is_ok());
}

#[test]
fn each_cutting_list_has_a_limit() {
    let n = crate::family::cutting::MAX_CUTTERS as u32;
    let mut forms = vec![slab(SLAB)];
    forms.extend((0..=n).map(|k| block(100 + k)));
    forms[0] = with(slab(SLAB), "joined_by", &(0..=n).map(|k| 100 + k).collect::<Vec<_>>());
    assert!(family(forms).check(&|_| true).unwrap_err().contains("more than"));
}

#[test]
fn the_api_refuses_a_form_with_no_guid_a_void_and_itself() {
    let mut nameless = block(BLOCK);
    nameless.as_object_mut().unwrap().remove("guid");
    let mut f = family(vec![slab(SLAB), nameless, hole(HOLE)]);
    assert!(f.cut(0, 1).unwrap_err().contains("no GUID"));
    assert!(f.join(1, 0).unwrap_err().contains("no GUID"));
    assert!(f.cut(0, 0).unwrap_err().contains("itself"));
    assert!(f.cut(2, 0).unwrap_err().contains("void"));
    assert!(f.join(0, 2).unwrap_err().contains("void"));
    assert!(f.cut(0, 9).unwrap_err().contains("isn't a form"));
    // A list holding a nil GUID is refused whole.
    f.forms[0].cut_by = vec![Guid::default()];
    assert!(f.check(&|_| true).is_err());
}

#[test]
fn a_join_that_would_close_a_loop_is_refused_and_leaves_the_forms_alone() {
    let mut f = family(vec![slab(SLAB), block(BLOCK), block(4)]);
    f.join(0, 1).unwrap();
    f.join(1, 2).unwrap();
    let before = f.forms.clone();
    assert!(f.join(2, 0).unwrap_err().contains("loop"));
    assert!(f.join(0, 1).unwrap_err().contains("already"));
    assert_eq!(f.forms, before);
}

#[test]
fn a_family_without_the_lists_is_written_as_it_was_and_one_with_them_reads_back() {
    let plain = family(vec![slab(SLAB), hole(HOLE)]);
    let json = serde_json::to_string(&plain).unwrap();
    assert!(!json.contains("cut_by") && !json.contains("joined_by"), "{json}");
    let again: Family = serde_json::from_str(&json).unwrap();
    assert_eq!(serde_json::to_string(&again).unwrap(), json, "bytes unchanged");
    let mut f = family(vec![hole(HOLE), slab(SLAB), block(BLOCK)]);
    f.cut(1, 0).unwrap();
    f.join(1, 2).unwrap();
    f.forms[1].uncut_by = Vec::new();
    let json = serde_json::to_string(&f).unwrap();
    let back: Family = serde_json::from_str(&json).unwrap();
    assert_eq!(back, f);
    assert!(json.contains("\"cut_by\"") && json.contains("\"joined_by\""));
}

fn session(mut forms: Vec<Value>) -> Session {
    // The project's library holds no materials of these names.
    forms.iter_mut().filter_map(Value::as_object_mut).for_each(|f| drop(f.remove("material")));
    let mut s = Session::new();
    s.execute("family", &json!({"name": "F", "types": {"A": {}}, "forms": forms})).unwrap_or_else(|e| panic!("{e}"));
    s
}

#[test]
fn the_family_command_sets_and_clears_the_lists_and_refuses_unsound_ones() {
    let mut s = session(vec![hole(HOLE), slab(SLAB)]);
    s.execute("family", &json!({"name": "F", "form": {"guid": gs(SLAB), "cut_by": [gs(HOLE)]}})).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.model.families["F"].forms[1].cut_by, [g(HOLE)]);
    s.execute("family", &json!({"name": "F", "form": {"guid": gs(SLAB), "cut_by": null}})).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.model.families["F"].forms[1].cut_by.is_empty());
    let r = s.execute("family", &json!({"name": "F", "form": {"guid": gs(SLAB), "joined_by": [gs(HOLE)]}}));
    assert!(r.is_err(), "a void can't be joined");
    assert!(s.model.families["F"].forms[1].joined_by.is_empty(), "rolled back");
}

#[test]
fn deleting_a_form_takes_it_from_every_list() {
    let mut s = session(vec![hole(HOLE), with(with(slab(SLAB), "cut_by", &[HOLE]), "joined_by", &[BLOCK]), block(BLOCK)]);
    s.execute("family", &json!({"name": "F", "delete_form": [gs(BLOCK)]})).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.model.families["F"].forms[1].joined_by.is_empty());
    assert_eq!(s.model.families["F"].forms[1].cut_by, [g(HOLE)]);
    s.execute("family", &json!({"name": "F", "delete_form": [gs(HOLE)]})).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.model.families["F"].forms[0].cut_by.is_empty());
}

fn forms_of(which: &[usize]) -> Copying {
    Copying { forms: which.to_vec(), ..Copying::default() }
}

#[test]
fn a_copy_names_the_copies_where_both_ends_are_copied_and_drops_the_rest() {
    let mut f = family(vec![hole(HOLE), slab(SLAB), block(BLOCK), block(4)]);
    f.forms[1].joined_by = vec![g(BLOCK)];
    f.forms[1].cut_by = vec![g(4)];
    let c = f.copies(&forms_of(&[1, 2])).unwrap();
    let [slab2, block2] = c.forms.as_slice() else { panic!() };
    assert_eq!(slab2.joined_by, [block2.guid], "both copied");
    assert_ne!(block2.guid, g(BLOCK));
    assert!(slab2.cut_by.is_empty(), "only one end copied: the reference is dropped");
    // The slab alone: both of its references reach past it.
    let alone = f.copies(&forms_of(&[1])).unwrap();
    assert!(alone.forms[0].joined_by.is_empty() && alone.forms[0].cut_by.is_empty());
}

#[test]
fn a_copied_solid_is_cut_by_what_cut_the_original_though_it_lands_after_the_voids() {
    let f = family(vec![slab(SLAB), hole(HOLE)]);
    let added = |f: &Family, which: &[usize]| {
        let c = f.copies(&forms_of(which)).unwrap();
        let mut all = f.clone();
        all.forms.extend(c.forms.clone());
        all.tidy_cutting();
        all.check(&|_| true).unwrap();
        (c.forms, all)
    };
    // The slab alone: its copy is after the hole, which would no longer cut it; it is named in its `cut_by`.
    let (copies, all) = added(&f, &[0]);
    assert_eq!(copies[0].cut_by, [g(HOLE)]);
    assert_eq!(volumes(&all), [HOLED, HOLED]);
    // Both, slab then hole: the hole's copy is listed after the slab's, and cuts it by the order.
    let (copies, all) = added(&f, &[0, 1]);
    assert!(copies[0].cut_by.is_empty());
    assert_eq!(volumes(&all), [HOLED, HOLED]);
    // Both, hole then slab: the hole's copy is before the slab's, which names it.
    let (copies, all) = added(&f, &[1, 0]);
    assert_eq!(copies[1].cut_by, [copies[0].guid]);
    assert_eq!(volumes(&all), [HOLED, HOLED]);
    // A void the original was told not to be cut by stays off its copy, and so does the copy of it that is listed after.
    let mut told = f.clone();
    told.forms[0].uncut_by = vec![g(HOLE)];
    let (copies, all) = added(&told, &[0]);
    assert!(copies[0].cut_by.is_empty() && copies[0].uncut_by == [g(HOLE)], "kept, for an editor that lists the copy before the void");
    assert!(all.forms[2].uncut_by.is_empty(), "stale where the copy is listed after the void, so tidied");
    assert_eq!(volumes(&all), [WHOLE, WHOLE]);
    // (A copy of the void is a new cutter, listed after the original slab, which was told nothing about it.)
    let (copies, all) = added(&told, &[0, 1]);
    assert_eq!(copies[0].uncut_by, [copies[1].guid]);
    assert_eq!(volumes(&all), [HOLED, WHOLE]);
}

#[test]
fn pasting_keeps_a_copy_cut_by_the_voids_that_cut_the_original_and_checks() {
    let mut fam = family(vec![slab(SLAB), hole(HOLE)]);
    let clip = fam.clip(&forms_of(&[0])).unwrap();
    let pasted = fam.paste(&clip).unwrap();
    assert_eq!(pasted.forms[0].cut_by, [g(HOLE)]);
    fam.forms.extend(pasted.forms);
    fam.check(&|_| true).unwrap();
    assert_eq!(volumes(&fam), [HOLED, HOLED]);
}

#[test]
fn reordering_forms_leaves_nothing_stale_once_tidied() {
    // The slab told not to be cut by the hole after it; the hole is then moved above it.
    let mut f = family(vec![with(slab(SLAB), "uncut_by", &[HOLE]), hole(HOLE)]);
    f.check(&|_| true).unwrap();
    f.forms.swap(0, 1);
    assert!(f.check(&|_| true).unwrap_err().contains("wouldn't cut"), "check stays strict");
    f.tidy_cutting();
    f.check(&|_| true).unwrap();
    assert!(f.forms[1].uncut_by.is_empty());
    // A `cut_by` void now listed after its solid cuts it by the order: redundant, refused, and tidied.
    let mut g2 = family(vec![hole(HOLE), with(slab(SLAB), "cut_by", &[HOLE])]);
    g2.check(&|_| true).unwrap();
    g2.forms.swap(0, 1);
    assert!(g2.check(&|_| true).unwrap_err().contains("cuts it already"));
    g2.tidy_cutting();
    g2.check(&|_| true).unwrap();
    assert_eq!(volumes(&g2), [HOLED]);
    // Joins and solids in the lists stay as they were.
    let mut j = family(vec![slab(SLAB), block(BLOCK)]);
    j.join(0, 1).unwrap();
    j.forms.swap(0, 1);
    j.tidy_cutting();
    assert_eq!(j.forms[1].joined_by, [g(BLOCK)]);
}

#[test]
fn the_family_command_tidies_a_reordered_list_so_it_saves() {
    let mut s = session(vec![with(slab(SLAB), "uncut_by", &[HOLE]), hole(HOLE)]);
    let forms = s.model.families["F"].forms.clone();
    let reordered = json!([forms[1], forms[0]]);
    s.execute("family", &json!({"name": "F", "forms": reordered})).unwrap_or_else(|e| panic!("{e}"));
    let f = &s.model.families["F"];
    assert!(f.forms[1].uncut_by.is_empty() && f.forms[0].void);
}

#[test]
fn cut_refuses_a_host_void_and_one_listed_after_that_cuts_already() {
    let mut host = hole(HOLE);
    host["cuts"] = json!("host");
    let mut f = family(vec![slab(SLAB), host]);
    assert!(f.cut(0, 1).unwrap_err().contains("host alone"));
    assert!(f.forms[0].cut_by.is_empty());
    // A void listed after cuts it already.
    let mut g2 = family(vec![slab(SLAB), hole(HOLE)]);
    assert!(g2.cut(0, 1).unwrap_err().contains("already"));
    // `check` refuses the redundant `cut_by`, and once tidied `uncut` works.
    g2.forms[0].cut_by = vec![g(HOLE)];
    assert!(g2.check(&|_| true).unwrap_err().contains("cuts it already"));
    g2.tidy_cutting();
    g2.uncut(0, 1).unwrap();
    assert_eq!(g2.forms[0].uncut_by, [g(HOLE)]);
    assert_eq!(volumes(&g2), [WHOLE]);
}

#[test]
fn a_join_refuses_a_pair_that_already_cuts() {
    let mut f = family(vec![slab(SLAB), block(BLOCK)]);
    f.cut(0, 1).unwrap();
    assert!(f.join(0, 1).unwrap_err().contains("already"));
    assert!(f.join(1, 0).unwrap_err().contains("already"));
    f.unjoin(0, 1).unwrap_err();
    f.uncut(0, 1).unwrap();
    f.join(1, 0).unwrap();
}

#[test]
fn a_paste_drops_a_cutter_check_would_refuse() {
    let mut host = hole(HOLE);
    host["cuts"] = json!("host");
    let mut fam = family(vec![slab(SLAB), hole(HOLE)]);
    let clip = fam.clip(&forms_of(&[0])).unwrap();
    // Pasted where the hole now cuts the host alone, the copy isn't named as cut by it.
    fam.forms[1].cuts = Some(crate::family::Cuts::Host);
    let pasted = fam.paste(&clip).unwrap();
    assert!(pasted.forms[0].cut_by.is_empty());
    fam.forms.extend(pasted.forms);
    fam.check(&|_| true).unwrap();
    // And a family without the hole takes none of its GUIDs.
    let mut other = family(vec![slab(5)]);
    let pasted = other.paste(&clip).unwrap();
    other.forms.extend(pasted.forms);
    other.check(&|_| true).unwrap();
    let _ = host;
}

#[test]
fn a_void_that_cuts_nothing_is_not_warned_of_where_a_cut_by_gives_it_a_solid() {
    let f = family(vec![hole(HOLE), with(slab(SLAB), "cut_by", &[HOLE])]);
    let (_, warnings) = f.problems(&|_| true);
    assert!(warnings.iter().all(|w| !w.contains("cuts nothing")), "{warnings:?}");
    let g2 = family(vec![hole(HOLE), slab(SLAB)]);
    let (_, warnings) = g2.problems(&|_| true);
    assert!(warnings.iter().any(|w| w.contains("cuts nothing")), "{warnings:?}");
    // Told not to, it cuts nothing.
    let h = family(vec![with(slab(SLAB), "uncut_by", &[HOLE]), hole(HOLE)]);
    let (_, warnings) = h.problems(&|_| true);
    assert!(warnings.iter().any(|w| w.contains("cuts nothing")), "{warnings:?}");
}
