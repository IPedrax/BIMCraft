use serde_json::{Value, json};

use super::*;
use crate::engine::Session;
use crate::model::Model;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn stair_of(s: &Session, id: u64) -> crate::model::Stair {
    match s.model.elements.get(id) {
        Some(crate::model::Element::Stair(st)) => st.clone(),
        _ => panic!("{id} is no stair"),
    }
}

/// The rules of the findings `stair_check` has for stair `id`.
fn broken(s: &mut Session, id: u64) -> Vec<String> {
    let r = run(s, "stair_check", json!({"ids": [id]}));
    let list = r["stairs"][0]["findings"].as_array().cloned().unwrap_or_default();
    list.iter().filter_map(|f| f["rule"].as_str().map(String::from)).collect()
}

#[test]
fn every_code_reads_names_its_sources_and_keeps_its_own_rules() {
    let all: Vec<&BuildingCode> = of(Discipline::Architectural).collect();
    let names: Vec<&str> = all.iter().map(|c| c.code.as_str()).collect();
    assert_eq!(
        names,
        ["generic", "nbr-9050", "nbr-9077", "ibc", "din", "jis", "it-dm-1975", "it-fvg", "ua-dbn", "qcvn-04-2021", "qcvn-06-2022"]
    );
    for c in all {
        assert!(!c.name.is_empty() && !c.note.is_empty(), "{}", c.code);
        assert!(c.code == GENERIC || !c.references.is_empty(), "{} names no source", c.code);
        // An amendment holds only what it changes: its stairs are its base's.
        if !c.amends.is_empty() {
            assert!(of(Discipline::Architectural).any(|b| b.code == c.amends), "{} amends no code", c.code);
            continue;
        }
        c.stairs().check().unwrap_or_else(|e| panic!("{}: {e}", c.code));
        let r = &c.stairs();
        // What a new stair starts with is inside the code it starts under.
        assert!((r.riser_min..=r.riser_max).contains(&r.riser), "{}", c.code);
        assert!((r.going_min..=r.going_max).contains(&r.going), "{}", c.code);
        assert!((r.step_min..=r.step_max).contains(&(2.0 * r.riser + r.going)), "{}", c.code);
    }
}

#[test]
fn every_rule_of_the_vietnamese_codes_names_its_source() {
    let codes: Vec<&BuildingCode> = Discipline::ALL.iter().flat_map(|d| of(*d)).filter(|c| c.region == "Vietnam").collect();
    assert_eq!(codes.len(), 6);
    for c in codes {
        for (key, rules) in &c.sections {
            for rule in
                rules.as_object().into_iter().flatten().map(|(k, _)| k).filter(|k| !["standard", "classes", "items"].contains(&k.as_str()))
            {
                assert!(c.source(key, rule).is_some_and(|s| !s.is_empty()), "{}: {key}.{rule} names no source", c.code);
            }
        }
    }
}

#[test]
fn every_rule_of_the_japanese_codes_names_its_source() {
    let codes: Vec<&BuildingCode> = Discipline::ALL.iter().flat_map(|d| of(*d)).filter(|c| c.region == "Japan").collect();
    assert_eq!(codes.len(), 5);
    for c in codes {
        for (key, rules) in &c.sections {
            for rule in rules.as_object().into_iter().flatten().map(|(k, _)| k).filter(|k| k.as_str() != "note") {
                assert!(c.source(key, rule).is_some_and(|s| !s.is_empty()), "{}: {key}.{rule} names no source", c.code);
            }
        }
    }
}

#[test]
fn the_japanese_codes_keep_their_verified_numbers() {
    let jis = |d: Discipline| of(d).find(|c| c.code == "jis").unwrap_or_else(|| panic!("no jis code for {d:?}"));
    let arch = jis(Discipline::Architectural);
    let kitchen = arch.sections["rooms"]["kinds"].as_array().unwrap().iter().find(|k| k["kind"] == "kitchen").unwrap();
    assert_eq!(kitchen["light_min"], json!(0), "a kitchen is not in the article 19(3) daylight table");
    let structural = jis(Discipline::Structural);
    assert_eq!(structural.sections["loads"]["fixed_loads_n_per_m2"]["roof_tiles_without_soil"], json!(640));
    assert_eq!(structural.sections["loads"]["allowable_bearing_capacity_kpa"]["rock"], json!(1000));
    assert_eq!(structural.sections["loads"]["site_climate"]["values_bundled"], json!(false));
    assert_eq!(structural.sections["loads"]["site_climate"]["wind_speed_v0_m_per_s_range"], json!([30, 46]));
    let electrical = jis(Discipline::Electrical);
    assert_eq!(electrical.sections["wiring"]["leakage_current_divisor_max"], json!(2000));
    let mechanical = jis(Discipline::Mechanical);
    assert_eq!(mechanical.sections["ventilation"]["cooling_tower"]["storeys_min"], json!(11));
    let plumbing = jis(Discipline::Plumbing);
    assert_eq!(plumbing.sections["water_sewage"]["sewage_treatment"]["e_coli_cfu_per_ml_max"], json!(800));
    assert_eq!(plumbing.sections["water_sewage"]["water_fixtures"]["test_pressure_mpa"], json!(1.75));
    assert_eq!(plumbing.sections["water_sewage"]["water_fixtures"]["frost_test_c"], json!(-20));
}

#[test]
fn choosing_the_japanese_code_brings_its_values() {
    let mut s = Session::new();
    let r = run(&mut s, "building_code", json!({"set": "jis"}));
    assert_eq!(r["code"], "jis");
    assert_eq!(r["stairs"]["riser_max"], 220.0);
    assert_eq!(r["stairs"]["riser"], 180.0);
    assert_eq!(r["stairs"]["going"], 260.0);
}

#[test]
fn a_project_has_no_code_until_one_is_chosen_and_then_its_rules() {
    let mut s = Session::new();
    let r = run(&mut s, "building_code", json!({}));
    assert_eq!(r["code"], "generic");
    assert_eq!(r["all"].as_array().map(Vec::len), Some(11));
    assert_eq!(r["stairs"]["riser"], 180.0, "a stair as it always was");
    assert_eq!(r["stairs"]["going"], 280.0);

    let r = run(&mut s, "building_code", json!({"set": "ibc"}));
    assert_eq!(r["code"], "ibc");
    assert_eq!(r["stairs"]["riser_max"], 177.8, "seven inches");
    assert_eq!(r["stairs"]["walk_line"], "narrow_side");
    assert_eq!(r["stairs"]["walk_line_offset"], 304.8);
    assert_eq!(r["changed"], json!([]));
    assert_eq!(s.history(), ["Building Codes"]);

    let e = s.execute("building_code", &json!({"set": "nec"})).unwrap_err();
    assert!(e.contains("generic, nbr-9050, nbr-9077, ibc, din, jis, it-dm-1975, ua-dbn"), "{e}");
}

#[test]
fn a_project_changes_its_code_s_rules_and_the_answer_says_which() {
    let mut s = Session::new();
    run(&mut s, "building_code", json!({"set": "nbr"}));
    let r = run(&mut s, "building_code", json!({"stairs": {"width_min": 1100, "winders": false}}));
    assert_eq!(r["stairs"]["width_min"], 1100.0);
    assert_eq!(r["stairs"]["riser_max"], 180.0, "the rest stays the code's");
    assert_eq!(r["changed"], json!(["width_min", "winders"]));

    // A file keeps the code and what the project changed of it.
    let (back, left_out) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.building_code().code, "nbr-9050", "`nbr` is NBR 9050 now");
    assert_eq!(back.stair_rules().width_min, 1100.0);

    // Another code brings its own rules, unless the project's are kept.
    let r = run(&mut s, "building_code", json!({"set": "din", "keep_rules": true}));
    assert_eq!(r["stairs"]["width_min"], 1100.0);
    let r = run(&mut s, "building_code", json!({"set": "din"}));
    assert_eq!(r["stairs"]["width_min"], 1000.0);
    assert_eq!(r["changed"], json!([]));

    run(&mut s, "building_code", json!({"stairs": {"headroom": 2200}}));
    let r = run(&mut s, "building_code", json!({"reset": true}));
    assert_eq!(r["stairs"]["headroom"], 2000.0);
    assert_eq!(s.model.stair_rules, None);
}

#[test]
fn rules_that_cannot_be_are_refused() {
    let mut s = Session::new();
    for p in [
        json!({"stairs": {"riser_max": -1}}),
        json!({"stairs": {"riser_min": 300}}),
        json!({"stairs": {"going_max": 1e300}}),
        json!({"stairs": {"flight_risers_max": 0}}),
        json!({"stairs": {"flight_risers_max": 2.5}}),
        json!({"stairs": {"landing_rule": "long"}}),
        json!({"stairs": {"walk_line": "left"}}),
        json!({"stairs": {"colour": 1}}),
        json!({"stairs": {"winders": "yes"}}),
        json!({"stairs": []}),
        json!({"stairs": {"riser": null}}),
        json!({"set": 5}),
        json!({"reset": "yes"}),
        json!({"reset": true, "stairs": {"headroom": 2100}}),
        json!({"colour": 1}),
    ] {
        assert!(s.execute("building_code", &p).is_err(), "{p}");
    }
    assert_eq!(s.model.stair_rules, None);
    assert_eq!(s.model.building_code, None);
}

#[test]
fn a_new_stair_starts_with_its_code_s_riser_and_going() {
    let mut s = Session::new();
    run(&mut s, "building_code", json!({"set": "ibc"}));
    let id = run(&mut s, "stair", json!({"start": [0, 0], "angle": 0}))["id"].as_u64().unwrap();
    let st = stair_of(&s, id);
    assert_eq!((st.riser, st.tread), (177.8, 279.4));
    assert_eq!(broken(&mut s, id), ["width_min"], "a metre wide, where the IBC asks 44 inches");
}

#[test]
fn a_stair_outside_its_code_is_built_and_reported() {
    let mut s = Session::new();
    run(&mut s, "building_code", json!({"set": "nbr"}));
    // 3000 up in 15 risers of 200, goings of 240: too steep and too short, though its step, 640, is inside the rule.
    let id = run(&mut s, "stair", json!({"start": [0, 0], "angle": 0, "riser": 200, "tread": 240, "width": 1200}))["id"].as_u64().unwrap();
    assert_eq!(broken(&mut s, id), ["riser_max", "going_min"]);
    let r = run(&mut s, "stair_check", json!({}));
    assert_eq!(r["code"], "nbr-9050");
    assert_eq!(r["count"], 2);
    let f = &r["stairs"][0]["findings"][0];
    assert_eq!((f["value"].as_f64(), f["limit"].as_f64()), (Some(200.0), Some(180.0)));
    assert!(f["message"].as_str().is_some_and(|t| t.contains("200") && t.contains("180")), "{f}");
    assert_eq!(r["stairs"][0]["step"], 640.0);

    // Changing the rule is the project's right, and then the stair is inside it.
    run(&mut s, "building_code", json!({"stairs": {"riser_max": 200, "going_min": 240}}));
    assert_eq!(broken(&mut s, id), Vec::<String>::new());

    // The generic rules ask little.
    run(&mut s, "building_code", json!({"set": "generic"}));
    assert_eq!(broken(&mut s, id), Vec::<String>::new());
    assert!(s.execute("stair_check", &json!({"ids": [100000]})).unwrap_err().contains("stair"));
}

#[test]
fn a_flight_too_high_is_due_a_landing_which_auto_gives_it() {
    let mut s = Session::new();
    run(&mut s, "building_code", json!({"set": "nbr"}));
    let up = json!({"start": [0, 0], "angle": 0, "height": 5400, "width": 1200});
    let id = run(&mut s, "stair", up.clone())["id"].as_u64().unwrap();
    assert_eq!(broken(&mut s, id), ["flight_rise_max"], "5.4 m in one flight, where a landing is due every 3.2 m");

    let mut auto = up;
    auto["landings"] = json!("auto");
    let id = run(&mut s, "stair", auto.clone())["id"].as_u64().unwrap();
    let st = stair_of(&s, id);
    assert_eq!(st.landings.iter().map(|l| (l.at, l.turn)).collect::<Vec<_>>(), [(16.0, 0.0)], "31 risers of 174 in two flights");
    assert_eq!(broken(&mut s, id), Vec::<String>::new());

    // DIN counts risers: a landing after 18 at most.
    run(&mut s, "building_code", json!({"set": "din"}));
    let id = run(&mut s, "stair", auto)["id"].as_u64().unwrap();
    let st = stair_of(&s, id);
    assert!(st.landings.len() == 1 && st.landings[0].at <= 18.0, "{:?}", st.landings);
    // Its landing is as long as DIN asks, a going and a step, 270 + 630 or so, not as the stair is wide, 1200.
    assert!((st.landings[0].length - 900.0).abs() < 15.0, "{:?}", st.landings);
    assert_eq!(broken(&mut s, id), Vec::<String>::new());
    run(&mut s, "modify", json!({"id": id, "width": 800}));
    assert_eq!(broken(&mut s, id), ["width_min"], "the landing keeps its own length");
    run(&mut s, "modify", json!({"id": id, "landings": [{"at": st.landings[0].at, "length": 600}]}));
    assert_eq!(broken(&mut s, id), ["width_min", "landing_length"]);
}

#[test]
fn a_stair_stands_by_its_location_line_which_stays_when_it_widens() {
    let mut s = Session::new();
    // Climbing north from the origin, the line its left edge: the stair lies east of it.
    let id = run(&mut s, "stair", json!({"start": [0, 0], "angle": 90, "width": 1000, "line": "left"}))["id"].as_u64().unwrap();
    let left = |s: &Session| {
        let l = crate::stairs::stair(&s.model, &stair_of(s, id));
        l.runs[0].ring().iter().map(|p| p.0).fold(f64::INFINITY, f64::min)
    };
    assert!(left(&s).abs() < 1e-6);
    run(&mut s, "modify", json!({"id": id, "width": 1400}));
    assert!(left(&s).abs() < 1e-6, "its left edge stays on the line");
    run(&mut s, "modify", json!({"id": id, "offset": 200}));
    assert!((left(&s) + 200.0).abs() < 1e-6, "200 to the left of it");
    run(&mut s, "modify", json!({"id": id, "line": "center", "offset": 0}));
    assert!((left(&s) + 700.0).abs() < 1e-6);
    assert!(s.execute("stair", &json!({"start": [0, 0], "angle": 90, "line": "middle"})).is_err());
    assert!(s.execute("stair", &json!({"start": [0, 0], "angle": 90, "offset": 1e300})).is_err());
}

