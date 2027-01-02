//! Steel connections driven through commands: each kind on its joint, what follows a member, what is refused, and what comes out in
//! IFC and a file.

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use bimcraft_core::connection::{PartKind, Shape, shape};
    use bimcraft_core::engine::Session;
    use bimcraft_core::model::{Element, Id, Model};

    fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
    }
    fn fails(s: &mut Session, cmd: &str, p: Value) -> String {
        let before = s.model.to_json().unwrap();
        let e = s.execute(cmd, &p).expect_err(&format!("{cmd} {p} should fail"));
        assert_eq!(before, s.model.to_json().unwrap(), "a refused command changes nothing");
        e
    }
    fn id(v: &Value) -> Id {
        v["id"].as_u64().or(v["ids"][0].as_u64()).unwrap()
    }
    fn worked(m: &Model, id: Id) -> Shape {
        let Some(Element::Connection(c)) = m.elements.get(id) else { panic!("{id} isn't a connection") };
        shape(m, c).unwrap()
    }
    /// The box round the parts of `kind`.
    fn span(w: &Shape, kind: PartKind) -> [[f64; 3]; 2] {
        let pts = w.parts.iter().filter(|p| p.kind == kind).flat_map(|p| p.solids.iter().flatten().flatten());
        pts.fold([[f64::MAX; 3], [f64::MIN; 3]], |[lo, hi], p| {
            [std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k]))]
        })
    }
    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.01
    }
    fn extension(m: &Model, beam: Id) -> (f64, f64) {
        let Some(Element::Beam(r)) = m.elements.get(beam) else { panic!("{beam} isn't a beam") };
        (r.start_extension, r.end_extension)
    }

    struct Frame {
        s: Session,
        column: Id,
        girder: Id,
        beam: Id,
    }

    /// An HEA 200 column at the origin, a flange toward an IPE 300 beam from it to an IPE 400 girder 5 m east, tops flush at 3000.
    fn frame() -> Frame {
        let mut s = Session::default();
        let column = id(&run(&mut s, "structural_column", json!({"at": [0, 0], "type": "HEA 200", "height": 3200, "angle": 90})));
        let girder = id(&run(&mut s, "beam", json!({"points": [[5000, -3000], [5000, 3000]], "type": "IPE 400", "offset": 3000})));
        let beam = id(&run(&mut s, "beam", json!({"points": [[0, 0], [5000, 0]], "type": "IPE 300", "offset": 3000})));
        Frame { s, column, girder, beam }
    }

    #[test]
    fn a_shear_tab_reaches_from_the_girders_web_to_the_beams() {
        let Frame { mut s, girder, beam, .. } = frame();
        let made = run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": girder}));
        assert_eq!((&made["end"], &made["gap"], &made["bolts"]), (&json!("end"), &Value::Null, &json!(3)));
        assert_eq!(extension(&s.model, beam), (0.0, 0.0), "the beam ends at the girder's flange, as it did");
        let w = worked(&s.model, id(&made));
        let [lo, hi] = span(&w, PartKind::Plate);
        // From the girder's web (8.6 thick) to two edges past the beam's end, at its flange (180 wide).
        assert!(near(hi[0], 5000.0 - 4.3) && near(lo[0], 5000.0 - 90.0 - 80.0), "{lo:?} {hi:?}");
        // On the left of the beam's web, 7.1 thick, in the middle of its depth.
        assert!(near(lo[1], 3.55) && near(hi[1], 13.55), "{lo:?} {hi:?}");
        assert!(near(lo[2], 2850.0 - 115.0) && near(hi[2], 2850.0 + 115.0), "{lo:?} {hi:?}");
        // Its bolts go through both.
        let [lo, hi] = span(&w, PartKind::Bolt);
        assert!(lo[1] < -3.55 && hi[1] > 13.55 && lo[0] > 4830.0 && hi[0] < 4910.0, "{lo:?} {hi:?}");
        // 165.7 x 230 x 10 of steel, and the bolts.
        assert!(made["weight_kg"].as_f64().unwrap() > 165.7 * 230.0 * 10.0 * 7.85e-6);
        // On the other side.
        run(&mut s, "modify", json!({"id": id(&made), "side": "right"}));
        let [lo, hi] = span(&worked(&s.model, id(&made)), PartKind::Plate);
        assert!(near(lo[1], -13.55) && near(hi[1], -3.55));
    }

    #[test]
    fn a_beam_on_a_column_is_held_off_it_and_let_go() {
        let Frame { mut s, column, beam, .. } = frame();
        let made = run(&mut s, "connection", json!({"kind": "clip_angles", "member": beam, "support": column}));
        assert_eq!((&made["end"], &made["gap"]), (&json!("start"), &json!(12.0)));
        // Its flange's face is at x = 95 (190 deep): the beam stops 12 short of it.
        let start = |s: &Session| extension(&s.model, beam).0;
        assert!(near(start(&s), -107.0), "{}", start(&s));
        let w = worked(&s.model, id(&made));
        assert_eq!(w.parts.iter().filter(|p| p.kind == PartKind::Angle).count(), 2);
        // On the flange.
        assert!(near(span(&w, PartKind::Angle)[0][0], 95.0), "{:?}", span(&w, PartKind::Angle));
        // A wider gap moves the beam; none lets it go.
        run(&mut s, "modify", json!({"id": id(&made), "gap": 20}));
        assert!(near(start(&s), -115.0));
        run(&mut s, "delete", json!({"ids": [id(&made)]}));
        assert_eq!(start(&s), 0.0);
        run(&mut s, "undo", json!({}));
        assert!(near(start(&s), -115.0));
    }

    #[test]
    fn an_extension_of_its_own_is_kept_unless_a_gap_is_asked_for() {
        let Frame { mut s, column, beam, .. } = frame();
        run(&mut s, "modify", json!({"id": beam, "start_extension": -130}));
        let made = run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": column}));
        assert_eq!((&made["gap"], extension(&s.model, beam).0), (&Value::Null, -130.0));
        run(&mut s, "delete", json!({"ids": [id(&made)]}));
        assert_eq!(extension(&s.model, beam).0, -130.0, "it was never the connection's");
        let e = fails(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": column, "gap": 900}));
        assert!(e.contains("gap"), "{e}");
    }

    #[test]
    fn a_seat_is_under_the_beam_on_its_support() {
        let Frame { mut s, girder, column, beam } = frame();
        // Under an IPE 300 flush with it, an IPE 400's web has no 90 mm left clear of its fillet.
        let e = fails(&mut s, "connection", json!({"kind": "seat", "member": beam, "support": girder}));
        assert!(e.contains("leg"), "{e}");
        let made = run(&mut s, "connection", json!({"kind": "seat", "member": beam, "support": column}));
        let w = worked(&s.model, id(&made));
        assert_eq!((w.parts.len(), w.bolts()), (5, 4));
        let [lo, hi] = span(&w, PartKind::Angle);
        assert!(near(hi[2], 2700.0) && near(lo[2], 2610.0) && near(lo[0], 95.0), "{lo:?} {hi:?}");
        assert!(near(hi[0], 107.0 + 80.0), "the beam bears on it: {hi:?}");
        // Turned a quarter, the beam passes between its flanges to its web's fillet, and the seat goes with it.
        run(&mut s, "modify", json!({"id": column, "angle": 0}));
        let [lo, hi] = span(&worked(&s.model, id(&made)), PartKind::Angle);
        let end = -extension(&s.model, beam).0;
        assert!(near(lo[0], 3.25) && end > 15.25 && end < 33.25 && near(hi[0], end + 80.0), "{lo:?} {hi:?} {end}");
    }

    #[test]
    fn plates_go_at_a_columns_top_and_foot() {
        let mut s = Session::default();
        let column = id(&run(&mut s, "structural_column", json!({"at": [0, 0], "type": "HEA 200", "height": 3000})));
        let base = run(&mut s, "connection", json!({"kind": "base_plate", "member": column}));
        let w = worked(&s.model, id(&base));
        assert_eq!((w.parts.len(), w.bolts()), (5, 4));
        let [lo, hi] = span(&w, PartKind::Plate);
        // 200 x 190 and 80 past it each way, on what the column stands on.
        assert_eq!([lo, hi].map(|p| p.map(f64::round)), [[-180.0, -175.0, 0.0], [180.0, 175.0, 20.0]]);
        assert!(near(span(&w, PartKind::Anchor)[0][2], -300.0));
        let cap = run(&mut s, "connection", json!({"kind": "cap_plate", "member": column}));
        assert_eq!((&cap["bolts"], &cap["end"]), (&json!(0), &json!("top")));
        run(&mut s, "delete", json!({"ids": [id(&cap)]}));
        // A beam over the column, its underside on it.
        let beam = id(&run(&mut s, "beam", json!({"points": [[-2000, 0], [2000, 0]], "type": "IPE 300", "offset": 3300})));
        let cap = run(&mut s, "connection", json!({"kind": "cap_plate", "member": column}));
        assert_eq!(cap["support"], json!(beam), "it finds the beam that rests there");
        let w = worked(&s.model, id(&cap));
        assert!(near(span(&w, PartKind::Plate)[1][2], 3000.0) && w.bolts() == 4);
        // Raised off the column, the beam leaves it.
        let reply = run(&mut s, "modify", json!({"id": beam, "offset": 3500}));
        assert_eq!(reply["connections"][0]["id"], json!(id(&cap)), "{reply}");
        assert!(s.model.elements.get(id(&cap)).is_none());
    }

    #[test]
    fn a_connection_follows_its_members() {
        let Frame { mut s, girder, column, beam } = frame();
        let tab = id(&run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": girder})));
        let clip = id(&run(&mut s, "connection", json!({"kind": "clip_angles", "member": beam, "support": column})));
        let plate = |s: &Session| span(&worked(&s.model, tab), PartKind::Plate);
        let was = plate(&s);
        // All of it moved.
        run(&mut s, "move", json!({"ids": [girder, beam, column], "by": [500, 700]}));
        let now = plate(&s);
        assert!(near(now[0][0] - was[0][0], 500.0) && near(now[0][1] - was[0][1], 700.0), "{was:?} {now:?}");
        // Another section: a deeper web takes more bolts, a thicker one moves the plate.
        for name in ["IPE 500", "IPE 600"] {
            run(&mut s, "type", json!({"category": "beam", "name": name, "profile": name}));
        }
        run(&mut s, "type", json!({"category": "structuralcolumn", "name": "HEA 240", "profile": "HEA 240"}));
        run(&mut s, "modify", json!({"id": girder, "type": "IPE 600", "offset": 3100}));
        run(&mut s, "modify", json!({"id": beam, "type": "IPE 500"}));
        assert!(worked(&s.model, tab).bolts() > 3);
        // A deeper column holds the beam's end further off: 230 deep, and the gap.
        run(&mut s, "modify", json!({"id": column, "type": "HEA 240"}));
        assert!(near(extension(&s.model, beam).0, -127.0), "{:?}", extension(&s.model, beam));
        // Raised with their level.
        let level = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Level(_))).map(|(id, _)| *id).unwrap();
        let z = plate(&s)[0][2];
        run(&mut s, "modify", json!({"id": level, "elevation": 250}));
        assert!(near(plate(&s)[0][2] - z, 250.0));
        // The girder moved takes the beam's end with it, and the tab.
        run(&mut s, "move", json!({"ids": [girder], "by": [1000, 0]}));
        assert!(near(plate(&s)[1][0] - was[1][0], 1500.0 + 4.3 - 6.0), "{was:?} {:?}", plate(&s));
        // The beam's end pulled back leaves no joint there; the column's is as it was.
        let reply = run(&mut s, "modify", json!({"id": beam, "end": [4000, 700]}));
        assert!(reply["connections"][0]["note"].as_str().is_some_and(|n| n.contains("doesn't meet")), "{reply}");
        assert!(s.model.elements.get(tab).is_none() && s.model.elements.get(clip).is_some());
        // And goes with its beam.
        run(&mut s, "delete", json!({"ids": [beam]}));
        assert!(s.model.elements.get(clip).is_none());
    }

    #[test]
    fn members_copied_together_bring_their_connection() {
        let Frame { mut s, girder, beam, .. } = frame();
        let tab = id(&run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": girder})));
        let all = |s: &Session| s.model.rare("connection");
        run(&mut s, "copy", json!({"ids": [beam, girder], "by": [0, 8000]}));
        assert_eq!(all(&s).len(), 2);
        let [a, b] = [0, 1].map(|k| span(&worked(&s.model, all(&s)[k]), PartKind::Plate)[0]);
        assert!(near((a[1] - b[1]).abs(), 8000.0));
        run(&mut s, "copy", json!({"ids": [beam], "by": [0, 1000]}));
        assert_eq!(all(&s).len(), 2, "a beam alone brings none");
        let e = fails(&mut s, "copy", json!({"ids": [tab], "by": [0, 1000]}));
        assert!(e.contains("members"), "{e}");
        // Mirrored across x = 0 with what it joins, the tab is still on the same side in the model.
        run(&mut s, "mirror", json!({"ids": [beam, girder], "axis": [[0, 0], [0, 1000]], "copy": false}));
        let [lo, _] = span(&worked(&s.model, tab), PartKind::Plate);
        assert!(near(lo[1], 3.55), "{lo:?}");
    }

    #[test]
    fn what_cannot_be_joined_is_refused_with_a_reason() {
        let Frame { mut s, girder, column, beam } = frame();
        let mut no = |p: Value, says: &str| {
            let e = fails(&mut s, "connection", p.clone());
            assert!(e.contains(says), "{p}: {e}");
        };
        no(json!({"member": beam, "support": girder}), "kind");
        no(json!({"kind": "weld", "member": beam, "support": girder}), "shear_tab");
        no(json!({"kind": "shear_tab", "member": beam}), "support");
        no(json!({"kind": "shear_tab", "member": beam, "support": beam}), "another");
        no(json!({"kind": "shear_tab", "member": column, "support": beam}), "of a beam");
        no(json!({"kind": "base_plate", "member": beam}), "column");
        no(json!({"kind": "base_plate", "member": column, "support": beam}), "no `support`");
        no(json!({"kind": "cap_plate", "member": column, "support": beam}), "rest on");
        no(json!({"kind": "shear_tab", "member": beam, "support": girder, "end": "start"}), "doesn't meet");
        no(json!({"kind": "shear_tab", "member": beam, "support": column, "gap": null}), "gap");
        // A plain rectangle has no web; a slope and a skew are for later.
        let plain = id(&run(&mut s, "beam", json!({"points": [[0, 1500], [5000, 1500]], "offset": 3000})));
        let slope =
            id(&run(&mut s, "beam", json!({"points": [[0, -1500], [5000, -1500]], "type": "IPE 300", "offset": 2800, "end_offset": 3000})));
        let skew = id(&run(&mut s, "beam", json!({"points": [[0, -2500], [5000, -500]], "type": "IPE 300", "offset": 3000})));
        for (beam, says) in [(plain, "web"), (slope, "slopes"), (skew, "square")] {
            let e = fails(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": girder}));
            assert!(e.contains(says), "{e}");
        }
        // One to an end, by a command or a change of one.
        run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": girder}));
        let e = fails(&mut s, "connection", json!({"kind": "clip_angles", "member": beam, "support": girder}));
        assert!(e.contains("already"), "{e}");
        // Too many bolts for the web: the type isn't taken, and the connections of it stay.
        let e = fails(&mut s, "type", json!({"category": "connection", "name": "Shear Tab", "rows": 9}));
        assert!(e.contains("rows"), "{e}");
        let e = fails(&mut s, "type", json!({"category": "connection", "name": "X", "kind": "seat", "leg": 5}));
        assert!(e.contains("leg"), "{e}");
    }

    #[test]
    fn a_type_of_its_own_and_the_schedule() {
        let Frame { mut s, girder, beam, .. } = frame();
        run(
            &mut s,
            "type",
            json!({"category": "connection", "name": "PL 12", "kind": "shear_tab", "thickness": 12, "rows": 2, "columns": 2}),
        );
        let made = run(&mut s, "connection", json!({"type": "PL 12", "member": beam, "support": girder}));
        assert_eq!(made["bolts"], json!(4));
        let table = run(&mut s, "schedule", json!({"category": "connection"})).to_string();
        assert!(table.contains("PL 12") && table.contains("shear_tab"), "{table}");
        let levels = run(&mut s, "schedule", json!({"category": "connection", "fields": ["Level"]}));
        assert_eq!(levels["rows"][0], json!(["Level 1"]));
    }

    #[test]
    fn a_file_keeps_connections_and_one_without_opens() {
        let Frame { mut s, girder, beam, .. } = frame();
        let old = s.model.to_json().unwrap();
        assert!(!old.contains("\"connection\""), "a project without them says nothing of them");
        let made = id(&run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": girder})));
        let kept = Model::from_json(&s.model.to_json().unwrap()).unwrap();
        assert_eq!(kept.elements.get(made), s.model.elements.get(made));
        Model::from_json(&old).unwrap();
    }

    #[test]
    fn it_is_drawn_in_plan_and_in_3d() {
        let Frame { mut s, girder, beam, .. } = frame();
        let made = id(&run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": girder})));
        let scene = bimcraft_core::view3d::Scene::new(&s.model);
        let (lo, hi) = scene.extent_of(&[made]).expect("it is in the 3D view");
        assert!(hi[0] - lo[0] > 160.0 && hi[2] - lo[2] > 229.0);
    }

    #[test]
    fn ifc_has_its_plate_and_its_bolts() {
        let Frame { mut s, girder, column, beam } = frame();
        run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": girder}));
        run(&mut s, "connection", json!({"kind": "clip_angles", "member": beam, "support": column}));
        run(&mut s, "connection", json!({"kind": "base_plate", "member": column}));
        let bolts: usize = s.model.rare("connection").iter().map(|id| worked(&s.model, *id).bolts()).sum();
        let f = bimcraft_core::ifc::export(&s.model);
        let count = |x: &str| f.matches(x).count();
        assert_eq!(count("=IFCELEMENTASSEMBLY("), 3);
        assert_eq!((count("=IFCPLATE("), count("=IFCMECHANICALFASTENER(")), (2, bolts));
        assert_eq!(count(".ANCHORBOLT."), 4);
        // Each assembly is of its parts.
        let assemblies: Vec<&str> = f.lines().filter(|l| l.contains("=IFCELEMENTASSEMBLY(")).filter_map(|l| l.split('=').next()).collect();
        for a in assemblies {
            assert!(f.lines().any(|l| l.contains("=IFCRELAGGREGATES(") && l.contains(&format!(",{a},("))), "{a} has no parts");
        }
        // Read back, the connections are connections again, between the same members.
        let back = bimcraft_core::import::ifc(f.as_bytes(), "frame").expect("it reads back").model;
        assert_eq!(back.rare("connection").len(), 3);
        for id in s.model.rare("connection") {
            let g = s.model.guid(id);
            let (Some(Element::Connection(a)), Some(Element::Connection(b))) =
                (s.model.elements.get(id), back.elements.id(g).and_then(|id| back.elements.get(id)))
            else {
                panic!("connection {id} is lost")
            };
            assert_eq!((a.member, a.support, a.end, a.gap), (b.member, b.support, b.end, b.gap));
            assert_eq!(worked(&back, back.elements.id(g).unwrap()).bolts(), worked(&s.model, id).bolts());
        }
    }

    #[test]
    fn two_beams_at_a_corner_column_are_each_held_square_whichever_came_first() {
        let Frame { mut s, column, beam, .. } = frame();
        let first = id(&run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": column})));
        let alone = span(&worked(&s.model, first), PartKind::Bolt);
        // Another at the node, which would mitre the end of the first.
        let second = id(&run(&mut s, "beam", json!({"points": [[0, 0], [0, 5000]], "type": "IPE 300", "offset": 3000})));
        assert_eq!(span(&worked(&s.model, first), PartKind::Bolt), alone);
        assert!(near(extension(&s.model, beam).0, -107.0));
        let made = run(&mut s, "connection", json!({"kind": "seat", "member": second, "support": column}));
        // Its bolts are in the beam, which is square there: from the gap off the column's web on.
        let start = -extension(&s.model, second).0;
        let outline = bimcraft_core::runs::outline(&s.model, second);
        let low = outline.iter().map(|p| p.1).fold(f64::MAX, f64::min);
        assert!(near(low, start) && outline.iter().filter(|p| near(p.1, low)).count() == 2, "{start} {outline:?}");
        assert!(made["bolts"] == json!(4));
    }

    #[test]
    fn a_channel_girders_web_is_found_on_the_side_it_is() {
        for (from, to) in [(-3000, 3000), (3000, -3000)] {
            for at_end in [false, true] {
                let mut s = Session::default();
                run(
                    &mut s,
                    "type",
                    json!({"category": "beam", "name": "U", "shape": "U", "width": 100, "depth": 400, "web": 10, "flange": 15}),
                );
                let girder = id(&run(&mut s, "beam", json!({"points": [[0, from], [0, to]], "type": "U", "offset": 3000})));
                let line = if at_end { json!([[5000, 0], [0, 0]]) } else { json!([[0, 0], [5000, 0]]) };
                let beam = id(&run(&mut s, "beam", json!({"points": line, "type": "IPE 300", "offset": 3000})));
                let made = id(&run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": girder})));
                // The web as 3D has it: the girder's solid at mid-height, by the plate's edge on it.
                let g = bimcraft_core::view3d::Scene::new(&s.model);
                assert!(g.extent_of(&[girder]).is_some());
                let edge = span(&worked(&s.model, made), PartKind::Plate)[0][0];
                // Its x is to the left of its run: a channel's web is on the other side of it, its flanges to the left.
                let web = if from < to { 50.0 } else { -40.0 };
                assert!(near(edge, web), "drawn {from} to {to}, at_end {at_end}: the plate starts at {edge}, the web's face is at {web}");
            }
        }
    }

    #[test]
    fn a_cap_plates_bolts_are_in_the_beam_over_it() {
        let mut s = Session::default();
        let column = id(&run(&mut s, "structural_column", json!({"at": [0, 0], "type": "HEA 200", "height": 3000})));
        // Its line 40 to the side of the column's middle, and ending over it.
        let beam = id(&run(&mut s, "beam", json!({"points": [[0, 40], [4000, 40]], "type": "IPE 300", "offset": 3300})));
        let cap = run(&mut s, "connection", json!({"kind": "cap_plate", "member": column}));
        assert_eq!((&cap["support"], &cap["bolts"]), (&json!(beam), &json!(2)));
        let [lo, hi] = span(&worked(&s.model, id(&cap)), PartKind::Bolt);
        assert!(lo[0] > 0.0 && near((lo[1] + hi[1]) / 2.0, 40.0), "{lo:?} {hi:?}");
    }

    #[test]
    fn a_connection_comes_down_with_its_member() {
        let Frame { mut s, girder, beam, .. } = frame();
        let tab = id(&run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": girder})));
        run(&mut s, "phase", json!({"name": "Later"}));
        run(&mut s, "modify", json!({"id": beam, "params": {"Phase Demolished": "Later"}}));
        let e = s.model.elements.get(tab).unwrap();
        assert_eq!(bimcraft_core::phasing::value(&s.model, e, "Phase Demolished"), Some("Later"));
    }

    /// A column of a wide lower segment and an HEA 200 upper one, and a beam of an IPE 300 between two concrete ends to it.
    fn stacked() -> (Session, Id, Id) {
        let mut s = Session::default();
        let segments = json!([{"width": 500, "depth": 500, "material": "Concrete", "length": 2000}, {"profile": "HEA 200"}]);
        run(&mut s, "type", json!({"category": "structural_column", "name": "Stack", "segments": segments}));
        let segments = json!([{"width": 200, "depth": 300, "material": "Concrete", "length": 2000}, {"profile": "IPE 300"}]);
        run(&mut s, "type", json!({"category": "beam", "name": "Stack", "segments": segments}));
        let column = id(&run(&mut s, "structural_column", json!({"at": [5000, 0], "type": "Stack", "height": 3200, "angle": 90})));
        let beam = id(&run(&mut s, "beam", json!({"points": [[0, 0], [5000, 0]], "type": "Stack", "offset": 3000})));
        (s, column, beam)
    }

    #[test]
    fn a_stacked_member_is_joined_at_the_segment_that_is_there() {
        let (mut s, column, beam) = stacked();
        // The column's upper segment is 190 deep, not 500, and the beam's last has a web, though its first has none.
        let tab = id(&run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": column})));
        let [_, hi] = span(&worked(&s.model, tab), PartKind::Plate);
        assert!(near(hi[0], 5000.0 - 95.0), "{hi:?}");
        let base = id(&run(&mut s, "connection", json!({"kind": "base_plate", "member": column})));
        let cap = id(&run(&mut s, "connection", json!({"kind": "cap_plate", "member": column})));
        let wide = |s: &Session, id: Id| {
            let [lo, hi] = span(&worked(&s.model, id), PartKind::Plate);
            hi[1] - lo[1]
        };
        assert!(near(wide(&s, base), 500.0 + 160.0) && near(wide(&s, cap), 200.0 + 160.0), "{} {}", wide(&s, base), wide(&s, cap));
        let low = id(&run(&mut s, "structural_column", json!({"at": [0, 0], "type": "HEA 200", "height": 3200, "angle": 90})));
        let e = fails(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": low}));
        assert!(e.contains("no web"), "{e}");
    }

    #[test]
    fn split_by_segments_hands_each_connection_to_the_piece_it_is_at() {
        let (mut s, column, beam) = stacked();
        let tab = id(&run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": column})));
        let base = id(&run(&mut s, "connection", json!({"kind": "base_plate", "member": column})));
        let cap = id(&run(&mut s, "connection", json!({"kind": "cap_plate", "member": column})));
        let all = [tab, base, cap];
        let before = all.map(|id| format!("{:?}", worked(&s.model, id).parts.iter().map(|p| p.solids.clone()).collect::<Vec<_>>()));
        let r = run(&mut s, "split_segments", json!({"ids": [column, beam]}));
        let after = all.map(|id| format!("{:?}", worked(&s.model, id).parts.iter().map(|p| p.solids.clone()).collect::<Vec<_>>()));
        assert!(before == after, "{r}");
        let last = |k: usize| s.model.guid(r["split"][k]["ids"][1].as_u64().unwrap());
        let of = |id: Id| match s.model.elements.get(id) {
            Some(Element::Connection(c)) => (c.member, c.support),
            _ => panic!("{id} is gone"),
        };
        assert_eq!((of(tab), of(cap)), ((last(1), Some(last(0))), (last(0), None)));
        assert_eq!(of(base), (s.model.guid(column), None));
    }

    #[test]
    fn members_that_lean_or_curve_are_refused() {
        let Frame { mut s, column, girder, beam } = frame();
        let tab = id(&run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": girder})));
        let slant = json!({"at": [0, 9000], "type": "HEA 200", "height": 3200, "slant": {"angle": 20}});
        let leaning = id(&run(&mut s, "structural_column", slant));
        for kind in ["base_plate", "cap_plate"] {
            let e = fails(&mut s, "connection", json!({"kind": kind, "member": leaning}));
            assert!(e.contains("leans"), "{e}");
        }
        let bowed = json!({"points": [[0, 0], [0, 5000]], "type": "IPE 300", "offset": 3000, "curve": {"bow": 60}});
        let bowed = id(&run(&mut s, "beam", bowed));
        let e = fails(&mut s, "connection", json!({"kind": "seat", "member": bowed, "support": column}));
        assert!(e.contains("curves"), "{e}");
        // One that was joined and bows since lets its connection go, and says why.
        let r = run(&mut s, "modify", json!({"id": beam, "curve": {"bow": 60}}));
        assert!(r["connections"][0]["note"].as_str().is_some_and(|n| n.contains("curves")), "{r}");
        assert!(s.model.elements.get(tab).is_none());
    }

    /// The model written to IFC and read back, and what the reading left out.
    fn round_trip(s: &Session) -> (Model, Vec<String>) {
        let back = bimcraft_core::import::ifc(bimcraft_core::ifc::export(&s.model).as_bytes(), "back").expect("it reads back");
        (back.model, back.skipped)
    }

    #[test]
    fn ifc_brings_back_connections_on_beams_drawn_any_way() {
        // A beam from the girder out, to the east, west, north and south of it, tabbed at its start, and one drawn to the girder.
        for (x, y) in [(4000, 0), (-4000, 0), (0, 4000), (0, -4000)] {
            for line in [[[0, 0], [x, y]], [[x, y], [0, 0]]] {
                for side in ["left", "right"] {
                    let mut s = Session::default();
                    let across = if x != 0 { [[0, -3000], [0, 3000]] } else { [[-3000, 0], [3000, 0]] };
                    let girder = id(&run(&mut s, "beam", json!({"points": across, "type": "IPE 400", "offset": 3000})));
                    let beam = id(&run(&mut s, "beam", json!({"points": line, "type": "IPE 300", "offset": 3000})));
                    let tab = json!({"kind": "shear_tab", "member": beam, "support": girder, "side": side});
                    let tab = id(&run(&mut s, "connection", tab));
                    let (back, skipped) = round_trip(&s);
                    let there = back.elements.id(s.model.guid(tab)).unwrap_or_else(|| panic!("{line:?} {side}: {skipped:?}"));
                    let Some(Element::Connection(c)) = back.elements.get(there) else { panic!("{there} isn't a connection") };
                    let w = shape(&back, c).unwrap_or_else(|e| panic!("{line:?} {side}: {e}"));
                    let (was, now) = (span(&worked(&s.model, tab), PartKind::Plate), span(&w, PartKind::Plate));
                    let same = was.iter().flatten().zip(now.iter().flatten()).all(|(a, b)| (a - b).abs() < 0.1);
                    assert!(same, "{line:?} {side}: {was:?} {now:?}");
                }
            }
        }
    }

    #[test]
    fn ifc_brings_back_what_a_connection_was_given() {
        let Frame { mut s, girder, beam, .. } = frame();
        let tab = id(&run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": girder})));
        let given = json!({"Mark": "C1", "Phase Created": "New Construction"});
        run(&mut s, "modify", json!({"id": tab, "params": given}));
        let (back, _) = round_trip(&s);
        let there = back.elements.id(s.model.guid(tab)).unwrap();
        assert_eq!(json!(back.elements.get(there).unwrap().params()), given);
    }

    #[test]
    fn the_schedule_names_what_a_connection_joins() {
        let Frame { mut s, column, girder, beam } = frame();
        run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": girder}));
        run(&mut s, "connection", json!({"kind": "base_plate", "member": column}));
        let t = run(&mut s, "schedule", json!({"category": "connection", "fields": ["Member", "Support"]}));
        assert_eq!(t["rows"], json!([[column as f64, null], [beam as f64, girder as f64]]));
    }

    #[test]
    fn a_seat_is_bolted_through_the_columns_flange() {
        let Frame { mut s, column, beam, .. } = frame();
        let seat = id(&run(&mut s, "connection", json!({"kind": "seat", "member": beam, "support": column})));
        let w = worked(&s.model, seat);
        assert!(w.parts.iter().all(|p| p.kind != PartKind::Anchor), "{:?}", w.parts.iter().map(|p| p.kind).collect::<Vec<_>>());
        // Through the angle and a flange, both 10 mm, and the nut and thread past them.
        let through: Vec<f64> = w.parts.iter().filter(|p| p.bolt()).map(|p| p.length).collect();
        assert!(through.len() == 4 && through.iter().all(|l| *l < 50.0), "{through:?}");
    }

    #[test]
    fn a_connection_another_beam_breaks_goes_and_the_reply_says_so() {
        let Frame { mut s, girder, beam, .. } = frame();
        let tab = id(&run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": girder})));
        let away = run(&mut s, "beam", json!({"points": [[5000, 9000], [3000, 9000]], "type": "IPE 300", "offset": 3000}));
        assert!(away.get("connections").is_none() && s.model.elements.get(tab).is_some());
        let r = run(&mut s, "beam", json!({"points": [[5000, 0], [3000, 2000]], "type": "IPE 300", "offset": 3000}));
        assert_eq!(r["connections"][0]["id"], json!(tab), "{r}");
        assert!(r["connections"][0]["note"].as_str().is_some_and(|n| n.contains("mitred")), "{r}");
        assert!(s.model.elements.get(tab).is_none());
        run(&mut s, "undo", json!({}));
        assert!(s.model.elements.get(tab).is_some());
    }

    #[test]
    fn a_beam_copied_without_its_column_is_let_go() {
        let Frame { mut s, column, beam, .. } = frame();
        run(&mut s, "connection", json!({"kind": "clip_angles", "member": beam, "support": column}));
        let held = extension(&s.model, beam);
        assert!(held.0 < 0.0);
        let copy = id(&run(&mut s, "copy", json!({"ids": [beam], "by": [0, 1000]})));
        assert_eq!((extension(&s.model, copy), extension(&s.model, beam)), ((0.0, 0.0), held));
        run(&mut s, "copy_to_clipboard", json!({"ids": [beam], "view": 100000}));
        let pasted = id(&run(&mut s, "paste", json!({"view": 100000, "at": [2500, 20000]})));
        assert_eq!(extension(&s.model, pasted), (0.0, 0.0));
        // With the column, the copy's connection holds it as before.
        let r = run(&mut s, "copy", json!({"ids": [beam, column], "by": [0, 9000]}));
        let copies: Vec<Id> = r["ids"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap()).collect();
        let copy = copies.into_iter().find(|x| matches!(s.model.elements.get(*x), Some(Element::Beam(_)))).unwrap();
        assert_eq!(extension(&s.model, copy), held);
    }

    #[test]
    fn a_beam_held_off_its_support_stays_out_of_groups() {
        let Frame { mut s, column, girder, beam } = frame();
        let clips = id(&run(&mut s, "connection", json!({"kind": "clip_angles", "member": beam, "support": column})));
        let e = fails(&mut s, "create_group", json!({"ids": [beam], "name": "G"}));
        assert!(e.contains(&format!("connection {clips}")) && e.contains("gap"), "{e}");
        run(&mut s, "delete", json!({"ids": [clips]}));
        run(&mut s, "create_group", json!({"ids": [beam], "name": "G"}));
        let e = fails(&mut s, "connection", json!({"kind": "clip_angles", "member": beam, "support": column}));
        assert!(e.contains("group") && e.contains("gap") && !e.contains("group conflict"), "{e}");
        // One that holds nothing changes nothing of the group, made or deleted.
        let tab = id(&run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": girder})));
        run(&mut s, "delete", json!({"ids": [tab]}));
    }

    #[test]
    fn bolts_that_do_not_fit_are_refused() {
        let Frame { mut s, column, girder, beam } = frame();
        run(&mut s, "type", json!({"category": "structural_column", "name": "Wide", "width": 500, "depth": 500}));
        let wide = id(&run(&mut s, "structural_column", json!({"at": [0, 9000], "type": "Wide", "height": 3200})));
        let on = id(&run(&mut s, "beam", json!({"points": [[0, 9000], [5000, 9000]], "type": "IPE 300", "offset": 3000})));
        run(&mut s, "type", json!({"category": "connection", "name": "Wide Seat", "kind": "seat", "width": 400}));
        let e = fails(&mut s, "connection", json!({"type": "Wide Seat", "member": on, "support": wide}));
        assert!(e.contains("flange") && e.contains("`width`"), "{e}");
        for (kind, name) in [("shear_tab", "Long Tab"), ("clip_angles", "Long Clip")] {
            run(&mut s, "type", json!({"category": "connection", "name": name, "kind": kind, "columns": 50, "pitch": 200}));
            let e = fails(&mut s, "connection", json!({"type": name, "member": beam, "support": girder}));
            assert!(e.contains("`columns`"), "{e}");
        }
        run(&mut s, "type", json!({"category": "connection", "name": "Many", "kind": "base_plate", "rows": 20, "columns": 20}));
        let e = fails(&mut s, "connection", json!({"type": "Many", "member": column}));
        assert!(e.contains("`rows`"), "{e}");
    }

    #[test]
    fn a_plate_goes_on_no_column_end_cut_to_a_slope() {
        let mut s = Session::default();
        let column = id(&run(&mut s, "structural_column", json!({"at": [2000, 2000], "type": "HEA 200", "height": 2500})));
        let eaves = json!([[0, 0], [8000, 0], [8000, 6000], [0, 6000]]);
        let roof = id(&run(&mut s, "roof", json!({"boundary": eaves, "offset": 3000, "slope": 30})));
        run(&mut s, "modify", json!({"id": column, "attach_top": roof}));
        let e = fails(&mut s, "connection", json!({"kind": "cap_plate", "member": column}));
        assert!(e.contains("slope"), "{e}");
        run(&mut s, "connection", json!({"kind": "base_plate", "member": column}));
    }

    #[test]
    fn a_connection_is_there_only_while_both_its_members_are() {
        let Frame { mut s, girder, beam, .. } = frame();
        run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": girder}));
        let phases = |s: &mut Session| {
            run(s, "schedule", json!({"category": "connection", "fields": ["Phase Created", "Phase Demolished"]}))["rows"][0].clone()
        };
        let (old, new) = ("Existing", "New Construction");
        for (a, b) in [(beam, girder), (girder, beam)] {
            run(&mut s, "modify", json!({"id": a, "params": {"Phase Created": old, "Phase Demolished": new}}));
            run(&mut s, "modify", json!({"id": b, "params": {"Phase Created": new, "Phase Demolished": null}}));
            assert_eq!(phases(&mut s), json!([new, new]), "{a} is the older");
        }
        run(&mut s, "modify", json!({"id": girder, "params": {"Phase Created": old, "Phase Demolished": old}}));
        run(&mut s, "modify", json!({"id": beam, "params": {"Phase Created": old, "Phase Demolished": new}}));
        assert_eq!(phases(&mut s), json!([old, old]));
        // Two never there at once are no error, and a file of them opens.
        run(&mut s, "modify", json!({"id": beam, "params": {"Phase Created": new, "Phase Demolished": null}}));
        assert_eq!(s.model.check(), Ok(()));
        let (back, skipped) = round_trip(&s);
        assert_eq!((back.check(), back.rare("connection").len()), (Ok(()), 1), "{skipped:?}");
    }

    /// Areas of the outlines the plan of the first level draws of connection `id`, mm², least first.
    fn drawn(s: &Session, id: Id) -> Vec<f64> {
        use bimcraft_core::render::{Prim, View, draw};
        let view = View { angle: 0.0, scale: 1.0, cx: 4900.0, cy: 0.0, width: 1000, height: 1000 };
        let d = draw(&s.model, s.model.levels()[0].0, view);
        let of = d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(id));
        let mut out: Vec<f64> = of
            .filter_map(|(p, _)| if let Prim::Line { pts, closed: true, .. } = p { Some(pts) } else { None })
            .map(|r| r.iter().zip(r.iter().cycle().skip(1)).map(|(a, b)| f64::from(a.0 * b.1 - b.0 * a.1)).sum::<f64>().abs() / 2.0)
            .collect();
        out.sort_by(f64::total_cmp);
        out
    }

    #[test]
    fn a_plan_shows_an_angle_under_its_cut_as_it_is_from_above() {
        for kind in ["clip_angles", "seat"] {
            let mut s = Session::default();
            let girder = id(&run(&mut s, "beam", json!({"points": [[5000, -3000], [5000, 3000]], "type": "IPE 600", "offset": 1000})));
            let beam = id(&run(&mut s, "beam", json!({"points": [[0, 0], [5000, 0]], "type": "IPE 300", "offset": 1000})));
            let made = id(&run(&mut s, "connection", json!({"kind": kind, "member": beam, "support": girder})));
            let w = worked(&s.model, made);
            let angles: Vec<_> = w.parts.iter().filter(|p| p.kind == PartKind::Angle).collect();
            // Upright, its section, which its volume over its length is; lying, all it covers.
            let [lo, hi] = span(&w, PartKind::Angle);
            let area = if kind == "seat" { (hi[0] - lo[0]) * (hi[1] - lo[1]) } else { angles[0].volume() / angles[0].length };
            let drawn = drawn(&s, made);
            let as_wide = drawn.iter().filter(|a| (**a - area).abs() < area * 0.01).count();
            assert_eq!(as_wide, angles.len(), "{kind}: {area} in {drawn:?}");
        }
    }

    /// So Split by Segments there has none to lose.
    #[test]
    fn a_beam_right_where_a_girders_segments_meet_is_refused() {
        let mut s = Session::default();
        let segments = json!([{"profile": "IPE 400", "length": 3000}, {"profile": "IPE 360"}]);
        run(&mut s, "type", json!({"category": "beam", "name": "Stack", "segments": segments}));
        let girder = id(&run(&mut s, "beam", json!({"points": [[5000, -3000], [5000, 3000]], "type": "Stack", "offset": 3000})));
        let beam = id(&run(&mut s, "beam", json!({"points": [[0, 0], [5000, 0]], "type": "IPE 300", "offset": 3000})));
        for kind in ["shear_tab", "clip_angles", "seat"] {
            let e = fails(&mut s, "connection", json!({"kind": kind, "member": beam, "support": girder}));
            assert!(e.contains("no flat face"), "{e}");
        }
    }

    #[test]
    fn a_connection_takes_a_shear_tab_unless_the_project_has_none() {
        let mut m = Session::default();
        run(&mut m, "type", json!({"category": "connection", "name": "Base Plate", "kind": "base_plate"}));
        assert_eq!(m.model.default_type("connection"), Some("Base Plate"));
        run(&mut m, "type", json!({"category": "connection", "name": "Shear Tab", "kind": "shear_tab"}));
        assert_eq!(m.model.default_type("connection"), Some("Shear Tab"));
    }

    /// How long a tower's connections take: `cargo test --test connections -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement"]
    fn how_long_many_connections_take() {
        let mut s = Session::default();
        for k in 0..400 {
            let (x, y) = (f64::from(k % 20) * 9000.0, f64::from(k / 20) * 9000.0);
            let column = json!({"at": [x, y], "type": "HEA 200", "height": 3200, "angle": 90});
            let column = id(&run(&mut s, "structural_column", column));
            let girder = json!({"points": [[x + 5000.0, y - 3000.0], [x + 5000.0, y + 3000.0]], "type": "IPE 400", "offset": 3000});
            let girder = id(&run(&mut s, "beam", girder));
            let beam = id(&run(&mut s, "beam", json!({"points": [[x, y], [x + 5000.0, y]], "type": "IPE 300", "offset": 3000})));
            run(&mut s, "connection", json!({"kind": "clip_angles", "member": beam, "support": column}));
            run(&mut s, "connection", json!({"kind": "shear_tab", "member": beam, "support": girder}));
        }
        let t = std::time::Instant::now();
        run(&mut s, "type", json!({"category": "structural_column", "name": "HEA 200", "profile": "HEA 220"}));
        println!("column type changed: {:?}", t.elapsed());
        let level = run(&mut s, "level", json!({"name": "High", "elevation": 90000}));
        let t = std::time::Instant::now();
        for _ in 0..5 {
            bimcraft_core::render::plan(&s.model, id(&level), 400, 300);
        }
        println!("a plan of a level with none of them, five times: {:?}", t.elapsed());
    }
}
