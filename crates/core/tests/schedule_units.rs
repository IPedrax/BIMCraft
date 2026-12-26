//! A schedule's numbers: areas as they are and not to the nearest 0.01 m², and files in the project's units.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::model::Schedule;
    use bimcraft_core::schedule::{self, Calculate};
    use serde_json::{Value, json};

    const FOOT: f64 = 304.8;

    fn run(s: &mut Session, command: &str, params: Value) -> Value {
        s.execute(command, &params).unwrap_or_else(|e| panic!("{command} {params}: {e}"))
    }

    /// A property of `w` by `d` feet, an area with nothing round it to reckon with, in a project of feet and inches.
    fn lot(w: f64, d: f64) -> Session {
        let mut s = Session::new();
        run(&mut s, "units", json!({"length": "ft-in"}));
        property(&mut s, "Lot", 0.0, w, d);
        s
    }

    fn property(s: &mut Session, name: &str, x: f64, w: f64, d: f64) {
        let p = |a: f64, b: f64| json!([a * FOOT, b * FOOT]);
        run(s, "mass", json!({"name": name, "boundary": [p(x, 0.0), p(x + w, 0.0), p(x + w, d), p(x, d)], "height": 3000}));
    }

    fn file(s: &mut Session, name: &str, more: Value) -> String {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("table.csv");
        let mut p = json!({"name": name, "path": path});
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        run(s, "schedule", p);
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn four_hundred_and_fifty_square_feet_is_that_and_no_hair_more() {
        let mut s = lot(15.0, 30.0);
        let t = run(&mut s, "schedule", json!({"name": "A", "category": "mass", "fields": ["Name", {"name": "Area", "total": true}]}));
        assert_eq!(t["rows"], json!([["Lot", 41.806368]]));
        assert_eq!(file(&mut s, "A", json!({})), "Name,Area (ft²)\nLot,450.0\n,450.0\n");
        // An element's own area is told as it was.
        let e = run(&mut s, "elements", json!({"category": "mass"}))["elements"][0].clone();
        assert_eq!(e["area_m2"], 41.81);
        assert!(e.get("exact").is_none(), "{e}");
    }

    #[test]
    fn a_formula_there_is_reads_what_it_read() {
        let mut s = lot(15.0, 30.0);
        let old = |s: &mut Session, more: Value| {
            let fields = json!([{"name": "Name"}, {"name": "Area"}, {"name": "Tenth", "formula": "Area / 10"}]);
            let mut sc: Schedule = serde_json::from_value(json!({"name": "", "of": "mass", "fields": fields})).unwrap();
            if more == "shown" {
                sc.calculate = Calculate::Shown;
            }
            schedule::table(&s.model, &sc).unwrap().rows
        };
        // As main worked it out, whether or not the schedule now adds up what it shows.
        assert_eq!(old(&mut s, json!("exact"))[0][2], 4.181);
        assert_eq!(old(&mut s, json!("shown"))[0][2], 4.181);
    }

    #[test]
    fn an_older_formula_that_reads_an_area_in_metres_is_warned_of_in_a_project_of_feet() {
        let mut s = lot(15.0, 30.0);
        let fields = json!([
            {"name": "Area"}, {"name": "Count"},
            {"name": "People", "formula": "roundup(Area / 150)"}, {"name": "Pairs", "formula": "Count * 2"},
        ]);
        let mut sc: Schedule = serde_json::from_value(json!({"name": "Old", "of": "mass", "fields": fields})).unwrap();
        let told = schedule::older_formulas(&s.model, &sc);
        assert!(told.len() == 1 && told[0].contains("`People`") && told[0].contains("ft²"), "{told:?}");
        sc.fields[2].units = Some(schedule::reckon::FormulaUnits::of(&s.model));
        assert!(schedule::older_formulas(&s.model, &sc).is_empty());
        sc.fields[2].units = None;
        run(&mut s, "units", json!({"length": "mm"}));
        assert!(schedule::older_formulas(&s.model, &sc).is_empty());
        // The command writes a new one in the project's units, and has nothing to warn of.
        run(&mut s, "units", json!({"length": "ft-in"}));
        let t = run(
            &mut s,
            "schedule",
            json!({"name": "New", "category": "mass", "fields": ["Area", {"name": "People", "formula": "roundup(Area / 150)"}]}),
        );
        assert!(t.get("warnings").is_none(), "{t}");
        assert_eq!(t["rows"][0][1], 3.0);
    }

    #[test]
    fn a_file_is_in_the_projects_units_with_the_unit_in_the_heading_or_metric_when_asked() {
        let mut s = lot(10.0, 10.0);
        run(&mut s, "wall", json!({"level": "Level 1", "points": [[0.0, 0.0], [12.0 * FOOT, 0.0]], "height": 9.5 * FOOT}));
        run(&mut s, "schedule", json!({"name": "W", "category": "wall", "fields": ["Length", "Height", "Area"]}));
        assert_eq!(file(&mut s, "W", json!({})), "Length (ft),Height (ft),Area (ft²)\n12.0,9.5,114.0\n");
        assert_eq!(file(&mut s, "W", json!({"units": "metric"})), "Length,Height,Area (m²)\n3657.6,2895.6,10.59094656\n");
        assert!(s.execute("schedule", &json!({"name": "W", "units": "furlongs"})).is_err());
        // An area and a length counted in units of their own.
        run(&mut s, "units", json!({"length": "in"}));
        assert_eq!(file(&mut s, "W", json!({})), "Length (in),Height (in),Area (ft²)\n144.0,114.0,114.0\n");
        run(&mut s, "units", json!({"length": "mm"}));
        assert!(file(&mut s, "W", json!({})).starts_with("Length (mm),Height (mm),Area (m²)\n3658.0,2896.0,10.59\n"));
    }

    #[test]
    fn two_areas_alike_to_the_hundredth_group_as_one() {
        let mut s = lot(10.0, 10.0);
        property(&mut s, "Lot", 50.0, 10.0, 10.0001);
        let t = run(
            &mut s,
            "schedule",
            json!({"name": "A", "category": "mass", "fields": ["Area", "Count"], "sort": ["Area"], "grouped": true}),
        );
        assert_eq!(t["rows"].as_array().unwrap().len(), 1, "{t}");
        assert!(t["rows"][0][0].is_number() && t["rows"][0][1] == 2.0, "{t}");
    }

    #[test]
    fn two_widths_alike_to_a_tenth_of_a_millimetre_group_as_one() {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [9000, 0]]}));
        for (name, width, x) in [("A", 914.4, 1500), ("B", 914.3999, 4500), ("C", 914.9, 7500)] {
            run(&mut s, "type", json!({"category": "window", "name": name, "width": width, "height": 1200}));
            run(&mut s, "window", json!({"at": [x, 0], "type": name}));
        }
        let by_width = json!({"name": "Sizes", "category": "window", "fields": ["Width", "Count"], "sort": ["Width"], "grouped": true});
        let rows = run(&mut s, "schedule", by_width)["rows"].clone();
        let counts: Vec<&Value> = rows.as_array().unwrap().iter().map(|r| &r[1]).collect();
        assert_eq!(counts, [&json!(2.0), &json!(1.0)], "{rows}");
        assert!(rows[0][0].is_number(), "one size, not several: {rows}");
    }

    /// The one row's cells of a schedule of masses with a calculated field after its area.
    fn reckoned(s: &mut Session, name: &str, formula: &str, more: Value) -> Value {
        let mut f = json!({"name": "X", "formula": formula});
        f.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        run(s, "schedule", json!({"name": name, "category": "mass", "fields": ["Area", f]}))["rows"][0][1].clone()
    }

    #[test]
    fn people_are_counted_by_the_square_feet_a_feet_project_shows() {
        let mut s = lot(20.0, 30.0);
        property(&mut s, "Hall", 100.0, 20.0, 30.0);
        assert_eq!(reckoned(&mut s, "O", "roundup(Area / 150)", json!({})), 4.0);
        assert_eq!(reckoned(&mut s, "C", "Area / 15", json!({"total": true})), 40.0);
        let t = run(&mut s, "schedule", json!({"name": "C"}));
        assert_eq!(t["totals"][1], 80.0);
        // Whole at the edge: 450 sq ft at 150 each is 3.
        let mut s = lot(15.0, 30.0);
        assert_eq!(reckoned(&mut s, "O", "roundup(Area / 150)", json!({})), 3.0);
        // The project's units change; what the formula was written in doesn't.
        run(&mut s, "units", json!({"length": "mm"}));
        assert_eq!(run(&mut s, "schedule", json!({"name": "O"}))["rows"][0][1], 3.0);
        // Changed there, it counts in square metres: 41.81 of them at 15 each.
        assert_eq!(reckoned(&mut s, "O", "roundup(Area / 15)", json!({})), 3.0);
        let tenth = reckoned(&mut s, "O", "Area / 10", json!({})).as_f64().unwrap();
        assert!((tenth - 4.181).abs() < 1e-9, "the area as shown, 41.81: {tenth}");
    }

    #[test]
    fn lengths_multiply_to_areas_and_add_only_to_lengths() {
        let mut s = lot(10.0, 10.0);
        run(&mut s, "wall", json!({"level": "Level 1", "points": [[0.0, 0.0], [12.0 * FOOT, 0.0]], "height": 9.5 * FOOT}));
        let fields = json!(["Length", {"name": "Face", "formula": "Length * Height", "kind": "area"}, {"name": "SF", "formula": "Length * Height"},
            {"name": "Longer", "formula": "Length + 2", "kind": "length"}]);
        let t = run(&mut s, "schedule", json!({"name": "W", "category": "wall", "fields": fields}));
        assert_eq!(t["rows"][0][2], 114.0);
        assert_eq!(t["rows"][0][3], 14.0 * FOOT);
        assert!((t["rows"][0][1].as_f64().unwrap() - 114.0 * 0.092_903_04).abs() < 1e-8);
        for (formula, kind, why) in [
            ("Length + Area", "number", "a length and an area"),
            ("Length * Height", "length", "comes to an area, and the field is a length"),
            ("1 / Length", "number", "divide or multiply"),
        ] {
            let bad = json!({"name": "W", "fields": ["Length", {"name": "X", "formula": formula, "kind": kind}]});
            let e = s.execute("schedule", &bad).unwrap_err();
            assert!(e.contains(why), "{e}");
        }
        // Units there aren't, and units on a field with no formula.
        for units in [json!({"length": "furlong", "area": "m2", "volume": "m3"}), json!("ft")] {
            let bad = json!({"name": "W", "fields": [{"name": "X", "formula": "Length", "units": units}]});
            assert!(s.execute("schedule", &bad).is_err());
        }
        let feet = json!({"length": "ft", "area": "ft2", "volume": "ft3"});
        assert!(s.execute("schedule", &json!({"name": "W", "fields": [{"name": "Length", "units": feet}]})).is_err());
        // Nothing to divide by: an empty cell.
        let t = run(&mut s, "schedule", json!({"name": "W", "fields": ["Length", {"name": "X", "formula": "Length / (Height - Height)"}]}));
        assert_eq!(t["rows"][0][1], Value::Null);
    }

    #[test]
    fn a_total_is_the_sum_of_the_cells_shown_unless_asked_for_the_exact() {
        let mut s = lot(100.4, 1.0);
        property(&mut s, "Two", 200.0, 100.4, 1.0);
        property(&mut s, "Three", 400.0, 100.4, 1.0);
        let whole = json!({"decimals": 0});
        let fields = json!([{"name": "Area", "total": true, "format": whole}, {"name": "X", "formula": "Area * 1", "total": true}]);
        let square_feet = |v: &Value| (v.as_f64().unwrap() / 0.092_903_04 * 1e4).round() / 1e4;
        let t = run(&mut s, "schedule", json!({"name": "A", "category": "mass", "fields": fields}));
        assert_eq!((square_feet(&t["totals"][0]), t["totals"][1].clone()), (300.0, json!(300.0)));
        let t = run(&mut s, "schedule", json!({"name": "A", "calculate": "exact"}));
        assert_eq!((square_feet(&t["totals"][0]), t["totals"][1].clone()), (301.2, json!(301.2)));
        assert!(s.execute("schedule", &json!({"name": "A", "calculate": "guess"})).is_err());
    }

    #[test]
    fn grouped_rows_and_listed_ones_have_one_total() {
        // Three of 450.4 square feet, each shown as 450.
        let mut s = lot(15.0, 450.4 / 15.0);
        property(&mut s, "Lot", 40.0, 15.0, 450.4 / 15.0);
        property(&mut s, "Lot", 80.0, 15.0, 450.4 / 15.0);
        let fields = json!([{"name": "Name"}, {"name": "Area", "total": true, "format": {"decimals": 0}}]);
        let total = |s: &mut Session, grouped: bool| {
            run(s, "schedule", json!({"name": "A", "category": "mass", "fields": fields, "sort": ["Name"], "grouped": grouped}));
            file(s, "A", json!({})).lines().last().unwrap().to_string()
        };
        let listed = total(&mut s, false);
        assert_eq!(listed, total(&mut s, true));
        assert_eq!(listed, ",1350.0", "what the rows add to, not the exact 1351");
    }

    #[test]
    fn a_size_in_small_inches_is_reckoned_to_the_fraction_it_shows() {
        let mut s = Session::new();
        run(&mut s, "units", json!({"length": "ft-in"}));
        run(&mut s, "wall", json!({"points": [[0, 0], [9000, 0]]}));
        run(&mut s, "door", json!({"at": [2000, 0], "type": "Single 900 x 2100"}));
        let of = |s: &mut Session, format: Value| {
            let fields = json!([{"name": "Height", "format": format, "total": true}]);
            let t = run(s, "schedule", json!({"name": "Sizes", "category": "door", "fields": fields}));
            // The cell keeps the size itself.
            assert_eq!(t["rows"][0][0], 2100.0);
            t["totals"][0].as_f64().unwrap() / 25.4
        };
        // 82.677 inches: 43/64 in a size's own 64ths, 11/16 in the project's 16ths.
        assert!((of(&mut s, json!({"feet_inches": true})) - (82.0 + 43.0 / 64.0)).abs() < 1e-3);
        assert!((of(&mut s, json!({})) - (82.0 + 11.0 / 16.0)).abs() < 1e-3);
    }

    #[test]
    fn a_formula_keeps_its_units_through_a_file_and_an_older_one_has_none() {
        let mut s = lot(20.0, 30.0);
        assert_eq!(reckoned(&mut s, "O", "roundup(Area / 150)", json!({})), 4.0);
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("lot.bimc");
        run(&mut s, "save", json!({"path": path}));
        run(&mut s, "open", json!({"path": path}));
        let t = run(&mut s, "schedule", json!({"name": "O", "sort": ["Area"]}));
        assert_eq!(t["rows"][0][1], 4.0);
        // The same fields given back, as the desktop does to change another of them, change no formula's units.
        run(&mut s, "units", json!({"length": "mm"}));
        let sc = run(&mut s, "elements", json!({"category": "schedules"}))["elements"][0].clone();
        assert_eq!(sc["fields"][1]["units"], json!({"length": "ft", "area": "ft2", "volume": "ft3"}));
        assert_eq!(run(&mut s, "schedule", json!({"name": "O", "fields": sc["fields"]}))["rows"][0][1], 4.0);
    }
}