#[test]
fn a_file_with_rules_that_cannot_be_is_refused_and_an_unknown_code_is_generic() {
    let mut m = Model::new("x");
    m.codes.architectural.code = Some("mars".into());
    assert_eq!(m.building_code().code, GENERIC);
    m.check().unwrap();
    m.codes.architectural.changes.insert("stairs".into(), json!({"headroom": -1}).as_object().cloned().unwrap());
    assert!(m.check().unwrap_err().contains("headroom"));

    // A file as #386 wrote it: its code, every stair rule and its own codes, taken in as the architectural choice.
    let mut rules = code("nbr-9050").unwrap().stairs();
    rules.width_min = 1100.0;
    let mut v: Value = serde_json::from_str(&Model::new("old").to_json().unwrap()).unwrap();
    v["building_code"] = json!("nbr");
    v["stair_rules"] = serde_json::to_value(&rules).unwrap();
    let mut own = serde_json::to_value(code("din").unwrap()).unwrap();
    own["code"] = json!("Ours");
    own["name"] = json!("Ours");
    own["stairs"] = own["sections"]["stairs"].take();
    own.as_object_mut().unwrap().remove("sections");
    own.as_object_mut().unwrap().remove("default");
    own["sources"] = json!({"riser_max": "ours"});
    v["building_codes"] = json!([own]);
    let (back, left_out) = Model::read(&v.to_string()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.building_code().code, "nbr-9050");
    assert_eq!(back.stair_rules().width_min, 1100.0);
    assert_eq!(back.codes.architectural.changes["stairs"].keys().collect::<Vec<_>>(), ["width_min"], "the rest is the code's");
    let ours = back.code("Ours").unwrap();
    assert_eq!(ours.source("stairs", "riser_max").as_deref(), Some("ours"));
    assert_eq!(ours.stairs(), code("din").unwrap().stairs());
    let again = back.to_json().unwrap();
    assert!(!again.contains("stair_rules") && !again.contains("\"building_code\""), "written the new way only");
}

#[test]
fn a_turn_winds_and_a_code_without_winders_says_so_and_still_builds_it() {
    let mut s = Session::new();
    run(&mut s, "building_code", json!({"set": "ibc"}));
    // 3000 up in 17 risers: 6 up, 3 winders round a turn to the left (2 more risers), 9 more.
    let p = json!({"start": [0, 0], "angle": 90, "width": 1200, "landings": [{"at": 6, "turn": 90, "winders": 3}]});
    let id = run(&mut s, "stair", p.clone())["id"].as_u64().unwrap();
    let st = stair_of(&s, id);
    let l = crate::stairs::stair(&s.model, &st);
    assert_eq!((l.runs.len(), l.pads.len(), l.winders), (2, 3, 3));
    assert_eq!((l.runs[0].risers, l.runs[1].risers), (6, 17 - 6 - 2));
    let each = 3000.0 / 17.0;
    for (k, pad) in l.pads.iter().enumerate() {
        assert!((pad.z - (6.0 + k as f64) * each).abs() < 1e-6, "{k}: {}", pad.z);
    }
    assert!((l.runs[1].z.0 - 8.0 * each).abs() < 1e-6 && (l.runs[1].z.1 - 3000.0).abs() < 1e-6);
    // The winders fill the landing's square, and all meet at the inside corner of the turn.
    let area: f64 = l.pads.iter().map(|p| crate::geom::area(&p.ring)).sum();
    assert!((area - 1200.0 * 1200.0).abs() < 1e-3, "{area}");
    let corner = crate::geom::P2(-600.0, 5.0 * 279.4);
    assert!(l.pads.iter().all(|p| p.ring.iter().any(|q| q.dist(corner) < 1e-6)), "{:?}", l.pads);
    // On the IBC's walk line, 12 inches from the narrow side: 304.8 × 90° / 3 = 159.6, under 11 inches; and a point.
    assert_eq!(broken(&mut s, id), ["winder_going_min", "winder_narrow_min"]);

    // A code with no winders: built all the same, and said.
    run(&mut s, "building_code", json!({"set": "nbr", "stairs": {"winders": false}}));
    assert!(broken(&mut s, id).contains(&"winders".to_string()));

    // Back beside the run, six winders through 180.
    let mut back = p;
    back["landings"] = json!([{"at": 5, "turn": -180, "winders": 6}]);
    let id = run(&mut s, "stair", back)["id"].as_u64().unwrap();
    let l = crate::stairs::stair(&s.model, &stair_of(&s, id));
    let area: f64 = l.pads.iter().map(|p| crate::geom::area(&p.ring)).sum();
    assert!((area - 2.0 * 1200.0 * 1200.0).abs() < 1e-3, "{area}");

    for bad in [
        json!([{"at": 6, "turn": 0, "winders": 3}]),
        json!([{"at": 6, "turn": 90, "winders": 31}]),
        json!([{"at": 14, "turn": 90, "winders": 4}]),
        json!([{"at": 6, "turn": 90, "winders": -1}]),
    ] {
        let p = json!({"start": [0, 0], "angle": 90, "landings": bad});
        assert!(s.execute("stair", &p).is_err(), "{p}");
    }
    assert!(s.execute("ramp", &json!({"start": [0, 0], "angle": 0, "landings": [{"at": 500, "turn": 90, "winders": 3}]})).is_err());
}

