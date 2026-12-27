//! What may be built on a property: setbacks, the buildable area and volume, and the check of what is built.
#[cfg(test)]
mod tests {
    use bimcraft_core::geom::{self, P2};
    use bimcraft_core::site::limits::buildable;
    use bimcraft_core::{engine::Session, model::Model, render};
    use serde_json::{Value, json};

    fn run(s: &mut Session, command: &str, params: Value) -> Value {
        s.execute(command, &params).unwrap_or_else(|e| panic!("{command}: {e}"))
    }

    fn id(v: &Value) -> u64 {
        v["id"].as_u64().unwrap()
    }

    fn kinds(v: &Value) -> Vec<&str> {
        v["issues"].as_array().unwrap().iter().map(|i| i["kind"].as_str().unwrap()).collect()
    }

    /// A plot 20 m by 30 m, its street to the south: 5 m from the street, 3 m from the sides, 6 m from the rear.
    fn plot(s: &mut Session, more: Value) -> u64 {
        let mut p = json!({"name": "Plot", "points": [[0, 0], [20000, 0], [20000, 30000], [0, 30000]],
            "setbacks": {"front": 5000, "side": 3000, "rear": 6000}, "edge_roles": ["front", "side", "rear", "side"]});
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        id(&run(s, "property_line", p))
    }

