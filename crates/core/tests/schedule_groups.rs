//! Groups' headings and footers, through the `schedule` command: where they stand, what they say and add up.

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use bimcraft_core::engine::Session;
    use bimcraft_core::model::Id;

    fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
    }

    /// Walls 1, 2 and 4 m long marked A, and one of 3 m marked B.
    fn walls() -> Session {
        let mut s = Session::new();
        run(&mut s, "parameter", json!({"name": "Mark", "kind": "text", "categories": ["wall"]}));
        for (i, (length, mark)) in [(1000.0, "A"), (2000.0, "A"), (3000.0, "B"), (4000.0, "A")].into_iter().enumerate() {
            let y = i as f64 * 1000.0;
            let id = run(&mut s, "wall", json!({"points": [[0.0, y], [length, y]]}))["ids"][0].as_u64().unwrap();
            run(&mut s, "modify", json!({"id": id, "params": {"Mark": mark}}));
        }
        s
    }

    fn schedule(s: &mut Session, sort: Value, more: Value) -> Value {
        let fields = json!(["Mark", "Type", {"name": "Length", "total": true}]);
        let mut p = json!({"name": "Walls", "category": "wall", "fields": fields, "sort": sort});
        for (k, v) in more.as_object().unwrap() {
            p[k] = v.clone();
        }
        run(s, "schedule", p)
    }

    /// (row it stands before, footer, what it says), each in turn.
    fn told(r: &Value) -> Vec<(u64, bool, String)> {
        let groups = r["groups"].as_array().cloned().unwrap_or_default();
        groups
            .iter()
            .map(|g| (g["before"].as_u64().unwrap(), g["footer"].as_bool().unwrap(), g["says"].as_str().unwrap().to_string()))
            .collect()
    }

    fn says(before: u64, footer: bool, text: &str) -> (u64, bool, String) {
        (before, footer, text.to_string())
    }

    #[test]
    fn each_group_opens_with_its_heading_and_closes_with_its_totals() {
        let mut s = walls();
        let sort = json!([{"field": "Mark", "header": true, "footer": true, "count": true}, "Length"]);
        let r = schedule(&mut s, sort, json!({}));
        assert_eq!(
            told(&r),
            [says(0, false, "A (3)"), says(3, true, "Total A (3)"), says(3, false, "B (1)"), says(4, true, "Total B (1)")]
        );
        assert_eq!(r["groups"][1]["totals"][2], json!(7000.0));
        assert_eq!(r["groups"][3]["totals"][2], json!(3000.0));
        assert_eq!(r["totals"][2], json!(10000.0));
        assert_eq!(r["rows"].as_array().unwrap().len(), 4, "the rows are the walls' alone");
        let plain = schedule(&mut s, json!(["Mark"]), json!({"name": "Plain", "grand_total": false}));
        assert!(plain.get("groups").is_none() && plain.get("totals").is_none());
    }

    #[test]
    fn a_count_column_says_a_footers_count_once() {
        let mut s = walls();
        let sort = json!([{"field": "Mark", "header": true, "footer": true, "count": true}]);
        let r = schedule(&mut s, sort.clone(), json!({"fields": ["Mark", "Count"]}));
        assert_eq!(told(&r), [says(0, false, "A (3)"), says(3, true, "Total A"), says(3, false, "B (1)"), says(4, true, "Total B")]);
        assert_eq!(r["groups"][1]["totals"][1], json!(3.0));
        let hidden = json!({"name": "Hidden", "fields": ["Mark", {"name": "Count", "hidden": true}]});
        assert_eq!(told(&schedule(&mut s, sort, hidden))[1], says(3, true, "Total A (3)"), "no column to read it in");
    }

    #[test]
    fn groups_nest_the_inner_closing_first() {
        let mut s = walls();
        let sort = json!([{"field": "Mark", "header": true, "footer": true}, {"field": "Length", "header": true, "footer": true}]);
        let r = schedule(&mut s, sort, json!({}));
        let first: Vec<_> = told(&r).into_iter().take(3).map(|(at, footer, _)| (at, footer)).collect();
        assert_eq!(first, [(0, false), (0, false), (1, true)], "A opens, then its first length; that closes after one wall");
        let last: Vec<_> = r["groups"].as_array().unwrap().iter().rev().take(2).map(|g| g["totals"][2].clone()).collect();
        assert_eq!(last, [json!(3000.0), json!(3000.0)]);
        assert_eq!(told(&r).last().unwrap().2, "Total B");
    }

    #[test]
    fn a_group_is_of_the_walls_and_not_of_the_rows_they_are_grouped_in() {
        let mut s = walls();
        let r = schedule(&mut s, json!([{"field": "Mark", "footer": true, "count": true}]), json!({"grouped": true}));
        assert_eq!(r["rows"].as_array().unwrap().len(), 2);
        assert_eq!(told(&r), [says(1, true, "Total A (3)"), says(2, true, "Total B (1)")]);
    }

    #[test]
    fn an_empty_value_and_a_number_say_what_they_are() {
        let mut s = walls();
        let id = run(&mut s, "wall", json!({"points": [[0, 9000], [1000, 9000]]}))["ids"][0].as_u64().unwrap();
        run(&mut s, "modify", json!({"id": id, "params": {"Mark": ""}}));
        let r = schedule(&mut s, json!([{"field": "Mark", "header": true}]), json!({}));
        assert!(told(&r).iter().any(|(_, _, says)| says == "Mark: none"), "{:?}", told(&r));
        let r = schedule(&mut s, json!([{"field": "Length", "header": true}]), json!({"name": "By length"}));
        assert_eq!(told(&r)[0].2, "Length: 1000 mm");
    }

    #[test]
    fn an_edit_moves_a_wall_from_group_to_group() {
        let mut s = walls();
        let sort = json!([{"field": "Mark", "header": true, "footer": true}]);
        let first = schedule(&mut s, sort, json!({}));
        let wall: Id = first["elements"][3][0].as_u64().unwrap();
        run(&mut s, "modify", json!({"id": wall, "params": {"Mark": "A"}}));
        let r = run(&mut s, "schedule", json!({"name": "Walls"}));
        assert_eq!(told(&r), [says(0, false, "A"), says(4, true, "Total A")]);
        assert_eq!(r["groups"][1]["totals"][2], json!(10000.0));
    }

    #[test]
    fn a_file_has_the_groups_between_its_rows_and_the_shared_headings_in_its_own() {
        let mut s = walls();
        let path = std::env::temp_dir().join(format!("bimcraft-groups-{}.csv", std::process::id()));
        let fields = json!([{"name": "Mark", "over": "Wall"}, {"name": "Length", "total": true, "over": "Wall"}]);
        let more = json!({"fields": fields, "path": path});
        schedule(&mut s, json!([{"field": "Mark", "header": true, "footer": true}, "Length"]), more);
        let csv = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).ok();
        let lines: Vec<&str> = csv.lines().collect();
        assert!(lines[0].starts_with("Wall Mark,Wall Length"), "{csv}");
        assert_eq!(
            lines.iter().map(|l| l.split(',').next().unwrap()).collect::<Vec<_>>()[1..],
            ["A", "A", "A", "A", "Total A", "B", "B", "Total B", ""]
        );
    }

    #[test]
    fn a_spreadsheet_has_the_groups_lines_and_reads_only_the_rows_between_them() {
        let mut s = walls();
        let sort = json!([{"field": "Mark", "header": true, "footer": true}, "Length"]);
        schedule(&mut s, sort, json!({}));
        let dir = tempfile::tempdir().unwrap();
        for file in ["walls.xlsx", "walls.csv"] {
            let path = dir.path().join(file);
            run(&mut s, "schedule_export", json!({"path": path, "schedules": ["Walls"]}));
            let out = run(&mut s, "schedule_import", json!({"path": path, "schedule": "Walls"}));
            for nothing in ["changed", "conflicts", "refused", "gone", "new_rows"] {
                assert_eq!(out[nothing], json!([]), "{file}: {out}");
            }
        }
        // `heading` and `total` key the groups' lines, `total` the grand total too: heading A, its three rows, its totals, and B's.
        let path = dir.path().join("walls.csv");
        let text = std::fs::read_to_string(&path).unwrap();
        let keys: Vec<&str> = text.lines().skip(1).filter_map(|l| l.split(',').next()).map(|k| if k.len() > 10 { "" } else { k }).collect();
        assert_eq!(keys, ["heading", "", "", "", "total", "heading", "", "total", "total"], "{text}");
        // Every line of A typed over: what its three walls say is read, and what names their group isn't.
        std::fs::write(&path, text.replace(",A,", ",D,").replace(",Total B,", ",Total C,")).unwrap();
        let out = run(&mut s, "schedule_import", json!({"path": path, "schedule": "Walls"}));
        assert_eq!((out["changed"].as_array().unwrap().len(), &out["refused"]), (3, &json!([])), "{out}");
    }

    #[test]
    fn what_groups_nothing_is_refused() {
        let mut s = walls();
        let p = |sort: Value| json!({"name": "Walls", "category": "wall", "fields": ["Mark", "Length"], "sort": sort});
        assert!(s.execute("schedule", &p(json!([{"field": "Mark", "count": true}]))).is_err());
        let five: Vec<Value> =
            ["Mark", "Type", "Length", "Level", "Comments"].iter().map(|f| json!({"field": f, "header": true})).collect();
        let e = s.execute("schedule", &p(json!(five))).unwrap_err();
        assert!(e.contains("up to 4"), "{e}");
        for over in ["", "two\nlines"] {
            let p = json!({"name": "Walls", "category": "wall", "fields": [{"name": "Mark", "over": over}]});
            assert!(s.execute("schedule", &p).is_err(), "{over:?}");
        }
    }

    #[test]
    fn a_schedule_is_duplicated_with_all_it_is_and_on_no_sheet() {
        let mut s = walls();
        let first = schedule(&mut s, json!([{"field": "Mark", "header": true}]), json!({}));
        let copy = run(&mut s, "duplicate_view", json!({"view": first["id"]}));
        assert_eq!(copy["name"], "Walls Copy 1");
        let again = run(&mut s, "schedule", json!({"name": copy["name"]}));
        assert_eq!((&again["rows"], &again["groups"], &again["columns"]), (&first["rows"], &first["groups"], &first["columns"]));
        run(&mut s, "schedule", json!({"name": copy["name"], "sort": ["Length"]}));
        assert!(run(&mut s, "schedule", json!({"name": "Walls"})).get("groups").is_some(), "each is its own from then on");
        assert_eq!(run(&mut s, "duplicate_view", json!({"view": first["id"]}))["name"], "Walls Copy 2");
        assert!(s.execute("duplicate_view", &json!({"view": first["id"], "mode": "dependent"})).is_err());
        // One every project has, before anything of it was changed; and it is no less that one afterwards.
        let doors = run(&mut s, "duplicate_view", json!({"view": "Door Schedule"}));
        assert_eq!(doors["name"], "Door Schedule Copy 1");
        assert!(bimcraft_core::schedule::standard(&s.model, "door").0.is_none(), "the copy isn't taken for it");
    }
}
