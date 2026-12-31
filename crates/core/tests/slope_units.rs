//! Slopes in the unit Project Units shows them in, in tags and schedules.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::schedule::{self, Show};
    use serde_json::{Value, json};

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
    }

    fn id(v: &Value) -> u64 {
        v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
    }

    fn read(s: &Session, id: u64, field: &str) -> Option<String> {
        schedule::field_text(&s.model, id, field)
    }
    /// A roof's Slope in a tag and in a schedule, in the unit Project Units shows slopes in.
    #[test]
    fn a_roofs_slope_is_tagged_and_scheduled_in_the_projects_unit() {
        let mut s = Session::new();
        let slope = 35f64.atan2(100.0).to_degrees();
        let boundary = json!([[0, 0], [8000, 0], [8000, 6000], [0, 6000]]);
        let roof = id(&run(&mut s, "roof", json!({"boundary": boundary, "slope": slope})));
        run(&mut s, "roof", json!({"boundary": [[20000, 0], [28000, 0], [28000, 6000], [20000, 6000]], "slope": 45}));
        let fields = json!({"name": "Roofs", "of": "roof", "fields": [{"name": "Slope"}], "sort": [{"field": "Slope", "header": true}], "grouped": false});
        let sc: bimcraft_core::model::Schedule = serde_json::from_value(fields).unwrap();
        // What its cells and its groups' headings say, as on a sheet, and the numbers under them, which the unit leaves alone.
        let table = |s: &Session| {
            let (m, t) = (&s.model, schedule::table_kept(&s.model, None, &sc).unwrap());
            let show =
                Show { units: m.units, display: &m.display, decimals: m.decimals, show_units: true, signs: None, rounding: m.rounding };
            let (c, kept) = (&t.columns[0], t.rows.iter().map(|r| r[0].as_f64().unwrap()).collect::<Vec<_>>());
            assert!((kept[0] - slope).abs() < 1e-9 && kept[1] == 45.0, "{kept:?}");
            let cells: Vec<String> =
                t.rows.iter().map(|r| schedule::shown_formatted(show.clone(), c.kind, c.format.as_ref(), &r[0])).collect();
            (cells, t.bands.iter().map(|b| schedule::groups::said(m, b)).collect::<Vec<_>>())
        };
        assert_eq!(table(&s).0, ["19.29", "45"]);
        assert_eq!(read(&s, roof, "Slope").as_deref(), Some("19.29"));
        run(&mut s, "units", json!({"slope": "percent"}));
        let (cells, heads) = table(&s);
        assert_eq!(cells, ["35%", "100%"]);
        assert!(heads[0].ends_with("35%") && heads[1].ends_with("100%"), "{heads:?}");
        assert_eq!(read(&s, roof, "Slope").as_deref(), Some("35%"));
        run(&mut s, "units", json!({"slope": "deg"}));
        assert_eq!(table(&s).0, ["19.29°", "45°"]);
        assert_eq!(read(&s, roof, "Slope").as_deref(), Some("19.29°"));
    }

    /// In a file for a spreadsheet the numbers are those shown and the heading says their unit; a file with it reads back.
    #[test]
    fn a_schedules_file_has_its_slopes_as_shown_and_reads_back() {
        let mut s = Session::new();
        run(&mut s, "roof", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 45}));
        run(&mut s, "ramp", json!({"start": [0, 9000], "end": [6000, 9000], "width": 1200}));
        run(&mut s, "units", json!({"slope": "percent"}));
        let folder = std::env::temp_dir().join(format!("bimcraft-slopes-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for (of, unit, line) in [("roofs", "percent", "Slope (%)"), ("ramps", "deg", "Slope (°)")] {
            run(&mut s, "units", json!({"slope": unit}));
            run(&mut s, "schedule", json!({"category": of, "fields": ["Slope", "Mark", "Comments"], "name": of}));
            let path = folder.join(format!("{of}.csv"));
            run(&mut s, "schedule_export", json!({"path": path, "schedules": [of]}));
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(text.contains(line), "{text}");
            assert!(of != "roofs" || text.contains(",100,"), "{text}");
            let back = run(&mut s, "schedule_import", json!({"path": path, "schedule": of}));
            assert!(!back.to_string().contains("isn't the schedule's"), "{back}");
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// A rule and a group's look say slopes as the model keeps them: they hold on the same roofs whatever unit shows them.
    #[test]
    fn looks_by_slope_stay_on_the_same_roofs_whatever_the_unit() {
        use bimcraft_core::schedule::overrides::{Dress, On};
        let mut s = Session::new();
        for (x, slope) in [(0, 20), (20000, 45)] {
            let boundary = json!([[x, 0], [x + 8000, 0], [x + 8000, 6000], [x, 6000]]);
            run(&mut s, "roof", json!({"boundary": boundary, "slope": slope}));
        }
        let of = json!({"name": "", "of": "roof", "fields": [{"name": "Slope"}, {"name": "Area"}], "sort": [{"field": "Slope"}], "grouped": true,
            "conditional": [{"field": "Slope", "op": "greater", "value": 30, "bold": true}],
            "overrides": [{"group": [45], "background": [255, 0, 0]}]});
        let sc: bimcraft_core::model::Schedule = serde_json::from_value(of).unwrap();
        for unit in [None, Some("percent"), Some("deg")] {
            if let Some(unit) = unit {
                run(&mut s, "units", json!({"slope": unit}));
            }
            let t = schedule::table(&s.model, &sc).unwrap();
            let dress = Dress::of(&s.model, &sc, On::Sheet);
            let looks: Vec<_> = t.rows.iter().enumerate().map(|(j, r)| dress.row(&t, j, r).swap_remove(0)).collect();
            assert_eq!(looks.iter().map(|l| l.bold).collect::<Vec<_>>(), [false, true], "{unit:?}: 20° is 36%, still under 30°");
            assert_eq!(looks.iter().map(|l| l.background.is_some()).collect::<Vec<_>>(), [false, true], "{unit:?}");
        }
    }
}