    /// A house 10 m by 12 m to its walls' outer faces, its south-west corner at `(x, y)`, one storey high; its
    /// walls go round clockwise, their exterior out.
    fn house(s: &mut Session, x: f64, y: f64) -> Vec<u64> {
        let ring = json!([[x, y], [x, y + 12000.0], [x + 10000.0, y + 12000.0], [x + 10000.0, y]]);
        let walls = run(s, "wall", json!({"points": ring, "closed": true, "location": "exterior-finish", "height": 3000}));
        run(s, "floor", json!({"boundary": ring}));
        walls["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect()
    }

    fn check(s: &mut Session) -> Value {
        run(s, "site_check", json!({}))["properties"][0].clone()
    }

    #[test]
    fn the_buildable_area_is_the_property_line_offset_by_each_edges_setback() {
        let mut s = Session::new();
        let plot = plot(&mut s, json!({}));
        let v = check(&mut s);
        assert_eq!((&v["site_area_m2"], &v["buildable_m2"], &v["buildable_m3"]), (&json!(600.0), &json!(14.0 * 19.0), &Value::Null));
        let ring: Vec<[f64; 2]> = serde_json::from_value(v["buildable"][0]["outer"].clone()).unwrap();
        for corner in [[3000.0, 5000.0], [17000.0, 5000.0], [17000.0, 24000.0], [3000.0, 24000.0]] {
            assert!(ring.contains(&corner), "{corner:?} in {ring:?}");
        }
        assert_eq!(ring.len(), 4);
        // One edge its own, and a height: a volume.
        run(
            &mut s,
            "modify",
            json!({"id": plot, "setbacks": {"front": 5000, "side": 3000, "rear": 6000, "per_edge": [null, 0, null, null]}, "max_height": 9000}),
        );
        let v = check(&mut s);
        assert_eq!((&v["buildable_m2"], &v["buildable_m3"]), (&json!(17.0 * 19.0), &json!(17.0 * 19.0 * 9.0)));
        assert_eq!(v["limits"]["setbacks"], json!([5000.0, 0.0, 6000.0, 3000.0]));
    }

    #[test]
    fn a_plot_of_any_shape_is_offset_and_one_the_setbacks_cover_has_nothing_left() {
        let l = |ps: &[(f64, f64)]| ps.iter().map(|(x, y)| P2(*x, *y)).collect::<Vec<_>>();
        // An L, 1 m from every edge, either way round: its inner corner turned square.
        let mut ell = l(&[(0., 0.), (20e3, 0.), (20e3, 10e3), (10e3, 10e3), (10e3, 20e3), (0., 20e3)]);
        for _ in 0..2 {
            let r = buildable(&ell, &[1000.0; 6]);
            assert_eq!((r.len(), r[0].outer.len()), (1, 6), "{r:?}");
            assert!((r[0].area() - (18.0 * 8.0 + 8.0 * 10.0) * 1e6).abs() < 1e3, "{}", r[0].area());
            ell.reverse();
        }
        // Its two arms parted where the setback of one edge crosses the neck.
        let r = buildable(
            &l(&[(0., 0.), (10e3, 0.), (10e3, 4e3), (20e3, 4e3), (20e3, 0.), (30e3, 0.), (30e3, 10e3), (0., 10e3)]),
            &[3000.0; 8],
        );
        assert_eq!(r.len(), 2, "{r:?}");
        // A corner cut off, shorter than its neighbours' setbacks: it leaves no mark.
        let r = buildable(&l(&[(200., 0.), (20e3, 0.), (20e3, 20e3), (0., 20e3), (0., 200.)]), &[3000.0; 5]);
        assert!((r[0].area() - 14.0 * 14.0 * 1e6).abs() < 1e3, "{r:?}");
        assert!(buildable(&l(&[(0., 0.), (5e3, 0.), (5e3, 5e3), (0., 5e3)]), &[3000.0; 4]).is_empty());
        // Every edge of a plot of many corners stands as far as asked.
        let round: Vec<P2> =
            (0..60).map(|k| f64::from(k) * 0.104_719_755).map(|a| P2(a.cos() * 20e3, a.sin() * (15e3 + 3e3 * (3.0 * a).cos()))).collect();
        let r = buildable(&round, &[2000.0; 60]);
        assert_eq!(r.len(), 1);
        for q in &r[0].outer {
            let far = geom::ring_edges(&round).map(|(a, b)| geom::dist_to_segment(*q, a, b)).fold(f64::MAX, f64::min);
            assert!(far > 1995.0, "{q:?} is {far} mm from the plot's edge");
        }
    }

    #[test]
    fn a_wall_over_the_setback_is_an_issue_naming_it() {
        let mut s = Session::new();
        plot(&mut s, json!({}));
        let walls = house(&mut s, 5000.0, 6000.0);
        assert_eq!(check(&mut s)["issues"], json!([]), "within its setbacks");
        run(&mut s, "undo", json!({}));
        run(&mut s, "undo", json!({}));
        // Half a metre over the west side's.
        let _ = walls;
        let walls = house(&mut s, 2500.0, 6000.0);
        let v = check(&mut s);
        let west = v["issues"].as_array().unwrap().iter().find(|i| i["ids"][0] == json!(walls[0])).expect("the west wall");
        assert_eq!((&west["kind"], &west["by"], &west["edge"]), (&json!("over_setback"), &json!(500.0), &json!(4)));
        assert!(west["message"].as_str().unwrap().contains("500 mm into the setback of edge 4 (side, 3000 mm)"), "{west}");
        assert!(kinds(&v).iter().all(|k| *k == "over_setback"), "{v}");
        assert!(!v["issues"].as_array().unwrap().iter().any(|i| i["ids"][0] == json!(walls[2])), "the east wall is within them");
        // Left out by id and by category.
        let r = run(&mut s, "site_check", json!({"ignore": ["walls", "floors"]}));
        assert_eq!(r["ok"], json!(true), "{r}");
    }

    #[test]
    fn plants_planting_areas_and_hedges_are_no_part_of_a_building() {
        let mut s = Session::new();
        plot(&mut s, json!({"max_height": 200}));
        let shrub = json!({"family": "Plant", "type": "Generic Shrub"});
        run(&mut s, "family", json!({"name": "Plant", "types": {"Generic Shrub": {}}}));
        // Each over the property line, and higher than what may be built.
        run(&mut s, "component", json!({"family": "Plant", "type": "Generic Shrub", "at": [-2000, 8000]}));
        run(&mut s, "hedge", json!({"line": [[-3000, 12000], [23000, 12000]], "plant": shrub, "spacing": 1000}));
        run(
            &mut s,
            "planting_area",
            json!({"boundary": [[-4000, 15000], [4000, 15000], [4000, 20000], [-4000, 20000]],
                "mix": [{"family": "Plant", "type": "Generic Shrub", "share": 100}], "density": 0.5}),
        );
        // However a 3D view draws them.
        for plants in ["simple", "low_poly", "none"] {
            run(&mut s, "graphics", json!({"view": "{3D}", "plants": plants}));
            assert_eq!(check(&mut s)["issues"], json!([]), "{plants}");
        }
        // Any other component there is.
        let chair = id(&run(&mut s, "component", json!({"family": "Chair", "at": [-2000, 4000]})));
        let v = check(&mut s);
        assert!(v["issues"].as_array().unwrap().iter().any(|i| i["ids"][0] == json!(chair) && i["kind"] == "outside_property"), "{v}");
    }

    #[test]
    fn what_crosses_the_property_line_or_stands_too_high_is_named() {
        let mut s = Session::new();
        let plot = plot(&mut s, json!({"max_height": 2500}));
        house(&mut s, 5000.0, 6000.0);
        let v = check(&mut s);
        assert_eq!(kinds(&v), ["over_height"; 4]);
        assert_eq!((&v["issues"][0]["by"], &v["height"]), (&json!(500.0), &json!(3000.0)));
        // Measured from higher ground, it is low enough.
        run(&mut s, "modify", json!({"id": plot, "height_base": 600}));
        assert_eq!(check(&mut s)["issues"], json!([]));
        // A floor that reaches over the street, though its corners and the plot's are apart.
        let slab = id(&run(&mut s, "floor", json!({"boundary": [[-1000, 8000], [21000, 8000], [21000, 9000], [-1000, 9000]]})));
        let v = check(&mut s);
        let i = v["issues"].as_array().unwrap().iter().find(|i| i["ids"][0] == json!(slab)).unwrap().clone();
        assert_eq!((&i["kind"], &i["by"]), (&json!("underground_outside_property"), &json!(1000.0)), "a slab under the base: {i}");
        // A building on no property is checked against the nearest.
        let far = id(&run(&mut s, "column", json!({"at": [30000, 5000]})));
        let v = check(&mut s);
        assert!(v["issues"].as_array().unwrap().iter().any(|i| i["ids"][0] == json!(far) && i["kind"] == "outside_property"), "{v}");
    }

    #[test]
    fn a_slab_over_a_notch_in_the_buildable_area_is_over_the_setback() {
        // Its corners and its sides' middles are all in the buildable area of a U; the notch lies under its middle.
        let mut s = Session::new();
        run(
            &mut s,
            "property_line",
            json!({"points": [[0, 0], [30000, 0], [30000, 20000], [16000, 20000], [16000, 9000], [14000, 9000], [14000, 20000], [0, 20000]]}),
        );
        run(&mut s, "floor", json!({"boundary": [[1000, 1000], [29000, 1000], [29000, 10000], [1000, 10000]]}));
        let v = check(&mut s);
        assert_eq!(v["issue_count"], json!(1), "{v}");
        assert_eq!(v["issues"][0]["by"], json!(1000.0));
    }

    #[test]
    fn coverage_and_far_from_a_simple_house() {
        let mut s = Session::new();
        let plot = plot(&mut s, json!({}));
        house(&mut s, 5000.0, 6000.0);
        let v = check(&mut s);
        assert_eq!((&v["footprint_m2"], &v["coverage_pct"]), (&json!(120.0), &json!(20.0)), "{v}");
        assert_eq!((&v["gross_floor_area_m2"], &v["far"]), (&json!(120.0), &json!(0.2)));
        assert_eq!(v["issues"], json!([]));
        // A second storey half as deep, and a basement: the footprint stays, the floor area grows by the storey alone.
        for (elevation, depth) in [(3000, 6000.0), (-3000, 12000.0)] {
            let level = id(&run(&mut s, "level", json!({"elevation": elevation, "name": format!("L{elevation}")})));
            let ring = json!([[5000.0, 6000.0], [5000.0, 6000.0 + depth], [15000.0, 6000.0 + depth], [15000.0, 6000.0]]);
            run(&mut s, "wall", json!({"points": ring, "closed": true, "location": "exterior-finish", "height": 3000, "level": level}));
            run(&mut s, "floor", json!({"boundary": ring, "level": level}));
        }
        run(&mut s, "modify", json!({"id": plot, "max_coverage_pct": 15, "max_far": 0.25}));
        let v = check(&mut s);
        assert_eq!((&v["footprint_m2"], &v["gross_floor_area_m2"], &v["far"]), (&json!(120.0), &json!(180.0), &json!(0.3)), "{v}");
        let counted: Vec<bool> = v["storeys"].as_array().unwrap().iter().map(|s| s["counted"].as_bool().unwrap()).collect();
        assert_eq!(counted, [false, true, true]);
        assert_eq!(kinds(&v), ["over_coverage", "over_far"]);
        assert!(v["issues"][0]["message"].as_str().unwrap().contains("30.00 m² too much"), "{v}");
    }

    #[test]
    fn generic_code_has_no_limits_and_no_issues() {
        let mut s = Session::new();
        let plot = id(&run(&mut s, "property_line", json!({"points": [[0, 0], [20000, 0], [20000, 30000], [0, 30000]]})));
        house(&mut s, 0.0, 0.0);
        let v = check(&mut s);
        assert_eq!((&v["issues"], &v["buildable_m2"]), (&json!([]), &json!(600.0)), "right up to the line: {v}");
        assert_eq!((&v["limits"]["max_height"], &v["limits"]["max_far"]), (&Value::Null, &Value::Null));
        // A code with zoning is what a property that says nothing is held to; what the property says wins, and less than the
        // code's least setback is said.
        run(
            &mut s,
            "building_code",
            json!({"rules": {"zoning": {"max_coverage_pct": 10.0, "min_setback_side": 1000.0, "max_height": 2000.0}}}),
        );
        let v = check(&mut s);
        assert_eq!(v["limits"]["setbacks"], json!([1000.0, 1000.0, 1000.0, 1000.0]));
        let mut said = kinds(&v);
        said.dedup();
        assert!(["over_setback", "over_height", "over_coverage"].iter().all(|k| said.contains(k)), "{said:?}");
        run(&mut s, "modify", json!({"id": plot, "setbacks": {"side": 0}, "max_height": 5000, "max_coverage_pct": 50}));
        assert_eq!(kinds(&check(&mut s)), ["setback_under_code"; 4]);
        assert!(s.execute("building_code", &json!({"rules": {"zoning": {"max_coverage_pct": 120.0}}})).is_err());
    }

    #[test]
    fn a_plans_text_is_left_out_of_a_property_or_a_view_and_its_buildable_area_shown() {
        let mut s = Session::new();
        let plot = plot(&mut s, json!({}));
        let level = s.model.levels()[0].0;
        let view = render::View { angle: 0.0, cx: 10000.0, cy: 15000.0, scale: 0.02, width: 800, height: 800 };
        // How many strokes of the property line's are its text, and how many its lines.
        let count = |s: &Session| {
            let d = render::draw(&s.model, level, view);
            let own = || d.owners.iter().zip(&d.parts).filter(|(o, _)| **o == Some(plot));
            let text = own().filter(|(_, p)| **p == render::Part::Text).count();
            (text, own().count() - text)
        };
        let (text, lines) = count(&s);
        assert!(text > 0 && lines > 0);
        run(&mut s, "modify", json!({"id": plot, "label": false}));
        assert_eq!(count(&s), (0, lines));
        run(&mut s, "modify", json!({"id": plot, "label": true}));
        let r = run(&mut s, "graphics", json!({"view": level, "hide": ["propertylabel"], "buildable": true}));
        assert_eq!(r["buildable"], json!(true));
        assert_eq!(count(&s).0, 0);
        assert!(count(&s).1 > lines, "the buildable area's outline, hidden unless a view shows it");
        let r = run(&mut s, "graphics", json!({"view": level, "buildable": false}));
        assert_eq!((count(&s), &r["buildable"]), ((0, lines), &json!(false)));
    }

    #[test]
    fn limits_are_kept_checked_and_follow_the_boundary() {
        let mut s = Session::new();
        let plot = plot(&mut s, json!({"label": false, "max_height": 9000, "height_base": 150, "max_far": 1.2}));
        let (again, left) = Model::read(&s.model.to_json().unwrap()).unwrap();
        assert!(left.is_empty() && again.elements == s.model.elements);
        for bad in [
            json!({"setbacks": {"front": -1}}),
            json!({"setbacks": {"per_edge": [1000]}}),
            json!({"edge_roles": ["front"]}),
            json!({"edge_roles": ["street", "side", "side", "side"]}),
            json!({"max_height": 0}),
            json!({"max_coverage_pct": 101}),
            json!({"height_base": 1e12}),
        ] {
            let mut p = bad.clone();
            p["id"] = json!(plot);
            assert!(s.execute("modify", &p).is_err(), "{bad}");
        }
        // Another corner: what each edge was is not known any more; its setbacks by what they face stay.
        run(&mut s, "modify", json!({"id": plot, "points": [[0, 0], [20000, 0], [20000, 30000], [10000, 31000], [0, 30000]]}));
        let v = check(&mut s);
        assert_eq!(v["limits"]["setbacks"], json!([3000.0, 3000.0, 3000.0, 3000.0, 3000.0]));
        assert!(s.execute("site_check", &json!({"property_line": 1})).is_err());
        assert!(Session::new().execute("site_check", &json!({})).is_err(), "no property line");
    }

    #[test]
    fn the_height_base_can_be_read_from_the_ground() {
        let mut s = Session::new();
        run(&mut s, "toposolid", json!({"points": [[-5000, -5000, 0], [25000, -5000, 0], [25000, 35000, 4000], [-5000, 35000, 4000]]}));
        plot(&mut s, json!({}));
        let v = check(&mut s);
        assert!((v["ground"].as_f64().unwrap() - 2000.0).abs() < 1.0, "{}", v["ground"]);
        assert_eq!(v["issues"], json!([]), "the ground is no building");
    }
}
