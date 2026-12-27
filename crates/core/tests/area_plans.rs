//! Areas ([area plans](../../../docs/areas/area-plans.md)): area lines drawn and taken from walls, the loops they close, the
//! rounding of what is shown, area plans and the Area Summary, all through commands.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::model::{Element, FORMAT, Id, Model};
    use serde_json::{Value, json};

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {}: {e}", p.to_string().chars().take(300).collect::<String>()))
    }

    fn fails(s: &mut Session, id: &str, p: Value) -> String {
        let before = s.model.clone();
        let e = s.execute(id, &p).err().unwrap_or_else(|| panic!("{id} {p} should fail"));
        assert!(*s.model == *before, "a refused {id} changes nothing");
        e
    }

    fn id_of(v: &Value) -> Id {
        v["id"].as_u64().unwrap_or_else(|| panic!("no id in {v}")) as Id
    }

    fn ids_of(v: &Value) -> Vec<Id> {
        v["ids"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(|i| i as Id).collect()
    }

    fn get(s: &mut Session, id: Id) -> Value {
        let all = run(s, "elements", json!({"category": "area"}));
        let found = all["elements"].as_array().and_then(|a| a.iter().find(|e| e["id"] == json!(id)));
        found.cloned().unwrap_or_else(|| panic!("no area {id} in {all}"))
    }

    fn m2(v: &Value) -> f64 {
        v["area_m2"].as_f64().unwrap_or(f64::NAN)
    }

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-5, "{a} is not {b}");
    }

    /// Siding 10, sheathing 12, studs 90 and drywall 13: its studs run from 49.5 mm inside its centre line to 40.5 mm outside.
    fn framed(s: &mut Session) {
        run(
            s,
            "type",
            json!({"category": "wall", "name": "Framed", "layers": [
            {"function": "finish", "thickness": 10}, {"function": "substrate", "thickness": 12},
            {"function": "structure", "thickness": 90}, {"function": "finish", "thickness": 13}]}),
        );
    }

    /// The house from the outside of its studs to the outside of its studs, metres: of the walls facing each other one was drawn
    /// inside out, so its studs' outside is their inside to it.
    const WIDE: f64 = 10.09;
    const DEEP: f64 = 8.09;

    /// A 10 × 8 m house on centre lines, each wall drawn a way of its own, so that no side of a wall says what is outside.
    fn house(s: &mut Session) -> Vec<Id> {
        framed(s);
        [[[0, 0], [10_000, 0]], [[10_000, 0], [10_000, 8_000]], [[0, 8_000], [10_000, 8_000]], [[0, 0], [0, 8_000]]]
            .iter()
            .flat_map(|w| ids_of(&run(s, "wall", json!({"points": w, "type": "Framed"}))))
            .collect()
    }

    fn square(x: i64, y: i64, w: i64, h: i64) -> Value {
        json!({"points": [[x, y], [x + w, y], [x + w, y + h], [x, y + h]], "closed": true})
    }

    /// The rows of schedule `made` with its groups' totals where they stand, between them.
    fn with_totals(made: &Value) -> Vec<Value> {
        let mut rows = made["rows"].as_array().cloned().unwrap_or_default();
        for g in made["groups"].as_array().into_iter().flatten().rev() {
            rows.insert(g["before"].as_u64().unwrap_or(0) as usize, json!([g["says"], g["totals"][1]]));
        }
        rows
    }

    #[test]
    fn an_area_is_what_the_loop_of_area_lines_round_its_point_covers_and_walls_bound_nothing() {
        let mut s = Session::new();
        house(&mut s);
        let a = run(&mut s, "area", json!({"point": [5000, 4000], "name": "MAIN LEVEL", "type": "Livable"}));
        assert_eq!((&a["enclosed"], &a["area_m2"]), (&json!(false), &Value::Null), "walls alone close no loop: {a}");
        assert!(a["warnings"][0].as_str().is_some_and(|w| w.contains("no loop")), "{a}");
        run(&mut s, "area_line", square(0, 0, 10_000, 5_000));
        let main = get(&mut s, id_of(&a));
        near(m2(&main), 50.0);
        assert_eq!((&main["set"], &main["group"]), (&json!("Gross Building"), &json!("Livable")));
        // A line across it is shared by the area on each side of it, and a loop with no area in it is a void in none.
        run(&mut s, "area_line", json!({"points": [[7000, 0], [7000, 5000]]}));
        let garage = run(&mut s, "area", json!({"point": [8000, 1000], "name": "GARAGE", "type": "garage"}));
        near(m2(&garage), 15.0);
        run(&mut s, "area_line", square(1000, 1000, 1000, 2000));
        near(m2(&get(&mut s, id_of(&a))), 33.0);
        // A second area in a loop has none, and says whose the loop is.
        let twice = run(&mut s, "area", json!({"point": [6000, 1000], "name": "MAIN LEVEL"}));
        assert_eq!((&twice["type"], &twice["area_m2"], &twice["shares_loop_with"]), (&json!("Livable"), &Value::Null, &a["id"]));
    }

    #[test]
    fn a_line_drawn_past_its_corner_and_a_round_one_bound_as_they_look() {
        let mut s = Session::new();
        // A quarter of a disc of radius 4 m on a square's corner, its lines running past where they cross.
        for l in [json!([[-500, 0], [4500, 0]]), json!([[0, -500], [0, 4500]])] {
            run(&mut s, "area_line", json!({"points": l}));
        }
        run(&mut s, "area_line", json!({"start": [4000, 0], "end": [0, 4000], "arc": 90}));
        let a = run(&mut s, "area", json!({"point": [1000, 1000], "name": "PORCH"}));
        let (area, round) = (m2(&a), a["perimeter_m"].as_f64().unwrap_or(0.0));
        assert!((area - 4.0 * std::f64::consts::PI).abs() < 0.05, "{a}");
        assert!((round - (8.0 + 2.0 * std::f64::consts::PI)).abs() < 0.05, "{a}");
    }

    #[test]
    fn exterior_lines_are_on_the_outside_of_the_studs_whichever_way_each_wall_was_drawn() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let made = run(&mut s, "area_line", json!({"walls": "exterior"}));
        assert_eq!((ids_of(&made).len(), &made["warnings"]), (4, &json!([])), "{made}");
        let a = run(&mut s, "area", json!({"point": [5000, 4000], "name": "MAIN LEVEL", "type": "Livable"}));
        near(m2(&a), WIDE * DEEP);
        // Each remembers its wall and face, so a later change can follow it.
        for id in ids_of(&made) {
            let Some(Element::AreaLine(l)) = s.model.elements.get(id) else { panic!("no line {id}") };
            assert!(l.picked.is_some_and(|p| s.model.elements.id(p.wall).is_some_and(|w| walls.contains(&w))), "{l:?}");
        }
        // Asked for again, they are there already.
        let again = run(&mut s, "area_line", json!({"walls": "exterior"}));
        assert_eq!((ids_of(&again).len(), &again["already_there"]), (0, &json!(4)));
        // Named walls face out of the building too, and take another face or an offset.
        run(&mut s, "area_line", json!({"walls": walls, "set": "Rentable", "face": "interior-finish"}));
        let r = run(&mut s, "area", json!({"point": [5000, 4000], "name": "SUITE", "type": "Rentable"}));
        near(m2(&r), (10.0 - 0.125) * (8.0 - 0.125));
    }

    #[test]
    fn an_inside_walls_line_runs_on_to_the_outside_lines_and_splits_the_floor_into_a_house_and_its_garage() {
        let mut s = Session::new();
        house(&mut s);
        let inner = ids_of(&run(&mut s, "wall", json!({"points": [[6000, 0], [6000, 8000]], "type": "Framed"})));
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        let line = run(&mut s, "area_line", json!({"walls": inner, "side": [0, 4000]}));
        assert_eq!(ids_of(&line).len(), 1, "{line}");
        let main = run(&mut s, "area", json!({"point": [3000, 4000], "name": "MAIN LEVEL", "type": "Livable"}));
        let garage = run(&mut s, "area", json!({"point": [8000, 4000], "name": "GARAGE"}));
        let Some(Element::AreaLine(l)) = s.model.elements.get(ids_of(&line)[0]) else { panic!("no line") };
        let x = l.curve.start().0;
        assert!((x - 6000.0).abs() < 50.0 && x < 6000.0, "on the side asked for: {x}");
        near(m2(&main), (x + 40.5) / 1e3 * DEEP);
        near(m2(&main) + m2(&garage), WIDE * DEEP);
    }

    #[test]
    fn a_wall_with_no_structural_layer_is_measured_at_its_finish_and_says_so() {
        let mut s = Session::new();
        run(&mut s, "type", json!({"category": "wall", "name": "Glass", "layers": [{"function": "finish", "thickness": 100}]}));
        run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "closed": true, "type": "Glass"}));
        let made = run(&mut s, "area_line", json!({"walls": "exterior"}));
        let w = made["warnings"].as_array().cloned().unwrap_or_default();
        assert!(w.len() == 1 && w[0].as_str().is_some_and(|w| w.contains("Glass") && w.contains("finish")), "{made}");
        near(m2(&run(&mut s, "area", json!({"point": [1000, 1000], "name": "PORCH"}))), 4.1 * 4.1);
        // Walls that close no loop have no outside.
        let mut open = Session::new();
        run(&mut open, "wall", json!({"points": [[0, 0], [4000, 0]]}));
        assert!(fails(&mut open, "area_line", json!({"walls": "exterior"})).contains("don't close a loop"));
    }

    #[test]
    fn a_line_stays_its_walls_while_they_move_together_and_is_let_go_when_moved_or_left_alone() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let lines = ids_of(&run(&mut s, "area_line", json!({"walls": "exterior"})));
        let picked = |s: &Session, id: Id| match s.model.elements.get(id) {
            Some(Element::AreaLine(l)) => l.picked.map(|p| s.model.elements.id(p.wall)),
            _ => panic!("no line {id}"),
        };
        let all: Vec<Id> = walls.iter().chain(&lines).copied().collect();
        run(&mut s, "move", json!({"ids": all, "by": [1000, 0]}));
        assert!(lines.iter().all(|l| picked(&s, *l).is_some()));
        // Copied together, a copied line is the copied wall's; copied alone, it is no wall's.
        let copies = ids_of(&run(&mut s, "copy", json!({"ids": all, "by": [50_000, 0]})));
        let of: Vec<_> = copies.iter().filter(|id| matches!(s.model.elements.get(**id), Some(Element::AreaLine(_)))).collect();
        assert!(of.len() == 4 && of.iter().all(|l| picked(&s, **l).flatten().is_some_and(|w| copies.contains(&w))));
        let alone = ids_of(&run(&mut s, "copy", json!({"ids": [lines[0]], "by": [0, 50_000]})));
        assert_eq!(picked(&s, alone[0]), None);
        // The wall deleted: its line stays where it was, no wall's.
        let of = picked(&s, lines[0]).flatten().unwrap_or_else(|| panic!("no wall"));
        run(&mut s, "delete", json!({"ids": [of]}));
        assert_eq!(picked(&s, lines[0]), None);
        assert!(lines[1..].iter().all(|l| picked(&s, *l).is_some()));
        run(&mut s, "move", json!({"ids": [lines[1]], "by": [0, 100]}));
        assert_eq!(picked(&s, lines[1]), None, "moved off its wall");
    }

    /// A house of three floors' worth of loops, whose exact square feet round one way each and another together.
    fn summed(s: &mut Session) {
        run(s, "units", json!({"length": "ft-in"}));
        let ft = 304.8;
        // 100.4, 100.4 and 50.4 sq ft of livable; two garages of 10.3, of one name spelled two ways.
        for (k, (name, kind, sf)) in [
            ("MAIN LEVEL", "Livable", 100.4),
            ("UPPER LEVEL", "Livable", 100.4),
            ("REC.", "Livable", 50.4),
            ("GARAGE", "Garage", 10.3),
            ("Garage", "Garage", 10.3),
        ]
        .iter()
        .enumerate()
        {
            let (x, w, h) = (k as f64 * 20_000.0, sf / 10.0 * ft, 10.0 * ft);
            run(s, "area_line", json!({"points": [[x, 0], [x + w, 0], [x + w, h], [x, h]], "closed": true}));
            run(s, "area", json!({"point": [x + w / 2.0, h / 2.0], "name": name, "type": kind}));
        }
    }

    #[test]
    fn the_area_summary_adds_areas_as_their_labels_read_and_its_totals_add_its_rows() {
        let mut s = Session::new();
        summed(&mut s);
        let made = run(&mut s, "schedule", json!({"template": "area_summary"}));
        assert_eq!(made["name"], json!("Area Summary"));
        let rows: Vec<(String, f64)> =
            with_totals(&made).iter().map(|r| (r[0].as_str().unwrap_or("").to_string(), r[1].as_f64().unwrap_or(f64::NAN))).collect();
        let want = [
            ("MAIN LEVEL", 100.0),
            ("REC.", 50.0),
            ("UPPER LEVEL", 100.0),
            ("Total Livable", 250.0),
            ("GARAGE", 20.0),
            ("Total Other", 20.0),
        ];
        assert_eq!(rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), want.map(|w| w.0), "{made}");
        // A command's areas are in square metres: these are whole square feet, to the micrometre.
        for ((name, m2), (_, sf)) in rows.iter().zip(want) {
            assert!((m2 / 0.09290304 - sf).abs() < 1e-3, "{name}: {m2} m² is not {sf} sq ft");
        }
        assert!(made["totals"].is_null(), "no total of livable and garage together: {made}");
    }

    #[test]
    fn a_label_reads_whole_square_feet_or_hundredths_of_a_square_metre() {
        let mut s = Session::new();
        run(&mut s, "area_line", square(0, 0, 10_000, 5_555));
        let a = id_of(&run(&mut s, "area", json!({"point": [100, 100], "name": "MAIN LEVEL", "type": "Livable"})));
        assert_eq!(get(&mut s, a)["shown"], json!("55.55 m²"));
        run(&mut s, "units", json!({"length": "ft-in"}));
        assert_eq!(get(&mut s, a)["shown"], json!("598 SF"));
    }

    #[test]
    fn an_area_plan_shows_its_sets_areas_and_no_other_view_does() {
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        run(&mut s, "area", json!({"point": [5000, 4000], "name": "MAIN LEVEL", "type": "Livable"}));
        let plan = run(&mut s, "area_plan", json!({"level": "Level 1"}));
        assert_eq!((&plan["name"], &plan["set"]), (&json!("Level 1 Area Plan"), &json!("Gross Building")));
        let rent = run(&mut s, "area_plan", json!({"level": "Level 1", "set": "Rentable"}));
        assert_eq!(rent["name"], json!("Level 1 Area Plan (Rentable)"));
        let copy = run(&mut s, "duplicate_view", json!({"view": plan["id"]}));
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let mut svg = |view: &Value| {
            let path = dir.path().join("plan.svg");
            run(&mut s, "export", json!({"path": path, "format": "svg", "view": view}));
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{e}"))
        };
        let fill = "#cde1f2";
        let filled = |svg: &str| svg.to_lowercase().contains(fill);
        assert!(filled(&svg(&plan["id"])) && filled(&svg(&copy["id"])), "filled in its type's colour");
        assert!(!filled(&svg(&rent["id"])) && !filled(&svg(&json!("Level 1"))), "none in another set's plan or a floor plan");
        // A line drawn in an area plan, or an area placed there, is of its set.
        run(&mut s, "area_line", json!({"level": rent["id"], "points": [[0, 0], [1000, 0], [1000, 1000]], "closed": true}));
        let a = run(&mut s, "area", json!({"level": rent["id"], "point": [900, 100], "name": "Lobby", "type": "Common"}));
        assert_eq!((&a["set"], &a["enclosed"]), (&json!("Rentable"), &json!(true)));
    }

    #[test]
    fn types_and_sets_are_the_projects_own_to_name_colour_and_total() {
        let mut s = Session::new();
        let t = run(&mut s, "area_type", json!({"name": "Workshop", "color": "#aabbcc", "group": "other"}));
        assert_eq!(t["type"], json!({"set": "Gross Building", "color": [170, 187, 204], "group": "Other"}), "the group there already");
        run(&mut s, "area_line", square(0, 0, 4_000, 4_000));
        let a = id_of(&run(&mut s, "area", json!({"point": [100, 100], "name": "SHOP", "type": "Workshop"})));
        let plan = id_of(&run(&mut s, "area_plan", json!({})));
        run(&mut s, "area_type", json!({"name": "Workshop", "rename": "Shop"}));
        run(&mut s, "area_set", json!({"name": "Gross Building", "rename": "Our Count"}));
        let a = get(&mut s, a);
        assert_eq!((&a["type"], &a["set"], &a["enclosed"]), (&json!("Shop"), &json!("Our Count"), &json!(true)));
        let Some(Element::PlanView(v)) = s.model.elements.get(plan) else { panic!("no plan") };
        assert_eq!(v.area_set.as_deref(), Some("Our Count"));
        assert!(fails(&mut s, "area_type", json!({"name": "Shop", "delete": true})).contains("another type first"));
        assert!(fails(&mut s, "area_type", json!({"name": "Shop", "set": "Rentable"})).contains("can't change sets"));
        assert!(fails(&mut s, "area_set", json!({"name": "Our Count", "delete": true})).contains("first"));
        // One set is the one sheets read.
        run(&mut s, "area_set", json!({"name": "Rentable", "sheet": true}));
        assert_eq!(s.model.area_sets.values().filter(|x| x.sheet).count(), 1);
        run(&mut s, "area_set", json!({"name": "Appraisal", "face": "exterior-finish"}));
        run(&mut s, "area_set", json!({"name": "Appraisal", "delete": true}));
    }

    #[test]
    fn what_is_wrong_is_refused_and_says_what_to_fix() {
        let mut s = Session::new();
        let walls = house(&mut s);
        for (id, p, says) in [
            ("area", json!({"point": [0, 0]}), "`name` is required"),
            ("area", json!({"point": [0, 0], "name": "DECK"}), "Livable"),
            ("area", json!({"point": [0, 0], "name": "DECK", "type": "Deck"}), "no area type"),
            ("area", json!({"point": [0, 0], "name": "DECK", "type": "Patio", "set": "Rentable"}), "Gross Building"),
            ("area", json!({"point": [1e300, 0], "name": "DECK", "type": "Patio"}), ""),
            ("area", json!({"point": [0, 0], "name": "x".repeat(300), "type": "Patio"}), ""),
            ("area_line", json!({"points": [[0, 0]]}), "2 points"),
            ("area_line", json!({"points": [[0, 0], [1e300, 0]]}), ""),
            ("area_line", json!({"points": [[0, 0], [1, 0]], "walls": walls}), "not both"),
            ("area_line", json!({"points": [[0, 0], [1, 0]], "face": "centre"}), "walls"),
            ("area_line", json!({"walls": "inside"}), "exterior"),
            ("area_line", json!({"walls": "exterior", "flip": true}), "flip"),
            ("area_line", json!({"walls": walls, "face": "core"}), "exterior-core"),
            ("area_line", json!({"walls": walls, "offset": 1e300}), ""),
            ("area_line", json!({"points": [[0, 0], [1000, 0]], "set": "Net"}), "Rentable"),
            ("area_type", json!({"name": "Shop", "color": "blue"}), "rrggbb"),
            ("area_set", json!({"name": "Net", "face": 5}), ""),
        ] {
            let e = fails(&mut s, id, p.clone());
            assert!(e.contains(says), "{id} {p}: {e}");
        }
    }

    #[test]
    fn a_file_keeps_areas_and_one_from_before_them_opens_with_the_starter_sets() {
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        run(&mut s, "area", json!({"point": [5000, 4000], "name": "MAIN LEVEL", "type": "Livable"}));
        run(&mut s, "area_plan", json!({}));
        run(&mut s, "schedule", json!({"template": "area_summary"}));
        let text = serde_json::to_string(&*s.model).unwrap_or_else(|e| panic!("{e}"));
        let (read, left_out) = Model::read(&text).unwrap_or_else(|e| panic!("{e}"));
        assert!(read == *s.model, "read as written: {left_out:?}");
        let mut old = serde_json::to_value(&*Session::new().model).unwrap_or_else(|e| panic!("{e}"));
        old["format"] = json!(FORMAT - 1);
        if let Some(o) = old.as_object_mut() {
            o.remove("area_sets");
            o.remove("area_types");
        }
        let (read, _) = Model::read(&old.to_string()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(read.area_sets.keys().collect::<Vec<_>>(), ["Gross Building", "Rentable"]);
        assert_eq!(read.area_types.len(), 6);
    }

    #[test]
    fn a_changed_name_and_type_are_a_modify_and_undo_takes_a_line_back() {
        let mut s = Session::new();
        run(&mut s, "area_line", square(0, 0, 4_000, 4_000));
        let a = id_of(&run(&mut s, "area", json!({"point": [100, 100], "name": "DECK", "type": "Patio"})));
        run(&mut s, "modify", json!({"id": a, "name": "COV. PATIO", "comments": "Covered"}));
        assert_eq!(get(&mut s, a)["name"], json!("COV. PATIO"));
        let line = ids_of(&run(&mut s, "area_line", json!({"points": [[2000, 0], [2000, 4000]]})))[0];
        near(m2(&get(&mut s, a)), 8.0);
        run(&mut s, "delete", json!({"ids": [line]}));
        near(m2(&get(&mut s, a)), 16.0);
        run(&mut s, "undo", json!({}));
        near(m2(&get(&mut s, a)), 8.0);
    }

    #[test]
    fn a_garage_wall_whose_face_is_out_of_line_with_the_wall_it_carries_on_is_joined_to_it_across_the_step() {
        let mut s = Session::new();
        framed(&mut s);
        let wall = |s: &mut Session, p: Value| ids_of(&run(s, "wall", json!({"points": p, "type": "Framed"})));
        // An L of a house with its garage in the corner; the wall between them carries on the garage's own, drawn the other way.
        for w in [
            json!([[0, 0], [8000, 0]]),
            json!([[8000, -2000], [8000, 0]]),
            json!([[8000, -2000], [16000, -2000]]),
            json!([[16000, 6000], [16000, -2000]]),
            json!([[16000, 6000], [13000, 6000]]),
            json!([[13000, 6000], [13000, 10000]]),
            json!([[0, 10000], [13000, 10000]]),
            json!([[0, 10000], [0, 0]]),
        ] {
            wall(&mut s, w);
        }
        let between = wall(&mut s, json!([[8000, 0], [8000, 6000], [13000, 6000]]));
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        run(&mut s, "area_line", json!({"walls": between, "side": [6000, 9000]}));
        let main = run(&mut s, "area", json!({"point": [1000, 1000], "name": "MAIN LEVEL", "type": "Livable"}));
        let garage = run(&mut s, "area", json!({"point": [15000, 1000], "name": "GARAGE"}));
        assert_eq!((&main["warnings"], &garage["warnings"]), (&json!([]), &json!([])));
        assert!((m2(&garage) - 64.0).abs() < 1.6 && (m2(&main) + m2(&garage) - 164.0).abs() < 3.0, "{main} {garage}");
    }

    #[test]
    fn an_area_with_no_loop_is_blank_in_the_summary_and_a_void_is_left_unfilled() {
        let mut s = Session::new();
        run(&mut s, "area", json!({"point": [-9000, 0], "name": "DECK", "type": "Patio"}));
        run(&mut s, "area_line", square(0, 0, 9000, 9000));
        run(&mut s, "area_line", square(3000, 3000, 1000, 3000));
        run(&mut s, "area", json!({"point": [1000, 1000], "name": "UPPER LEVEL", "type": "Livable"}));
        let sum = run(&mut s, "schedule", json!({"template": "area_summary"}));
        assert_eq!(
            json!(with_totals(&sum)),
            json!([["UPPER LEVEL", 78.0], ["Total Livable", 78.0], ["DECK", "NOT ENCLOSED"], ["Total Other", "NOT ENCLOSED"]])
        );
        let plan = run(&mut s, "area_plan", json!({}));
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("plan.svg");
        run(&mut s, "export", json!({"path": path, "format": "svg", "view": plan["id"]}));
        let svg = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{e}"));
        let fill = svg.lines().find(|l| l.to_lowercase().contains("#cde1f2")).unwrap_or_else(|| panic!("no fill"));
        assert!(fill.matches('M').count() > 1, "its fill is drawn round the void: {fill}");
    }

    #[test]
    fn a_total_short_of_an_area_whose_loop_is_open_is_no_number() {
        let mut s = Session::new();
        let mut closed = |x: i32, name: &str, ty: &str| {
            let points = [[x, 0], [x + 10_000, 0], [x + 10_000, 10_000], [x, 10_000]];
            let lines = run(&mut s, "area_line", json!({"points": points, "closed": true}));
            run(&mut s, "area", json!({"point": [x + 5_000, 5_000], "name": name, "type": ty}));
            lines["ids"][0].clone()
        };
        closed(0, "MAIN LEVEL", "Livable");
        let line = closed(20_000, "MAIN LEVEL", "Livable");
        closed(40_000, "GARAGE", "Garage");
        // A second area in a loop counts nothing, and leaves the numbers alone.
        run(&mut s, "area", json!({"point": [42_000, 5_000], "name": "GARAGE", "type": "Garage"}));
        let table =
            |s: &mut Session, name: &str| run(s, "schedule", json!({"template": "area_summary", "name": name, "grand_total": true}));
        let whole = table(&mut s, "Whole");
        assert_eq!(
            json!(with_totals(&whole)),
            json!([["MAIN LEVEL", 200.0], ["Total Livable", 200.0], ["GARAGE", 100.0], ["Total Other", 100.0]])
        );
        run(&mut s, "delete", json!({"id": line}));
        let (open, t) = ("NOT ENCLOSED", table(&mut s, "Open"));
        assert_eq!(
            json!(with_totals(&t)),
            json!([["MAIN LEVEL", open], ["Total Livable", open], ["GARAGE", 100.0], ["Total Other", 100.0]])
        );
        assert_eq!(t["totals"], json!([null, open]));
    }

    #[test]
    fn the_table_and_the_labels_write_one_unit() {
        use bimcraft_core::schedule::{self, TextCase, UnitShow};
        let mut s = Session::new();
        summed(&mut s);
        let made = run(&mut s, "schedule", json!({"template": "area_summary"}));
        let Some(Element::Schedule(sc)) = s.model.elements.get(id_of(&made)) else { panic!("no schedule") };
        let table = schedule::table(&s.model, sc).unwrap_or_else(|e| panic!("{e}"));
        let heading = schedule::heading_shown(s.model.units, &s.model.display, UnitShow::Heading, TextCase::AsTyped, &table.columns[1]);
        assert_eq!(heading, "Area (SF)");
    }

    #[test]
    fn a_line_left_open_stays_so_when_others_are_drawn_or_taken_elsewhere() {
        let mut s = Session::new();
        framed(&mut s);
        let wall = |s: &mut Session, p: Value| ids_of(&run(s, "wall", json!({"points": p, "type": "Framed"})));
        let one = wall(&mut s, json!([[0, 0], [5000, 0]]));
        let first = ids_of(&run(&mut s, "area_line", json!({"walls": one})));
        let was = s.model.elements.get(first[0]).cloned();
        // A line drawn just past its end, and a wall's far away.
        let drawn = run(&mut s, "area_line", json!({"points": [[5100, -1000], [5100, 1000]]}));
        assert_eq!((ids_of(&drawn).len(), &drawn["extended"]), (1, &Value::Null));
        let far = wall(&mut s, json!([[0, 30_000], [5000, 30_000]]));
        run(&mut s, "area_line", json!({"walls": far}));
        assert_eq!(s.model.elements.get(first[0]).cloned(), was);
        // A wall's line it ends just short of is met, and the reply says so.
        let near = wall(&mut s, json!([[5150, -2000], [5150, 2000]]));
        let met = run(&mut s, "area_line", json!({"walls": near}));
        assert_eq!(met["extended"], json!([first[0]]), "{met}");
    }

    #[test]
    fn a_wall_cut_or_deleted_lets_its_lines_go_and_a_guests_copy_follows() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let lines = ids_of(&run(&mut s, "area_line", json!({"walls": "exterior"})));
        let free =
            |m: &Model| lines.iter().filter(|l| matches!(m.elements.get(**l), Some(Element::AreaLine(l)) if l.picked.is_none())).count();
        let before = s.model.clone();
        run(&mut s, "cut_to_clipboard", json!({"ids": [walls[0]]}));
        assert_eq!(free(&s.model), 1);
        run(&mut s, "delete", json!({"ids": [walls[1], walls[2]]}));
        assert_eq!(free(&s.model), 3);
        let delta = bimcraft_core::cowork::delta(&before, &s.model).unwrap_or_else(|e| panic!("{e}"));
        let copy = bimcraft_core::cowork::apply(&before, &delta).unwrap_or_else(|e| panic!("{e}"));
        assert!(copy == *s.model);
        assert_eq!(free(&copy), 3);
    }

    #[test]
    fn lines_pasted_with_their_wall_are_the_pasted_walls_and_without_it_no_walls() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let lines = ids_of(&run(&mut s, "area_line", json!({"walls": "exterior"})));
        let all: Vec<Id> = walls.iter().chain(&lines).copied().collect();
        for (ids, kept) in [(all, true), (lines.clone(), false)] {
            let clip = run(&mut s, "copy_to_clipboard", json!({"ids": ids}))["clipboard"].clone();
            for mut into in [s.model.clone(), Session::new().model.clone()].map(|m| {
                let mut t = Session::new();
                t.reset((*m).clone(), None);
                t
            }) {
                let old: Vec<Id> = into.model.elements.keys().copied().collect();
                run(&mut into, "paste", json!({"clipboard": clip, "view": "Level 1", "by": [40_000, 0]}));
                let new: Vec<_> = into.model.elements.iter().filter(|(id, _)| !old.contains(id)).collect();
                let of: Vec<_> = new.iter().filter_map(|(_, e)| if let Element::AreaLine(l) = e { Some(l.picked) } else { None }).collect();
                assert_eq!(of.len(), 4);
                for p in of {
                    let wall = p.and_then(|p| into.model.elements.id(p.wall));
                    assert_eq!(wall.is_some_and(|w| new.iter().any(|(id, _)| **id == w)), kept, "{p:?}");
                    assert!(kept || p.is_none());
                }
            }
        }
    }

    #[test]
    fn a_file_from_before_areas_has_the_starters_in_its_own_language() {
        let mut s = Session::new();
        run(&mut s, "language", json!({"code": "de"}));
        let mut old = serde_json::to_value(&*s.model).unwrap_or_else(|e| panic!("{e}"));
        if let Some(o) = old.as_object_mut() {
            o.remove("area_sets");
            o.remove("area_types");
        }
        // 23 to 27 were other changes' numbers, and a file of any of them that has no areas gets the starters: what it holds says so.
        for format in 22..=27 {
            old["format"] = json!(format);
            let (read, _) = Model::read(&old.to_string()).unwrap_or_else(|e| panic!("{format}: {e}"));
            assert!(read.area_types.contains_key("Wohnfläche"), "{format}: {:?}", read.area_types.keys());
            assert_eq!(read.area_types.len(), 6, "{format}");
        }
    }

    #[test]
    fn a_file_the_area_plans_own_builds_marked_23_keeps_its_types_and_areas() {
        // Areas were 23 before they were 28. Such a file in German may hold types of its own, or areas of the English starters.
        for own in [true, false] {
            let mut s = Session::new();
            measured(&mut s);
            run(&mut s, "language", json!({"code": "de"}));
            if own {
                run(&mut s, "area_type", json!({"name": "Werkstatt", "set": "Gross Building"}));
            }
            let mut old = serde_json::to_value(&*s.model).unwrap_or_else(|e| panic!("{e}"));
            old["format"] = json!(23);
            let (read, left_out) = Model::read(&old.to_string()).unwrap_or_else(|e| panic!("{e}"));
            assert!(left_out.is_empty(), "{left_out:?}");
            assert_eq!((&read.area_sets, &read.area_types), (&s.model.area_sets, &s.model.area_types));
            assert!(read.check().is_ok(), "{:?}", read.check());
        }
    }

    fn line(s: &mut Session, id: Id) -> Value {
        let all = run(s, "elements", json!({"category": "arealine"}));
        let found = all["elements"].as_array().and_then(|a| a.iter().find(|e| e["id"] == json!(id)));
        found.cloned().unwrap_or_else(|| panic!("no area line {id} in {all}"))
    }

    /// How many area lines there are.
    fn lines_of(s: &Session) -> usize {
        s.model.elements.iter().filter(|(_, e)| matches!(e, Element::AreaLine(_))).count()
    }

    /// The walls of [`house`], lines round it and an area in them.
    fn measured(s: &mut Session) -> (Vec<Id>, Id) {
        let walls = house(s);
        run(s, "area_line", json!({"level": "Level 1", "walls": "exterior"}));
        let a = id_of(&run(s, "area", json!({"level": "Level 1", "point": [2000, 2000], "name": "MAIN", "type": "Livable"})));
        (walls, a)
    }

    #[test]
    fn a_wall_taken_twice_has_one_line() {
        let mut s = Session::new();
        let (_, a) = measured(&mut s);
        let was = m2(&get(&mut s, a));
        let inside = ids_of(&run(&mut s, "wall", json!({"points": [[5000, 0], [5000, 8000]], "type": "Framed"})))[0];
        run(&mut s, "area_line", json!({"level": "Level 1", "walls": [inside]}));
        let (count, half) = (lines_of(&s), m2(&get(&mut s, a)));
        assert!(half < was * 0.6, "{half} of {was}");
        let again = run(&mut s, "area_line", json!({"level": "Level 1", "walls": [inside]}));
        assert_eq!((again["ids"].clone(), again["already_there"].clone()), (json!([]), json!(1)), "{again}");
        let again = run(&mut s, "area_line", json!({"level": "Level 1", "walls": "exterior"}));
        assert_eq!((again["ids"].clone(), again["already_there"].clone()), (json!([]), json!(4)), "{again}");
        assert!(again.get("refreshed").is_none() && again.get("removed").is_none(), "{again}");
        assert_eq!(lines_of(&s), count);
        near(m2(&get(&mut s, a)), half);
    }

    #[test]
    fn a_wall_that_moves_takes_its_line_along_and_there_is_nothing_to_take_again() {
        for (by, grown) in [([0, 1000], 1000.0), ([0, -1500], -1500.0), ([0, 60], 60.0)] {
            let mut s = Session::new();
            let (walls, a) = measured(&mut s);
            let (count, was) = (lines_of(&s), get(&mut s, a));
            // The wall across the top, whichever it is.
            let top = *walls
                .iter()
                .max_by(|a, b| {
                    let y = |id: &Id| s.model.wall(*id).map_or(0.0, |w| w.start.1 + w.end.1);
                    y(a).total_cmp(&y(b))
                })
                .unwrap();
            let told = run(&mut s, "move", json!({"ids": [top], "by": by}));
            let tied = s
                .model
                .elements
                .iter()
                .find(|(_, e)| matches!(e, Element::AreaLine(l) if l.picked.is_some_and(|p| s.model.elements.id(p.wall) == Some(top))));
            let tied = *tied.unwrap().0;
            assert!(ids_in(&told["area_lines"]).contains(&tied), "{by:?} {told}");
            let plan = run(&mut s, "area_plan", json!({"level": "Level 1"}));
            let sum = run(&mut s, "schedule", json!({"template": "area_summary"}));
            assert!(![&told, &plan, &sum].iter().any(|v| v.to_string().contains("off the walls")), "{told} {plan} {sum}");

            let again = run(&mut s, "area_line", json!({"level": "Level 1", "walls": "exterior"}));
            assert_eq!(again["ids"], json!([]), "{by:?} {again}");
            assert!(again.get("refreshed").is_none(), "{by:?} {again}");
            assert_eq!(lines_of(&s), count, "{by:?} {again}");
            assert_eq!(line(&mut s, tied)["on_wall"], json!(true));
            let now = get(&mut s, a);
            let wide = (m2(&now) - m2(&was)) / (grown / 1000.0);
            assert!((wide - 10.0).abs() < 0.3, "{by:?}: {} to {}", m2(&was), m2(&now));
            // No line runs past the corners: round the loop is as long as the lines together.
            let long: f64 =
                s.model.elements.values().filter_map(|e| if let Element::AreaLine(l) = e { Some(l.curve.length()) } else { None }).sum();
            assert!((long / 1000.0 - now["perimeter_m"].as_f64().unwrap()).abs() < 0.05, "{by:?}: {long} {now}");
        }
    }

    #[test]
    fn an_inside_walls_line_goes_after_the_outside_line_it_met_or_the_reply_says_it_is_short() {
        for joined in [true, false] {
            let mut s = Session::new();
            let (walls, a) = measured(&mut s);
            let inside = ids_of(&run(&mut s, "wall", json!({"points": [[5000, 0], [5000, 8000]], "type": "Framed"})))[0];
            run(&mut s, "area_line", json!({"level": "Level 1", "walls": [inside]}));
            let (count, was) = (lines_of(&s), m2(&get(&mut s, a)));
            if !joined {
                run(&mut s, "modify", json!({"id": inside, "join": false}));
            }
            let told = run(&mut s, "move", json!({"ids": [walls[2]], "by": [0, 1000]}));
            // The inside wall reaches the wall that moved, or is left where it was.
            let end = s.model.wall(inside).unwrap().end.1;
            assert_eq!(end, if joined { 9000.0 } else { 8000.0 });
            let again = run(&mut s, "area_line", json!({"level": "Level 1", "walls": "exterior"}));
            assert_eq!((again["ids"].clone(), lines_of(&s)), (json!([]), count), "{again}");
            let short = told["warnings"].to_string().contains("no longer reach");
            let now = m2(&get(&mut s, a));
            if joined {
                assert!(!short, "{again}");
                assert!((now - was - 5.0).abs() < 0.2, "{was} to {now}");
            } else {
                assert!(short, "{again}");
            }
        }
    }

    #[test]
    fn a_wall_between_house_and_garage_keeps_its_whole_line_when_the_outline_is_taken_again() {
        let mut s = Session::new();
        let (walls, a) = measured(&mut s);
        // A shallower garage on the house's east side: the house's east wall is outside for part of its length.
        for (from, to) in [([10000, 0], [16000, 0]), ([16000, 0], [16000, 5000]), ([16000, 5000], [10000, 5000])] {
            run(&mut s, "wall", json!({"points": [from, to], "type": "Framed"}));
        }
        run(&mut s, "area_line", json!({"level": "Level 1", "walls": "exterior"}));
        let g = id_of(&run(&mut s, "area", json!({"level": "Level 1", "point": [14000, 2000], "name": "GARAGE", "type": "Garage"})));
        let (house_was, garage_was) = (m2(&get(&mut s, a)), get(&mut s, g));
        assert_eq!(garage_was["enclosed"], json!(true), "{garage_was}");
        let count = lines_of(&s);
        let again = run(&mut s, "area_line", json!({"level": "Level 1", "walls": "exterior"}));
        assert_eq!((again["ids"].clone(), lines_of(&s)), (json!([]), count), "{again}");
        near(m2(&get(&mut s, a)), house_was);
        near(m2(&get(&mut s, g)), m2(&garage_was));
        // Moved, the wall between them moves the line for both, and what one gains the other loses.
        let east = *walls
            .iter()
            .max_by(|a, b| {
                let x = |id: &Id| s.model.wall(*id).map_or(0.0, |w| w.start.0 + w.end.0);
                x(a).total_cmp(&x(b))
            })
            .unwrap();
        run(&mut s, "area_line", json!({"level": "Level 1", "walls": [east]}));
        assert_eq!(lines_of(&s), count, "the east wall's line is there already");
        run(&mut s, "move", json!({"ids": [east], "by": [600, 0]}));
        let again = run(&mut s, "area_line", json!({"level": "Level 1", "walls": "exterior"}));
        assert_eq!((again["ids"].clone(), lines_of(&s)), (json!([]), count), "{again}");
        let (house, garage) = (m2(&get(&mut s, a)), m2(&get(&mut s, g)));
        assert!((house - house_was - 0.6 * DEEP).abs() < 0.1, "{house_was} to {house}");
        assert!((m2(&garage_was) - garage - 0.6 * 5.0).abs() < 0.2, "{garage_was} to {garage}");
    }

    #[test]
    fn a_round_walls_line_and_one_whose_type_changed_go_where_the_wall_is() {
        let mut s = Session::new();
        framed(&mut s);
        for w in [[[0, 0], [6000, 0]], [[6000, 0], [6000, 5000]], [[0, 5000], [0, 0]]] {
            run(&mut s, "wall", json!({"points": w, "type": "Framed"}));
        }
        let round = ids_of(&run(&mut s, "wall", json!({"points": [[6000, 5000], [0, 5000]], "arcs": [90], "type": "Framed"})))[0];
        run(&mut s, "area_line", json!({"level": "Level 1", "walls": "exterior"}));
        let a = id_of(&run(&mut s, "area", json!({"level": "Level 1", "point": [2000, 2000], "name": "MAIN", "type": "Livable"})));
        let (count, was) = (lines_of(&s), m2(&get(&mut s, a)));
        run(
            &mut s,
            "type",
            json!({"category": "wall", "name": "Thick", "like": "Framed", "layers": [
            {"function": "finish", "thickness": 10}, {"function": "structure", "thickness": 400}, {"function": "finish", "thickness": 13}]}),
        );
        run(&mut s, "modify", json!({"id": round, "type": "Thick"}));
        let again = run(&mut s, "area_line", json!({"level": "Level 1", "walls": "exterior"}));
        assert_eq!((again["ids"].clone(), lines_of(&s)), (json!([]), count), "{again}");
        let now = m2(&get(&mut s, a));
        assert!(now > was + 0.8 && now < was + 1.6, "{was} to {now}");
        let all = run(&mut s, "elements", json!({"category": "arealine"}));
        assert!(all["elements"].as_array().unwrap().iter().all(|l| l["on_wall"] != json!(false)), "{all}");
    }

    #[test]
    fn an_area_line_shortened_along_its_wall_is_still_the_walls() {
        let mut s = Session::new();
        measured(&mut s);
        let id = s.model.elements.iter().find(|(_, e)| matches!(e, Element::AreaLine(_))).map(|(id, _)| *id).unwrap();
        let Some(Element::AreaLine(l)) = s.model.elements.get(id).cloned() else { panic!() };
        let mid = l.curve.middle();
        run(&mut s, "modify", json!({"id": id, "end": [mid.0, mid.1]}));
        assert_eq!(line(&mut s, id)["on_wall"], json!(true));
        run(&mut s, "modify", json!({"id": id, "end": [mid.0 + 700.0, mid.1 + 700.0]}));
        assert!(line(&mut s, id).get("on_wall").is_none());
    }

    #[test]
    fn a_type_of_another_set_and_a_tag_off_its_plan_are_refused_and_a_wall_deleted_says_what_let_go() {
        let mut s = Session::new();
        let (walls, a) = measured(&mut s);
        let e = fails(&mut s, "modify", json!({"id": a, "type": "Rentable"}));
        assert!(e.contains("of area set `Rentable`, not `Gross Building`"), "{e}");
        run(&mut s, "modify", json!({"id": a, "type": "Porch"}));
        let e = fails(&mut s, "tag", json!({"ids": [a]}));
        assert!(e.contains("doesn't show area"), "a level's plan draws no areas: {e}");
        let edge = s.model.elements.iter().find(|(_, e)| matches!(e, Element::AreaLine(_))).map(|(id, _)| *id).unwrap();
        let e = fails(&mut s, "tag", json!({"ids": [edge]}));
        assert!(e.contains("takes no tag"), "{e}");
        let e = fails(&mut s, "area_line", json!({"level": "Level 1", "points": [[0, 0], [0, 0]]}));
        assert!(e.contains("no line to draw"), "{e}");
        let gone = run(&mut s, "delete", json!({"ids": [walls[0]]}));
        assert!(gone["warnings"].to_string().contains("1 area line"), "{gone}");
    }

    #[test]
    fn an_area_is_tagged_on_the_area_plans_that_draw_it_and_nowhere_else() {
        let mut s = Session::new();
        let (_, a) = measured(&mut s);
        let plan = run(&mut s, "area_plan", json!({"level": "Level 1"}))["id"].clone();
        let rent = run(&mut s, "area_plan", json!({"level": "Level 1", "set": "Rentable"}))["id"].clone();
        let e = fails(&mut s, "tag", json!({"ids": [a], "level": rent}));
        assert!(e.contains("doesn't show area"), "{e}");
        let said = |s: &Session, id: Id| {
            let Some(Element::Tag(t)) = s.model.elements.get(id) else { panic!("no tag") };
            s.model.tag_text(t)
        };
        // Of no type it says the name, as a room's does.
        let plain = ids_of(&run(&mut s, "tag", json!({"ids": [a], "level": plan})))[0];
        assert_eq!(said(&s, plain), "MAIN");
        run(&mut s, "delete", json!({"ids": [plain]}));
        // Of a type, its columns, the area as the plan's own label rounds it.
        run(
            &mut s,
            "tag_type",
            json!({"name": "Area Tag", "of": "area", "parts": [{"parameter": "Name"}, {"parameter": "Area", "break": true}]}),
        );
        let shown = get(&mut s, a)["shown"].as_str().unwrap_or_default().to_string();
        let typed = ids_of(&run(&mut s, "tag", json!({"category": "area", "type": "Area Tag", "level": plan})));
        assert_eq!(typed.len(), 1, "Tag All finds it");
        let text = said(&s, typed[0]);
        assert!(text.contains("MAIN") && text.contains(&shown), "{text} says {shown}");
        assert!(fails(&mut s, "tag", json!({"category": "area", "level": plan})).contains("nothing to tag"));
        assert!(fails(&mut s, "tag", json!({"category": "area", "level": "Level 1"})).contains("nothing to tag"));
        assert!(s.model.check().is_ok());
        // It goes with its area.
        run(&mut s, "delete", json!({"ids": [a]}));
        assert!(s.model.elements.get(typed[0]).is_none());
    }

    fn ids_in(v: &Value) -> Vec<Id> {
        v.as_array().into_iter().flatten().map(|x| x.as_u64().unwrap() as Id).collect()
    }
}
