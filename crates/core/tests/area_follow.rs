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
            all.push(("rotate", json!({"ids": w, "angle": 30, "center": [0, 0]})));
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
            let Ok(told) = s.execute(c, &p) else { continue };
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
}