#[test]
fn a_project_saves_its_rules_as_a_code_of_its_own_and_hands_it_on_as_xml() {
    let mut s = Session::new();
    run(&mut s, "building_code", json!({"set": "nbr", "stairs": {"width_min": 1100, "winders": false}}));
    let r = run(&mut s, "building_code", json!({"save": "São Paulo IT 11"}));
    assert_eq!(
        (r["code"].as_str(), r["custom"].as_bool(), r["based_on"].as_str()),
        (Some("São Paulo IT 11"), Some(true), Some("nbr-9050"))
    );
    assert_eq!(r["changed"], json!([]), "they are the code's own rules now");
    assert_eq!(r["stairs"]["width_min"], 1100.0);
    assert_eq!(r["all"].as_array().map(Vec::len), Some(12));
    assert_eq!(s.model.stair_rules, None);

    // Another code and back; a file keeps it.
    run(&mut s, "building_code", json!({"set": "din"}));
    let r = run(&mut s, "building_code", json!({"set": "São Paulo IT 11"}));
    assert_eq!(r["stairs"]["width_min"], 1100.0);
    let (back, left_out) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.stair_rules().width_min, 1100.0);

    // Out as XML, and into another project.
    let dir = std::env::temp_dir().join(format!("bimcraft-codes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("it11.xml").to_string_lossy().to_string();
    run(&mut s, "building_code_export", json!({"path": path}));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.contains(
            "<rule name=\"width_min\" value=\"1100.0\" source=\"São Paulo IT 11: the project's own number\" kind=\"assumption\"/>"
        ),
        "{text}"
    );
    assert!(text.contains("name=\"São Paulo IT 11\"") && text.contains("source=\"NBR 9050:2020 6.8.2\""), "the sources go with it: {text}");
    let mut other = Session::new();
    let r = run(&mut other, "building_code_import", json!({"path": path, "set": true}));
    assert_eq!((r["code"].as_str(), r["left_out"].as_array().map(Vec::len)), (Some("São Paulo IT 11"), Some(0)));
    assert_eq!(other.model.stair_rules(), s.model.stair_rules());
    assert_eq!(other.model.building_code().based_on, "nbr-9050");

    // One written by hand: what it leaves out is the generic code's, what it has that we don't know is said.
    let hand = dir.join("hand.xml").to_string_lossy().to_string();
    std::fs::write(&hand, "<building-code name='A &amp; B'><stairs><rule name='riser_max' value='170'/><rule name='colour' value='1'/></stairs><extra/></building-code>").unwrap();
    let r = run(&mut other, "building_code_import", json!({"path": hand}));
    assert_eq!(r["code"], "A & B");
    assert_eq!(r["left_out"], json!(["rule `colour`", "<extra>"]));
    let own = other.model.code("A & B").unwrap();
    assert_eq!((own.stairs().riser_max, own.stairs().going), (170.0, 280.0));
    assert_eq!(other.model.building_code().code, "São Paulo IT 11", "not set: the project stays as it was");

    // A code BIMCraft has, exported as it is, needs a name of the project's own to come back.
    run(&mut other, "building_code_export", json!({"path": hand, "code": "ibc"}));
    assert!(other.execute("building_code_import", &json!({"path": hand})).unwrap_err().contains("name"));
    run(&mut other, "building_code_import", json!({"path": hand, "name": "IBC, ours"}));
    assert_eq!(other.model.code("IBC, ours").unwrap().stairs().riser_max, 177.8);

    // Taken away while the project is held to it: the rules stay, as its own, under the code it was based on.
    let r = run(&mut s, "building_code", json!({"delete": "São Paulo IT 11"}));
    assert_eq!((r["code"].as_str(), r["stairs"]["width_min"].as_f64()), (Some("nbr-9050"), Some(1100.0)));
    assert_eq!(r["changed"], json!(["width_min", "winders"]));
    for p in [
        json!({"save": "nbr-9050"}),
        json!({"save": ""}),
        json!({"save": "x".repeat(65)}),
        json!({"delete": "nbr-9050"}),
        json!({"save": 5}),
    ] {
        assert!(s.execute("building_code", &p).is_err(), "{p}");
    }
    for bad in
        ["", "<building-code", "<stairs/>", "<building-code name='x'><stairs><rule name='riser_min' value='900'/></stairs></building-code>"]
    {
        std::fs::write(&hand, bad).unwrap();
        assert!(s.execute("building_code_import", &json!({"path": hand})).is_err(), "{bad}");
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_stair_flipped_climbs_the_other_way_over_the_same_ground() {
    let mut s = Session::new();
    let p = json!({"start": [0, 0], "angle": 90, "width": 1000, "line": "left", "offset": 100,
        "landings": [{"at": 5, "turn": 90, "winders": 3}, {"at": 11, "turn": -180, "length": 1400}]});
    let id = run(&mut s, "stair", p)["id"].as_u64().unwrap();
    let ground = |s: &Session| {
        let l = crate::stairs::stair(&s.model, &stair_of(s, id));
        let mut pts: Vec<(i64, i64)> = l
            .runs
            .iter()
            .flat_map(|r| r.ring())
            .chain(l.pads.iter().flat_map(|p| p.ring.clone()))
            .map(|p| ((p.0 * 10.0).round() as i64, (p.1 * 10.0).round() as i64))
            .collect();
        pts.sort_unstable();
        pts.dedup();
        (pts, l.runs.iter().map(|r| r.risers).collect::<Vec<_>>())
    };
    let (before, risers) = ground(&s);
    run(&mut s, "flip", json!({"ids": [id]}));
    let (after, back) = ground(&s);
    assert_eq!(after, before, "the same runs, landings and winders");
    assert_eq!(back, risers.iter().rev().copied().collect::<Vec<_>>());
    let st = stair_of(&s, id);
    assert_eq!(st.landings.iter().map(|l| (l.at, l.turn, l.winders)).collect::<Vec<_>>(), [(6.0, 180.0, 0), (10.0, -90.0, 3)]);
    assert_eq!(st.line, crate::model::StairLine::Right);
    run(&mut s, "flip", json!({"ids": [id]}));
    assert_eq!(ground(&s).0, before);
}

#[test]
fn a_stair_s_grips_move_it_turn_it_widen_it_and_shift_its_landings() {
    use crate::geom::P2;
    use crate::model::Side;
    use crate::stairs::{Grip, dragged, grips};
    let mut s = Session::new();
    let p = json!({"start": [0, 0], "angle": 90, "width": 1000, "landings": [{"at": 6, "turn": 90}, {"at": 12, "turn": 0}]});
    let id = run(&mut s, "stair", p)["id"].as_u64().unwrap();
    let st = stair_of(&s, id);
    let m = &s.model;
    let at = |g: Grip| grips(m, &st).into_iter().find(|(k, _)| *k == g).map(|(_, p)| p).unwrap();
    let near = |a: P2, b: P2| a.dist(b) < 1e-6;
    assert!(near(at(Grip::Foot), P2(0.0, 0.0)));
    assert!(near(at(Grip::Turn(0)), P2(0.0, 5.0 * 280.0)));
    assert!(near(at(Grip::Landing(0)), P2(0.0, 5.0 * 280.0 + 1000.0)));
    assert!((at(Grip::Width(Side::Right)).0 - 500.0).abs() < 1e-6);

    assert_eq!(dragged(m, &st, Grip::Foot, P2(250.0, -40.0)).start, P2(250.0, -40.0));
    // The first run two treads longer: its landing two risers on, and the next landing with it.
    let longer = dragged(m, &st, Grip::Turn(0), P2(30.0, 7.0 * 280.0 + 20.0));
    assert_eq!(longer.landings.iter().map(|l| l.at).collect::<Vec<_>>(), [8.0, 14.0]);
    assert_eq!(dragged(m, &st, Grip::Turn(0), P2(0.0, -5000.0)).landings[0].at, 2.0, "a run keeps two risers");
    assert_eq!(dragged(m, &st, Grip::Width(Side::Right), P2(700.0, 300.0)).width, 1400.0);
    assert_eq!(dragged(m, &st, Grip::Landing(1), at(Grip::Landing(1)) + P2(-400.0, 0.0)).landings[1].length, 1400.0, "it runs west there");
    // The top dragged a quarter turn round the foot.
    let top = at(Grip::Top);
    let turned = dragged(m, &st, Grip::Top, P2(top.1, -top.0));
    assert!((turned.angle - 0.0).abs() < 1e-6, "{}", turned.angle);
    // From a side that is its location line, the width is from that line.
    let mut left = st.clone();
    left.line = crate::model::StairLine::Left;
    assert_eq!(grips(m, &left).iter().filter(|(g, _)| matches!(g, Grip::Width(_))).count(), 1);
    assert_eq!(dragged(m, &left, Grip::Width(Side::Right), P2(1300.0, 0.0)).width, 1300.0);
}

#[test]
fn winders_balanced_into_the_flights_have_depth_at_the_narrow_end() {
    let mut s = Session::new();
    run(&mut s, "building_code", json!({"set": "din"}));
    // 3000 up in 17 risers of 176.5, goings of 270: 6 up, 3 winders round a turn, and 3 treads of each flight with them.
    let p = json!({"start": [0, 0], "angle": 90, "width": 1000, "landings": [{"at": 7, "turn": 90, "winders": 3, "balance": 3}]});
    let id = run(&mut s, "stair", p.clone())["id"].as_u64().unwrap();
    let st = stair_of(&s, id);
    let l = crate::stairs::stair(&s.model, &st);
    assert_eq!((l.runs[0].risers, l.runs[1].risers, l.winders), (4, 17 - 7 - 2 - 3, 9));
    // The nine steps cover the corner and three treads each side, with no overlap.
    let area: f64 = l.pads.iter().map(|p| crate::geom::area(&p.ring)).sum();
    assert!((area - (1000.0 * 1000.0 + 2.0 * 3.0 * 270.0 * 1000.0)).abs() < 1.0, "{area}");
    let each = 3000.0 / 17.0;
    for (k, pad) in l.pads.iter().enumerate() {
        assert!((pad.z - (4.0 + k as f64) * each).abs() < 1e-6, "{k}: {}", pad.z);
        assert!(crate::geom::area(&pad.ring) > 1e4, "{k}: {:?}", pad.ring);
    }
    assert!((l.runs[1].z.0 - 12.0 * each).abs() < 1e-6 && (l.runs[1].z.1 - 3000.0).abs() < 1e-6);
    // Every step is 2 × 3 × 270 / 9 = 180 deep on the inside string, and the middle one of the nine goes round the corner.
    let corner = crate::geom::P2(-500.0, 3.0 * 270.0 + 3.0 * 270.0);
    assert_eq!(
        l.pads.iter().filter(|p| p.ring.iter().any(|q| q.dist(corner) < 1e-6)).count(),
        1,
        "one step holds the corner, none comes to a point there"
    );
    // DIN asks 100 at the narrow end: 180 holds it, where a point did not.
    assert_eq!(broken(&mut s, id), Vec::<String>::new());
    let mut point = p.clone();
    point["landings"][0]["balance"] = json!(0);
    let other = run(&mut s, "stair", point)["id"].as_u64().unwrap();
    assert!(broken(&mut s, other).contains(&"winder_narrow_min".to_string()));

    // Back beside the run, and flipped over the same ground.
    let mut back = p;
    back["landings"] = json!([{"at": 8, "turn": -180, "winders": 6, "balance": 2}]);
    let id = run(&mut s, "stair", back)["id"].as_u64().unwrap();
    let l = crate::stairs::stair(&s.model, &stair_of(&s, id));
    let area: f64 = l.pads.iter().map(|p| crate::geom::area(&p.ring)).sum();
    assert!((area - (2.0 * 1000.0 * 1000.0 + 2.0 * 2.0 * 270.0 * 1000.0)).abs() < 1.0, "{area}");
    assert_eq!(l.winders, 10);

    for bad in [
        json!([{"at": 7, "turn": 90, "balance": 2}]),
        json!([{"at": 7, "turn": 90, "winders": 3, "balance": 31}]),
        json!([{"at": 3, "turn": 90, "winders": 3, "balance": 3}]),
        json!([{"at": 12, "turn": 90, "winders": 3, "balance": 3}]),
    ] {
        let p = json!({"start": [0, 0], "angle": 90, "landings": bad});
        assert!(s.execute("stair", &p).is_err(), "{p}");
    }
}

#[test]
fn the_walk_line_goes_round_a_winding_turn_at_the_stair_s_middle() {
    let mut s = Session::new();
    let p = json!({"start": [0, 0], "angle": 90, "width": 1000, "landings": [{"at": 7, "turn": 90, "winders": 3, "balance": 2}]});
    let id = run(&mut s, "stair", p)["id"].as_u64().unwrap();
    let l = crate::stairs::stair(&s.model, &stair_of(&s, id));
    // The inside corner of the turn: every point of the arc is half the width from it, and the line only climbs.
    let corner = crate::geom::P2(-500.0, 4.0 * 280.0 + 2.0 * 280.0);
    let round: Vec<_> = l.walk.iter().filter(|(q, _)| (q.dist(corner) - 500.0).abs() < 1e-6).collect();
    assert!(round.len() >= 7, "{:?}", l.walk);
    assert!(l.walk.windows(2).all(|w| w[1].1 >= w[0].1 - 1e-9), "{:?}", l.walk);
    let (first, last) = (l.walk.first().unwrap(), l.walk.last().unwrap());
    assert_eq!((first.1, (last.1 - 3000.0).abs() < 1e-6), (0.0, true));
    // A railing down its side goes round with it.
    let r = run(&mut s, "railing", json!({"host": id, "side": "left"}));
    assert_eq!(r["ids"].as_array().map(Vec::len), Some(1), "{r}");
}

#[test]
fn a_stair_turns_by_any_angle_on_a_landing_or_on_winders() {
    use crate::geom::P2;
    let mut s = Session::new();
    // North, then 45 to the left on a landing.
    let id = run(&mut s, "stair", json!({"start": [0, 0], "angle": 90, "width": 1000, "landings": [{"at": 6, "turn": 45}]}))["id"]
        .as_u64()
        .unwrap();
    let l = crate::stairs::stair(&s.model, &stair_of(&s, id));
    let (a, b) = (l.runs[0], l.runs[1]);
    assert!((b.u.0 + 0.5f64.sqrt()).abs() < 1e-9 && (b.u.1 - 0.5f64.sqrt()).abs() < 1e-9, "north-west: {:?}", b.u);
    // The runs share the inside corner of the turn, the left end of the first run's top.
    let corner = a.end() + P2(-500.0, 0.0);
    assert!(b.ring().iter().any(|q| q.dist(corner) < 1e-6), "{:?}", b.ring());
    // The landing: a kite of w × w·tan(22.5°).
    let kite = 1000.0 * 1000.0 * (22.5f64).to_radians().tan();
    assert!((crate::geom::area(&l.pads[0].ring) - kite).abs() < 1e-3, "{}", crate::geom::area(&l.pads[0].ring));

    // The same turn on winders, plain and balanced: the same ground and the flights' treads, no gaps.
    for (winders, balance, ground) in [(2, 0, kite), (2, 2, kite + 2.0 * 2.0 * 280.0 * 1000.0)] {
        let p = json!({"start": [0, 0], "angle": 90, "width": 1000, "landings": [{"at": 6, "turn": -45, "winders": winders, "balance": balance}]});
        let id = run(&mut s, "stair", p)["id"].as_u64().unwrap();
        let l = crate::stairs::stair(&s.model, &stair_of(&s, id));
        let area: f64 = l.pads.iter().map(|p| crate::geom::area(&p.ring)).sum();
        assert!((area - ground).abs() < 1.0, "{winders} {balance}: {area} against {ground}");
        assert_eq!(l.winders as u32, winders + 2 * balance);
        assert!((l.walk.last().unwrap().1 - 3000.0).abs() < 1e-6);
    }
    // And flipped, over the same ground.
    let before: f64 = crate::stairs::stair(&s.model, &stair_of(&s, id)).pads.iter().map(|p| crate::geom::area(&p.ring)).sum();
    run(&mut s, "flip", json!({"ids": [id]}));
    let l = crate::stairs::stair(&s.model, &stair_of(&s, id));
    assert!((l.pads.iter().map(|p| crate::geom::area(&p.ring)).sum::<f64>() - before).abs() < 1.0);

    for turn in [3, 140, 179, -200] {
        assert!(s.execute("stair", &json!({"start": [0, 0], "angle": 90, "landings": [{"at": 6, "turn": turn}]})).is_err(), "{turn}");
    }
}

#[test]
fn a_spiral_stair_winds_about_its_centre() {
    use crate::geom::P2;
    let mut s = Session::new();
    // Starting east of its centre and climbing north, counter-clockwise: 3000 up in 17 risers, a quarter turn in all.
    let p = json!({"start": [1500, 0], "angle": 90, "width": 1000, "spiral": {"radius": 1500, "sweep": 90}});
    let id = run(&mut s, "stair", p.clone())["id"].as_u64().unwrap();
    let st = stair_of(&s, id);
    let l = crate::stairs::stair(&s.model, &st);
    assert_eq!((l.runs.len(), l.pads.len(), l.winders), (0, 16, 16));
    // A quarter of the ring between 1000 and 2000 from the centre.
    let area: f64 = l.pads.iter().map(|p| crate::geom::area(&p.ring)).sum();
    let ring = std::f64::consts::PI * (2000.0f64.powi(2) - 1000.0f64.powi(2)) / 4.0;
    assert!((area - ring).abs() / ring < 0.002, "{area} against {ring}");
    assert!(l.pads.iter().flat_map(|p| &p.ring).all(|q| (999.0..=2001.0).contains(&q.dist(P2(0.0, 0.0)))));
    let (top, z) = *l.walk.last().unwrap();
    assert!(top.dist(P2(0.0, 1500.0)) < 1e-6 && (z - 3000.0).abs() < 1e-6, "{top:?} {z}");
    // The generic rules: 1500 × 90° / 16 = 147 on the middle line, under any going, and 98 at the narrow end.
    assert_eq!(broken(&mut s, id), ["winder_going_min", "winder_narrow_min"]);

    // By its tread on the middle line, it turns as far as that makes it; clockwise with the centre to its right.
    let id = run(&mut s, "stair", json!({"start": [0, 0], "angle": 90, "width": 900, "tread": 280, "spiral": {"radius": -1100}}))["id"]
        .as_u64()
        .unwrap();
    let l = crate::stairs::stair(&s.model, &stair_of(&s, id));
    let centre = P2(1100.0, 0.0);
    assert!(l.walk.iter().all(|(q, _)| (q.dist(centre) - 1100.0).abs() < 1e-6));
    assert!(l.walk[1].0.1 > 0.0, "north first");
    assert_eq!(broken(&mut s, id), Vec::<String>::new());
    // Flipped, over the same ground.
    let ground =
        |s: &Session| crate::stairs::stair(&s.model, &stair_of(s, id)).pads.iter().map(|p| crate::geom::area(&p.ring)).sum::<f64>();
    let (before, top) = (ground(&s), l.walk.last().unwrap().0);
    run(&mut s, "flip", json!({"ids": [id]}));
    assert!((ground(&s) - before).abs() < 1.0);
    assert!(crate::stairs::stair(&s.model, &stair_of(&s, id)).walk[0].0.dist(top) < 0.01);
    // A code with no winders at all.
    run(&mut s, "building_code", json!({"set": "nbr", "stairs": {"winders": false}}));
    assert!(broken(&mut s, id).contains(&"winders".to_string()));

    for bad in [json!({"radius": 100}), json!({"radius": 1500, "sweep": 2}), json!({"radius": 1e300}), json!({"sweep": 90}), json!(5)] {
        assert!(s.execute("stair", &json!({"start": [0, 0], "angle": 90, "spiral": bad})).is_err(), "{bad}");
    }
    let mut landed = p;
    landed["landings"] = json!([{"at": 8, "turn": 0}]);
    assert!(s.execute("stair", &landed).unwrap_err().contains("landings"));
}

#[test]
fn a_stair_is_built_as_its_type_says() {
    let mut s = Session::new();
    let names = s.model.type_names("stair").join(", ");
    assert!(names.contains("Monolithic 150mm") && names.contains("Cantilevered Treads"), "{names}");
    let p = json!({"start": [0, 0], "angle": 0, "width": 1000, "landings": [{"at": 8, "turn": 90}]});
    let solid = run(&mut s, "stair", p.clone())["id"].as_u64().unwrap();
    assert!(crate::stairs::parts(&s.model, &stair_of(&s, solid)).is_none(), "of no type: solid to its level");

    let of = |s: &mut Session, name: &str| {
        let mut p = p.clone();
        p["type"] = json!(name);
        let id = run(s, "stair", p)["id"].as_u64().unwrap();
        crate::stairs::parts(&s.model, &stair_of(s, id)).unwrap()
    };
    // Monolithic: nothing of it under the floor, and under the landing nothing lower than the slab.
    let mono = of(&mut s, "Monolithic 150mm");
    assert!(mono.iter().all(|(ring, bottom, top)| ring.iter().all(|q| bottom.at(*q) >= -1e-6 && top.at(*q) > bottom.at(*q) - 1e-6)));
    let each = 3000.0 / 17.0;
    let landing = mono.iter().find(|(_, _, top)| (top.z - 8.0 * each).abs() < 1e-6 && top.g == crate::geom::P2(0.0, 0.0)).unwrap();
    assert!((landing.1.z - (8.0 * each - 150.0)).abs() < 1e-6, "the landing is the slab's thickness");
    // The flight's slab goes on under the landing until its underside meets the landing's.
    let joint = mono.iter().find(|(_, bottom, top)| {
        (top.z - landing.1.z).abs() < 1e-6 && top.g == crate::geom::P2(0.0, 0.0) && bottom.g != crate::geom::P2(0.0, 0.0)
    });
    assert!(joint.is_some(), "a wedge joins the flight to the landing");
    // Halfway up the first run, the underside is the slab's thickness below the steps' inner corners, square to the slope.
    let at = crate::geom::P2(4.0 * 280.0 + 1.0, 0.0);
    let under = mono.iter().filter(|(ring, _, _)| crate::geom::contains(ring, at)).map(|(_, b, _)| b.at(at)).fold(f64::INFINITY, f64::min);
    let slope = each / 280.0;
    let want = at.0 * slope - 150.0 * (1.0 + slope * slope).sqrt();
    assert!((under - want).abs() < 1e-6, "{under} against {want}");

    // Open treads: each 50 thick, 7 in the first run and 8 in the second, a landing, and no risers; with stringers, two a run.
    let free = of(&mut s, "Cantilevered Treads");
    assert_eq!(free.len(), 7 + 8 + 1);
    assert!(free.iter().all(|(_, b, t)| (t.z - b.z - 80.0).abs() < 1e-6));
    let strung = of(&mut s, "Stringers - Open Risers");
    assert!(strung.len() >= 7 + 8 + 1 + 4, "{}", strung.len());
    let closed = of(&mut s, "Stringers - Closed Risers");
    assert_eq!(closed.len(), strung.len() + 8 + 9, "a riser for each riser");

    // A type of the project's own, and one that cannot be.
    run(&mut s, "type", json!({"category": "stair", "name": "Slab 200", "waist": 200}));
    assert_eq!(s.model.types.stair["Slab 200"].waist, 200.0);
    run(&mut s, "modify", json!({"id": solid, "type": "Slab 200"}));
    assert!(crate::stairs::parts(&s.model, &stair_of(&s, solid)).is_some());
    assert!(s.execute("type", &json!({"category": "stair", "name": "Nothing"})).is_err());
    assert!(s.execute("type", &json!({"category": "stair", "name": "Deep", "waist": 1e9})).is_err());
    assert!(s.execute("modify", &json!({"id": solid, "type": "No such type"})).unwrap_err().contains("Monolithic"));
    // A file keeps the type, by its GUID.
    let (back, left_out) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.types.stair["Slab 200"].waist, 200.0);
}

#[test]
fn the_solver_proposes_the_nearest_stairs_that_fit_the_code() {
    let mut s = Session::new();
    run(&mut s, "building_code", json!({"set": "nbr"}));
    // 3000 up in 15 risers of 200 with treads of 240, a metre wide: too steep, too short a tread, too narrow.
    let id = run(&mut s, "stair", json!({"start": [0, 0], "angle": 0, "riser": 200, "tread": 240}))["id"].as_u64().unwrap();
    assert_eq!(broken(&mut s, id), ["riser_max", "going_min", "width_min"]);
    let r = run(&mut s, "stair_solve", json!({"id": id}));
    assert_eq!(r["inside"], false);
    let all = r["proposals"].as_array().unwrap();
    assert!(!all.is_empty() && all.iter().all(|p| p["findings"] == json!([])), "{r}");
    // The nearest: 17 risers of 176.5 (the fewest under 180), the least tread the step rule allows, the least width.
    let first = &all[0];
    assert_eq!((first["risers"].as_u64(), first["width"].as_f64()), (Some(17), Some(1200.0)));
    let (riser, tread) = (first["riser"].as_f64().unwrap(), first["tread"].as_f64().unwrap());
    assert!((630.0..=650.0).contains(&(2.0 * riser + tread)) && (280.0..=320.0).contains(&tread), "{first}");
    assert!(first["changes"].as_array().unwrap().iter().any(|c| c.as_str().unwrap().contains("17 risers")), "{first}");

    // Locked, the width stays, and the answers say what they still break.
    let r = run(&mut s, "stair_solve", json!({"id": id, "lock": ["width"]}));
    let locked = r["proposals"].as_array().unwrap();
    let narrow = |p: &Value| p["findings"].as_array().unwrap().iter().any(|f| f["rule"] == "width_min");
    assert!(locked.iter().all(|p| p["width"] == 1000.0 && narrow(p)), "{r}");
    assert_eq!(locked[0]["findings"].as_array().map(Vec::len), Some(1), "the nearest breaks the width alone");

    // Applied, the stair is inside the rules, in one step; and then there is nothing to propose.
    let steps = s.history().len();
    run(&mut s, "stair_solve", json!({"id": id, "apply": 1}));
    assert_eq!(s.history().len(), steps + 1);
    assert_eq!(broken(&mut s, id), Vec::<String>::new());
    let r = run(&mut s, "stair_solve", json!({"id": id}));
    assert_eq!((r["inside"].as_bool(), r["proposals"].as_array().map(Vec::len)), (Some(true), Some(0)));
    assert!(s.execute("stair_solve", &json!({"id": id, "apply": 1})).is_err());

    // A flight too high gets its landing, and a short landing its length.
    let tall = run(&mut s, "stair", json!({"start": [0, 5000], "angle": 0, "height": 5400, "width": 1200}))["id"].as_u64().unwrap();
    assert_eq!(broken(&mut s, tall), ["flight_rise_max"]);
    let r = run(&mut s, "stair_solve", json!({"id": tall}));
    assert!(r["proposals"][0]["changes"][0].as_str().unwrap().contains("landing"), "{r}");
    run(&mut s, "stair_solve", json!({"id": tall, "apply": 1}));
    assert_eq!(broken(&mut s, tall), Vec::<String>::new());
    assert_eq!(stair_of(&s, tall).landings.len(), 1);
    assert!(s.execute("stair_solve", &json!({"id": tall, "lock": ["colour"]})).is_err());
}

#[test]
fn a_multistorey_stair_stands_on_each_level_with_the_risers_its_storey_asks() {
    let mut s = Session::new();
    // Level 2 is 3000 up; a third 3600 over it, and a fourth 3000 over that.
    let l3 = run(&mut s, "level", json!({"name": "Level 3", "elevation": 6600}))["id"].as_u64().unwrap();
    let l4 = run(&mut s, "level", json!({"name": "Level 4", "elevation": 9600}))["id"].as_u64().unwrap();
    let p =
        json!({"start": [0, 0], "angle": 90, "width": 1200, "top_level": l4, "multistorey": true, "landings": [{"at": 8, "turn": 180}]});
    let id = run(&mut s, "stair", p)["id"].as_u64().unwrap();
    let st = stair_of(&s, id);
    // It is the stair of its first storey: 17 risers of 176.5.
    let (n, each, _) = s.model.flight(&st);
    assert_eq!(n, 17);
    assert!((each - 3000.0 / 17.0).abs() < 1e-9);
    let all = crate::stairs::storeys(&s.model, &st);
    assert_eq!(all.len(), 3);
    assert_eq!(all[2].0, s.model.guid(l3), "by the level each stands on");
    // The middle storey is 3600: 20 risers of 180, its landing after the same share of them (8 of 17: 9 of 20).
    let counts: Vec<Vec<u32>> = all.iter().map(|(_, l)| l.runs.iter().map(|r| r.risers).collect()).collect();
    assert_eq!(counts, [vec![8, 9], vec![9, 11], vec![8, 9]]);
    let tops: Vec<f64> = all.iter().map(|(_, l)| l.walk.last().unwrap().1).collect();
    assert!(tops.iter().zip([3000.0, 6600.0, 9600.0]).all(|(a, b)| (a - b).abs() < 1e-6), "{tops:?}");
    // Every storey starts where the first does.
    assert!(all.iter().all(|(_, l)| l.runs[0].start == all[0].1.runs[0].start));
    let whole = crate::stairs::stair(&s.model, &st);
    assert_eq!((whole.runs.len(), whole.pads.len()), (6, 3));

    // Its storeys' risers are 176.5 and 180: 3.5 apart, inside the generic rules' 10 and outside NBR's 5? No: inside both.
    assert_eq!(broken(&mut s, id), Vec::<String>::new());
    // A storey of 2800 has 16 risers of 175 under a riser of 180; of 2500, 14 of 178.6. Tighten the rule to see it said.
    run(&mut s, "building_code", json!({"stairs": {"uniformity": 2}}));
    let found = run(&mut s, "stair_check", json!({"ids": [id]}));
    let f = &found["stairs"][0]["findings"][0];
    assert_eq!(f["rule"], "uniformity");
    assert!((f["value"].as_f64().unwrap() - 3.53).abs() < 0.01, "{f}");

    // The plan of the middle level shows its own storey, going up.
    let png = std::env::temp_dir().join(format!("bimcraft-storeys-{}.png", std::process::id())).to_string_lossy().to_string();
    let r = run(&mut s, "render", json!({"view": "Level 3", "path": png}));
    assert_eq!(r["kind"], "plan");
    std::fs::remove_file(&png).ok();
    // Each storey is built in the 3D scene.
    run(&mut s, "modify", json!({"id": id, "type": "Monolithic 150mm"}));
    let parts = crate::stairs::parts(&s.model, &stair_of(&s, id)).unwrap();
    let high = parts.iter().map(|(ring, _, top)| ring.iter().map(|q| top.at(*q)).fold(0.0, f64::max)).fold(0.0, f64::max);
    assert!((high - (9600.0 - 3000.0 / 17.0)).abs() < 1e-6, "the top tread, a riser under the top floor: {high}");

    // Not multistorey, the same stair is one flight to the top; and a multistorey stair needs a top level.
    run(&mut s, "modify", json!({"id": id, "multistorey": false}));
    assert_eq!(crate::stairs::storeys(&s.model, &stair_of(&s, id)).len(), 1);
    assert!(s.execute("stair", &json!({"start": [0, 0], "angle": 0, "height": 6000, "multistorey": true})).is_err());
    let _ = l4;
}

#[test]
fn stair_solve_proposes_no_stair_of_more_risers_than_a_stair_takes() {
    let mut s = Session::new();
    let id = run(&mut s, "stair", json!({"start": [0, 0], "angle": 0, "type": "Monolithic 150mm"}))["id"].as_u64().unwrap();
    // Its type's risers 10 mm at most: a storey of 3000 would take 300 of them.
    run(&mut s, "type", json!({"category": "stair", "name": "Monolithic 150mm", "rules": {"riser_min": 5, "riser_max": 10}}));
    // Only its risers may change, so every proposal is a count of them.
    let r = run(&mut s, "stair_solve", json!({"id": id, "lock": ["tread", "width", "landings"]}));
    let most = r["proposals"].as_array().unwrap().iter().filter_map(|p| p["risers"].as_u64()).max();
    assert!(most.is_none_or(|n| n <= 200), "{r}");
}

#[test]
fn a_turn_of_more_winders_than_a_stair_takes_is_refused_not_laid_out() {
    // The command lays a stair out before the check refuses it: u32::MAX winders once asked that for 100 GB.
    let mut s = Session::new();
    let p = json!({"start": [0, 0], "path": [{"to": [3000, 0]}, {"to": [3000, 3000], "winders": u32::MAX}]});
    let e = s.execute("stair", &p).unwrap_err();
    assert!(e.contains("winders"), "{e}");
    let p = json!({"start": [0, 0], "angle": 0, "landings": [{"at": 6, "turn": 90, "winders": u32::MAX, "balance": u32::MAX}]});
    assert!(s.execute("stair", &p).is_err());
}

#[test]
fn every_storey_of_a_multistorey_stair_holds_2_to_200_risers() {
    let mut s = Session::new();
    // Level 2 is 3000 up; a third 40 m over it, a storey of more than 200 risers however high each is allowed.
    let l3 = run(&mut s, "level", json!({"name": "Level 3", "elevation": 43000}))["id"].as_u64().unwrap();
    let e = s.execute("stair", &json!({"start": [0, 0], "angle": 0, "top_level": l3, "multistorey": true})).unwrap_err();
    assert!(e.contains("in its storey 2") && e.contains("2 to 200"), "{e}");
    // Up to Level 2 alone, its one storey is a stair.
    run(&mut s, "stair", json!({"start": [0, 0], "angle": 0, "top_level": "Level 2", "multistorey": true}));
}

#[test]
fn a_floor_over_a_stair_is_reported_and_cut_open_where_the_headroom_is_short() {
    let mut s = Session::new();
    // A floor 300 thick on Level 2, over all of a stair that climbs to it: 3000 up in 17 risers.
    run(&mut s, "type", json!({"category": "floor", "name": "Slab 300", "thickness": 300}));
    let floor = run(
        &mut s,
        "floor",
        json!({"level": "Level 2", "type": "Slab 300", "boundary": [[-3000, -3000], [9000, -3000], [9000, 3000], [-3000, 3000]]}),
    )["id"]
        .as_u64()
        .unwrap();
    let id = run(&mut s, "stair", json!({"start": [0, 0], "angle": 0, "width": 1000}))["id"].as_u64().unwrap();
    // The underside is 2700 up: a step 880 up or more has under 2000 over it (the generic rule's headroom).
    let found = run(&mut s, "stair_check", json!({"ids": [id]}));
    let f = &found["stairs"][0]["findings"][0];
    assert_eq!(f["rule"], "headroom");
    assert_eq!(f["value"], 0.0, "its top tread, 2824 up, is inside the floor's thickness");
    assert!(f["message"].as_str().unwrap().contains(&floor.to_string()), "{f}");

    // Cut open: one shaft through that floor alone, round the steps short of headroom: from the 4th tread to the top.
    let r = run(&mut s, "stair_opening", json!({"id": id}));
    assert_eq!((r["floors"].clone(), r["shafts"].as_array().map(Vec::len)), (json!([floor]), Some(1)));
    let shaft = r["shafts"][0].as_u64().unwrap();
    let Some(crate::model::Element::Shaft(sh)) = s.model.elements.get(shaft) else { panic!("no shaft") };
    assert_eq!(sh.boundary.len(), 4, "a rectangle: {:?}", sh.boundary);
    let xs: Vec<f64> = sh.boundary.iter().map(|q| q.0).collect();
    let (lo, hi) = (xs.iter().copied().fold(f64::INFINITY, f64::min), xs.iter().copied().fold(0.0, f64::max));
    // Steps 700 up or less keep 2000: the 4th tread is 705.9 up, and starts 840 along.
    assert!((lo - 840.0).abs() < 1e-6 && (hi - 16.0 * 280.0).abs() < 1e-6, "{lo} to {hi}");
    assert_eq!(broken(&mut s, id), Vec::<String>::new());
    let again = run(&mut s, "stair_opening", json!({"id": id}));
    assert_eq!(again["shafts"], json!([]), "it has its headroom");

    // An L of treads is cut round as an L, not as its hull.
    let l = run(&mut s, "stair", json!({"start": [0, -2000], "angle": 0, "width": 1000, "landings": [{"at": 12, "turn": -90}]}))["id"]
        .as_u64()
        .unwrap();
    let r = run(&mut s, "stair_opening", json!({"id": l}));
    let shaft = r["shafts"][0].as_u64().unwrap();
    let Some(crate::model::Element::Shaft(sh)) = s.model.elements.get(shaft) else { panic!("no shaft") };
    assert_eq!(sh.boundary.len(), 6, "{:?}", sh.boundary);
    assert_eq!(broken(&mut s, l), Vec::<String>::new());
    assert!(s.execute("stair_opening", &json!({"id": floor})).is_err());
}

#[test]
fn a_stair_is_drawn_by_hand_riser_by_riser_and_a_made_one_becomes_one() {
    use crate::geom::P2;
    use crate::stairs::{Grip, dragged, grips};
    let mut s = Session::new();
    // Six risers fanning out: 900 wide at the foot, 1500 at the top, 300 apart on the middle line.
    let steps: Vec<Value> = (0..6)
        .map(|i| {
            let (y, half) = (300.0 * f64::from(i), 450.0 + 60.0 * f64::from(i));
            json!({"riser": [[-half, y], [half, y]]})
        })
        .collect();
    let id = run(&mut s, "stair", json!({"sketch": steps, "height": 1050}))["id"].as_u64().unwrap();
    let st = stair_of(&s, id);
    assert_eq!((st.start, st.angle), (P2(0.0, 0.0), 90.0));
    let (n, each, length) = s.model.flight(&st);
    assert_eq!((n, each, length), (6, 175.0, 1500.0));
    let l = crate::stairs::stair(&s.model, &st);
    assert_eq!((l.runs.len(), l.pads.len()), (0, 5));
    assert!((l.pads[0].z - 175.0).abs() < 1e-9 && (l.pads[4].z - 875.0).abs() < 1e-9);
    assert!((crate::geom::area(&l.pads[0].ring) - 300.0 * (900.0 + 1020.0) / 2.0).abs() < 1e-6);
    assert_eq!(l.walk.last().unwrap().1, 1050.0);
    // Measured as drawn: 300 on the middle line and 900 at its narrowest, under NBR's 1200.
    run(&mut s, "building_code", json!({"set": "nbr"}));
    assert_eq!(broken(&mut s, id), ["width_min"]);
    run(&mut s, "building_code", json!({"set": "generic"}));
    assert_eq!(broken(&mut s, id), Vec::<String>::new());

    // An end of a riser dragged, the treads on both sides of it follow; its foot dragged, all of it.
    let m = &s.model;
    assert_eq!(grips(m, &st).len(), 1 + 12);
    let wide = dragged(m, &st, Grip::Riser(2, true), P2(900.0, 600.0));
    assert_eq!(wide.sketch[2].riser[1], P2(900.0, 600.0));
    let moved = dragged(m, &st, Grip::Foot, P2(1000.0, 500.0));
    assert_eq!((moved.start, moved.sketch[5].riser[0]), (P2(1000.0, 500.0), P2(1000.0 - 750.0, 2000.0)));
    // Moved and flipped as any stair is.
    run(&mut s, "move", json!({"ids": [id], "by": [100, 0]}));
    assert_eq!(stair_of(&s, id).sketch[0].riser[0], P2(-350.0, 0.0));
    run(&mut s, "flip", json!({"ids": [id]}));
    let back = stair_of(&s, id);
    assert_eq!((back.sketch[0].riser, back.angle), ([P2(850.0, 1500.0), P2(-650.0, 1500.0)], -90.0));

    // A stair made by runs, a landing and winders becomes one drawn by hand, and stands as it did.
    let p = json!({"start": [5000, 0], "angle": 90, "width": 1000, "landings": [{"at": 5, "turn": 90, "winders": 3, "balance": 1}, {"at": 13, "turn": -90}]});
    let made = run(&mut s, "stair", p)["id"].as_u64().unwrap();
    let ground = |s: &Session| {
        let l = crate::stairs::stair(&s.model, &stair_of(s, made));
        let mut all: Vec<(i64, i64)> = l
            .runs
            .iter()
            .flat_map(|r| {
                let n = r.u.perp() * 500.0;
                (0..r.risers).flat_map(move |k| {
                    let at = r.start + r.u * (f64::from(k) * 280.0);
                    [at + n, at - n]
                })
            })
            .chain(l.pads.iter().flat_map(|p| p.ring.clone()))
            .map(|q| ((q.0 * 10.0).round() as i64, (q.1 * 10.0).round() as i64))
            .collect();
        all.sort_unstable();
        all.dedup();
        (all, l.walk.last().unwrap().1)
    };
    let before = ground(&s);
    let r = run(&mut s, "stair_sketch", json!({"id": made}));
    assert_eq!(r["risers"], 17);
    let after = stair_of(&s, made);
    assert!(after.landings.is_empty() && after.sketch.len() == 17);
    assert_eq!(ground(&s), before, "every riser and every corner where it was");
    assert!(s.execute("stair_sketch", &json!({"id": made})).unwrap_err().contains("already"));

    for bad in [
        json!([{"riser": [[0, 0], [1000, 0]]}]),
        json!([{"riser": [[0, 0], [0, 0]]}, {"riser": [[0, 300], [1000, 300]]}]),
        json!([{"riser": [[0, 0], [1000, 0]], "outline": [[0, 0], [1, 1]]}, {"riser": [[0, 300], [1000, 300]]}]),
        json!([{"riser": [[0, 0], [1e300, 0]]}, {"riser": [[0, 300], [1000, 300]]}]),
        json!("x"),
    ] {
        assert!(s.execute("stair", &json!({"sketch": bad})).is_err(), "{bad}");
    }
    assert!(s.execute("stair", &json!({"sketch": steps_of(2), "landings": [{"at": 1, "turn": 0}]})).is_err());
}

fn steps_of(n: u32) -> Value {
    json!((0..n).map(|i| json!({"riser": [[0, 300 * i], [1000, 300 * i]]})).collect::<Vec<_>>())
}

#[test]
fn the_solver_balances_winders_that_come_to_a_point() {
    let mut s = Session::new();
    run(&mut s, "building_code", json!({"set": "din"}));
    let p = json!({"start": [0, 0], "angle": 90, "width": 1000, "landings": [{"at": 7, "turn": 90, "winders": 3}]});
    let id = run(&mut s, "stair", p)["id"].as_u64().unwrap();
    assert!(broken(&mut s, id).contains(&"winder_narrow_min".to_string()));
    let r = run(&mut s, "stair_solve", json!({"id": id}));
    let first = &r["proposals"][0];
    assert_eq!(first["findings"], json!([]), "{r}");
    // DIN asks 100 at the narrow end: one tread of each flight gives 2 × 270 / 5 = 108.
    assert_eq!(first["landings"][0]["balance"], 1);
    assert!(first["changes"].as_array().unwrap().iter().any(|c| c.as_str().unwrap().contains("balanced over 1 tread")), "{first}");
    run(&mut s, "stair_solve", json!({"id": id, "apply": 1}));
    assert_eq!(broken(&mut s, id), Vec::<String>::new());
}

#[test]
fn a_run_after_a_landing_takes_a_width_of_its_own() {
    use crate::geom::P2;
    let mut s = Session::new();
    // North 1200 wide; then left, 900 wide; then back beside that run, 1500 wide.
    let p = json!({"start": [0, 0], "angle": 90, "width": 1200,
        "landings": [{"at": 6, "turn": 90, "width": 900}, {"at": 11, "turn": 180, "width": 1500}]});
    let id = run(&mut s, "stair", p)["id"].as_u64().unwrap();
    let st = stair_of(&s, id);
    let l = crate::stairs::stair(&s.model, &st);
    assert_eq!(l.runs.iter().map(|r| r.width).collect::<Vec<_>>(), [1200.0, 900.0, 1500.0]);
    // The first landing is as wide as the first run and as deep as the second is wide; the second run leaves its far end.
    let top = 5.0 * 280.0;
    let near = |a: P2, b: P2| a.dist(b) < 1e-6;
    assert!((crate::geom::area(&l.pads[0].ring) - 1200.0 * 900.0).abs() < 1e-3);
    assert!(near(l.runs[1].start, P2(-600.0, top + 450.0)), "{:?}", l.runs[1].start);
    // The landing back is across both runs, 900 + 1500, and as deep as the run onto it is wide.
    assert!((crate::geom::area(&l.pads[1].ring) - 2400.0 * 900.0).abs() < 1e-3, "{}", crate::geom::area(&l.pads[1].ring));
    let end = l.runs[1].end();
    assert!(
        near(l.runs[2].start, end + P2(0.0, -1200.0)),
        "beside it to its left, their middles 1200 apart: {:?} from {:?}",
        l.runs[2].start,
        end
    );
    // Its narrowest run is held to the least width; flipped, the widths are met the other way round.
    run(&mut s, "building_code", json!({"stairs": {"width_min": 1000}}));
    assert_eq!(broken(&mut s, id), ["width_min"]);
    run(&mut s, "flip", json!({"ids": [id]}));
    let back = stair_of(&s, id);
    assert_eq!((back.width, back.landings.iter().map(|l| l.width).collect::<Vec<_>>()), (1500.0, vec![900.0, 1200.0]));
    let widths: Vec<f64> = crate::stairs::stair(&s.model, &back).runs.iter().map(|r| r.width).collect();
    assert_eq!(widths, [1500.0, 900.0, 1200.0]);

    for bad in [
        json!([{"at": 6, "turn": 90, "winders": 3, "width": 900}]),
        json!([{"at": 6, "turn": 45, "width": 900}]),
        json!([{"at": 6, "turn": 90, "width": 50}]),
        json!([{"at": 6, "turn": 90, "width": -900}]),
    ] {
        assert!(s.execute("stair", &json!({"start": [0, 0], "angle": 90, "landings": bad})).is_err(), "{bad}");
    }
}

#[test]
fn a_spiral_s_centre_dragged_sets_its_radius_and_keeps_its_first_riser() {
    use crate::geom::P2;
    use crate::stairs::{Grip, dragged, grips};
    let mut s = Session::new();
    let id =
        run(&mut s, "stair", json!({"start": [1500, 0], "angle": 90, "width": 1000, "spiral": {"radius": 1500}}))["id"].as_u64().unwrap();
    let st = stair_of(&s, id);
    let m = &s.model;
    let all = grips(m, &st);
    assert_eq!(all.len(), 2);
    assert!(all[1].1.dist(P2(0.0, 0.0)) < 1e-6, "its centre, to its left: {:?}", all[1]);
    // The centre dragged to the south of its foot, 2000 away: it starts where it did, going west now, still turning left.
    let wider = dragged(m, &st, Grip::Centre, P2(1500.0, -2000.0));
    assert_eq!((wider.start, wider.spiral.map(|sp| sp.radius)), (P2(1500.0, 0.0), Some(2000.0)));
    assert!((wider.angle - 180.0).abs() < 1e-6 || (wider.angle + 180.0).abs() < 1e-6, "west, the centre to its left: {}", wider.angle);
    // No nearer than half its width.
    assert_eq!(dragged(m, &st, Grip::Centre, P2(1400.0, 0.0)).spiral.map(|sp| sp.radius), Some(500.0));
}

#[test]
fn a_stair_is_drawn_along_a_path_of_flights_and_landings() {
    use crate::geom::P2;
    let mut s = Session::new();
    // North 5 treads, a landing east 2500 long, then south to the top: two flights 2500 apart, a U with a well.
    let p = json!({"start": [0, 0], "width": 1000, "path": [
        {"to": [0, 1900]},
        {"to": [2500, 1900], "landing": true},
        {"to": [2500, -5000]}
    ]});
    let id = run(&mut s, "stair", p)["id"].as_u64().unwrap();
    let st = stair_of(&s, id);
    assert_eq!(st.angle, 90.0);
    let l = crate::stairs::stair(&s.model, &st);
    // The first flight stops half the width short of the corner: 1400 of it, 5 treads, 6 risers; the second has the 11 left.
    assert_eq!(l.runs.iter().map(|r| r.risers).collect::<Vec<_>>(), [6, 11]);
    let near = |a: P2, b: P2| a.dist(b) < 1e-6;
    assert!(near(l.runs[0].end(), P2(0.0, 1400.0)) && near(l.runs[1].start, P2(2500.0, 1400.0)), "{:?}", l.runs);
    assert!(near(l.runs[1].u, P2(0.0, -1.0)));
    // One landing between them, round both corners: 3500 long at the stair's width, 1000.
    assert_eq!((l.pads.len(), l.turns.clone()), (1, vec![1]));
    assert!((crate::geom::area(&l.pads[0].ring) - (3500.0 * 1000.0)).abs() < 1.0, "{}", crate::geom::area(&l.pads[0].ring));
    let each = 3000.0 / 17.0;
    assert!((l.pads[0].z - 6.0 * each).abs() < 1e-6 && (l.walk.last().unwrap().1 - 3000.0).abs() < 1e-6);
    assert!(!crate::stairs::path_full(&s.model, &st) || l.runs[1].length <= 6400.0);
    assert_eq!(broken(&mut s, id), Vec::<String>::new());

    // Two flights meeting at a corner with no landing drawn: the corner is the landing; with winders asked, winders.
    let corner = json!({"start": [10000, 0], "width": 1000, "path": [{"to": [10000, 2000]}, {"to": [16000, 2000]}]});
    let id = run(&mut s, "stair", corner.clone())["id"].as_u64().unwrap();
    let l = crate::stairs::stair(&s.model, &stair_of(&s, id));
    assert_eq!((l.runs[0].risers, l.pads.len(), l.pads[0].tread), (6, 1, false));
    assert!(
        (crate::geom::area(&l.pads[0].ring) - 1100.0 * 1000.0).abs() < 1.0,
        "treads of one depth: the corner and the 100 the treads leave short of it: {}",
        crate::geom::area(&l.pads[0].ring)
    );
    let mut wound = corner;
    wound["path"][1]["winders"] = json!(3);
    let id = run(&mut s, "stair", wound)["id"].as_u64().unwrap();
    let l = crate::stairs::stair(&s.model, &stair_of(&s, id));
    assert_eq!((l.winders, l.runs.iter().map(|r| r.risers).sum::<u32>()), (3, 17 - 2));

    // Drawn past its top, the path is cut where the risers run out; a straight path of two clicks is one flight.
    let long = json!({"start": [20000, 0], "path": [{"to": [20000, 3000]}, {"to": [23000, 3000], "landing": true}, {"to": [23000, 9000]}, {"to": [30000, 9000]}]});
    let id = run(&mut s, "stair", long)["id"].as_u64().unwrap();
    let l = crate::stairs::stair(&s.model, &stair_of(&s, id));
    assert_eq!(l.runs.iter().map(|r| r.risers).sum::<u32>(), 17);
    assert!(crate::stairs::path_full(&s.model, &stair_of(&s, id)));
    let id =
        run(&mut s, "stair", json!({"start": [30000, 0], "path": [{"to": [30000, 1000]}, {"to": [30000, 2000]}]}))["id"].as_u64().unwrap();
    let l = crate::stairs::stair(&s.model, &stair_of(&s, id));
    assert_eq!((l.runs.len(), l.runs[0].risers, l.pads.len()), (1, 17, 0));

    // Round an arc: a quarter turn to the left of radius 2000, ring-shaped treads; then flipped and moved as any stair.
    let id = run(&mut s, "stair", json!({"start": [40000, 0], "width": 1000, "path": [{"to": [38000, 2000], "arc": 90}]}))["id"]
        .as_u64()
        .unwrap();
    let l = crate::stairs::stair(&s.model, &stair_of(&s, id));
    assert_eq!((l.runs.len(), l.pads.len()), (0, 16));
    let centre = P2(38000.0, 0.0);
    assert!(
        l.pads.iter().flat_map(|p| &p.ring).all(|q| (1499.0..=2501.0).contains(&q.dist(centre))),
        "between 1500 and 2500 from its centre"
    );
    run(&mut s, "move", json!({"ids": [id], "by": [0, 500]}));
    assert_eq!(stair_of(&s, id).path[0].to, P2(38000.0, 2500.0));
    run(&mut s, "flip", json!({"ids": [id]}));
    let back = stair_of(&s, id);
    assert_eq!((back.start, back.path[0].to, back.path[0].arc), (P2(38000.0, 2500.0), P2(40000.0, 500.0), -90.0));

    for bad in [
        json!([{"to": [0, 0]}]),
        json!([{"to": [0, 1000], "landing": true}]),
        json!([{"to": [0, 1000], "arc": 350}]),
        json!([{"to": [0, 1000], "landing": true, "winders": 3}, {"to": [0, 2000]}]),
        json!([{"to": [0, 1e300]}]),
        json!("x"),
    ] {
        assert!(s.execute("stair", &json!({"start": [0, 0], "path": bad})).is_err(), "{bad}");
    }
    assert!(s.execute("stair", &json!({"start": [0, 0], "path": [{"to": [0, 2000]}], "landings": [{"at": 4, "turn": 0}]})).is_err());
}

#[test]
fn a_stair_type_has_rules_of_its_own_and_says_how_its_stairs_show_in_plan() {
    let mut s = Session::new();
    // The type's own most for a riser, and a pitch no code has; the rest the building code's.
    run(
        &mut s,
        "type",
        json!({"category": "stair", "name": "Gentle", "waist": 150, "rules": {"riser_max": 170, "pitch_max": 30},
        "plan": {"below": "no_break_hidden"}}),
    );
    let id = run(&mut s, "stair", json!({"start": [0, 0], "angle": 0, "type": "Gentle"}))["id"].as_u64().unwrap();
    // 17 risers of 176.5 with treads of 280: over the type's 170, and 32.2 degrees.
    assert_eq!(broken(&mut s, id), ["riser_max", "pitch_max"]);
    // The solver counts by the type's rules: 18 risers of 166.7 at the least, more for the pitch.
    let r = run(&mut s, "stair_solve", json!({"id": id}));
    assert!(r["proposals"][0]["risers"].as_u64().unwrap_or(0) >= 18, "{r}");
    // A rule taken off again is the code's.
    run(&mut s, "type", json!({"category": "stair", "name": "Gentle", "rules": {"riser_max": null, "pitch_max": null}}));
    assert_eq!(broken(&mut s, id), Vec::<String>::new());
    assert!(s.execute("type", &json!({"category": "stair", "name": "Gentle", "rules": {"riser_min": 200, "riser_max": 100}})).is_err());
    assert!(s.execute("type", &json!({"category": "stair", "name": "Gentle", "plan": {"same": "sideways"}})).is_err());

    // Drawn along a path, a flight's treads stretch or shrink inside their range to end where it was drawn: 2500 in 9
    // treads of 277.8, the nearest to the usual 280 that share it evenly.
    let id = run(
        &mut s,
        "stair",
        json!({"start": [0, 5000], "lock_going": false, "path": [{"to": [3000, 5000]}, {"to": [3000, 9000], "landing": true}, {"to": [-3000, 9000]}]}),
    )["id"]
        .as_u64()
        .unwrap();
    let l = crate::stairs::stair(&s.model, &stair_of(&s, id));
    assert!((l.runs[0].length - 2500.0).abs() < 1e-6, "to the corner, half the width short of the point: {}", l.runs[0].length);
    let going = l.runs[0].going();
    let range = crate::stairs::goings(&s.model, &stair_of(&s, id), 3000.0 / 17.0);
    assert!((range.min..=range.max).contains(&going) && (l.runs[0].length / going).fract().abs() < 1e-9, "{going} {range:?}");

    // On the plan of the level below it, the type shows it hidden: a stair from Level 2 up, seen on Level 1.
    run(&mut s, "level", json!({"name": "Level 3", "elevation": 6000}));
    let up = run(&mut s, "stair", json!({"start": [10000, 0], "angle": 0, "level": "Level 2", "type": "Gentle"}))["id"].as_u64().unwrap();
    let levels: Vec<crate::model::Id> = s.model.levels().into_iter().map(|(id, _)| id).collect();
    let d = crate::render::plan(&s.model, levels[0], 800, 600);
    assert!(d.owners.contains(&Some(up)), "drawn on the level below");
    let plain = run(&mut s, "stair", json!({"start": [10000, 3000], "angle": 0, "level": "Level 2"}))["id"].as_u64().unwrap();
    let d = crate::render::plan(&s.model, levels[0], 800, 600);
    assert!(!d.owners.contains(&Some(plain)), "a stair of no type is not");
}

#[test]
fn a_stair_type_lays_finishes_over_its_steps_measured_finish_to_finish() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "stair", "name": "Clad", "waist": 150, "tread_cover": 25, "riser_cover": 15, "cover_nosing": 10}),
    );
    let id = run(&mut s, "stair", json!({"start": [0, 0], "angle": 90, "type": "Clad"}))["id"].as_u64().unwrap();
    let st = stair_of(&s, id);
    let covers = crate::stairs::covers(&s.model, &st);
    let (_, each, _) = s.model.flight(&st);
    // The first tread's cover: its top the finished step, 25 thick, out past the riser's cover by 10.
    let first = covers.first().unwrap();
    assert!((first.2.z - each).abs() < 1e-6 && (first.1.z - (each - 25.0)).abs() < 1e-6, "{first:?}");
    assert!(first.0.iter().any(|q| (q.1 + 25.0).abs() < 1e-6), "from 15 + 10 before the first riser: {:?}", first.0);
    // The structure sits under the cover.
    let parts = crate::stairs::parts(&s.model, &st).unwrap();
    assert!(parts.iter().all(|(_, _, top)| top.z <= 3000.0 - 25.0 + 1e-6));
    let ifc = crate::ifc::export(&s.model);
    assert!(ifc.contains("IFCCOVERING(") && ifc.contains(".FLOORING."));
}

