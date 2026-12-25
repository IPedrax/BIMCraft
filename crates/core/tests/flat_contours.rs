//! Ground from flat contours: a survey's contours drawn at 0, given heights by lines across them.
//! The drawing is `tools/contours/flat_contours.py`'s: 160 m by 120 m, a hill and a hollow on a slope, 1 m apart, the main ones
//! every 5 m on a layer of their own and broken for their heights.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::geom::P2;
    use bimcraft_core::site::flat::guess;
    use bimcraft_core::site::ground::Ground;
    use serde_json::{Value, json};

    const MINOR: &str = "TOPO-CONTOUR-MINOR";
    const MAJOR: &str = "TOPO-CONTOUR-MAJOR";

    fn run(s: &mut Session, command: &str, params: Value) -> Value {
        s.execute(command, &params).unwrap_or_else(|e| panic!("{command}: {e}"))
    }

    /// The ground the drawing was made from, mm at mm.
    fn truth(p: P2) -> f64 {
        let (x, y) = (p.0 / 1000.0, p.1 / 1000.0);
        let hill = 9.0 * (-((x - 105.0).powi(2) / 700.0 + (y - 75.0).powi(2) / 420.0)).exp();
        let hollow = -5.0 * (-((x - 45.0).powi(2) / 300.0 + (y - 35.0).powi(2) / 260.0)).exp();
        (100.03 + 0.07 * x + 0.035 * y + hill + hollow) * 1000.0
    }

    fn sample() -> (Session, u64) {
        let mut s = Session::new();
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/flat-contours.dxf");
        let v = run(&mut s, "import_cad", json!({"path": path, "position": "origin"}));
        assert_eq!(v["unit"], json!("m"), "{v}");
        let id = v["id"].as_u64().unwrap();
        (s, id)
    }

    /// `more` over what every call here takes.
    fn ask(import: u64, lines: Value, more: Value) -> Value {
        let mut p = json!({"import": import, "interval": 1000, "layers": [MINOR], "major_layers": [MAJOR], "lines": lines});
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        p
    }

    /// Up the slope from the west to the hill's top, and from the hollow's rim to its bottom and out.
    fn lines() -> Value {
        json!([
            {"line": [[0, 75000], [105500, 75000]], "start": 103000},
            {"line": [[20000, 75000], [45000, 35000]], "start": 104000, "falls": true},
        ])
    }

    #[test]
    fn a_line_across_flat_contours_gives_each_its_height() {
        let (mut s, import) = sample();
        let v = run(&mut s, "flat_contours", ask(import, json!([]), json!({})));
        let contours = v["contours"].as_u64().unwrap();
        assert_eq!((&v["set"], v["unset"].as_u64()), (&json!(0), Some(contours)), "{v}");
        // The main contours, broken for their heights, are one contour each: 100 in the hollow, 105, 110,
        // 115 round the hill and 115 again in the north-east corner.
        assert_eq!(v["major"], json!(5), "{v}");
        let v = run(&mut s, "flat_contours", ask(import, lines(), json!({})));
        assert_eq!((&v["issue_count"], &v["shift"]), (&json!(0), &Value::Null), "{v}");
        let mains: Vec<f64> =
            v["heights"].as_array().unwrap().iter().filter(|h| h["major"] == json!(true)).map(|h| h["z"].as_f64().unwrap()).collect();
        assert!(mains.contains(&105000.0) && mains.contains(&110000.0) && mains.iter().all(|z| z % 5000.0 == 0.0), "{v}");
        assert!(v["set"].as_u64().unwrap() * 10 >= contours * 6, "{v}");
    }

    #[test]
    fn the_ground_made_of_them_is_the_ground_they_were_drawn_from() {
        let (mut s, import) = sample();
        let mut flat = ask(import, lines(), json!({"zero": 100000}));
        let (layers, _) = (flat["layers"].take(), flat.as_object_mut().unwrap().remove("import"));
        flat.as_object_mut().unwrap().remove("layers");
        let v = run(&mut s, "toposolid_import", json!({"import": import, "layers": layers, "flat": flat}));
        assert_eq!(v["flat"]["issue_count"], json!(0), "{v}");
        let ground = Ground::of(&s.model, None);
        for (x, y) in [(20.0, 75.0), (60.0, 75.0), (80.0, 75.0), (95.0, 70.0), (110.0, 80.0), (45.0, 50.0), (35.0, 35.0)] {
            let p = P2(x * 1000.0, y * 1000.0);
            let (is, was) = (ground.height(p).unwrap_or(f64::NAN), truth(p) - 100000.0);
            assert!((is - was).abs() < 700.0, "at {p:?} {is} is not {was}");
        }
        run(&mut s, "undo", json!({}));
        assert!(s.model.elements.values().all(|e| e.category() != "toposolid"));
    }

    #[test]
    fn a_wrong_start_and_a_contour_missed_are_said() {
        let (mut s, import) = sample();
        // Every height a metre high: the main contours tell.
        let v = run(&mut s, "flat_contours", ask(import, json!([{"line": [[0, 75000], [105500, 75000]], "start": 104000}]), json!({})));
        assert_eq!((&v["shift"], &v["issue_count"]), (&json!(-1000.0), &json!(1)), "{v}");
        assert!(v["issues"][0]["message"].as_str().unwrap().contains("every start may be 1 m off"), "{v}");
        // Two lines that disagree, and one that crosses nothing.
        let v = run(
            &mut s,
            "flat_contours",
            ask(
                import,
                json!([
                    {"line": [[0, 75000], [90000, 75000]], "start": 103000},
                    {"line": [[0, 78000], [90000, 78000]], "start": 107000},
                    {"line": [[-4000, 0], [-3000, 0]], "start": 107000},
                ]),
                json!({}),
            ),
        );
        let said: Vec<&str> = v["issues"].as_array().unwrap().iter().map(|i| i["message"].as_str().unwrap()).collect();
        assert!(said.iter().any(|m| m.starts_with("line 2 starts at 107 m on a contour another line has at 103 m")), "{said:?}");
        assert!(said.contains(&"line 3 crosses no contour"), "{said:?}");
    }

    #[test]
    fn a_line_over_a_top_comes_down_the_other_side() {
        let (mut s, import) = sample();
        let over = |to: f64| json!([{"line": [[60000, 75000], [to, 75000]], "start": 108000}]);
        let up = run(&mut s, "flat_contours", ask(import, over(105500.0), json!({})));
        let v = run(&mut s, "flat_contours", ask(import, over(125000.0), json!({})));
        assert_eq!((&v["issue_count"], &v["heights"][0]["z"]), (&json!(0), &json!(108000.0)), "{v}");
        let top = |v: &Value| v["heights"].as_array().unwrap().last().unwrap()["z"].clone();
        assert_eq!((top(&v), top(&up)), (json!(119000.0), json!(119000.0)));
    }

    #[test]
    fn a_contour_broken_for_its_height_is_one_only_within_the_gap() {
        let (mut s, import) = sample();
        let of =
            |s: &mut Session, gap: f64| run(s, "flat_contours", ask(import, json!([]), json!({"gap": gap})))["major"].as_u64().unwrap();
        let (joined, apart) = (of(&mut s, 5000.0), of(&mut s, 1000.0));
        assert_eq!(joined + 2, apart, "105 and 110 are each broken once");
    }

    #[test]
    fn hostile_flat_contours_are_refused() {
        let (mut s, import) = sample();
        for (more, says) in [
            (json!({"interval": 0}), "interval"),
            (json!({"interval": null}), "interval"),
            (json!({"gap": -1}), "gap"),
            (json!({"major_every": 2.5}), "major_every"),
            (json!({"zero": 1e300}), "zero"),
            (json!({"layers": ["No Such Layer"]}), "no layer"),
            (json!({"layers": 5}), "layers"),
            (json!({"lines": [{"line": [[0, 0]], "start": 0}]}), "line 1"),
            (json!({"lines": [{"line": [[0, 0], [1000, 0]]}]}), "start"),
            (json!({"import": 5}), "5"),
        ] {
            let e = s.execute("flat_contours", &ask(import, json!([]), more.clone())).expect_err(&more.to_string());
            assert!(e.contains(says), "{more}: {e}");
        }
        let e = s.execute("toposolid_import", &json!({"text": "0,0,0", "flat": {}})).unwrap_err();
        assert!(e.contains("`flat`"), "{e}");
    }

    #[test]
    fn the_layers_are_guessed_by_their_names() {
        let of = |l: &[&str]| guess(l.iter().copied());
        let s = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(of(&["0", MINOR, MAJOR, "TOPO-CONTOUR-TEXT", "SHEET-FRAME"]), (s(&[MAJOR]), s(&[MINOR])));
        assert_eq!(of(&["Contours Main", "Contours Sub", "Walls"]), (s(&["Contours Main"]), s(&["Contours Sub"])));
        assert_eq!(of(&["A", "B"]), (s(&[]), s(&[])));
    }
}
