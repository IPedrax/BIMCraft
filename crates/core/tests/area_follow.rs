//! Area lines follow the walls they were taken from ([area plans](../../../docs/areas/area-plans.md)).
#[cfg(test)]
mod tests {
    use bimcraft_core::areas::{self, Look};
    use bimcraft_core::engine::Session;
    use bimcraft_core::geom::P2;
    use bimcraft_core::model::{Element, Id};
    use serde_json::{Value, json};

    const SET: &str = "Gross Building";

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
    }

    fn ids(v: &Value) -> Vec<Id> {
        v.as_array().into_iter().flatten().filter_map(Value::as_u64).map(|x| x as Id).collect()
    }

    fn layers(studs: f64) -> Value {
        json!([{"function": "finish", "thickness": 10}, {"function": "substrate", "thickness": 12},
            {"function": "structure", "thickness": studs}, {"function": "finish", "thickness": 13}])
    }

    fn wall(s: &mut Session, from: [f64; 2], to: [f64; 2]) -> Id {
        ids(&run(s, "wall", json!({"points": [from, to], "type": "Framed"}))["ids"])[0]
    }

    /// A 10 × 8 m house on centre lines, drawn clockwise, so each wall's left, its exterior, faces out: its studs' outside is
    /// 40.5 mm out. South, west, north, east.
    fn house(s: &mut Session) -> [Id; 4] {
        run(s, "type", json!({"category": "wall", "name": "Framed", "layers": layers(90.0)}));
        [
            wall(s, [10_000.0, 0.0], [0.0, 0.0]),
            wall(s, [0.0, 0.0], [0.0, 8_000.0]),
            wall(s, [0.0, 8_000.0], [10_000.0, 8_000.0]),
            wall(s, [10_000.0, 8_000.0], [10_000.0, 0.0]),
        ]
    }

    fn look(s: &Session) -> Look {
        Look::new(&s.model, s.model.guid(s.model.levels()[0].0), SET)
    }

    /// The area of the loop round a point, mm², once no line is off its wall, no area open and no line runs past a corner.
    fn sound(s: &Session, at: P2) -> f64 {
        let l = look(s);
        assert_eq!((l.off_walls(), l.open(), areas::out_of_date(&s.model, SET)), (vec![], vec![], vec![]));
        l.at(at).unwrap().region.area()
    }

    fn long(s: &Session) -> f64 {
        s.model.elements.iter().filter_map(|(_, e)| if let Element::AreaLine(l) = e { Some(l.curve.length()) } else { None }).sum()
    }

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 2.0, "{a} is not {b}");
    }

    #[test]
    fn the_outline_goes_where_a_wall_goes_in_the_same_step() {
        let at = P2(2_000.0, 2_000.0);
        for k in 0..4 {
            let mut s = Session::new();
            let walls = house(&mut s);
            let lines = ids(&run(&mut s, "area_line", json!({"walls": "exterior"}))["ids"]);
            run(&mut s, "area", json!({"point": [2_000, 2_000], "name": "MAIN", "type": "Livable"}));
            near(sound(&s, at), 10_081.0 * 8_081.0);
            let was = s.model.clone();
            let by = [[0, -600], [-600, 0], [0, 600], [600, 0]][k];
            let told = run(&mut s, "move", json!({"ids": [walls[k]], "by": by}));
            assert_eq!((told.get("warnings"), told["area_lines"].as_array().map(Vec::is_empty)), (None, Some(false)), "{told}");
            let (w, h) = if k % 2 == 0 { (10_081.0, 8_681.0) } else { (10_681.0, 8_081.0) };
            near(sound(&s, at), w * h);
            near(long(&s), 2.0 * (w + h));
            assert!(lines.iter().all(|id| s.model.elements.contains_key(id)), "the same lines");
            // One step back is the walls and the lines.
            run(&mut s, "undo", json!({}));
            assert!(s.model.elements.iter().eq(was.elements.iter()));
        }
    }

    #[test]
    fn a_type_with_thicker_studs_takes_the_lines_out_with_it() {
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        run(&mut s, "type", json!({"category": "wall", "name": "Framed", "layers": layers(140.0)}));
        // Centred on its line: 175 mm thick, its studs' outside 65.5 mm out.
        near(sound(&s, P2(2_000.0, 2_000.0)), 10_131.0 * 8_131.0);
    }

    #[test]
    fn a_wall_between_two_areas_gives_to_one_what_it_takes_from_the_other() {
        let mut s = Session::new();
        house(&mut s);
        let mid = wall(&mut s, [6_000.0, 0.0], [6_000.0, 8_000.0]);
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        run(&mut s, "area_line", json!({"walls": [mid]}));
        run(&mut s, "area", json!({"point": [2_000, 2_000], "name": "MAIN", "type": "Livable"}));
        run(&mut s, "area", json!({"point": [8_000, 2_000], "name": "GARAGE", "type": "Garage"}));
        let (main, garage) = (sound(&s, P2(2_000.0, 2_000.0)), sound(&s, P2(8_000.0, 2_000.0)));
        run(&mut s, "move", json!({"ids": [mid], "by": [-500, 0]}));
        near(sound(&s, P2(2_000.0, 2_000.0)), main - 500.0 * 8_081.0);
        near(sound(&s, P2(8_000.0, 2_000.0)), garage + 500.0 * 8_081.0);
    }

    #[test]
    fn a_wall_flipped_keeps_its_line_on_the_same_side_of_the_building() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        run(&mut s, "flip", json!({"ids": [walls[3]]}));
        // Turned about its centre line, its studs reach 49.5 mm out in place of 40.5.
        near(sound(&s, P2(2_000.0, 2_000.0)), 10_090.0 * 8_081.0);
        run(&mut s, "flip", json!({"ids": [walls[3]]}));
        near(sound(&s, P2(2_000.0, 2_000.0)), 10_081.0 * 8_081.0);
    }

    #[test]
    fn every_wall_flipped_at_once_leaves_the_lines_where_they_are() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "area_line", json!({"walls": "exterior", "face": "centre"}));
        run(&mut s, "area", json!({"point": [2_000, 2_000], "name": "MAIN", "type": "Livable"}));
        let was = sound(&s, P2(2_000.0, 2_000.0));
        run(&mut s, "flip", json!({"ids": walls}));
        near(sound(&s, P2(2_000.0, 2_000.0)) / 1e4, was / 1e4);
    }

    #[test]
    fn a_line_drawn_or_let_go_stays_and_one_flipped_stays_flipped() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let lines = ids(&run(&mut s, "area_line", json!({"walls": "exterior"}))["ids"]);
        let porch = ids(&run(&mut s, "area_line", json!({"points": [[0, 20_000], [5_000, 20_000]]}))["ids"])[0];
        let at = P2(2_000.0, 2_000.0);
        let east = |s: &Session| {
            let on = |id: &&Id| matches!(s.model.elements.get(**id), Some(Element::AreaLine(l)) if (l.curve.start().0 - l.curve.end().0).abs() < 1.0 && l.curve.start().0 > 5_000.0);
            *lines.iter().find(on).unwrap()
        };
        let line = east(&s);
        run(&mut s, "flip", json!({"ids": [line]}));
        near(sound(&s, at), 9_991.0 * 8_081.0);
        run(&mut s, "move", json!({"ids": [walls[3]], "by": [600, 0]}));
        near(sound(&s, at), 10_591.0 * 8_081.0);
        let Some(Element::AreaLine(l)) = s.model.elements.get(porch) else { panic!() };
        assert_eq!((l.curve.start(), l.curve.end()), (P2(0.0, 20_000.0), P2(5_000.0, 20_000.0)));
    }

    #[test]
    fn a_house_moved_whole_takes_its_lines_and_a_stretch_of_a_wall_stays_that_stretch() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        run(&mut s, "move", json!({"ids": walls, "by": [1_000, 500]}));
        near(sound(&s, P2(3_000.0, 2_500.0)), 10_081.0 * 8_081.0);

        let mut s = Session::new();
        let walls = house(&mut s);
        let line = ids(&run(&mut s, "area_line", json!({"walls": [walls[0]]}))["ids"])[0];
        run(&mut s, "modify", json!({"id": line, "start": [6_000, -40.5], "end": [2_000, -40.5]}));
        run(&mut s, "move", json!({"ids": [walls[0]], "by": [0, -300]}));
        let Some(Element::AreaLine(l)) = s.model.elements.get(line) else { panic!() };
        assert_eq!((l.curve.start(), l.curve.end()), (P2(6_000.0, -340.5), P2(2_000.0, -340.5)));
    }

    #[test]
    fn a_round_wall_given_another_type_keeps_one_line_and_no_stray_joint() {
        let mut s = Session::new();
        run(&mut s, "type", json!({"category": "wall", "name": "Framed", "layers": layers(90.0)}));
        run(&mut s, "type", json!({"category": "wall", "name": "Thick", "like": "Framed", "layers": layers(400.0)}));
        for (a, b) in [([0.0, 0.0], [6_000.0, 0.0]), ([6_000.0, 0.0], [6_000.0, 5_000.0]), ([0.0, 5_000.0], [0.0, 0.0])] {
            wall(&mut s, a, b);
        }
        let round = ids(&run(&mut s, "wall", json!({"points": [[6_000, 5_000], [0, 5_000]], "arcs": [90], "type": "Framed"}))["ids"])[0];
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        let told = run(&mut s, "modify", json!({"id": round, "type": "Thick"}));
        let all: Vec<_> = s
            .model
            .elements
            .iter()
            .filter_map(|(id, e)| {
                if let Element::AreaLine(l) = e { Some((*id, l.curve.start(), l.curve.end(), l.curve.length(), l.picked)) } else { None }
            })
            .collect();
        let l = look(&s);
        assert!(all.len() == 4, "{told}\n{all:#?}\n{:?}", l.at(P2(2_000.0, 2_000.0)).map(|l| l.region.perimeter()));
        assert_eq!((l.off_walls(), l.open()), (vec![], vec![]));
    }

    /// A house with a shallower garage on its east side, the wall between them in both; walls in the order given.
    fn with_garage(s: &mut Session) -> Vec<Id> {
        run(s, "type", json!({"category": "wall", "name": "Framed", "layers": layers(90.0)}));
        let walls: Vec<Id> = [
            ([10_000.0, 0.0], [0.0, 0.0]),
            ([0.0, 0.0], [0.0, 8_000.0]),
            ([0.0, 8_000.0], [10_000.0, 8_000.0]),
            ([10_000.0, 8_000.0], [10_000.0, 0.0]),
            ([10_000.0, 5_000.0], [16_000.0, 5_000.0]),
            ([16_000.0, 5_000.0], [16_000.0, 0.0]),
            ([16_000.0, 0.0], [10_000.0, 0.0]),
        ]
        .into_iter()
        .map(|(a, b)| wall(s, a, b))
        .collect();
        run(s, "area_line", json!({"walls": "exterior"}));
        run(s, "area_line", json!({"walls": [walls[3]]}));
        run(s, "area", json!({"point": [2_000, 2_000], "name": "MAIN", "type": "Livable"}));
        run(s, "area", json!({"point": [13_000, 2_000], "name": "GARAGE", "type": "Garage"}));
        walls
    }

    #[test]
    fn every_change_of_a_house_with_a_garage_ends_as_taking_its_walls_again_would() {
        let changes = |w: &[Id]| {
            let mut all: Vec<(&str, Value)> = Vec::new();
            for id in w {
                for by in [[0, 400], [0, -400], [400, 0], [-400, 0]] {
                    all.push(("move", json!({"ids": [id], "by": by})));
                }
                all.push(("flip", json!({"ids": [id]})));
                all.push(("modify", json!({"id": id, "type": "Thick"})));
            }
            all.push(("move", json!({"ids": w, "by": [700, 300]})));
            all.push(("rotate", json!({"ids": w, "angle": 30, "about": [0, 0]})));
            all.push(("move", json!({"ids": [w[4], w[5]], "by": [500, 500]})));
            all
        };
        let mut base = Session::new();
        let walls = with_garage(&mut base);
        run(&mut base, "type", json!({"category": "wall", "name": "Thick", "like": "Framed", "layers": layers(190.0)}));
        let sums = |s: &Session| -> Vec<(Id, i64)> {
            let a = areas::Areas::new(&s.model);
            let of = |(id, e): (&Id, &Element)| match e {
                Element::Area(x) => Some((*id, a.bound(*id, x).map_or(-1, |r| (r.area() / 1e3).round() as i64))),
                _ => None,
            };
            s.model.elements.iter().filter_map(of).collect()
        };
        let lines = |s: &Session| s.model.elements.iter().filter(|(_, e)| matches!(e, Element::AreaLine(_))).count();
        let mut wrong = Vec::new();
        for (c, p) in changes(&walls) {
            let mut s = Session::new();
            s.model = base.model.clone();
            let told = run(&mut s, c, p.clone());
            let l = look(&s);
            let (now, n, run_past) = (sums(&s), lines(&s), long(&s));
            if !l.off_walls().is_empty()
                || !l.open().is_empty()
                || told.get("warnings").is_some_and(|w| w.to_string().contains("area line"))
            {
                wrong.push(format!("{c} {p}: off {:?} open {:?} {}", l.off_walls(), l.open(), told["warnings"]));
            }
            run(&mut s, "area_line", json!({"walls": "exterior"}));
            run(&mut s, "area_line", json!({"walls": [walls[3]]}));
            let then = (sums(&s), lines(&s), long(&s));
            if now != then.0 || n != then.1 || (run_past - then.2).abs() > 1.0 {
                wrong.push(format!("{c} {p}: {now:?} {n} lines {run_past:.1} long, again {then:?}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// The number of each area, and how many lines there are.
    fn sums(s: &Session) -> (Vec<(Id, i64)>, usize) {
        let a = areas::Areas::new(&s.model);
        let of = |(id, e): (&Id, &Element)| match e {
            Element::Area(x) => Some((*id, a.bound(*id, x).map_or(-1, |r| (r.area() / 1e4).round() as i64))),
            _ => None,
        };
        (s.model.elements.iter().filter_map(of).collect(), s.model.lookup().rare("arealine").count())
    }

    #[test]
    fn a_house_moved_far_turned_or_mirrored_takes_every_line_and_leaves_none_behind() {
        let mut base = Session::new();
        let mut all: Vec<Id> = house(&mut base).to_vec();
        let across = wall(&mut base, [4_000.0, 0.0], [4_000.0, 8_000.0]);
        all.push(across);
        run(&mut base, "area_line", json!({"walls": "exterior"}));
        run(&mut base, "area_line", json!({"walls": [across]}));
        let west = ids(&json!([run(&mut base, "area", json!({"point": [2_000, 2_000], "name": "WEST", "type": "Livable"}))["id"]]))[0];
        let east = ids(&json!([run(&mut base, "area", json!({"point": [8_000, 2_000], "name": "EAST", "type": "Livable"}))["id"]]))[0];
        all.extend([west, east]);
        let was = sums(&base);
        assert!(was.0.iter().all(|(_, a)| *a > 0));
        let motions = [
            ("move", json!({"by": [5_000, 0]})),
            ("move", json!({"by": [10_500, 0]})),
            ("move", json!({"by": [30_000, -20_000]})),
            ("rotate", json!({"angle": 90, "about": [0, 0]})),
            ("rotate", json!({"angle": 90, "about": [5_000, 4_000]})),
            ("rotate", json!({"angle": 180, "about": [5_000, 4_000]})),
            ("rotate", json!({"angle": 37, "about": [-20_000, 0]})),
            ("mirror", json!({"axis": [[13_000, 0], [13_000, 1_000]], "copy": false})),
            // About a wall's own line, which lands on itself: an outside one and the partition.
            ("mirror", json!({"axis": [[0, 0], [0, 1_000]], "copy": false})),
            ("mirror", json!({"axis": [[4_000, 0], [4_000, 1_000]], "copy": false})),
            ("mirror", json!({"axis": [[0, 8_000], [1_000, 8_000]], "copy": false})),
        ];
        for ((c, p), with_areas) in motions.iter().flat_map(|x| [(x.clone(), true), (x.clone(), false)]) {
            let mut s = Session::new();
            s.model = base.model.clone();
            let mut p = p;
            // The walls alone, as in a floor plan, or the areas picked with them: each goes once.
            p["ids"] = if with_areas { json!(all) } else { json!(all[..5]) };
            let told = run(&mut s, c, p.clone());
            assert_eq!(told.get("areas").is_some(), !with_areas, "{c} {p}: {told}");
            assert!(told.get("warnings").is_none_or(|w| w == &json!([])), "{c} {p}: {told}");
            assert!(look(&s).off_walls().is_empty() && look(&s).open().is_empty(), "{c} {p}");
            assert_eq!(sums(&s), was, "{c} {p}");
            assert_eq!(run(&mut s, "area_line", json!({"walls": "exterior"}))["ids"], json!([]), "{c} {p}");
        }
    }

    #[test]
    fn a_moved_house_takes_its_areas_names_and_labels_and_the_porch_drawn_by_hand() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        run(&mut s, "area_line", json!({"points": [[1_000, -40.5], [1_000, -2_500], [5_000, -2_500], [5_000, -40.5]]}));
        // One that hangs together with nothing stays where it is.
        let alone = ids(&run(&mut s, "area_line", json!({"points": [[-9_000, 0], [-9_000, 3_000]]}))["ids"])[0];
        let main = ids(&json!([run(&mut s, "area", json!({"point": [2_000, 2_000], "name": "MAIN", "type": "Livable"}))["id"]]))[0];
        let porch = ids(&json!([run(&mut s, "area", json!({"point": [2_000, -1_500], "name": "PORCH", "type": "Porch"}))["id"]]))[0];
        run(&mut s, "modify", json!({"id": main, "label": [7_000, 7_000]}));
        let at = |s: &Session, id: Id| match s.model.elements.get(id) {
            Some(Element::Area(a)) => (a.point, a.label),
            Some(Element::AreaLine(l)) => (l.curve.start(), None),
            _ => panic!(),
        };
        // One wall is no house: the names stay, and so does the porch.
        let told = run(&mut s, "move", json!({"ids": [walls[1]], "by": [-300, 0]}));
        assert!(told.get("areas").is_none(), "{told}");
        let was = sums(&s);
        for (c, p) in [
            ("move", json!({"by": [0, 3_000]})),
            ("move", json!({"by": [20_000, 1_000]})),
            ("rotate", json!({"angle": 90, "about": [0, 0]})),
            ("mirror", json!({"axis": [[0, -9_000], [1_000, -9_000]], "copy": false})),
            ("mirror", json!({"axis": [[0, 0], [1_000, 0]], "copy": false})),
            // About the porch's own side, which lands on itself.
            ("mirror", json!({"axis": [[1_000, 0], [1_000, 1_000]], "copy": false})),
        ] {
            let mut t = Session::new();
            t.model = s.model.clone();
            let mut p = p;
            p["ids"] = json!(walls);
            let told = run(&mut t, c, p.clone());
            assert_eq!(told["areas"], json!([main, porch]), "{c} {p}: {told}");
            assert!(told.get("warnings").is_none_or(|w| w == &json!([])), "{c} {p}: {told}");
            assert_eq!(sums(&t), was, "{c} {p}");
            assert_eq!(at(&t, alone), at(&s, alone));
        }
        run(&mut s, "move", json!({"ids": walls, "by": [20_000, 1_000]}));
        assert_eq!(at(&s, main), (P2(22_000.0, 3_000.0), Some(P2(27_000.0, 8_000.0))));
        run(&mut s, "undo", json!({}));
        assert_eq!(at(&s, main), (P2(2_000.0, 2_000.0), Some(P2(7_000.0, 7_000.0))));
        assert_eq!(sums(&s), was);
    }

    #[test]
    fn a_porch_drawn_a_little_past_the_line_it_closes_on_is_run_on_to_it_too() {
        let mut s = Session::new();
        let [south, ..] = house(&mut s);
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        run(&mut s, "area_line", json!({"points": [[1_000, 0], [1_000, -2_500], [5_000, -2_500], [5_000, 0]]}));
        run(&mut s, "area", json!({"point": [2_000, 2_000], "name": "MAIN", "type": "Livable"}));
        run(&mut s, "area", json!({"point": [2_000, -1_500], "name": "PORCH", "type": "Porch"}));
        let told = run(&mut s, "move", json!({"ids": [south], "by": [0, 500]}));
        assert!(told.get("warnings").is_none_or(|w| w == &json!([])), "{told}");
        near(sound(&s, P2(2_000.0, -1_500.0)) / 4_000.0, 2_959.5);
    }

    #[test]
    fn a_wall_slid_further_along_itself_than_it_is_long_keeps_its_one_line() {
        let mut s = Session::new();
        run(&mut s, "type", json!({"category": "wall", "name": "Framed", "layers": layers(90.0)}));
        let w = wall(&mut s, [0.0, 0.0], [4_000.0, 0.0]);
        run(&mut s, "area_line", json!({"walls": [w]}));
        for by in [[9_000, 0], [-30_000, 0], [0, 7_000]] {
            run(&mut s, "move", json!({"ids": [w], "by": by}));
            assert_eq!(s.model.lookup().rare("arealine").count(), 1, "{by:?}");
            assert!(look(&s).off_walls().is_empty(), "{by:?}");
            near(long(&s), 4_000.0);
        }
    }

    #[test]
    fn a_porch_drawn_by_hand_still_meets_the_wall_that_moved_and_one_left_open_is_said() {
        let mut s = Session::new();
        let [south, west, ..] = house(&mut s);
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        run(&mut s, "area_line", json!({"points": [[1_000, -40.5], [1_000, -2_500], [5_000, -2_500], [5_000, -40.5]]}));
        run(&mut s, "area", json!({"point": [8_000, 2_000], "name": "MAIN", "type": "Livable"}));
        run(&mut s, "area", json!({"point": [2_000, -1_500], "name": "PORCH", "type": "Porch"}));
        let lines = sums(&s).1;
        for (by, deep) in [(500.0, 2_959.5), (-1_000.0, 1_959.5), (500.0, 2_459.5)] {
            let told = run(&mut s, "move", json!({"ids": [south], "by": [0, by]}));
            assert!(told.get("warnings").is_none_or(|w| w == &json!([])), "{told}");
            near(sound(&s, P2(2_000.0, -1_500.0)) / 4_000.0, deep);
            assert_eq!(sums(&s).1, lines, "{by}");
        }
        // The outline no longer passes over the porch's left side: nothing to run on to.
        let told = run(&mut s, "move", json!({"ids": [west], "by": [2_000, 0]}));
        assert!(told["warnings"].to_string().contains("`PORCH` is no longer enclosed"), "{told}");
        assert_eq!(run(&mut s, "move", json!({"ids": [west], "by": [100, 0]}))["warnings"], Value::Null, "said once");
    }

    #[test]
    fn a_partition_that_no_longer_parts_two_areas_says_which_one_lost_its_number() {
        let mut s = Session::new();
        house(&mut s);
        let across = wall(&mut s, [4_000.0, 0.0], [4_000.0, 8_000.0]);
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        run(&mut s, "area_line", json!({"walls": [across]}));
        run(&mut s, "area", json!({"point": [2_000, 2_000], "name": "WEST", "type": "Livable"}));
        run(&mut s, "area", json!({"point": [8_000, 2_000], "name": "EAST", "type": "Livable"}));
        let was = sums(&s);
        let told = run(&mut s, "modify", json!({"id": across, "end": [4_000, 5_000]}));
        assert!(told["warnings"].to_string().contains("`EAST` is now in the same loop"), "{told}");
        run(&mut s, "modify", json!({"id": across, "end": [4_000, 8_000]}));
        assert_eq!(sums(&s), was);
    }

    #[test]
    fn a_partition_pulled_askew_by_its_neighbour_closes_as_one_taken_afresh_does() {
        let build = |step: f64, lines_first: bool| {
            let mut s = Session::new();
            run(&mut s, "type", json!({"category": "wall", "name": "Plain", "thickness": 200}));
            let mut w = |a: [f64; 2], b: [f64; 2]| ids(&run(&mut s, "wall", json!({"points": [a, b], "type": "Plain"}))["ids"])[0];
            let at = if lines_first { 9_000.0 } else { step };
            w([0.0, 0.0], [0.0, 6_000.0]);
            w([0.0, 6_000.0], [at, 6_000.0]);
            let short = w([at, 6_000.0], [at, 9_000.0]);
            w([at, 9_000.0], [15_000.0, 9_000.0]);
            w([15_000.0, 9_000.0], [15_000.0, 0.0]);
            w([15_000.0, 0.0], [0.0, 0.0]);
            let part = w([9_000.0, 0.0], [at, 6_000.0]);
            run(&mut s, "area_line", json!({"walls": "exterior"}));
            run(&mut s, "area_line", json!({"walls": [part], "side": [10_000, 3_000]}));
            run(&mut s, "area", json!({"point": [2_000, 3_000], "name": "HOUSE", "type": "Livable"}));
            run(&mut s, "area", json!({"point": [12_000, 3_000], "name": "GARAGE", "type": "Garage"}));
            if lines_first {
                run(&mut s, "move", json!({"ids": [short], "by": [step - 9_000.0, 0]}));
            }
            let sums: Vec<i64> = sums(&s).0.into_iter().map(|(_, a)| a).collect();
            assert!(sums.iter().all(|a| *a > 0), "{step} {lines_first}: {sums:?}");
            sums
        };
        for step in [8_000.0, 9_600.0, 8_700.0] {
            for (a, b) in build(step, true).iter().zip(build(step, false)) {
                assert!((a - b).abs() <= 2, "{step}: {a} and {b}");
            }
        }
    }

    #[test]
    fn a_second_line_further_out_on_the_same_face_goes_with_the_wall_too() {
        let mut s = Session::new();
        let [.., east] = house(&mut s);
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        run(&mut s, "area_line", json!({"walls": [east], "offset": 300}));
        run(&mut s, "move", json!({"ids": [east], "by": [500, 0]}));
        assert!(look(&s).off_walls().is_empty());
        assert_eq!(s.model.lookup().rare("arealine").count(), 5);
    }

    #[test]
    fn a_label_a_wall_goes_over_is_put_back_inside_its_area_and_others_stay() {
        let mut s = Session::new();
        let [_, _, _, east] = house(&mut s);
        run(&mut s, "area_plan", json!({"level": "Level 1"}));
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        run(&mut s, "area_line", json!({"points": [[10_040.5, 2_000], [14_000, 2_000], [14_000, 6_000], [10_040.5, 6_000]]}));
        let area = |s: &mut Session, x: f64, name: &str, of: &str| {
            ids(&json!([run(s, "area", json!({"point": [x, 4_000], "name": name, "type": of}))["id"]]))[0]
        };
        let main = area(&mut s, 5_000.0, "MAIN", "Livable");
        let porch = area(&mut s, 12_000.0, "PORCH", "Porch");
        let label = |s: &Session, id: Id| match s.model.elements.get(id) {
            Some(Element::Area(a)) => (a.point, a.label),
            _ => panic!(),
        };
        let told = run(&mut s, "move", json!({"ids": [east], "by": [100, 0]}));
        assert!(told.get("area_labels").is_none(), "clear of the wall still: {told}");
        // The wall ends just short of the porch's point, so its name lies across it.
        let told = run(&mut s, "move", json!({"ids": [east], "by": [1_700, 0]}));
        assert_eq!(told["area_labels"], json!([porch]), "{told}");
        let (point, Some(at)) = label(&s, porch) else { panic!("no label") };
        assert_eq!((point, at.1), (P2(12_000.0, 4_000.0), 4_000.0));
        assert!(at.0 > 12_100.0 && at.0 < 13_500.0, "slid along, clear of the wall: {at:?}");
        assert_eq!(label(&s, main), (P2(5_000.0, 4_000.0), None));
        run(&mut s, "undo", json!({}));
        assert_eq!(label(&s, porch).1, None);
        // Past the whole porch: it is said by id.
        let told = run(&mut s, "move", json!({"ids": [east], "by": [6_000, 0]}));
        assert_eq!(told["areas_lost"], json!([porch]), "{told}");
    }

    #[test]
    fn a_wall_that_passes_an_areas_point_leaves_the_area_its_own_loop() {
        let mut s = Session::new();
        let [_, _, _, east] = house(&mut s);
        let across = wall(&mut s, [4_000.0, 0.0], [4_000.0, 8_000.0]);
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        run(&mut s, "area_line", json!({"walls": [across]}));
        run(&mut s, "area_line", json!({"points": [[10_040.5, 2_000], [13_000, 2_000], [13_000, 6_000], [10_040.5, 6_000]]}));
        for (x, name, of) in [(3_000, "WEST", "Livable"), (9_700, "EAST", "Livable"), (10_500, "PORCH", "Porch")] {
            run(&mut s, "area", json!({"point": [x, 4_000], "name": name, "type": of}));
        }
        let all = |s: &Session| -> Vec<f64> { sums(s).0.into_iter().map(|(_, a)| a as f64 / 100.0).collect() };
        let was = all(&s);
        // The partition past WEST's point, and back past EAST's.
        for (by, west) in [(-2_000.0, -16.162), (7_900.0, 47.68), (-5_900.0, 0.0)] {
            let told = run(&mut s, "move", json!({"ids": [across], "by": [by, 0]}));
            assert!(told.get("warnings").is_none_or(|w| w == &json!([])), "{by}: {told}");
            let now = all(&s);
            assert!((now[0] - was[0] - west).abs() < 0.03 && (now[1] - was[1] + west).abs() < 0.03, "{by}: {was:?} then {now:?}");
        }
        assert_eq!(all(&s), was);
        // An outside wall in past EAST's point, then out until the porch is a strip.
        for (by, east_by, porch_by) in [(-1_000.0, -8.081, 4.0), (3_400.0, 19.394, -9.6)] {
            let told = run(&mut s, "move", json!({"ids": [east], "by": [by, 0]}));
            assert!(told.get("warnings").is_none_or(|w| w == &json!([])), "{by}: {told}");
            let now = all(&s);
            assert!((now[1] - was[1] - east_by).abs() < 0.03 && (now[2] - was[2] - porch_by).abs() < 0.03, "{by}: {was:?} then {now:?}");
        }
    }

    #[test]
    fn a_new_area_clicked_close_to_a_line_has_its_label_clear_of_it() {
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        let id = ids(&json!([run(&mut s, "area", json!({"point": [100, 4_000], "name": "MAIN LEVEL", "type": "Livable"}))["id"]]))[0];
        let Some(Element::Area(a)) = s.model.elements.get(id) else { panic!() };
        let at = a.label.unwrap();
        assert_eq!((a.point, at.1), (P2(100.0, 4_000.0), 4_000.0));
        assert!(at.0 > 500.0 && at.0 < 3_000.0, "no farther than it must: {at:?}");
    }

    #[test]
    fn an_area_line_dragged_past_an_areas_point_leaves_the_area_its_own_loop_too() {
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        let across = ids(&run(&mut s, "area_line", json!({"points": [[4_000, -40.5], [4_000, 8_040.5]]}))["ids"])[0];
        run(&mut s, "area", json!({"point": [3_000, 4_000], "name": "WEST", "type": "Livable"}));
        run(&mut s, "area", json!({"point": [9_000, 4_000], "name": "EAST", "type": "Livable"}));
        let was = sums(&s);
        run(&mut s, "move", json!({"ids": [across], "by": [-2_000, 0]}));
        let now = sums(&s);
        assert!(now.0[0].1 < was.0[0].1 && now.0[1].1 > was.0[1].1 && now.0[0].1 > 0, "{was:?} then {now:?}");
        run(&mut s, "undo", json!({}));
        assert_eq!(sums(&s), was);
        // With the line gone the two are one loop, and nothing is made up.
        let told = run(&mut s, "delete", json!({"ids": [across]}));
        assert_eq!(sums(&s).0[1].1, -1);
        assert_eq!(told["areas_lost"].as_array().map(Vec::len), Some(1), "said though no wall moved: {told}");
    }

    #[test]
    fn a_new_line_round_an_areas_point_leaves_the_area_where_it_was_clicked() {
        let mut s = Session::new();
        run(&mut s, "area_line", json!({"points": [[0, 0], [4_000, 0], [4_000, 6_000], [0, 6_000], [0, 0]]}));
        run(&mut s, "area", json!({"point": [500, 500], "name": "A", "type": "Livable"}));
        let point =
            |s: &Session| s.model.elements.iter().find_map(|(_, e)| if let Element::Area(a) = e { Some(a.point) } else { None }).unwrap();
        let cuts = [
            (json!([[0, 2_000], [2_000, 0]]), 200),
            (json!([[0, 1_500], [1_500, 1_500], [1_500, 0]]), 225),
            (json!([[200, 200], [1_200, 200], [1_200, 1_200], [200, 1_200], [200, 200]]), 100),
            (json!([[0, 3_000], [4_000, 3_000]]), 1_200),
        ];
        for (points, covers) in cuts {
            run(&mut s, "area_line", json!({"points": points}));
            assert_eq!((point(&s), sums(&s).0[0].1), (P2(500.0, 500.0), covers), "{points}");
            run(&mut s, "undo", json!({}));
        }
    }
}