#[test]
fn a_monolithic_stair_s_riser_may_slant_back_under_its_nosing() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "stair", "name": "Raked", "waist": 150, "profile": "slanted", "nosing": 40, "carriage_width": 0}),
    );
    let id = run(&mut s, "stair", json!({"start": [0, 0], "angle": 0, "type": "Raked"}))["id"].as_u64().unwrap();
    let parts = crate::stairs::parts(&s.model, &stair_of(&s, id)).unwrap();
    // The wedge before the first riser: 40 out in front of it, its underside sloping down to the riser's foot.
    assert!(parts.iter().any(|(ring, bottom, _)| ring.iter().any(|q| (q.0 + 40.0).abs() < 1e-6) && bottom.g.length() > 1.0), "{parts:?}");
    assert!(s.execute("type", &json!({"category": "stair", "name": "Raked", "nosing": 0})).is_err(), "a slant needs its nosing");
    assert!(s.execute("type", &json!({"category": "stair", "name": "Raked", "profile": "round"})).is_err());
}

#[test]
fn a_landing_s_free_edge_is_dragged_out_and_its_steps_stay() {
    use crate::geom::P2;
    use crate::stairs::{Grip, dragged, grips};
    let mut s = Session::new();
    // A U: north, a landing east across the top, then south.
    let p = json!({"start": [0, 0], "width": 1000, "path": [
        {"to": [0, 1900]},
        {"to": [2500, 1900], "landing": true},
        {"to": [2500, -5000]}
    ]});
    let id = run(&mut s, "stair", p)["id"].as_u64().unwrap();
    let st = stair_of(&s, id);
    let before = crate::stairs::stair(&s.model, &st);
    // The landing's far side, north, faces the way the stair starts: a grip at its middle.
    let (grip, at) = grips(&s.model, &st).into_iter().find(|(g, _)| *g == Grip::Edge(0, 0)).expect("a grip on the landing's far edge");
    assert!((at.1 - 2400.0).abs() < 1e-6, "{at:?}");
    let moved = dragged(&s.model, &st, grip, at + P2(0.0, 500.0));
    run(&mut s, "modify", json!({"id": id, "edges": moved.edges}));
    let after = crate::stairs::stair(&s.model, &stair_of(&s, id));
    assert_eq!(after.runs, before.runs, "the flights stay");
    let area = crate::geom::area(&after.pads[0].ring);
    assert!((area - 3500.0 * 1500.0).abs() < 1.0, "{area}");
    // Its south side: the risers onto it and off it have no grip; the edge over the well between them has.
    let south: Vec<P2> =
        grips(&s.model, &stair_of(&s, id)).into_iter().filter(|(g, _)| *g == Grip::Edge(0, 1800)).map(|(_, p)| p).collect();
    assert_eq!(south.len(), 1);
    assert!(south[0].dist(P2(1250.0, 1400.0)) < 1e-6, "{south:?}");
}

