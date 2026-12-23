//! What the desktop asks of areas while they are drawn ([area plans](../../../docs/areas/area-plans.md)): the loop under the
//! cursor, broken and empty loops, the line a wall would give, and the line tools on area lines.
#[cfg(test)]
mod tests {
    use bimcraft_core::areas::{self, Look, Side, WallLines};
    use bimcraft_core::engine::Session;
    use bimcraft_core::geom::P2;
    use bimcraft_core::model::{Element, Guid, Id};
    use bimcraft_core::walls::Face;
    use serde_json::{Value, json};

    const SET: &str = "Gross Building";

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
    }

    fn fails(s: &mut Session, id: &str, p: Value) -> String {
        let before = s.model.clone();
        let e = s.execute(id, &p).err().unwrap_or_else(|| panic!("{id} {p} should fail"));
        assert!(*s.model == *before, "a refused {id} changes nothing");
        e
    }

    fn ids(v: &Value) -> Vec<Id> {
        v.as_array().into_iter().flatten().map(|x| x.as_u64().unwrap() as Id).collect()
    }

    fn level(s: &Session) -> Guid {
        s.model.guid(s.model.levels()[0].0)
    }

    fn look(s: &Session) -> Look {
        Look::new(&s.model, level(s), SET)
    }

    fn area(s: &mut Session, x: i64, y: i64, name: &str) -> Id {
        run(s, "area", json!({"point": [x, y], "name": name, "type": "Livable"}))["id"].as_u64().unwrap() as Id
    }

    /// A line for each stretch through `pts`.
    fn draw(s: &mut Session, pts: Value) -> Vec<Id> {
        ids(&run(s, "area_line", json!({"points": pts}))["ids"])
    }

    fn curve(s: &Session, id: Id) -> (P2, P2) {
        let Some(Element::AreaLine(l)) = s.model.elements.get(id) else { panic!("{id} is no area line") };
        (l.curve.start(), l.curve.end())
    }

    /// A 10 × 8 m house on centre lines, its studs' outside 40.5 mm out of them and their inside 49.5 mm in; the last wall was
    /// drawn the other way round, its own exterior side in: its studs run from 49.5 mm out to 40.5 mm in.
    fn house(s: &mut Session) -> Vec<Id> {
        run(
            s,
            "type",
            json!({"category": "wall", "name": "Framed", "layers": [
            {"function": "finish", "thickness": 10}, {"function": "substrate", "thickness": 12},
            {"function": "structure", "thickness": 90}, {"function": "finish", "thickness": 13}]}),
        );
        [[[10_000, 0], [0, 0]], [[10_000, 8_000], [10_000, 0]], [[0, 8_000], [10_000, 8_000]], [[0, 8_000], [0, 0]]]
            .iter()
            .flat_map(|w| ids(&run(s, "wall", json!({"points": w, "type": "Framed"}))["ids"]))
            .collect()
    }

    #[test]
    fn the_loop_under_the_cursor_says_what_it_covers_and_whose_it_is() {
        let mut s = Session::new();
        draw(&mut s, json!([[0, 0], [10_000, 0], [10_000, 5_000], [0, 5_000], [0, 0]]));
        draw(&mut s, json!([[7_000, 0], [7_000, 5_000]]));
        draw(&mut s, json!([[1_000, 1_000], [2_000, 1_000], [2_000, 2_000], [1_000, 2_000], [1_000, 1_000]]));
        // A line that runs into the loop and stops bounds nothing.
        draw(&mut s, json!([[4_000, 0], [4_000, 500]]));
        let main = area(&mut s, 5_000, 4_000, "MAIN");
        let l = look(&s);
        let at = l.at(P2(3_000.0, 300.0)).unwrap();
        assert_eq!((at.area, at.region.holes.len(), at.region.outer.contains(&P2(4_000.0, 500.0))), (Some(main), 1, false));
        assert_eq!(at.region.area(), 34e6);
        assert_eq!(l.at(P2(8_000.0, 300.0)).unwrap().area, None);
        assert_eq!(l.at(P2(20_000.0, 0.0)), None);
        assert!(l.gaps().is_empty() && l.open().is_empty() && l.shared().is_empty());
    }

    #[test]
    fn a_broken_loop_is_marked_where_it_is_broken_and_only_while_an_area_is_in_it() {
        let mut s = Session::new();
        // The last side stops 300 mm short of the first; a stray line stands elsewhere, and one runs a little past its corner.
        draw(&mut s, json!([[0, 0], [10_000, 0], [10_000, 5_000], [0, 5_000], [0, 300]]));
        draw(&mut s, json!([[20_000, 0], [25_000, 0]]));
        assert!(look(&s).gaps().is_empty(), "no area is open yet");
        let a = area(&mut s, 5_000, 2_000, "MAIN");
        assert_eq!(look(&s).open(), vec![a]);
        assert_eq!(look(&s).gaps(), [(P2(0.0, 0.0), P2(0.0, 300.0))]);
        let told = run(&mut s, "area_check", json!({}));
        assert_eq!((&told["open"], &told["gaps"], &told["set"]), (&json!([a]), &json!([[[0.0, 0.0], [0.0, 300.0]]]), &json!(SET)));
        draw(&mut s, json!([[0, 400], [0, -200]]));
        assert!(look(&s).open().is_empty() && look(&s).gaps().is_empty());
    }

    #[test]
    fn a_line_short_of_the_one_it_should_meet_is_marked_straight_on_and_a_missing_side_across() {
        let mut s = Session::new();
        draw(&mut s, json!([[0, 0], [10_000, 0]]));
        draw(&mut s, json!([[0, 0], [0, 3_000]]));
        draw(&mut s, json!([[6_000, 120], [6_000, 3_000]]));
        area(&mut s, 3_000, 1_000, "MAIN");
        let l = look(&s);
        let mut gaps = l.gaps().to_vec();
        gaps.sort_by(|a, b| a.0.1.total_cmp(&b.0.1));
        assert_eq!(gaps, [(P2(6_000.0, 120.0), P2(6_000.0, 0.0)), (P2(0.0, 3_000.0), P2(6_000.0, 3_000.0))]);
    }

    #[test]
    fn a_short_side_that_stops_before_its_corner_is_marked_too() {
        let mut s = Session::new();
        draw(&mut s, json!([[0, 0], [0, 2_000], [5_500, 2_000], [5_500, 700]]));
        draw(&mut s, json!([[0, 0], [5_500, 0]]));
        area(&mut s, 2_500, 1_000, "DECK");
        assert_eq!(look(&s).gaps(), [(P2(5_500.0, 700.0), P2(5_500.0, 0.0))]);
    }

    #[test]
    fn a_gap_is_marked_along_the_missing_side_not_to_a_stray_tip_nearer_by() {
        let mut s = Session::new();
        // The south side goes only from a line across it, whose tip stands inside, nearer the open corner than the side does.
        draw(&mut s, json!([[4_000, 0], [10_000, 0], [10_000, 6_000], [0, 6_000], [0, 0]]));
        draw(&mut s, json!([[5_000, -2_000], [3_000, 2_000]]));
        area(&mut s, 5_000, 5_000, "MAIN");
        assert_eq!(look(&s).gaps(), [(P2(0.0, 0.0), P2(4_000.0, 0.0))]);
    }

    #[test]
    fn one_line_of_arcs_that_nearly_comes_round_is_marked_at_its_own_two_ends() {
        let mut s = Session::new();
        run(&mut s, "area_line", json!({"points": [[0, 0], [5_000, 0], [5_000, 5_000], [0, 5_000], [0, 200]], "arcs": [0, 0, 0, 0]}));
        area(&mut s, 1_000, 1_000, "MAIN");
        assert_eq!(look(&s).gaps(), [(P2(0.0, 0.0), P2(0.0, 200.0))]);
    }

    #[test]
    fn a_wall_that_leaves_its_area_line_says_so_and_which_areas_are_out_of_date() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        draw(&mut s, json!([[6_000, -40.5], [6_000, 8_040.5]]));
        let main = area(&mut s, 2_000, 2_000, "MAIN");
        let garage = area(&mut s, 8_000, 2_000, "GARAGE");
        assert!(areas::out_of_date(&s.model, SET).is_empty());
        // Something else moved, or changed, says nothing of areas.
        let other = ids(&run(&mut s, "wall", json!({"points": [[20_000, 0], [25_000, 0]], "type": "Framed"}))["ids"])[0];
        assert_eq!(run(&mut s, "move", json!({"ids": [other], "by": [0, 500]}))["warnings"], Value::Null);
        // The east wall is the garage's alone; the two it meets go with it, longer on the lines they had.
        let told = run(&mut s, "move", json!({"ids": [walls[1]], "by": [600, 0]}));
        let said = told["warnings"].as_array().unwrap();
        assert!(said.len() == 1 && said[0].as_str().unwrap().contains("1 area line(s) of `Gross Building` are off the walls"), "{told}");
        assert_eq!((look(&s).out_of_date(), areas::out_of_date(&s.model, SET)), (vec![garage], vec![garage]));
        let check = run(&mut s, "area_check", json!({"level": "Level 1"}));
        assert_eq!((&check["off_walls"], &check["out_of_date"]), (&json!(look(&s).off_walls()), &json!([garage])));
        assert_eq!(look(&s).off_walls().len(), 1);
        // Said once, not after every command that follows.
        assert_eq!(run(&mut s, "move", json!({"ids": [other], "by": [0, 500]}))["warnings"], Value::Null);
        // A wall of both.
        let told = run(&mut s, "move", json!({"ids": [walls[0]], "by": [0, -300]}));
        assert!(told["warnings"][0].as_str().unwrap().starts_with("1 area line(s)"), "{told}");
        assert_eq!(look(&s).out_of_date(), [main, garage]);
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        assert!(look(&s).out_of_date().is_empty() && look(&s).off_walls().is_empty());
        // A type that is thicker outside the studs' line moves none; one with thicker studs does.
        let told = run(
            &mut s,
            "type",
            json!({"category": "wall", "name": "Framed", "layers": [
            {"function": "finish", "thickness": 10}, {"function": "substrate", "thickness": 12},
            {"function": "structure", "thickness": 140}, {"function": "finish", "thickness": 13}]}),
        );
        assert!(told["warnings"][0].as_str().unwrap().contains("off the walls"), "{told}");
    }

    #[test]
    fn a_loop_with_no_area_is_empty_only_inside_the_building() {
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        draw(&mut s, json!([[4_000, 3_000], [6_000, 3_000], [6_000, 4_000], [4_000, 4_000], [4_000, 3_000]]));
        // A porch stands outside.
        draw(&mut s, json!([[2_000, -40.5], [2_000, -2_000], [5_000, -2_000], [5_000, -40.5]]));
        assert_eq!(look(&s).empty().len(), 2, "the house and the stair in it");
        area(&mut s, 1_000, 1_000, "MAIN");
        let l = look(&s);
        let [stair] = l.empty() else { panic!("{:?}", l.empty()) };
        assert_eq!((stair.region.area(), stair.area), (2e6, None));
        assert!(stair.inside.0 > 4_000.0 && stair.inside.0 < 6_000.0 && stair.inside.1 > 3_000.0 && stair.inside.1 < 4_000.0);
        let told = run(&mut s, "area_check", json!({"level": "Level 1"}));
        assert_eq!((&told["empty"][0]["area_m2"], told["empty"].as_array().unwrap().len()), (&json!(2.0), 1));
        assert_eq!((&told["open"], &told["shared"], &told["off_walls"]), (&json!([]), &json!([]), &json!([])));
    }

    #[test]
    fn a_strip_is_the_line_a_click_lays_and_says_when_it_is_there() {
        let mut s = Session::new();
        let walls = house(&mut s);
        for (side, y) in [
            (Side::default(), -40.5),
            (Side { flip: true, ..Side::default() }, 49.5),
            (Side { toward: Some(P2(5_000.0, 900.0)), flip: false }, 49.5),
        ] {
            let mut t = Session::new();
            let again = house(&mut t);
            let strips = WallLines::new(&t.model, level(&t), SET);
            let strip = strips.strip(&t.model, again[0], Face::ExteriorCore, 0.0, side).unwrap();
            assert_eq!((strip.curve.start().1, strip.there, strip.no_studs, strip.wall), (y, false, false, Some(again[0])));
            let mut p = json!({"walls": [again[0]], "face": "exterior-core", "flip": side.flip});
            if let Some(q) = side.toward {
                p["side"] = json!([q.0, q.1]);
            }
            let made = ids(&run(&mut t, "area_line", p)["ids"]);
            assert_eq!(curve(&t, made[0]), (strip.curve.start(), strip.curve.end()));
            let strips = WallLines::new(&t.model, level(&t), SET);
            assert!(strips.strip(&t.model, again[0], Face::ExteriorCore, 0.0, side).unwrap().there);
        }
        let all = |s: &Session| WallLines::new(&s.model, level(s), SET).exterior(&s.model, Face::ExteriorCore, 0.0).unwrap();
        assert!(all(&s).len() == 4 && all(&s).iter().all(|x| !x.there));
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        assert!(all(&s).iter().all(|x| x.there));
        // Its whole line is longer than the stretch the outline takes, or the same: there either way.
        let one = WallLines::new(&s.model, level(&s), SET);
        assert!(one.strip(&s.model, walls[2], Face::ExteriorCore, 0.0, Side::default()).unwrap().there);
        assert!(!one.strip(&s.model, walls[2], Face::ExteriorCore, 100.0, Side::default()).unwrap().there);
    }

    #[test]
    fn flipped_an_area_line_goes_to_its_walls_other_face_and_back() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let line = ids(&run(&mut s, "area_line", json!({"walls": [walls[0]]}))["ids"])[0];
        let was = curve(&s, line);
        let told = run(&mut s, "flip", json!({"ids": [line]}));
        assert_eq!((&told["flipped"], curve(&s, line).0.1), (&json!([line]), 49.5));
        run(&mut s, "flip", json!({"ids": [line]}));
        assert_eq!(curve(&s, line), was);
        // Only a stretch of it: the same stretch.
        run(&mut s, "modify", json!({"id": line, "start": [6_000, -40.5], "end": [2_000, -40.5]}));
        run(&mut s, "flip", json!({"ids": [line]}));
        let mut xs = [curve(&s, line).0.0, curve(&s, line).1.0];
        xs.sort_by(f64::total_cmp);
        assert_eq!((xs, curve(&s, line).0.1), ([2_000.0, 6_000.0], 49.5));
        let drawn = draw(&mut s, json!([[0, 20_000], [5_000, 20_000]]))[0];
        assert!(fails(&mut s, "flip", json!({"ids": [drawn]})).contains("was drawn"));
        assert!(fails(&mut s, "flip", json!({"ids": [line, walls[0]]})).contains("by themselves"));
    }

    /// Flips `lines` in one command: the loop is `area` where that is given, and no line of the set runs past a corner.
    fn all_at_once(s: &mut Session, lines: &[Id], area: Option<f64>) {
        let told = run(s, "flip", json!({"ids": lines}));
        let l = look(s).at(P2(5_000.0, 4_000.0)).unwrap();
        assert_eq!((area.unwrap_or(l.region.area()), &told["warnings"]), (l.region.area(), &json!([])));
        let all = s.model.elements.iter().filter(|(_, e)| matches!(e, Element::AreaLine(_))).map(|(id, _)| id);
        let long: f64 = all.map(|id| curve(s, *id)).map(|(a, b)| a.dist(b)).sum();
        assert!((long - l.region.perimeter()).abs() < 1e-3, "{long} is not {}", l.region.perimeter());
    }

    #[test]
    fn an_outline_flipped_line_by_line_stays_closed() {
        let mut s = Session::new();
        house(&mut s);
        let lines = ids(&run(&mut s, "area_line", json!({"walls": "exterior"}))["ids"]);
        let a = area(&mut s, 5_000, 4_000, "MAIN");
        for id in &lines {
            let told = run(&mut s, "flip", json!({"ids": [id]}));
            assert_eq!(told["warnings"], json!([]), "{told}");
            assert_eq!(look(&s).open(), Vec::<Id>::new(), "open once {id} is flipped");
            // No line runs past a corner: together they are as long as the way round.
            let round = look(&s).at(P2(5_000.0, 4_000.0)).unwrap().region.perimeter();
            let long: f64 = lines.iter().map(|id| curve(&s, *id)).map(|(a, b)| a.dist(b)).sum();
            assert!((long - round).abs() < 1e-3, "{long} is not {round} once {id} is flipped");
        }
        let inside = look(&s).at(P2(5_000.0, 4_000.0)).unwrap();
        assert_eq!((inside.area, inside.region.area()), (Some(a), (10_000.0 - 49.5 - 40.5) * (8_000.0 - 99.0)));
        // All at once comes to the same, the joints the steps left counted.
        all_at_once(&mut s, &lines, Some(10_090.0 * 8_081.0));
        let mut s = Session::new();
        house(&mut s);
        let lines = ids(&run(&mut s, "area_line", json!({"walls": "exterior"}))["ids"]);
        all_at_once(&mut s, &lines, Some(9_910.0 * 7_901.0));
        all_at_once(&mut s, &lines, Some(10_090.0 * 8_081.0));
    }

    #[test]
    fn an_outline_with_an_inside_corner_flipped_there_and_back_runs_past_none() {
        let mut s = Session::new();
        for w in house(&mut s) {
            run(&mut s, "delete", json!({"ids": [w]}));
        }
        // Each wall drawn by itself, its studs' outside 40.5 mm out of its line or 49.5 mm.
        for w in [
            [[0, 0], [6_000, 0]],
            [[6_000, -2_000], [6_000, 0]],
            [[6_000, -2_000], [10_000, -2_000]],
            [[10_000, 8_000], [10_000, -2_000]],
            [[0, 8_000], [10_000, 8_000]],
            [[0, 8_000], [0, 0]],
        ] {
            run(&mut s, "wall", json!({"points": w, "type": "Framed"}));
        }
        let lines = ids(&run(&mut s, "area_line", json!({"walls": "exterior"}))["ids"]);
        let first = look(&s).at(P2(5_000.0, 4_000.0)).unwrap().region.area();
        all_at_once(&mut s, &lines, None);
        all_at_once(&mut s, &lines, Some(first));
        for id in &lines {
            run(&mut s, "flip", json!({"ids": [id]}));
        }
        all_at_once(&mut s, &lines, Some(first));
    }

    #[test]
    fn a_wall_whose_line_was_flipped_keeps_it_there_when_the_outline_is_taken_again() {
        let mut s = Session::new();
        house(&mut s);
        let lines = ids(&run(&mut s, "area_line", json!({"walls": "exterior"}))["ids"]);
        run(&mut s, "flip", json!({"ids": [lines[0]]}));
        let before: Vec<_> = lines.iter().map(|id| curve(&s, *id)).collect();
        let strips = WallLines::new(&s.model, level(&s), SET).exterior(&s.model, Face::ExteriorCore, 0.0).unwrap();
        assert!(strips.len() == 4 && look(&s).empty().len() == 1);
        let again = run(&mut s, "area_line", json!({"walls": "exterior"}));
        assert_eq!((&again["ids"], &again["warnings"]), (&json!([]), &json!([])), "{again}");
        assert_eq!(lines.iter().map(|id| curve(&s, *id)).collect::<Vec<_>>(), before, "{again}");
        assert_eq!(look(&s).empty().len(), 1);
    }

    #[test]
    fn the_line_tools_take_area_lines_which_stay_their_walls_while_they_run_along_them() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let picked = |s: &Session, id: Id| match s.model.elements.get(id) {
            Some(Element::AreaLine(l)) => l.picked,
            _ => None,
        };
        let line = ids(&run(&mut s, "area_line", json!({"walls": [walls[0]]}))["ids"])[0];
        let cut = draw(&mut s, json!([[4_000, 1_000], [4_000, 3_000]]))[0];
        run(&mut s, "trim_extend", json!({"boundary": line, "ids": [cut], "keep": [[4_000, 2_000]]}));
        assert_eq!(curve(&s, cut), (P2(4_000.0, -40.5), P2(4_000.0, 3_000.0)));
        run(&mut s, "trim_extend", json!({"boundary": cut, "ids": [line], "keep": [[8_000, -40.5]]}));
        assert!(picked(&s, line).is_some_and(|p| p.offset == 0.0), "trimmed along its wall");
        let two = ids(&run(&mut s, "split", json!({"id": line, "at": [7_000, -40.5]}))["ids"]);
        assert!(two.len() == 2 && two.iter().all(|id| picked(&s, *id).is_some()));
        let out = run(&mut s, "offset", json!({"id": two[0], "distance": 100, "toward": [8_000, -900]}))["id"].as_u64().unwrap() as Id;
        assert!((picked(&s, out).unwrap().offset - 100.0).abs() < 1e-6, "{:?}", picked(&s, out));
        // Two lines to a corner, then round it.
        let (a, b) = (draw(&mut s, json!([[0, 20_000], [5_000, 20_000]]))[0], draw(&mut s, json!([[6_000, 21_000], [6_000, 25_000]]))[0]);
        run(&mut s, "corner", json!({"ids": [a, b]}));
        assert_eq!((curve(&s, a).1, curve(&s, b).0), (P2(6_000.0, 20_000.0), P2(6_000.0, 20_000.0)));
        let arc = run(&mut s, "fillet", json!({"ids": [a, b], "radius": 500}))["id"].as_u64().unwrap() as Id;
        assert!(matches!(s.model.elements.get(arc), Some(Element::AreaLine(l)) if l.set == SET && l.picked.is_none()));
        // Lines of another set, or of a view, are drawn elsewhere.
        let other = ids(&run(&mut s, "area_line", json!({"set": "Rentable", "points": [[0, 22_000], [9_000, 22_000]]}))["ids"])[0];
        assert!(fails(&mut s, "corner", json!({"ids": [a, other]})).contains("different levels or area sets"));
        let detail = run(&mut s, "detail_line", json!({"view": "Level 1", "start": [0, 21_000], "end": [9_000, 21_000]}))["id"].clone();
        for (tool, p) in [("corner", json!({"ids": [a, detail]})), ("fillet", json!({"ids": [a, detail], "radius": 100}))] {
            assert!(fails(&mut s, tool, p).contains("two of one kind"));
        }
        assert!(fails(&mut s, "trim_extend", json!({"boundary": other, "ids": [b], "keep": [[6_000, 24_000]]})).contains("another view"));
    }

    #[test]
    fn deleting_the_line_between_two_areas_says_first_which_would_lose_its_number() {
        let mut s = Session::new();
        draw(&mut s, json!([[0, 0], [10_000, 0], [10_000, 5_000], [0, 5_000], [0, 0]]));
        let mid = draw(&mut s, json!([[7_000, 0], [7_000, 5_000]]))[0];
        let (a, b) = (area(&mut s, 1_000, 1_000, "MAIN"), area(&mut s, 8_000, 1_000, "GARAGE"));
        assert_eq!(areas::gone_together(&s.model, &[mid]), [(b, a)]);
        assert_eq!(areas::gone_together(&s.model, &[mid, a]), []);
        run(&mut s, "delete", json!({"ids": [mid, a]}));
        assert_eq!(look(&s).at(P2(1_000.0, 1_000.0)).unwrap().area, Some(b));
        run(&mut s, "undo", json!({}));
        run(&mut s, "delete", json!({"ids": [mid]}));
        assert_eq!(look(&s).shared(), [(b, a)]);
        assert_eq!(run(&mut s, "area_check", json!({}))["shared"], json!([[b, a]]));
    }

    #[test]
    fn a_label_goes_where_it_is_put_and_the_area_stays_in_its_loop() {
        let mut s = Session::new();
        draw(&mut s, json!([[0, 0], [5_000, 0], [5_000, 5_000], [0, 5_000], [0, 0]]));
        let a = area(&mut s, 1_000, 1_000, "MAIN");
        run(&mut s, "modify", json!({"id": a, "label": [9_000, 1_000]}));
        assert_eq!(look(&s).at(P2(4_000.0, 4_000.0)).unwrap().area, Some(a));
        assert_eq!(s.model.anchor(s.model.guid(a)), Some(P2(9_000.0, 1_000.0)));
        run(&mut s, "move", json!({"ids": [a], "by": [100, 0]}));
        let Some(Element::Area(l)) = s.model.elements.get(a) else { panic!() };
        assert_eq!((l.point, l.label), (P2(1_100.0, 1_000.0), Some(P2(9_100.0, 1_000.0))));
        assert!(!fails(&mut s, "modify", json!({"id": a, "label": [1e300, 0]})).is_empty());
        run(&mut s, "modify", json!({"id": a, "label": null}));
        assert_eq!(s.model.anchor(s.model.guid(a)), Some(P2(1_100.0, 1_000.0)));
    }

    #[test]
    fn names_in_use_come_with_their_types_and_plans_by_level_and_set() {
        let mut s = Session::new();
        area(&mut s, 0, 0, "Deck");
        run(&mut s, "area", json!({"point": [1, 1], "name": "DECK", "type": "Porch"}));
        run(&mut s, "area", json!({"point": [1, 1], "name": "Bay", "type": "Garage"}));
        let named = |n: &str, t: &str| (n.to_string(), t.to_string());
        assert_eq!(areas::names(&s.model, SET), [named("Bay", "Garage"), named("Deck", "Livable")]);
        assert!(areas::plans(&s.model, level(&s), SET).is_empty());
        let plan = run(&mut s, "area_plan", json!({}))["id"].as_u64().unwrap() as Id;
        run(&mut s, "area_plan", json!({"set": "Rentable"}));
        assert_eq!(areas::plans(&s.model, level(&s), SET), [plan]);
    }
}
