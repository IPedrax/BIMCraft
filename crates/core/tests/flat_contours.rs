//! Ground from flat contours: a survey's contours drawn at 0, given heights by how they lie.
//! The drawing most read is `tools/contours/flat_contours.py`'s: 160 m by 120 m, a hill and a hollow on a slope, 1 m apart, the main ones
//! every 5 m on a layer of their own and broken for their heights.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::geom::P2;
    use bimcraft_core::model::Element;
    use bimcraft_core::site::flat::{guess, heights, query};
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

    /// `tools/contours/flat_contours.py --valleys`' ground: 900 m by 600 m, main contours alone, 5 m apart.
    fn valleys(p: P2) -> f64 {
        let (x, y) = (p.0 / 1000.0, p.1 / 1000.0);
        let hump = |d: f64| (-d * d).exp();
        let bend = 40.0 * (y / 95.0).sin() + 18.0 * (y / 41.0 + 1.0).sin();
        let valley = 34.0 * hump((x - 330.0 + bend) / 70.0) + 30.0 * hump((y - 330.0 + 0.6 * bend) / 60.0) * (x / 900.0);
        let top = 26.0 * (-((x - 610.0) / 110.0).powi(2) - ((y - 150.0) / 80.0).powi(2)).exp();
        (868.3 - 0.052 * x + 9.0 * (x / 120.0).sin() * (y / 105.0).cos() + top - valley) * 1000.0
    }

    fn valley_sample() -> (Session, u64) {
        let mut s = Session::new();
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/flat-contours-valleys.dxf");
        let id = run(&mut s, "import_cad", json!({"path": path, "position": "origin"}))["id"].as_u64().unwrap();
        (s, id)
    }

    /// A drawing in metres of `lines` (layer, points) and `texts` (words, place), placed where it is drawn.
    fn drawn(name: &str, lines: &[(&str, Vec<(f64, f64)>)], texts: &[(&str, (f64, f64))]) -> (Session, u64) {
        let mut d = String::from("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
        for (layer, pts) in lines {
            d += &format!("0\nLWPOLYLINE\n8\n{layer}\n90\n{}\n70\n0\n", pts.len());
            pts.iter().for_each(|(x, y)| d += &format!("10\n{x}\n20\n{y}\n"));
        }
        for (words, (x, y)) in texts {
            d += &format!("0\nTEXT\n8\nT\n10\n{x}\n20\n{y}\n40\n1.5\n1\n{words}\n72\n1\n73\n2\n11\n{x}\n21\n{y}\n");
        }
        d += "0\nENDSEC\n0\nEOF\n";
        let path = std::env::temp_dir().join(format!("bimcraft-flat-{}-{name}.dxf", std::process::id()));
        std::fs::write(&path, d).unwrap();
        let mut s = Session::new();
        let v = run(&mut s, "import_cad", json!({"path": path, "position": "origin"}));
        std::fs::remove_file(&path).unwrap();
        (s, v["id"].as_u64().unwrap())
    }

    /// Straight contours across 100 m, one at each of `xs`, by its layer.
    fn straight(xs: &[(f64, &'static str)]) -> Vec<(&'static str, Vec<(f64, f64)>)> {
        xs.iter().map(|(x, layer)| (*layer, vec![(*x, 0.0), (*x, 50.0), (*x, 100.0)])).collect()
    }

    /// `more` over what every call here takes: no text read, so what the lines alone say is what is seen.
    fn ask(import: u64, more: Value) -> Value {
        let mut p = json!({"import": import, "interval": 1000, "layers": [MINOR], "major_layers": [MAJOR], "written": false});
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        p
    }

    /// The hill's top contour and the hollow's lowest.
    fn top_and_bottom() -> Value {
        json!([{"at": [105000, 80000], "z": 119000}, {"at": [40000, 35000], "z": 100000}])
    }

    /// Every height the reply gives is what the ground is there.
    fn right(v: &Value, truth: fn(P2) -> f64, within: f64) {
        let heights = v["heights"].as_array().unwrap();
        assert!(heights.len() > 5, "{v}");
        for h in heights {
            let at: P2 = serde_json::from_value(h["at"].clone()).unwrap();
            let (is, was) = (h["z"].as_f64().unwrap(), truth(at));
            assert!((is - was).abs() < within, "at {at:?} {is} is not {was}: {v}");
        }
        assert_eq!((&v["unset"], &v["issue_count"], &v["shift"]), (&json!(0), &json!(0), &Value::Null), "{v}");
    }

    #[test]
    fn a_drawing_with_its_heights_written_needs_nothing_said() {
        let (mut s, import) = sample();
        let v = run(&mut s, "flat_contours", json!({"import": import, "layers": [MINOR], "major_layers": [MAJOR]}));
        assert_eq!((&v["by"], &v["interval"], &v["guessed_up"]), (&json!("written"), &json!(1000.0), &json!(false)), "{v}");
        // 100 in the hollow, 105, 110, 115 round the hill and 115 again in the north-east corner, each one contour.
        assert_eq!((&v["major"], &v["read"], &v["elevated"]), (&json!(5), &json!(2), &json!(false)), "{v}");
        right(&v, truth, 100.0);
    }

    #[test]
    fn the_lines_alone_say_how_the_ground_runs() {
        let (mut s, import) = sample();
        // The top and the bottom told: everything between them follows.
        let v = run(&mut s, "flat_contours", ask(import, json!({"known": top_and_bottom()})));
        assert_eq!((&v["by"], &v["guessed_up"]), (&json!("known"), &json!(false)), "{v}");
        right(&v, truth, 100.0);
        // Nothing told: from 0, the main ones at whole multiples, one way up or the other.
        let v = run(&mut s, "flat_contours", ask(import, json!({})));
        assert_eq!((&v["by"], &v["guessed_up"], &v["unset"], &v["issue_count"]), (&json!("lowest"), &json!(true), &json!(0), &json!(0)));
        for h in v["heights"].as_array().unwrap().iter().filter(|h| h["major"] == json!(true)) {
            assert_eq!(h["z"].as_f64().unwrap() % 5000.0, 0.0, "{v}");
        }
        let turned = run(&mut s, "flat_contours", ask(import, json!({"flip": true})));
        let counts = |v: &Value| v["heights"].as_array().unwrap().iter().map(|h| h["contours"].clone()).collect::<Vec<_>>();
        assert_eq!(counts(&v), counts(&turned).into_iter().rev().collect::<Vec<_>>());
    }

    #[test]
    fn main_contours_alone_broken_wider_than_they_are_apart_are_joined_right() {
        let (mut s, import) = valley_sample();
        let layers = json!({"import": import, "major_layers": [MAJOR]});
        let v = run(&mut s, "flat_contours", layers.clone());
        assert_eq!((&v["by"], &v["interval"]), (&json!("written"), &json!(5000.0)), "{v}");
        assert!(v["bridged"].as_u64().unwrap() > 30, "{v}");
        right(&v, valleys, 400.0);
        // The same with no height read: the highest and the lowest are told.
        let heights = v["heights"].as_array().unwrap();
        let known: Vec<Value> = [&heights[0], &heights[heights.len() - 1]].iter().map(|h| json!({"at": h["at"], "z": h["z"]})).collect();
        let mut p = layers;
        p.as_object_mut().unwrap().extend(json!({"interval": 5000, "written": false, "known": known}).as_object().unwrap().clone());
        right(&run(&mut s, "flat_contours", p), valleys, 400.0);
    }

    #[test]
    fn the_ground_made_of_them_is_the_ground_they_were_drawn_from() {
        let (mut s, import) = sample();
        let v = run(
            &mut s,
            "toposolid_import",
            json!({"import": import, "layers": [MINOR], "flat": {"major_layers": [MAJOR], "zero": 100000}}),
        );
        assert_eq!(v["flat"]["issue_count"], json!(0), "{v}");
        let ground = Ground::of(&s.model, None);
        for (x, y) in [(20.0, 75.0), (60.0, 75.0), (80.0, 75.0), (95.0, 70.0), (110.0, 80.0), (45.0, 50.0), (35.0, 35.0), (140.0, 20.0)] {
            let p = P2(x * 1000.0, y * 1000.0);
            let (is, was) = (ground.height(p).unwrap_or(f64::NAN), truth(p) - 100000.0);
            assert!((is - was).abs() < 700.0, "at {p:?} {is} is not {was}");
        }
        run(&mut s, "undo", json!({}));
        assert!(s.model.elements.values().all(|e| e.category() != "toposolid"));
    }

    #[test]
    fn a_ridge_between_straight_contours_is_found_by_the_main_ones() {
        // Up from 1 to 8 and down again, 10 m apart, 5 a main one: only that says where it turns.
        let layer = |z: i32| if z == 5 { "MAIN" } else { "SUB" };
        let xs: Vec<(f64, &str)> = (1..=8).chain((1..=8).rev()).enumerate().map(|(i, z)| (i as f64 * 10.0, layer(z))).collect();
        let (mut s, import) = drawn("ridge", &straight(&xs), &[]);
        let known = json!([{"at": [0, 0], "z": 1000}, {"at": [10000, 0], "z": 2000}]);
        let p = json!({"import": import, "interval": 1000, "layers": ["SUB"], "major_layers": ["MAIN"], "known": known});
        let v = run(&mut s, "flat_contours", p);
        let heights: Vec<(f64, u64)> =
            v["heights"].as_array().unwrap().iter().map(|h| (h["z"].as_f64().unwrap(), h["contours"].as_u64().unwrap())).collect();
        assert_eq!(heights, (1..=8).map(|z| (f64::from(z) * 1000.0, 2)).collect::<Vec<_>>(), "{v}");
        assert_eq!(v["issue_count"], json!(0), "{v}");
    }

    #[test]
    fn written_heights_say_where_a_ridge_is_and_which_unit_they_are_in() {
        let xs: Vec<(f64, &str)> = (0..6).map(|i| (f64::from(i) * 10.0, "C")).collect();
        let (mut s, import) = drawn(
            "written",
            &straight(&xs),
            &[
                ("10,0", (0.0, 50.0)),
                ("12.5 m", (10.0, 50.0)),
                ("15", (20.0, 50.0)),
                ("15", (30.0, 50.0)),
                ("12.5", (40.0, 50.0)),
                ("R-7", (50.0, 50.0)),
            ],
        );
        let v = run(&mut s, "flat_contours", json!({"import": import, "layers": ["C"]}));
        let heights: Vec<f64> = v["heights"].as_array().unwrap().iter().map(|h| h["z"].as_f64().unwrap()).collect();
        assert_eq!((heights, &v["interval"], &v["issue_count"]), (vec![10000.0, 12500.0, 15000.0], &json!(2500.0), &json!(0)), "{v}");
        assert!(v["heights"].as_array().unwrap().iter().all(|h| h["contours"] == json!(2)), "{v}");
        // Another interval asked for than the one written is followed, and said.
        let v = run(&mut s, "flat_contours", json!({"import": import, "layers": ["C"], "interval": 1000}));
        assert_eq!(v["interval"], json!(1000.0));
        assert!(v["issues"][0]["message"].as_str().unwrap().contains("2.5 m apart, not 1 m"), "{v}");
    }

    #[test]
    fn a_height_written_wrong_is_said_and_moves_nothing() {
        let xs: Vec<(f64, &str)> = (0..7).map(|i| (f64::from(i) * 10.0, "C")).collect();
        let at = |x: f64| (x, 50.0);
        // 15, 20 and 25 with 20 written as 2: a slip nobody saw.
        let words =
            [("5", at(0.0)), ("10", at(10.0)), ("15", at(20.0)), ("2", at(30.0)), ("25", at(40.0)), ("30", at(50.0)), ("35", at(60.0))];
        let (mut s, import) = drawn("slip", &straight(&xs), &words);
        let v = run(&mut s, "flat_contours", json!({"import": import}));
        let heights: Vec<f64> = v["heights"].as_array().unwrap().iter().map(|h| h["z"].as_f64().unwrap()).collect();
        assert_eq!(heights, (1..=7).map(|k| f64::from(k) * 5000.0).collect::<Vec<_>>(), "{v}");
        // A whole step off as well: 30 written at the contour of 20.
        let words =
            [("5", at(0.0)), ("10", at(10.0)), ("15", at(20.0)), ("30", at(30.0)), ("25", at(40.0)), ("30", at(50.0)), ("35", at(60.0))];
        let (mut s, import) = drawn("step", &straight(&xs), &words);
        let v = run(&mut s, "flat_contours", json!({"import": import}));
        assert_eq!((&v["set"], &v["heights"][0]["z"], &v["heights"][6]["z"]), (&json!(7), &json!(5000.0), &json!(35000.0)), "{v}");
        assert!(v["issues"][0]["message"].as_str().unwrap().contains("said to be at 30 m lies at 20 m"), "{v}");
    }

    #[test]
    fn what_does_not_fit_is_said() {
        let (mut s, import) = sample();
        let says = |v: &Value, what: &str| {
            assert!(v["issues"].as_array().unwrap().iter().any(|i| i["message"].as_str().unwrap().contains(what)), "{what}: {v}");
        };
        // The lowest a metre too high: the main contours tell.
        let v = run(
            &mut s,
            "flat_contours",
            ask(import, json!({"known": [{"at": [105000, 80000], "z": 120000}, {"at": [40000, 35000], "z": 101000}]})),
        );
        assert_eq!(v["shift"], json!(-1000.0), "{v}");
        let v = run(
            &mut s,
            "flat_contours",
            ask(import, json!({"known": [{"at": [105000, 80000], "z": 119000}, {"at": [40000, 35000], "z": 100400}]})),
        );
        says(&v, "not a whole number of intervals");
        let v = run(&mut s, "flat_contours", ask(import, json!({"known": [{"at": [9000000, 0], "z": 0}]})));
        says(&v, "no contour is near");
        // Not bridged, the broken contours end inside the survey only as far as gaps are looked for.
        let of = |s: &mut Session, gap: f64| run(s, "flat_contours", ask(import, json!({"gap": gap})))["major"].as_u64().unwrap();
        assert_eq!((of(&mut s, 5000.0), of(&mut s, 1000.0)), (5, 7), "105 and 110 are each broken once");
        // A drawing with no heights in it says what is missing.
        let e = s.execute("flat_contours", &ask(import, json!({"interval": null}))).unwrap_err();
        assert!(e.contains("give `interval`"), "{e}");
    }

    #[test]
    fn a_contour_that_stops_inside_the_survey_is_said() {
        let mut lines = straight(&[(0.0, "C"), (10.0, "C"), (30.0, "C"), (40.0, "C")]);
        // One in four pieces, the third missing: far wider than the drawing's gaps.
        lines.push(("C", vec![(20.0, 90.0), (20.0, 100.0)]));
        lines.push(("C", vec![(20.0, 0.0), (20.0, 20.0)]));
        lines.push(("C", vec![(20.0, 24.0), (20.0, 40.0)]));
        let (mut s, import) = drawn("loose", &lines, &[]);
        let v = run(&mut s, "flat_contours", json!({"import": import, "interval": 1000}));
        assert_eq!((&v["contours"], &v["bridged"], &v["unset"]), (&json!(6), &json!(1), &json!(0)), "{v}");
        let ends = v["issues"].as_array().unwrap().iter().filter(|i| i["message"].as_str().unwrap().contains("ends here")).count();
        assert_eq!(ends, 2, "{v}");
    }

    #[test]
    fn dashes_are_joined_first_and_then_the_gaps_of_the_heights() {
        // Every contour in dashes of 3 m, 2 m apart, with 9 m left out in the middle: wider than the 7 m between contours.
        let mut lines = Vec::new();
        for x in (0..6).map(|i| f64::from(i) * 7.0) {
            for y in (0..40).map(|i| f64::from(i) * 5.0).filter(|y| !(96.0..104.0).contains(y)) {
                lines.push(("C", vec![(x, y), (x, y + 3.0)]));
            }
        }
        let (mut s, import) = drawn("dashes", &lines, &[]);
        let v = run(&mut s, "flat_contours", json!({"import": import, "interval": 500, "lowest": 2000}));
        assert_eq!((&v["contours"], &v["bridged"], &v["issue_count"]), (&json!(6), &json!(6 * 38), &json!(0)), "{v}");
        let heights: Vec<f64> = v["heights"].as_array().unwrap().iter().map(|h| h["z"].as_f64().unwrap()).collect();
        assert_eq!(heights, [2000.0, 2500.0, 3000.0, 3500.0, 4000.0, 4500.0], "{v}");
    }

    #[test]
    fn hostile_flat_contours_are_refused() {
        let (mut s, import) = sample();
        for (more, says) in [
            (json!({"interval": 0}), "interval"),
            (json!({"gap": -1}), "gap"),
            (json!({"major_every": 2.5}), "major_every"),
            (json!({"zero": 1e300}), "zero"),
            (json!({"lowest": 1e300}), "lowest"),
            (json!({"flip": 3}), "flip"),
            (json!({"lines": []}), "lines"),
            (json!({"layers": ["No Such Layer"]}), "no layer"),
            (json!({"layers": 5}), "layers"),
            (json!({"known": 5}), "known"),
            (json!({"known": [{"at": [0], "z": 0}]}), "`at` is [x, y]"),
            (json!({"known": [{"at": [0, 0]}]}), "`z`"),
            (json!({"known": [{"at": [0, 0], "z": 1e300}]}), "`z`"),
            (json!({"import": 5}), "5"),
        ] {
            let e = s.execute("flat_contours", &ask(import, more.clone())).expect_err(&more.to_string());
            assert!(e.contains(says), "{more}: {e}");
        }
        let e = s.execute("toposolid_import", &json!({"text": "0,0,0", "flat": {}})).unwrap_err();
        assert!(e.contains("`flat`"), "{e}");
        // Lines on one another, crossing and of one point repeated, in a drawing of no size: an answer, whatever it is.
        let star: Vec<(&str, Vec<(f64, f64)>)> =
            (0..40).map(|i| f64::from(i) * 0.157).map(|a| ("C", vec![(0.0, 0.0), (a.cos(), a.sin()), (0.0, 0.0), (0.0, 0.0)])).collect();
        let (mut s, import) = drawn("star", &star, &[("1", (0.0, 0.0)), ("999999", (0.5, 0.5)), ("-3", (0.0, 0.1))]);
        run(&mut s, "flat_contours", json!({"import": import, "interval": 1}));
        let (mut s, import) = drawn("one", &[("C", vec![(5.0, 5.0), (5.0, 6.0)])], &[("7", (5.0, 5.5))]);
        let v = run(&mut s, "flat_contours", json!({"import": import, "interval": 1000}));
        assert_eq!((&v["set"], &v["heights"][0]["z"], &v["by"]), (&json!(1), &json!(7000.0), &json!("written")), "{v}");
    }

    /// A drawing of the user's, whose lines have the heights they should be given: `BIMCRAFT_CONTOURS_DXF` names it, and
    /// `BIMCRAFT_CONTOURS_LAYER` its contours' layer.
    #[test]
    fn a_real_survey_named_comes_out_as_its_own_lines_have_it() {
        let (Ok(path), Ok(layer)) = (std::env::var("BIMCRAFT_CONTOURS_DXF"), std::env::var("BIMCRAFT_CONTOURS_LAYER")) else { return };
        let mut s = Session::new();
        let import = run(&mut s, "import_cad", json!({"path": path, "position": "origin"}))["id"].as_u64().unwrap();
        let took = std::time::Instant::now();
        let v = run(&mut s, "flat_contours", json!({"import": import, "major_layers": [layer]}));
        println!("{:?}: {}", took.elapsed(), v["issues"]);
        assert_eq!(
            (&v["elevated"], &v["issue_count"], &v["unset"], &v["by"]),
            (&json!(true), &json!(0), &json!(0), &json!("written")),
            "{v}"
        );
        let Some(Element::CadImport(ci)) = s.model.elements.values().find(|e| e.category() == "cadimport") else { panic!() };
        let cad = &s.model.cads[&ci.cad];
        let q = query("flat_contours", &json!({"major_layers": [layer]})).unwrap();
        let found = heights(&s.model, s.model.elements.id(import).unwrap(), &q).unwrap();
        let place = bimcraft_core::model::cad_place(ci);
        let mut wrong = 0;
        for e in cad.dxf().entities.iter().filter(|e| e.layer == layer) {
            // One line of the survey tried ends at 0 by mistake: its other end says its height.
            let Some((_, z)) = e.z.as_ref().and_then(|z| z.range()) else { continue };
            for (pts, _) in bimcraft_core::cad::paths(&e.shape) {
                let p = place(pts[pts.len() / 2]);
                let c = found.contours.iter().find(|c| c.points.iter().any(|q| q.dist(p) < 1.0)).unwrap();
                wrong += usize::from((c.z.unwrap() - z * 1000.0).abs() > 1.0);
            }
        }
        assert_eq!(wrong, 0);
    }

    #[test]
    fn the_layers_are_guessed_by_their_names() {
        let of = |l: &[&str]| guess(l.iter().copied());
        let s = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(of(&["0", MINOR, MAJOR, "TOPO-CONTOUR-TEXT", "SHEET-FRAME"]), (s(&[MAJOR]), s(&[MINOR])));
        assert_eq!(of(&["Contours Main", "Contours Sub", "Walls"]), (s(&["Contours Main"]), s(&["Contours Sub"])));
        assert_eq!(of(&["c_principales", "Cota", "Cotas", "cuadros", "0"]), (s(&["c_principales"]), s(&[])));
        assert_eq!(of(&["CURVAS MAESTRAS", "Curvas de nivel", "COTAS"]), (s(&["CURVAS MAESTRAS"]), s(&["Curvas de nivel"])));
        assert_eq!(of(&["A", "B"]), (s(&[]), s(&[])));
    }
}