#[test]
fn a_flight_of_a_stair_drawn_along_a_line_takes_a_width_of_its_own() {
    use crate::geom::P2;
    let mut s = Session::new();
    // North, a landing 1600 wide round the corner, then west 1400 wide.
    let p = json!({"start": [0, 0], "width": 1000, "path": [
        {"to": [0, 1700]},
        {"to": [0, 2900], "landing": true, "width": 1600},
        {"to": [-3000, 2900], "width": 1400}
    ]});
    let id = run(&mut s, "stair", p)["id"].as_u64().unwrap();
    let st = stair_of(&s, id);
    let l = crate::stairs::stair(&s.model, &st);
    assert_eq!(l.runs.iter().map(|r| r.width).collect::<Vec<_>>(), [1000.0, 1400.0]);
    // Its parts, picked on their own: a flight, the landing, a flight, each as wide as it is.
    let parts = crate::stairs::stair_parts(&st);
    assert_eq!(parts.iter().map(|p| (p.landing, p.width)).collect::<Vec<_>>(), [(false, 1000.0), (true, 1600.0), (false, 1400.0)]);
    assert_eq!(crate::stairs::part_at(&st, P2(0.0, 500.0)), Some(0));
    assert_eq!(crate::stairs::part_at(&st, P2(-2000.0, 2900.0)), Some(2));
    // Set apart in Properties: the path, with the width on its segment.
    let mut path = st.path.clone();
    path[0].width = Some(1200.0);
    run(&mut s, "modify", json!({"id": id, "path": path}));
    assert_eq!(crate::stairs::stair(&s.model, &stair_of(&s, id)).runs[0].width, 1200.0);
}

