//! A schedule that lists only what plans show: those on its sheet, or those it names.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::model::Id;
    use serde_json::{Value, json};

    fn run(s: &mut Session, command: &str, params: Value) -> Value {
        s.execute(command, &params).unwrap_or_else(|e| panic!("{command} {params}: {e}"))
    }

    fn id(v: &Value) -> Id {
        v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
    }

    fn doors(s: &mut Session, sheet: Value) -> Vec<Id> {
        listed(s, "Doors", sheet)
    }

    fn listed(s: &mut Session, name: &str, sheet: Value) -> Vec<Id> {
        let t = run(s, "schedule", json!({"name": name, "sheet": sheet}));
        let mut out: Vec<Id> =
            t["elements"].as_array().unwrap().iter().flat_map(|r| r.as_array().unwrap()).map(|v| v.as_u64().unwrap()).collect();
        out.sort_unstable();
        out
    }

    struct House {
        s: Session,
        /// Level 1 and Level 2.
        levels: [Id; 2],
        sheets: [Id; 2],
        /// West and east on Level 1, then on Level 2.
        doors: [Id; 4],
        schedule: Id,
    }

    /// A house of two floors, each wall one floor high, two doors a floor, a plan of each floor on a sheet of its own and one
    /// door schedule on both.
    fn house() -> House {
        let mut s = Session::new();
        let one = *s.model.elements.iter().find(|(_, e)| e.category() == "level").unwrap().0;
        let two = s.model.elements.iter().filter(|(id, e)| e.category() == "level" && **id != one).map(|(id, _)| *id).next().unwrap_or(0);
        let two = if two == 0 { id(&run(&mut s, "level", json!({"name": "Level 2", "elevation": 3000}))) } else { two };
        let mut doors = Vec::new();
        for level in [one, two] {
            let wall = run(&mut s, "wall", json!({"points": [[0, 0], [10000, 0]], "level": level, "height": 2900}));
            for x in [2000, 8000] {
                doors.push(id(&run(&mut s, "door", json!({"wall": id(&wall), "at": [x, 0], "width": 900, "height": 2100}))));
            }
        }
        let sheets = [id(&run(&mut s, "sheet", json!({"number": "A101"}))), id(&run(&mut s, "sheet", json!({"number": "A201"})))];
        let schedule = id(&run(
            &mut s,
            "schedule",
            json!({"name": "Doors", "category": "door", "fields": ["Mark", "Level", "Count"], "visible_in": "sheet"}),
        ));
        for (sheet, level) in sheets.into_iter().zip([one, two]) {
            run(&mut s, "place", json!({"sheet": sheet, "view": level, "at": [200, 200]}));
            run(&mut s, "place", json!({"sheet": sheet, "view": schedule, "at": [500, 200]}));
        }
        House { s, levels: [one, two], sheets, doors: doors.try_into().unwrap(), schedule }
    }

    #[test]
    fn each_sheet_lists_its_own_floors_doors() {
        let House { mut s, sheets: [a, b], doors: [d1, d2, d3, d4], .. } = house();
        assert_eq!(doors(&mut s, json!(a)), [d1, d2]);
        assert_eq!(doors(&mut s, json!(b)), [d3, d4]);
        assert_eq!(doors(&mut s, Value::Null), [d1, d2, d3, d4], "opened by itself, all of them");
        assert_eq!(doors(&mut s, json!("A201")), [d3, d4], "a sheet by its number");
    }

    #[test]
    fn a_door_in_a_two_story_wall_shows_on_its_own_floor_only() {
        let mut s = Session::new();
        let one = *s.model.elements.iter().find(|(_, e)| e.category() == "level").unwrap().0;
        let wall = id(&run(&mut s, "wall", json!({"points": [[0, 0], [10000, 0]], "level": one, "height": 6000})));
        let low = id(&run(&mut s, "window", json!({"wall": wall, "at": [2000, 0], "width": 900, "height": 1200, "sill": 900})));
        let high = id(&run(&mut s, "window", json!({"wall": wall, "at": [5000, 0], "width": 900, "height": 1200, "sill": 3900})));
        run(&mut s, "schedule", json!({"name": "Windows", "category": "window", "fields": ["Mark"], "visible_in": [one]}));
        assert_eq!(listed(&mut s, "Windows", Value::Null), [low], "not {high}, whose wall the plan cuts too");
        // A door stands right on its level, where the plan below ends.
        let below = id(&run(&mut s, "door", json!({"wall": wall, "at": [7000, 0], "level": one})));
        let two = *s.model.elements.iter().filter(|(_, e)| e.category() == "level").nth(1).unwrap().0;
        let above = id(&run(&mut s, "door", json!({"wall": wall, "at": [8500, 0], "level": two})));
        run(&mut s, "schedule", json!({"name": "Doors", "category": "door", "fields": ["Mark"], "visible_in": [one]}));
        assert_eq!(listed(&mut s, "Doors", Value::Null), [below], "not {above}");
    }

    #[test]
    fn a_crop_keeps_what_any_part_of_is_inside() {
        let House { mut s, levels: [one, _], sheets: [a, _], doors: [d1, d2, ..], .. } = house();
        run(&mut s, "crop", json!({"view": one, "region": [[-1000, -1000], [5000, 1000]]}));
        assert_eq!(doors(&mut s, json!(a)), [d1]);
        run(&mut s, "crop", json!({"view": one, "region": [[-1000, -1000], [8000, 1000]]}));
        assert_eq!(doors(&mut s, json!(a)), [d1, d2], "the line crosses the second");
        run(&mut s, "crop", json!({"view": one, "region": null}));
        assert_eq!(doors(&mut s, json!(a)), [d1, d2]);
    }

    #[test]
    fn what_a_plan_hides_is_not_listed_and_an_empty_one_says_so() {
        let House { mut s, levels: [one, _], sheets: [a, b], doors: [d1, d2, d3, d4], .. } = house();
        run(&mut s, "graphics", json!({"view": one, "hide_elements": [d1]}));
        assert_eq!(doors(&mut s, json!(a)), [d2]);
        run(&mut s, "graphics", json!({"view": one, "hide": ["door"]}));
        let t = run(&mut s, "schedule", json!({"name": "Doors", "sheet": a}));
        assert_eq!(t["rows"], json!([]));
        assert!(t["warnings"][0].as_str().unwrap().contains("no plan on this sheet shows any of it"), "{t}");
        assert_eq!(doors(&mut s, json!(b)), [d3, d4], "the other floor's is its own");
        let drawn = run(&mut s, "render", json!({"view": a}));
        assert!(drawn["notes"].to_string().contains("no plan on this sheet"), "{}", drawn["notes"]);
    }

    #[test]
    fn a_phase_not_built_yet_is_not_listed() {
        let House { mut s, levels: [one, _], sheets: [a, _], doors: [d1, d2, ..], .. } = house();
        let phase = s.model.phases.last().unwrap().clone();
        run(&mut s, "modify", json!({"id": d1, "params": {"Phase Demolished": phase}}));
        let all = doors(&mut s, json!(a));
        let filter = run(&mut s, "graphics", json!({"view": one, "phase_filter": "Show Complete"}));
        assert!(doors(&mut s, json!(a)).contains(&d2), "{all:?} {filter}");
        assert!(!doors(&mut s, json!(a)).contains(&d1));
    }

    #[test]
    fn two_plans_of_one_floor_list_a_door_once() {
        let House { mut s, levels: [one, _], sheets: [a, _], doors: [d1, d2, ..], .. } = house();
        let copy = id(&run(&mut s, "duplicate_view", json!({"view": one, "name": "Level 1 again"})));
        run(&mut s, "place", json!({"sheet": a, "view": copy, "at": [200, 400]}));
        assert_eq!(doors(&mut s, json!(a)), [d1, d2]);
        let t = run(&mut s, "schedule", json!({"name": "Doors", "sheet": a, "fields": ["Mark", {"name": "Count", "total": true}]}));
        assert_eq!(t["totals"][1], json!(2.0), "{t}");
    }

    /// The plan itself is the judge: what its drawing leaves ink of, of each kind, is what a schedule of that kind lists.
    #[test]
    fn a_whole_house_lists_what_its_plans_draw() {
        let mut s = Session::new();
        s.script(bimcraft_core::sample::SAMPLE).unwrap();
        let plans: Vec<Id> =
            s.model.elements.iter().filter(|(_, e)| matches!(e.category(), "level" | "planview")).map(|(id, _)| *id).collect();
        let mut seen = 0;
        for cut in [None, Some(300), Some(2600)] {
            for &plan in &plans {
                if let Some(cut) = cut {
                    run(&mut s, "graphics", json!({"view": plan, "view_range": {"cut": cut, "top": 2700}}));
                }
                let drawn: std::collections::BTreeSet<Id> =
                    bimcraft_core::render::plan(&s.model, plan, 1600, 1200).owners.into_iter().flatten().collect();
                for cat in ["wall", "door", "window", "floor", "roof", "column", "component", "stair", "railing", "room", "beam", "ceiling"]
                {
                    let t =
                        run(&mut s, "schedule", json!({"name": format!("{cat} {plan} {cut:?}"), "category": cat, "visible_in": [plan]}));
                    let mut listed: Vec<Id> = t["elements"].as_array().unwrap().iter().map(|r| r[0].as_u64().unwrap()).collect();
                    listed.sort_unstable();
                    let of: Vec<Id> =
                        drawn.iter().copied().filter(|id| s.model.elements.get(*id).is_some_and(|e| e.category() == cat)).collect();
                    assert_eq!(listed, of, "{cat} in plan {plan} cut at {cut:?}");
                    seen += of.len();
                }
            }
        }
        assert!(seen > 100, "{seen}");
    }

    #[test]
    fn a_tables_cell_on_a_sheet_reads_the_schedule_as_that_sheet_has_it() {
        let House { mut s, sheets: [a, _], levels: [one, _], .. } = house();
        run(&mut s, "schedule", json!({"name": "Doors", "fields": ["Mark", "Count"]}));
        run(&mut s, "crop", json!({"view": one, "region": [[-1000, -1000], [5000, 1000]]}));
        let t = run(
            &mut s,
            "table",
            json!({"sheet": a, "at": [20, 100], "columns": [{"heading": "Doors", "width": 30}],
                   "rows": [[{"source": {"schedule": "Doors", "field": "Count", "total": true}}]]}),
        );
        let shown = run(&mut s, "refresh_table", json!({"id": id(&t)}));
        assert!(shown.to_string().contains("\"1\""), "{shown}");
    }

    #[test]
    fn rooms_by_their_area_not_their_label() {
        let mut s = Session::new();
        let one = *s.model.elements.iter().find(|(_, e)| e.category() == "level").unwrap().0;
        run(&mut s, "wall", json!({"points": [[0, 0], [10000, 0], [10000, 4000], [0, 4000]], "closed": true}));
        run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 4000]]}));
        let west = id(&run(&mut s, "room", json!({"point": [2000, 2000], "name": "West"})));
        let east = id(&run(&mut s, "room", json!({"point": [8000, 2000], "name": "East"})));
        run(&mut s, "schedule", json!({"name": "Rooms", "category": "room", "fields": ["Name", "Area"], "visible_in": [one]}));
        // The east room's label is outside, and a meter of the room inside.
        run(&mut s, "crop", json!({"view": one, "region": [[-1000, -1000], [5000, 5000]]}));
        assert_eq!(listed(&mut s, "Rooms", Value::Null), [west, east]);
        run(&mut s, "crop", json!({"view": one, "region": [[-1000, -1000], [3000, 5000]]}));
        assert_eq!(listed(&mut s, "Rooms", Value::Null), [west]);
    }

    #[test]
    fn named_plans_list_the_same_anywhere_and_a_plan_deleted_is_forgotten() {
        let House { mut s, levels: [one, two], sheets: [a, b], doors: [d1, d2, d3, d4], schedule } = house();
        run(&mut s, "schedule", json!({"name": "Doors", "visible_in": [one, two]}));
        for on in [Value::Null, json!(a), json!(b)] {
            assert_eq!(doors(&mut s, on), [d1, d2, d3, d4]);
        }
        let copy = id(&run(&mut s, "duplicate_view", json!({"view": one, "name": "Level 1 again"})));
        run(&mut s, "schedule", json!({"name": "Doors", "visible_in": [copy]}));
        assert_eq!(doors(&mut s, json!(b)), [d1, d2]);
        run(&mut s, "delete", json!({"ids": [copy]}));
        assert!(s.model.elements.contains_key(schedule));
        let t = run(&mut s, "schedule", json!({"name": "Doors"}));
        assert_eq!(t["rows"], json!([]), "never everything, unasked");
        assert!(t["warnings"][0].as_str().unwrap().contains("they show none of it"), "{t}");
        run(&mut s, "schedule", json!({"name": "Doors", "visible_in": null}));
        assert_eq!(doors(&mut s, Value::Null).len(), 4);
    }

    #[test]
    fn a_file_is_what_the_sheet_has_and_the_rule_is_kept_in_the_project() {
        let House { mut s, sheets: [a, _], .. } = house();
        let dir = std::env::temp_dir().join(format!("bimcraft-visible-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let csv = dir.join("doors.csv");
        run(&mut s, "schedule", json!({"name": "Doors", "sheet": a, "path": csv}));
        assert_eq!(std::fs::read_to_string(&csv).unwrap().lines().count(), 3, "a heading and two doors");
        let file = dir.join("house.bimc");
        run(&mut s, "save", json!({"path": file}));
        let mut back = Session::new();
        run(&mut back, "open", json!({"path": file}));
        assert_eq!(doors(&mut back, json!(a)).len(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_makes_no_sense_is_refused_in_words() {
        let House { mut s, sheets: [a, _], doors: [d1, ..], levels: [one, _], .. } = house();
        for (given, says) in [
            (json!("sheets"), "a list of plans' ids"),
            (json!([]), "a list of plans' ids"),
            (json!([d1]), "isn't a plan"),
            (json!([a]), "isn't a plan"),
            (json!([one, one]), "twice"),
            (json!([999]), "no element"),
            (json!(7), "a list of plans' ids"),
        ] {
            let e = s.execute("schedule", &json!({"name": "Doors", "visible_in": given})).unwrap_err();
            assert!(e.contains(says), "{given}: {e}");
        }
        let e = s.execute("schedule", &json!({"name": "Doors", "sheet": d1})).unwrap_err();
        assert!(e.contains("sheet"), "{e}");
        let e = s.execute("schedule", &json!({"name": "Floors", "category": "level", "visible_in": "sheet"})).unwrap_err();
        assert!(e.contains("a plan shows no levels"), "{e}");
    }

    /// What listing by a plan costs on a storey of the tower beside drawing that plan. It times, it doesn't check; run it with
    /// `--ignored --nocapture`.
    #[test]
    #[ignore = "a timing"]
    fn what_a_plan_shows_costs_about_what_drawing_it_does() {
        use std::time::Instant;
        let mut s = Session::new();
        run(&mut s, "tower", json!({"storeys": 5}));
        let level = *s.model.elements.iter().find(|(_, e)| e.category() == "level").unwrap().0;
        let timed = |what: &str, f: &mut dyn FnMut()| {
            let t = Instant::now();
            f();
            println!("{what}: {:?}", t.elapsed());
        };
        println!("{} elements", s.model.elements.len());
        timed("the plan drawn", &mut || drop(bimcraft_core::render::plan(&s.model, level, 1600, 1200)));
        timed("the plan drawn again", &mut || drop(bimcraft_core::render::plan(&s.model, level, 1600, 1200)));
        for (name, shown) in [("All", json!(null)), ("Shown", json!([level])), ("Shown too", json!([level]))] {
            timed(name, &mut || {
                run(&mut s, "schedule", json!({"name": name, "category": "door", "fields": ["Mark", "Count"], "visible_in": shown}));
            });
        }
        timed("Shown, read again", &mut || drop(run(&mut s, "schedule", json!({"name": "Shown"}))));
    }
}