#[test]
fn the_brazilian_standards_are_two_codes_each_number_with_its_item() {
    for name in ["nbr-9050", "nbr-9077"] {
        let c = code(name).unwrap();
        assert!(!c.checked.is_empty(), "{name} was checked against its text");
        for rule in ORDER {
            assert!(c.source("stairs", rule).is_some(), "{name}: `{rule}` names no source");
        }
    }
    assert_eq!(code("nbr").unwrap().code, "nbr-9050", "a project made with `nbr` keeps its rules");
    // An emergency stair asks a nosing of 15 mm: a monolithic stair with none is short of it.
    let mut s = Session::new();
    run(&mut s, "building_code", json!({"set": "nbr-9077"}));
    let p = json!({"start": [0, 0], "angle": 0, "height": 2800, "width": 1200, "type": "Monolithic 150mm"});
    let id = run(&mut s, "stair", p)["id"].as_u64().unwrap();
    assert!(broken(&mut s, id).contains(&"nosing_min".to_string()));
    // With a finish standing out 15 mm, inside it.
    run(&mut s, "type", json!({"category": "stair", "name": "Monolithic 150mm", "tread_cover": 20, "cover_nosing": 15}));
    assert!(!broken(&mut s, id).contains(&"nosing_min".to_string()));
}

fn clad_stair(s: &mut Session, construction: &str, profile: &str) -> crate::model::Stair {
    run(
        s,
        "type",
        json!({"category": "stair", "name": "Clad stair", "construction": construction, "stringer_width": 50, "stringer_depth": 300,
            "riser_thickness": if construction == "treads" { 0 } else { 25 }, "nosing": 30, "tread_cover": 20,
            "riser_cover": 15, "cover_nosing": 10, "cover_side": 15, "finish_profile": profile}),
    );
    let id = run(s, "stair", json!({"start": [0, 0], "angle": 0, "width": 1000, "type": "Clad stair"}))["id"].as_u64().unwrap();
    stair_of(s, id)
}

#[test]
fn straight_stair_treads_and_risers_fit_between_side_stringers_with_square_finish() {
    check_straight_stair_widths("square");
}

#[test]
fn straight_stair_treads_and_risers_fit_between_side_stringers_with_rounded_finish() {
    check_straight_stair_widths("rounded");
}

fn check_straight_stair_widths(profile: &str) {
    use crate::stairs::{PartKind, covers, parts_tagged};
    for (construction, width) in [("stringers", 900.0), ("carriage", 1000.0), ("treads", 1000.0), ("monolithic", 1000.0)] {
        let mut s = Session::new();
        let st = clad_stair(&mut s, construction, profile);
        let check = |ring: &[crate::geom::P2], want: f64| {
            let min = ring.iter().map(|q| q.1).fold(f64::INFINITY, f64::min);
            let max = ring.iter().map(|q| q.1).fold(f64::NEG_INFINITY, f64::max);
            assert!(
                (min + want / 2.0).abs() < 1e-6 && (max - want / 2.0).abs() < 1e-6,
                "{construction}, {profile}: {min}..{max}, expected width {want}"
            );
        };
        let parts = parts_tagged(&s.model, &st).unwrap();
        for kind in [PartKind::Runs, PartKind::Risers] {
            let mut rings = parts.iter().filter(|(k, ..)| *k == kind).map(|(_, ring, ..)| ring);
            if kind == PartKind::Runs || matches!(construction, "stringers" | "carriage") {
                check(rings.next().expect("a stair part"), width);
            }
            for ring in rings {
                check(ring, width);
            }
        }
        let mut seen = [false; 2];
        for (ring, lo, hi) in covers(&s.model, &st) {
            let is_tread = hi.z - lo.z <= 20.0 + 1e-6;
            seen[usize::from(is_tread)] = true;
            let overhang = if is_tread && construction != "stringers" { 30.0 } else { 0.0 };
            check(&ring, width + overhang);
        }
        assert_eq!(seen, [construction != "treads", true], "riser and tread finishes for {construction}, {profile}");
    }
}

#[test]
fn side_stringers_wider_than_the_stair_stay_inside_its_width() {
    use crate::stairs::{PartKind, parts_tagged};
    let mut s = Session::new();
    // Climbing east from the origin, 1000 wide: its sides at y = -500 and 500.
    let id = run(&mut s, "stair", json!({"start": [0, 0], "angle": 0, "width": 1000, "type": "Stringers - Closed Risers"}))["id"]
        .as_u64()
        .unwrap();
    run(
        &mut s,
        "type",
        json!({"category": "stair", "name": "Stringers - Closed Risers", "stringer_width": 2000, "tread_cover": 20, "riser_cover": 15}),
    );
    let st = stair_of(&s, id);
    let parts = parts_tagged(&s.model, &st).unwrap();
    assert!(parts.iter().all(|(k, ..)| *k == PartKind::Supports), "no room for steps");
    assert!(crate::stairs::covers(&s.model, &st).is_empty(), "no room for finishes");
    let ys: Vec<f64> = parts.iter().filter(|(k, ..)| *k == PartKind::Supports).flat_map(|(_, ring, ..)| ring.iter().map(|q| q.1)).collect();
    assert!(!ys.is_empty() && ys.iter().all(|y| y.abs() <= 500.0 + 1e-6), "{ys:?}");
}

#[test]
fn a_stair_type_is_built_as_its_construction_says_with_stringers_round_its_landings() {
    use crate::stairs::{PartKind, parts_tagged};
    let mut s = Session::new();
    let p = json!({"start": [0, 0], "width": 1000, "type": "Monolithic 150mm",
        "path": [{"to": [0, 1900]}, {"to": [2500, 1900], "landing": true}, {"to": [2500, -5000]}]});
    let id = run(&mut s, "stair", p)["id"].as_u64().unwrap();
    // A monolithic type made a stair on stringers: no slab, stringers down its flights; none round its landing until asked.
    run(&mut s, "type", json!({"category": "stair", "name": "Monolithic 150mm", "construction": "stringers"}));
    let kinds = |s: &Session| parts_tagged(&s.model, &stair_of(s, id)).unwrap();
    let supports = |s: &Session| kinds(s).iter().filter(|(k, ..)| *k == PartKind::Supports).count();
    let before = supports(&s);
    assert!(before > 0, "stringers of their default size");
    run(&mut s, "type", json!({"category": "stair", "name": "Monolithic 150mm", "landing_stringers": true}));
    assert!(supports(&s) > before, "and round the landing's free edges");
    assert!(kinds(&s).iter().any(|(k, ..)| *k == PartKind::Landings));
    // A finish with a rounded edge is cut in slices at its nosing.
    run(&mut s, "type", json!({"category": "stair", "name": "Monolithic 150mm", "tread_cover": 30, "cover_nosing": 20}));
    let square = crate::stairs::covers(&s.model, &stair_of(&s, id)).len();
    run(&mut s, "type", json!({"category": "stair", "name": "Monolithic 150mm", "finish_profile": "bullnose"}));
    assert!(crate::stairs::covers(&s.model, &stair_of(&s, id)).len() > square);
    assert!(s.execute("type", &json!({"category": "stair", "name": "Monolithic 150mm", "construction": "glass"})).is_err());
}

#[test]
fn a_stair_goes_out_to_ifc_as_its_type_builds_it_and_comes_back_a_stair() {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "stair", "name": "Stringers - Closed Risers", "landing_stringers": true}));
    let p = json!({"start": [0, 0], "width": 1000, "type": "Stringers - Closed Risers",
        "path": [{"to": [0, 1900]}, {"to": [2500, 1900], "landing": true}, {"to": [2500, -5000]}]});
    let id = run(&mut s, "stair", p)["id"].as_u64().unwrap();
    let file = crate::ifc::export(&s.model);
    for want in [
        "Pset_StairCommon",
        "Pset_StairFlightCommon",
        "Qto_StairFlightBaseQuantities",
        ".STRINGER.",
        "BIMCraft_Stair",
        ".LANDING.",
        ".HALF_TURN_STAIR.",
    ] {
        assert!(file.contains(want), "{want}");
    }
    let dir = std::env::temp_dir().join(format!("bimcraft-stair-ifc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("stair.ifc");
    std::fs::write(&path, &file).unwrap();
    let mut back = Session::new();
    run(&mut back, "open", json!({"path": path.to_string_lossy()}));
    let made: Vec<crate::model::Stair> = back
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            crate::model::Element::Stair(st) => Some(st.clone()),
            _ => None,
        })
        .collect();
    let was = stair_of(&s, id);
    assert_eq!(made.len(), 1);
    assert_eq!((made[0].path.clone(), made[0].type_name.clone()), (was.path, was.type_name), "the same stair, of the same type");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_phased_stair_has_one_common_set_in_ifc_with_its_status_in_it() {
    let mut s = Session::new();
    let id = run(&mut s, "stair", json!({"start": [0, 0], "angle": 0, "type": "Monolithic 150mm"}))["id"].as_u64().unwrap();
    run(&mut s, "modify", json!({"id": id, "params": {"Phase Created": "New Construction"}}));
    let file = crate::ifc::export(&s.model);
    // IFC asks a property set's name to be one an object has once (IfcUniqueDefinitionNames).
    assert_eq!(file.matches("'Pset_StairCommon'").count(), 1, "{file}");
    assert!(file.contains("IFCPROPERTYENUMERATEDVALUE('Status'"));
}

#[test]
fn an_ifc_stair_s_common_set_brings_what_isn_t_the_stair_itself_as_parameters() {
    let mut s = Session::new();
    run(&mut s, "stair", json!({"start": [0, 0], "angle": 0, "type": "Monolithic 150mm"}));
    let file = crate::ifc::export(&s.model);
    // Another program's fire rating, beside what BIMCraft writes of the stair.
    let set = "'Pset_StairCommon',$,(";
    assert!(file.contains(set));
    let file = file.replacen(set, &format!("{set}#999999,"), 1);
    let end = file.rfind("ENDSEC;").unwrap();
    let file = format!("{}#999999=IFCPROPERTYSINGLEVALUE('FireRating',$,IFCLABEL('REI 60'),$);\n{}", &file[..end], &file[end..]);
    let dir = std::env::temp_dir().join(format!("bimcraft-stair-pset-ifc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("stair.ifc");
    std::fs::write(&path, &file).unwrap();
    let mut back = Session::new();
    run(&mut back, "open", json!({"path": path.to_string_lossy()}));
    let _ = std::fs::remove_dir_all(dir);
    let params: Vec<_> = back
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            crate::model::Element::Stair(st) => Some(st.params.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(params.len(), 1);
    assert_eq!(params[0].get("FireRating"), Some(&json!("REI 60")), "{:?}", params[0]);
    // What the stair is, and its type's name, are the stair's own: no parameters of it.
    for derived in ["NumberOfRiser", "RiserHeight", "TreadLength", "WaistThickness", "IsExternal", "Reference"] {
        assert!(!params[0].contains_key(derived), "{derived}");
    }
}

#[test]
fn a_stair_type_in_an_ifc_that_breaks_a_rule_stays_out_and_its_stair_comes_in_of_none() {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "stair", "name": "Ours", "waist": 150}));
    run(&mut s, "stair", json!({"start": [0, 0], "angle": 0, "type": "Ours"}));
    let file = crate::ifc::export(&s.model);
    // The type as a hand or another program left it: a waist no stair has.
    let marker = "'Its stair type as BIMCraft holds it, as JSON',IFCTEXT('";
    let at = file.find(marker).unwrap() + marker.len();
    let end = at + file[at..].find("')").unwrap();
    let file = format!("{}{}{}", &file[..at], r#"{"waist":1e300}"#, &file[end..]);
    let dir = std::env::temp_dir().join(format!("bimcraft-stair-type-ifc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("stair.ifc");
    std::fs::write(&path, &file).unwrap();
    let mut back = Session::new();
    let r = run(&mut back, "open", json!({"path": path.to_string_lossy()}));
    let _ = std::fs::remove_dir_all(dir);
    let made: Vec<crate::model::Stair> = back
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            crate::model::Element::Stair(st) => Some(st.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(made.len(), 1, "the stair came in");
    assert!(made[0].type_name.is_empty() && !back.model.types.stair.contains_key("Ours"), "of no type");
    let skipped = r["skipped"].to_string();
    assert!(skipped.contains("stair type `Ours`") && skipped.contains("waist"), "{skipped}");
}

#[test]
fn a_dimension_measures_to_a_stair_s_edges_and_a_view_shows_its_parts_as_it_says() {
    let mut s = Session::new();
    let id = run(&mut s, "stair", json!({"start": [0, 0], "angle": 0, "height": 2800, "width": 1200}))["id"].as_u64().unwrap();
    let edges = s.model.reference_lines(id);
    assert!(edges.len() > 10, "its sides, ends and risers");
    let (r, line) = edges[4];
    assert_eq!(s.model.reference_line(&r).unwrap(), line);
    assert!(matches!(r.face, crate::model::Face::Edge(4)));
    // A view hides a stair's walk line, and shows its headroom, which is off until shown.
    let look = crate::graphics::Look::of_3d(&s.model);
    assert!(!look.shows_part(id, crate::graphics::StairPart::Headroom.tag()));
    assert!(look.shows_part(id, crate::graphics::StairPart::Runs.tag()));
    let level = s.model.levels()[0].0;
    let r = run(&mut s, "stair_display", json!({"view": level, "same": "no_break_visible"}));
    assert_eq!(r["stairs"]["same"], "no_break_visible");
    let r = run(&mut s, "stair_display", json!({"view": level, "by_type": true}));
    assert_eq!(r["stairs"], "by type");
    assert!(s.execute("stair_display", &json!({"view": level, "below": "upside_down"})).is_err());
}

/// A view template holds a plan's stair display and controls it as one of its own settings (`controls`' `stairs`), apart
/// from its categories: a plan following it shows its stairs as it says, and can't change that for itself.
#[test]
fn a_view_template_controls_how_its_plans_show_stairs() {
    let mut s = Session::new();
    run(&mut s, "stair", json!({"start": [0, 0], "angle": 0, "height": 2800, "width": 1200}));
    let level = s.model.levels()[0].0;
    let shown = |s: &Session| crate::graphics::graphics_of(&s.model, level).and_then(|g| g.resolved(&s.model).stairs);
    // Made from a plan: its stair display with the rest.
    run(&mut s, "stair_display", json!({"view": level, "same": "no_break_visible"}));
    let r = run(&mut s, "template", json!({"name": "Stairs Plain", "from": level}));
    assert_eq!(r["stairs"]["same"], "no_break_visible", "{r}");
    assert!(r["controls"].as_array().is_some_and(|c| c.iter().any(|g| g == "stairs")), "a new template controls it: {r}");
    // Set on the template: what each level shows, by name, or back to each type's.
    let r = run(&mut s, "template", json!({"name": "Stairs Plain", "stairs": {"below": "below_visible"}}));
    assert_eq!((r["stairs"]["below"].as_str(), r["stairs"]["same"].as_str()), (Some("below_visible"), Some("no_break_visible")), "{r}");
    assert!(s.execute("template", &json!({"name": "Stairs Plain", "stairs": {"below": "upside_down"}})).is_err());
    // A plan following it shows its stairs as it says, and can't say otherwise for itself.
    run(&mut s, "stair_display", json!({"view": level, "by_type": true}));
    run(&mut s, "graphics", json!({"view": level, "template": "Stairs Plain"}));
    assert_eq!(shown(&s).map(|w| w.below), Some(crate::model::PlanShow::BelowVisible));
    let error = s.execute("stair_display", &json!({"view": level, "same": "not_shown"})).unwrap_err();
    assert!(error.contains("Stairs Plain"), "{error}");
    // It controls the stairs apart from the categories: without `stairs`, the plan's own stair display is its own again.
    run(&mut s, "template", json!({"name": "Stairs Plain", "controls": ["categories", "filters"]}));
    assert_eq!(shown(&s), None, "the plan's own: by type");
    run(&mut s, "stair_display", json!({"view": level, "same": "not_shown"}));
    assert_eq!(shown(&s).map(|w| w.same), Some(crate::model::PlanShow::NotShown));
    // And `stairs` with no ways is each type's again.
    let r = run(&mut s, "template", json!({"name": "Stairs Plain", "stairs": null}));
    assert_eq!(r["stairs"], "by type", "{r}");
}

#[test]
fn a_spiral_converts_to_a_sketch_and_any_converted_stair_converts_back() {
    let mut s = Session::new();
    let p = json!({"start": [0, 0], "angle": 90, "width": 1000, "spiral": {"radius": 900}, "type": "Monolithic 150mm"});
    let id = run(&mut s, "stair", p)["id"].as_u64().unwrap();
    let was = stair_of(&s, id);
    let risers = run(&mut s, "stair_sketch", json!({"id": id}))["risers"].as_u64().unwrap();
    assert_eq!(risers, u64::from(s.model.flight(&was).0), "a riser for each");
    let drawn = stair_of(&s, id);
    assert!(drawn.spiral.is_none() && !drawn.sketch.is_empty());
    run(&mut s, "stair_sketch", json!({"id": id, "back": true}));
    let back = stair_of(&s, id);
    assert_eq!((back.spiral, back.sketch.is_empty(), back.unsketched.is_none()), (was.spiral, true, true));
    assert!(s.execute("stair_sketch", &json!({"id": id, "back": true})).is_err(), "nothing to go back to");
}

#[test]
fn a_multistorey_stair_separates_into_a_stair_for_each_storey() {
    let mut s = Session::new();
    run(&mut s, "level", json!({"name": "Level 3", "elevation": 6000}));
    let p = json!({"start": [0, 0], "angle": 0, "width": 1000, "top_level": "Level 3", "multistorey": true});
    let id = run(&mut s, "stair", p)["id"].as_u64().unwrap();
    let before = crate::stairs::storeys(&s.model, &stair_of(&s, id)).len();
    assert_eq!(before, 2);
    let r = run(&mut s, "stair_storeys", json!({"id": id}));
    let other = r["made"][0].as_u64().unwrap();
    assert!(!stair_of(&s, id).multistorey);
    assert_ne!(stair_of(&s, id).level, stair_of(&s, other).level);
    // One changed alone.
    run(&mut s, "modify", json!({"id": other, "width": 1400}));
    assert_eq!((stair_of(&s, id).width, stair_of(&s, other).width), (1000.0, 1400.0));
    assert!(s.execute("stair_storeys", &json!({"id": id})).is_err());
}

#[test]
fn an_open_stair_round_an_arc_has_its_risers_stringers_and_an_unbroken_carriage() {
    use crate::stairs::{PartKind, parts_tagged};
    let mut s = Session::new();
    let path = json!([{"to": [0, 1300]}, {"to": [2500, 3800], "arc": -90}]);
    let curved = |s: &mut Session, name: &str| {
        let id = run(s, "stair", json!({"start": [0, 0], "width": 1000, "type": name, "path": path}))["id"].as_u64().unwrap();
        let st = stair_of(s, id);
        let l = crate::stairs::stair(&s.model, &st);
        // What stands within the arc's treads, past the straight run's end.
        let arc: Vec<Vec<crate::geom::P2>> = l.pads.iter().filter(|p| p.tread).map(|p| p.ring.clone()).collect();
        let over_arc = move |ring: &[crate::geom::P2]| arc.iter().any(|a| ring.iter().any(|q| crate::geom::contains(a, *q)));
        (parts_tagged(&s.model, &st).unwrap(), over_arc)
    };
    run(&mut s, "type", json!({"category": "stair", "name": "S", "construction": "stringers", "riser_thickness": 25}));
    let (parts, over_arc) = curved(&mut s, "S");
    let risers = parts.iter().filter(|(k, r, ..)| *k == PartKind::Risers && over_arc(r)).count();
    let stringers = parts.iter().filter(|(k, r, ..)| *k == PartKind::Supports && over_arc(r)).count();
    assert!(risers >= 10, "a riser under each tread round the arc: {risers}");
    assert!(stringers >= 20, "stringers down both sides of the arc: {stringers}");
    run(&mut s, "type", json!({"category": "stair", "name": "C", "construction": "carriage"}));
    let (parts, _) = curved(&mut s, "C");
    // Each piece of the carriage meets the next: its underside goes on from where the last one's ends.
    let carriage: Vec<_> = parts.iter().filter(|(k, ..)| *k == PartKind::Supports).collect();
    assert!(carriage.len() > 15);
    for (_, ring, bottom, top) in &carriage {
        let lowest_top = ring.iter().map(|q| top.at(*q)).fold(f64::INFINITY, f64::min);
        let highest_bottom = ring.iter().map(|q| bottom.at(*q)).fold(f64::NEG_INFINITY, f64::max);
        assert!(lowest_top > highest_bottom, "never cut through by its notches");
    }
}

#[test]
fn a_u_shaped_stair_made_a_sketch_keeps_its_walk_line_round_the_landing() {
    let mut s = Session::new();
    let p = json!({"start": [0, 0], "width": 1000, "type": "Monolithic 150mm",
        "path": [{"to": [0, 1700]}, {"to": [0, 2900], "landing": true}, {"to": [1200, 2900], "landing": true}, {"to": [1200, 0]}]});
    let id = run(&mut s, "stair", p)["id"].as_u64().unwrap();
    run(&mut s, "stair_sketch", json!({"id": id}));
    let l = crate::stairs::stair(&s.model, &stair_of(&s, id));
    // No step of the walk line cuts across the landing at a slant: each goes along a flight or square across.
    for w in l.walk.windows(2) {
        let d = w[1].0 - w[0].0;
        if d.length() > 1.0 {
            assert!(d.0.abs() < 1.0 || d.1.abs() < 1.0, "{:?} to {:?}", w[0].0, w[1].0);
        }
    }
    // And it goes into the landing, past the tops of both flights.
    let top = l.walk.iter().map(|(q, _)| q.1).fold(f64::NEG_INFINITY, f64::max);
    assert!(top > 1800.0, "{top}");
}

/// A U-shaped stair with two winder turns on a slab, as a stair drawn along a path makes one.
fn wound_u(s: &mut Session, ty: &str) -> crate::model::Stair {
    let p = json!({"start": [0, 0], "width": 1000, "type": ty,
        "path": [{"to": [2000, 0]}, {"to": [2000, 2000], "winders": 4}, {"to": [0, 2000], "winders": 4}]});
    let id = run(s, "stair", p)["id"].as_u64().unwrap();
    stair_of(s, id)
}

#[test]
fn a_landing_before_winders_ends_where_they_start_and_the_walk_line_never_turns_back() {
    let mut s = Session::new();
    let st = wound_u(&mut s, "Monolithic 150mm");
    let l = crate::stairs::stair(&s.model, &st);
    // The landing a flight leaves short of the winders is a plain rectangle up to their square, never on to the
    // path's corner and back.
    for pad in l.pads.iter().filter(|p| !p.tread) {
        let ring = &pad.ring;
        assert_eq!(ring.len(), 4, "{ring:?}");
        let box_area = {
            let (x0, x1) = ring.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q.0), b.max(q.0)));
            let (y0, y1) = ring.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q.1), b.max(q.1)));
            (x1 - x0) * (y1 - y0)
        };
        assert!((crate::geom::area(ring).abs() - box_area).abs() < 1.0, "{ring:?}");
    }
    let first = l.pads.iter().find(|p| !p.tread).unwrap();
    assert!(first.ring.iter().all(|q| q.0 <= 1500.0 + 1e-6), "{:?}", first.ring);
    // Each step of the walk line goes on the way the one before went, or turns, never back.
    let steps: Vec<crate::geom::P2> = l.walk.windows(2).map(|w| w[1].0 - w[0].0).filter(|d| d.length() > 1.0).map(|d| d.unit()).collect();
    for w in steps.windows(2) {
        assert!(w[0].dot(w[1]) > -0.1, "{:?} then {:?}", w[0], w[1]);
    }
}

#[test]
fn a_slab_under_winders_runs_on_unbroken_from_one_winder_to_the_next() {
    let mut s = Session::new();
    let st = wound_u(&mut s, "Monolithic 150mm");
    let l = crate::stairs::stair(&s.model, &st);
    let parts = crate::stairs::parts_tagged(&s.model, &st).unwrap();
    // How low the solids of the tread at `z` reach at `q`.
    let under = |q: crate::geom::P2, z: f64| {
        let Some(pad) = l.pads.iter().find(|p| p.tread && (p.z - z).abs() < 1e-6) else { return f64::INFINITY };
        parts
            .iter()
            .filter(|(_, ring, ..)| crate::geom::contains(ring, q) && crate::geom::contains(&pad.ring, crate::geom::centroid(ring)))
            .map(|(_, _, lo, _)| lo.at(q))
            .fold(f64::INFINITY, f64::min)
    };
    let treads: Vec<&crate::stairs::Pad> = l.pads.iter().filter(|p| p.tread).collect();
    let mut checked = 0;
    for a in &treads {
        for b in treads.iter().filter(|b| b.z > a.z + 1.0 && b.z < a.z + 300.0) {
            let shared: Vec<crate::geom::P2> = a.ring.iter().copied().filter(|v| b.ring.iter().any(|w| w.dist(*v) < 1e-3)).collect();
            if shared.len() < 2 {
                continue;
            }
            let (p, q) = (shared[0], shared[1]);
            let n = (q - p).unit().perp();
            // Along the edge they share, a millimetre to each side of it (near the corner the winders fan round, the
            // underside climbs steeply across a winder, so not too near it).
            for f in [0.3, 0.6, 0.9] {
                let m = p + (q - p) * f;
                let (lo_a, lo_b) = [(m + n, m - n), (m - n, m + n)]
                    .into_iter()
                    .find_map(|(x, y)| {
                        let (za, zb) = (under(x, a.z), under(y, b.z));
                        (za.is_finite() && zb.is_finite()).then_some((za, zb))
                    })
                    .unwrap_or_else(|| panic!("no slab under {m:?} at {} or {}", a.z, b.z));
                assert!((lo_a - lo_b).abs() < 10.0, "a step of {} under {m:?} between {} and {}", lo_a - lo_b, a.z, b.z);
                checked += 1;
            }
        }
    }
    assert!(checked >= 18, "{checked}");
}

#[test]
fn a_short_landing_before_winders_is_closed_under_the_flight_s_last_riser() {
    let mut s = Session::new();
    let st = wound_u(&mut s, "Monolithic 150mm");
    let l = crate::stairs::stair(&s.model, &st);
    let parts = crate::stairs::parts_tagged(&s.model, &st).unwrap();
    for run in l.runs.iter().filter(|r| r.risers > 1) {
        let Some(landing) = l.pads.iter().find(|p| !p.tread && (p.z - run.z.1).abs() < 1e-6) else { continue };
        // Just past the flight's end, on its middle line: solid from the flight's last tread down to its slab, with no
        // gap between the landing and the slab coming up under it.
        let q = run.end() + run.u * 5.0;
        assert!(crate::geom::contains(&landing.ring, q));
        let mut spans: Vec<(f64, f64)> =
            parts.iter().filter(|(_, ring, ..)| crate::geom::contains(ring, q)).map(|(_, _, lo, hi)| (lo.at(q), hi.at(q))).collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let each = (run.z.1 - run.z.0) / f64::from(run.risers);
        let mut reach = spans.first().map_or(f64::INFINITY, |s| s.0);
        assert!(reach < run.z.1 - each, "{spans:?}");
        for (lo, hi) in &spans {
            assert!(*lo <= reach + 1.0, "a gap from {reach} to {lo} under {q:?}: {spans:?}");
            reach = reach.max(*hi);
        }
        assert!(reach >= landing.z - 1.0, "{spans:?}");
    }
}

#[test]
fn a_carriage_runs_on_across_the_landing_before_winders_and_round_them() {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "stair", "name": "C", "construction": "carriage", "riser_thickness": 0}));
    let st = wound_u(&mut s, "C");
    let l = crate::stairs::stair(&s.model, &st);
    let parts = crate::stairs::parts_tagged(&s.model, &st).unwrap();
    let carriage: Vec<_> = parts.iter().filter(|(k, ..)| *k == crate::stairs::PartKind::Supports).collect();
    // Under the walk line, from the foot of the first flight to the top of the second, every point has carriage under
    // it (the walk line goes round the winders a little outside the carriage's line, so look along the middle of each
    // stretch between them).
    let first = l.runs.first().unwrap();
    let second = l.runs.get(1).unwrap();
    let mut points = vec![];
    for k in 1..40 {
        points.push(first.start + first.u * (first.length * f64::from(k) / 40.0));
    }
    // Across the landing and the first winder, on the first flight's middle line, to the middle of the turn.
    for x in (1400..=2000).step_by(25) {
        points.push(crate::geom::P2(f64::from(x), 0.0));
    }
    for y in (0..=500).step_by(25) {
        points.push(crate::geom::P2(2000.0, f64::from(y)));
    }
    for k in 1..40 {
        points.push(second.start + second.u * (second.length * f64::from(k) / 40.0));
    }
    for q in points {
        assert!(carriage.iter().any(|(_, ring, ..)| crate::geom::contains(ring, q)), "no carriage under {q:?}");
    }
}

#[test]
fn a_stair_in_a_tower_measures_its_headroom_to_what_is_over_it_and_only_that() {
    let m = crate::sample::highrise(12).unwrap();
    let mut s = Session::new();
    s.reset(m, None);
    // Under the beam along y = 24000 and up through the next storey's floor and the ceiling under it.
    let id = run(&mut s, "stair", json!({"start": [20000, 20000], "end": [20000, 25000]}))["id"].as_u64().unwrap();
    let st = stair_of(&s, id);
    let m = &s.model;
    let over: Vec<_> = crate::stairs::headroom(m, &st, 2100.0);
    let kinds: std::collections::BTreeSet<&str> = over.iter().filter_map(|(id, ..)| m.elements.get(*id)).map(|e| e.category()).collect();
    assert!(["floor", "ceiling", "beam"].iter().all(|k| kinds.contains(k)), "{kinds:?}");
    // Nothing of a storey above the one it climbs, and nothing not over it in plan.
    let top = crate::stairs::treads(m, &st).iter().map(|(_, z)| *z).fold(f64::NEG_INFINITY, f64::max);
    for (id, ..) in &over {
        let under = match m.elements.get(*id) {
            Some(crate::model::Element::Floor(f)) => {
                m.elevation(f.level) + f.offset - m.types.floor.get(&f.type_name).map_or(0.0, |t| t.thickness)
            }
            Some(crate::model::Element::Ceiling(c)) => m.elevation(c.level) + c.offset,
            Some(e @ crate::model::Element::Beam(_)) => m.run_geom(e).unwrap().z_span().0,
            _ => continue,
        };
        assert!(under < top + 2100.0, "{id} at {under}, over a stair whose top step is at {top}");
    }
    // The tower's whole height is not looked through: as quick at 12 storeys as the code check needs while drawing.
    let t = std::time::Instant::now();
    for _ in 0..10 {
        crate::codes::stair_findings(m, &st);
    }
    let each = t.elapsed() / 10;
    assert!(each < std::time::Duration::from_millis(200), "{each:?} for each code check");
}

/// For the hostile sweep (`tests::hostile_params_never_panic_or_break_the_model`): a typed stair of two storeys with a
/// landing, made in `base`; and payloads for the commands that solve, cut, sketch, separate, flip, move and change it,
/// and stairs drawn along paths they can't have.
pub(crate) fn sweep_payloads(base: &mut Session) -> Vec<(&'static str, Value)> {
    // Up to Level 2 and 3000 over it, so it stands again on Level 2.
    let p = json!({"start": [1000, 1000], "angle": 90, "width": 1000, "type": "Stringers - Closed Risers", "top_level": "Level 2",
        "top_offset": -3000, "multistorey": true, "landings": [{"at": 8, "turn": 180}]});
    let st = base.execute("stair", &p).ok().and_then(|r| r["id"].as_u64()).unwrap_or(0);
    let made = matches!(base.model.elements.get(st), Some(crate::model::Element::Stair(s)) if base.model.storeys(s).len() == 2);
    assert!(made, "the sweep's base has a stair of two storeys");
    let seg = |to: Value| json!({"to": to});
    let paths = [
        json!([seg(json!([1e300, 0]))]),
        json!([{"to": [3000, 0], "arc": 1e300}]),
        json!([{"to": [3000, 0], "arc": 339.9}, {"to": [3000.000001, 0], "landing": true}]),
        json!([seg(json!([0, 0]))]),
        json!([{"to": [3000, 0], "landing": true}]),
        json!([{"to": [3000, 0], "winders": 30}, {"to": [3000, 3000], "winders": u32::MAX, "width": -1}]),
        json!([{"to": [3000, 0], "width": 1e-300}, {"to": [3000, 3000], "arc": -340, "width": 1e300}]),
        json!([{"to": [3000, 0]}, {"to": [3000, 3000], "landing": true, "winders": 3}, {"to": [0, 3000], "arc": 5e-324}]),
        json!((1..=201).map(|i| seg(json!([i * 10, 0]))).collect::<Vec<_>>()),
        json!((1..=200).map(|i| seg(json!([(i % 2) * 1000, i]))).collect::<Vec<_>>()),
        json!("x"),
        json!([5, null, {"to": "x"}]),
    ];
    let mut out: Vec<(&'static str, Value)> = Vec::new();
    for path in paths {
        out.push(("stair", json!({"start": [0, 0], "path": path.clone()})));
        out.push(("stair", json!({"start": [0, 0], "path": path.clone(), "spiral": {"radius": 900}, "landings": [{"at": 4, "turn": 90}]})));
        out.push(("modify", json!({"id": st, "path": path})));
    }
    out.extend([
        ("stair_solve", json!({"id": st})),
        ("stair_solve", json!({"id": st, "apply": 1})),
        ("stair_solve", json!({"id": st, "lock": ["risers", "tread", "width", "landings"], "apply": 1e300})),
        ("stair_solve", json!({"id": st, "lock": [], "apply": u32::MAX})),
        ("stair_opening", json!({"id": st})),
        ("stair_opening", json!({"id": st, "headroom": 1e300})),
        ("stair_opening", json!({"id": st, "headroom": 1e-300, "margin": 2000})),
        ("stair_opening", json!({"id": st, "margin": -1})),
        ("stair_sketch", json!({"id": st})),
        ("stair_sketch", json!({"id": st, "back": true})),
        ("stair_sketch", json!({"id": st, "back": "x"})),
        ("stair_storeys", json!({"id": st})),
        ("stair_storeys", json!({"id": st, "ids": [st]})),
        ("stair_check", json!({"ids": [st, st]})),
        ("flip", json!({"ids": [st]})),
        ("flip", json!({"ids": [st, st, 100002]})),
        ("modify", json!({"id": st, "top_offset": -2e5})),
        ("modify", json!({"id": st, "top_offset": -1e300, "multistorey": false})),
        ("modify", json!({"id": st, "base_offset": 1e9, "riser": 1e-9})),
        ("modify", json!({"id": st, "edges": [{"landing": 0, "normal": 90, "by": 1e300}, {"landing": 1e9, "normal": 720, "by": 5}]})),
        ("modify", json!({"id": st, "spiral": {"radius": 1e-300, "sweep": 1e300}})),
        ("modify", json!({"id": st, "sketch": [{"riser": [[0, 0], [1e300, 0]]}, {"riser": [[0, 1], [0, 1]]}]})),
        ("modify", json!({"id": st, "line": "left", "offset": 1e300, "width": 1e-300})),
        ("modify", json!({"id": st, "type": "nope"})),
        ("move", json!({"ids": [st], "by": [9.99e8, 0]})),
        ("rotate", json!({"ids": [st], "about": [0, 0], "angle": 1e300})),
        ("mirror", json!({"ids": [st], "axis": [[0, 0], [1, 1]], "copy": true})),
        ("copy", json!({"ids": [st], "by": [1000, 0]})),
        ("delete", json!({"ids": [st]})),
        // Stringers wider than the stair, and a type taken away from under it.
        ("type", json!({"category": "stair", "name": "Stringers - Closed Risers", "stringer_width": 5000, "stringer_depth": 5000})),
        ("type", json!({"category": "stair", "name": "Stringers - Closed Risers", "landing_stringers": true, "tread_cover": 5000})),
        ("purge", json!({})),
    ]);
    out
}

/// The rows of every table in `v`, however deep: each element of an array whose elements are rows (arrays or objects, never
/// plain numbers, so a shared series such as the conductor sections is no table) and that holds at least one number, written
/// with every number as a float, so `9` and `9.0` read alike and an object's keys in order.
fn rows(v: &Value, out: &mut Vec<String>) {
    fn has_number(v: &Value) -> bool {
        match v {
            Value::Number(_) => true,
            Value::Array(a) => a.iter().any(has_number),
            Value::Object(o) => o.values().any(has_number),
            _ => false,
        }
    }
    fn norm(v: &Value) -> Value {
        match v {
            Value::Number(n) => n.as_f64().map(|f| json!(f)).unwrap_or(Value::Null),
            Value::Array(a) => Value::Array(a.iter().map(norm).collect()),
            Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), norm(x))).collect()),
            other => other.clone(),
        }
    }
    match v {
        Value::Array(a) => {
            for x in a {
                if matches!(x, Value::Array(_) | Value::Object(_)) && has_number(x) {
                    out.push(norm(x).to_string());
                }
                rows(x, out);
            }
        }
        // A table kept as an object keyed by name (wire types, voltages): each entry is a row.
        Value::Object(o) => {
            for x in o.values() {
                if matches!(x, Value::Object(_)) && has_number(x) {
                    out.push(norm(x).to_string());
                }
                rows(x, out);
            }
        }
        _ => {}
    }
}

#[test]
fn the_code_of_a_project_that_chose_none_holds_no_other_code_s_tables() {
    // A table a standard prints belongs to that standard's code: the default one reads it from the library, which says
    // whose it is, and never holds a copy under its own name (generic's wire types were NBR 5410's Tabelas 36 and 37). A
    // copy is caught row by row, so one changed row, a part of a table or its rows reordered don't hide it; four rows in
    // common are a copy. Every edition counts, superseded ones too.
    let mut checked = 0;
    for d in Discipline::ALL {
        let codes: Vec<&BuildingCode> = codes().iter().filter(|c| c.discipline == d).collect();
        if codes.is_empty() {
            continue;
        }
        let defaults: Vec<&&BuildingCode> = codes.iter().filter(|c| c.default).collect();
        assert_eq!(defaults.len(), 1, "{d:?} has one default code");
        let default = defaults[0];
        let mut theirs = std::collections::HashSet::new();
        for c in codes.iter().filter(|c| c.code != default.code) {
            let mut r = Vec::new();
            c.sections.values().for_each(|s| rows(s, &mut r));
            theirs.extend(r);
        }
        for (key, section) in &default.sections {
            let mut ours = Vec::new();
            rows(section, &mut ours);
            let shared: Vec<&String> = ours.iter().filter(|r| theirs.contains(*r)).collect();
            assert!(
                shared.len() < 4,
                "{d:?} {}'s {key} holds {} rows of another code's tables, as {:.120}",
                default.code,
                shared.len(),
                shared[0]
            );
        }
        checked += 1;
    }
    assert!(checked >= 5, "every discipline has codes");
}
