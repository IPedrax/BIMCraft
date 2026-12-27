//! Level heads: the ends a level's type puts them at, one view turning an end's on or off, and the jog that takes a head
//! clear of its neighbour's, through the commands a front end drives and what they draw.

#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::geom::P2;
    use bimcraft_core::level_heads::{self, End};
    use bimcraft_core::model::{Element, Id, Model, Viewport};
    use bimcraft_core::render::{self, Drawing, Prim, View};
    use bimcraft_core::sheet;
    use serde_json::{Value, json};

    type Px = (f32, f32);

    fn run(s: &mut Session, command: &str, p: Value) -> Value {
        s.execute(command, &p).unwrap_or_else(|e| panic!("{command} {p}: {e}"))
    }

    fn fails(s: &mut Session, command: &str, p: Value) -> String {
        match s.execute(command, &p) {
            Ok(v) => panic!("{command} {p} was taken: {v}"),
            Err(e) => e,
        }
    }

    /// A box of walls, a second level a floor up and a third 200 mm over it, and a section and an elevation of them at 1 : 50.
    struct House {
        s: Session,
        section: Id,
        elevation: Id,
        levels: [Id; 3],
    }

    fn house() -> House {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
        let first = s.model.levels()[0].0;
        let second = s.model.levels()[1].0;
        run(&mut s, "modify", json!({"ids": [second], "name": "Plate", "elevation": 3000}));
        let third = run(&mut s, "level", json!({"elevation": 3200, "name": "Upper Floor"}))["id"].as_u64().unwrap();
        let section = run(&mut s, "section", json!({"start": [-500, 3000], "end": [8500, 3000]}))["id"].as_u64().unwrap();
        let other = run(&mut s, "section", json!({"start": [-500, 2000], "end": [8500, 2000]}))["id"].as_u64().unwrap();
        for v in [section, other] {
            run(&mut s, "scale", json!({"view": v, "scale": 50}));
        }
        House { s, section, elevation: other, levels: [first, second, third] }
    }

    fn drawn(m: &Model, view: Id) -> (Drawing, View) {
        // Drawn at its own scale's pixels, so annotation is the size it is laid out at.
        let fit = render::section_fit(m, view, 1600, 900);
        let v = View { scale: sheet::DENSITY / 50.0, ..fit };
        (render::section(m, view, v), v)
    }

    fn points(p: &Prim) -> Vec<Px> {
        match p {
            Prim::Line { pts, .. } => pts.clone(),
            Prim::Fill { rings, .. } => rings.iter().flatten().copied().collect(),
            _ => Vec::new(),
        }
    }

    /// What level `id` draws: its line, and the box round the rest of it (its heads) left and right of the line's middle.
    fn level(d: &Drawing, id: Id) -> (Vec<Px>, [Option<[Px; 2]>; 2]) {
        let own: Vec<&Prim> = d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(id)).map(|(p, _)| p).collect();
        let long = |p: &Prim| {
            let pts = points(p);
            pts.first().zip(pts.last()).map_or(0.0, |(a, b)| (a.0 - b.0).abs())
        };
        let line = points(own.iter().max_by(|a, b| long(a).total_cmp(&long(b))).unwrap());
        let middle = (line.first().unwrap().0 + line.last().unwrap().0) / 2.0;
        let mut boxes: [Option<[Px; 2]>; 2] = [None, None];
        for p in own.iter().filter(|p| points(p) != line).flat_map(|p| points(p)) {
            let side = &mut boxes[usize::from(p.0 > middle)];
            let [lo, hi] = side.get_or_insert([p, p]);
            *lo = (lo.0.min(p.0), lo.1.min(p.1));
            *hi = (hi.0.max(p.0), hi.1.max(p.1));
        }
        (line, boxes)
    }

    /// The lettering at one side of level `id`'s line, stroke by stroke, from the corner of its box: what it says.
    fn letters(d: &Drawing, id: Id, side: usize) -> Vec<Vec<(i32, i32)>> {
        let (line, boxes) = level(d, id);
        let middle = (line[0].0 + line[line.len() - 1].0) / 2.0;
        let corner = boxes[side].unwrap()[0];
        let own = d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(id)).map(|(p, _)| points(p)).filter(|p| *p != line);
        own.filter(|p| usize::from(p[0].0 > middle) == side)
            .map(|p| p.iter().map(|q| ((q.0 - corner.0).round() as i32, (q.1 - corner.1).round() as i32)).collect())
            .collect()
    }

    fn sides(m: &Model, view: Id, id: Id) -> [bool; 2] {
        level(&drawn(m, view).0, id).1.map(|b| b.is_some())
    }

    #[test]
    fn a_head_stands_at_the_right_until_the_type_says_otherwise() {
        let mut h = house();
        let [_, plate, _] = h.levels;
        assert_eq!(sides(&h.s.model, h.section, plate), [false, true]);
        assert!(!h.s.model.to_json().unwrap().contains("\"heads\""), "a file says nothing of what every project starts with");
        run(&mut h.s, "level_type", json!({"name": "Level Head", "heads": "left"}));
        assert_eq!(sides(&h.s.model, h.section, plate), [true, false]);
        run(&mut h.s, "level_type", json!({"name": "Level Head", "heads": "both"}));
        for view in [h.section, h.elevation] {
            assert_eq!(sides(&h.s.model, view, plate), [true, true], "in every view");
        }
        let e = fails(&mut h.s, "level_type", json!({"name": "Level Head", "heads": "top"}));
        assert!(e.contains("left") && e.contains("both"), "{e}");
    }

    #[test]
    fn the_left_head_mirrors_the_right_for_every_marker() {
        for p in [
            json!({"symbol": "none"}),
            json!({"symbol": "triangle"}),
            json!({"symbol": "circle", "heading": {"text_offset": [6.0, 0.0]}}),
            json!({"heading": {"label": "{name} at {value}"}}),
        ] {
            let mut h = house();
            let mut q = p.clone();
            q["name"] = json!("Level Head");
            q["heads"] = json!("both");
            run(&mut h.s, "level_type", q);
            let (d, _) = drawn(&h.s.model, h.section);
            let (line, [left, right]) = level(&d, h.levels[1]);
            let (a, b, left, right) = (line[0], *line.last().unwrap(), left.unwrap(), right.unwrap());
            for (l, r) in [(a.0 - left[0].0, right[1].0 - b.0), (left[1].0 - a.0, b.0 - right[0].0)] {
                assert!((l - r).abs() < 1.0, "{p}: {l} at the left, {r} at the right");
            }
            assert!((left[0].1 - right[0].1).abs() < 0.1 && (left[1].1 - right[1].1).abs() < 0.1, "{p}: at one height");
        }
    }

    #[test]
    fn one_view_turns_an_end_on_or_off_and_no_other() {
        let mut h = house();
        let [_, plate, upper] = h.levels;
        run(&mut h.s, "level_head", json!({"view": h.section, "levels": ["Plate"], "end": "left", "on": true}));
        let said = run(&mut h.s, "level_head", json!({"view": h.section, "levels": [plate], "end": "right", "on": false}));
        assert_eq!((&said["levels"][0]["left"]["on"], &said["levels"][0]["right"]["on"]), (&json!(true), &json!(false)));
        assert_eq!(sides(&h.s.model, h.section, plate), [true, false]);
        assert_eq!(sides(&h.s.model, h.section, upper), [false, true], "the other level as it was");
        assert_eq!(sides(&h.s.model, h.elevation, plate), [false, true], "the other view as it was");
        // It stays in the file, and back on again it is the type's to say.
        let read = Model::from_json(&h.s.model.to_json().unwrap()).unwrap();
        assert_eq!(sides(&read, h.section, plate), [true, false]);
        run(&mut h.s, "level_head", json!({"view": h.section, "levels": "all", "on": null}));
        assert!(level_heads::of_element(&h.s.model.elements[&h.section]).unwrap().is_empty());
        run(&mut h.s, "level_head", json!({"view": h.section, "levels": "all", "end": "right", "on": true}));
        assert!(level_heads::of_element(&h.s.model.elements[&h.section]).unwrap().is_empty(), "as the type has it");
    }

    #[test]
    fn heads_sets_both_ends_in_one_command() {
        let House { mut s, section, levels, .. } = house();
        let at = json!([levels[1]]);
        for (heads, want) in [("left", [true, false]), ("both", [true, true]), ("none", [false, false]), ("type", [false, true])] {
            run(&mut s, "level_head", json!({"view": section, "levels": at, "heads": heads}));
            assert_eq!(sides(&s.model, section, levels[1]), want, "{heads}");
        }
        assert!(level_heads::of_element(s.model.elements.get(section).unwrap()).unwrap().is_empty(), "the type's again");
        let e = fails(&mut s, "level_head", json!({"view": section, "levels": at, "heads": "left", "on": true}));
        assert!(e.contains("leave out `on`"), "{e}");
        let e = fails(&mut s, "level_head", json!({"view": section, "levels": at, "heads": "top"}));
        assert!(e.contains("left, right, both, none or type"), "{e}");
    }

    #[test]
    fn a_jog_clears_the_neighbours_head_and_the_level_stays() {
        let mut h = house();
        let [_, plate, upper] = h.levels;
        let boxes = |m: &Model| {
            let (d, _) = drawn(m, h.section);
            [plate, upper].map(|l| level(&d, l).1[1].unwrap())
        };
        let reads = letters(&drawn(&h.s.model, h.section).0, upper, 1);
        let clear = |[a, b]: [[Px; 2]; 2]| a[0].1 > b[1].1 || b[0].1 > a[1].1;
        assert!(!clear(boxes(&h.s.model)), "200 mm apart at 1 : 50 they print on each other");
        let said = run(&mut h.s, "level_head", json!({"view": h.section, "levels": [upper], "end": "right", "jog": true}));
        let jog = &said["levels"][0]["right"]["jog"];
        assert!(jog["up"].as_f64().unwrap() > 0.0, "away from the one under it: {jog}");
        assert!(clear(boxes(&h.s.model)), "{:?}", boxes(&h.s.model));
        let (d, v) = drawn(&h.s.model, h.section);
        let (line, _) = level(&d, upper);
        assert_eq!(line.len(), 4, "level, step, level: {line:?}");
        let z = v.px(P2(0.0, 3200.0)).1;
        assert!((line[0].1 - z).abs() < 0.01 && (line[1].1 - z).abs() < 0.01, "the line stands at the level's height");
        let up = (jog["up"].as_f64().unwrap() * sheet::DENSITY) as f32;
        assert!((line[3].1 - (z - up)).abs() < 0.01 && line[3].1 == line[2].1, "its head `up` over it on paper");
        assert_eq!(letters(&d, upper, 1), reads, "and still reads the level's height");
        assert_eq!(h.s.model.elevation(upper), 3200.0);
        // Twice the scale, the same paper.
        run(&mut h.s, "scale", json!({"view": h.section, "scale": 100}));
        assert_eq!(run(&mut h.s, "level_head", json!({"view": h.section, "levels": [upper]}))["levels"][0]["right"]["jog"], *jog);
        // By hand, only what is given changes; and away again.
        run(&mut h.s, "level_head", json!({"view": h.section, "levels": [upper], "end": "right", "jog": {"up": -12, "bend": 30}}));
        let ends = level_heads::of_element(&h.s.model.elements[&h.section]).unwrap()[&h.s.model.guid(upper)];
        let now = ends.end(End::Right).jog.unwrap();
        assert_eq!((now.up, now.bend, json!(now.knee)), (-12.0, 30.0, jog["knee"].clone()));
        // An end whose head is off has nothing to jog, and draws straight.
        run(&mut h.s, "level_head", json!({"view": h.section, "levels": [upper], "end": "right", "on": false}));
        assert_eq!(level(&drawn(&h.s.model, h.section).0, upper).0.len(), 2);
        run(&mut h.s, "level_head", json!({"view": h.section, "levels": [upper], "on": null, "jog": false}));
        assert!(level_heads::of_element(&h.s.model.elements[&h.section]).unwrap().is_empty());
    }

    #[test]
    fn a_stack_of_close_levels_jogs_each_clear_of_all() {
        let mut h = house();
        let near = [3050.0, 3100.0].map(|z| run(&mut h.s, "level", json!({"elevation": z}))["id"].as_u64().unwrap());
        let all = [h.levels[1], h.levels[2], near[0], near[1]];
        run(&mut h.s, "level_head", json!({"view": h.section, "levels": all, "end": "right", "jog": true}));
        let (d, _) = drawn(&h.s.model, h.section);
        let mut boxes: Vec<[Px; 2]> = all.iter().map(|l| level(&d, *l).1[1].unwrap()).collect();
        boxes.sort_by(|a, b| a[0].1.total_cmp(&b[0].1));
        assert!(boxes.windows(2).all(|w| w[0][1].1 < w[1][0].1), "{boxes:?}");
    }

    /// How high the heads at the right of `levels` stand in the view, up, their boxes' top and bottom.
    fn heads_up(m: &Model, view: Id, levels: &[Id]) -> Vec<(f32, f32)> {
        let (d, _) = drawn(m, view);
        levels.iter().map(|l| level(&d, *l).1[1].unwrap()).map(|[top, bottom]| (-top.1, -bottom.1)).collect()
    }

    #[test]
    fn several_jogged_at_once_stand_in_their_levels_order() {
        for heights in [vec![2700, 2800, 2900, 3000], vec![2700, 2900, 3000], vec![2700, 2720, 3000, 3020, 5000], vec![2800, 2800, 3300]] {
            let mut h = house();
            run(&mut h.s, "delete", json!({"ids": [h.levels[2]]}));
            run(&mut h.s, "modify", json!({"ids": [h.levels[1]], "elevation": 9000}));
            let levels: Vec<Id> = heights.iter().map(|z| run(&mut h.s, "level", json!({"elevation": z}))["id"].as_u64().unwrap()).collect();
            let mut said = Vec::new();
            let start = h.s.model.clone();
            for turn in 0..levels.len() * 2 {
                let mut asked = levels.clone();
                asked.rotate_left(turn % levels.len());
                if turn >= levels.len() {
                    asked.reverse();
                }
                h.s.model = start.clone();
                run(&mut h.s, "level_head", json!({"view": h.section, "levels": asked, "jog": true}));
                let up = heads_up(&h.s.model, h.section, &levels);
                assert!(up.windows(2).all(|w| w[0].0 < w[1].1), "{heights:?} asked as {asked:?}: {up:?}");
                said.push(level_heads::of_element(&h.s.model.elements[&h.section]).unwrap().clone());
            }
            assert!(said.windows(2).all(|w| w[0] == w[1]), "{heights:?}: the same whatever the order: {said:?}");
        }
    }

    #[test]
    fn several_jogged_at_once_leave_no_jog_too_short_to_see() {
        // Three levels, from well on each other to clear, by quarters of a millimetre on paper.
        for step in (100..700).step_by(25) {
            let mut h = house();
            run(&mut h.s, "scale", json!({"view": h.section, "scale": 100}));
            run(&mut h.s, "delete", json!({"ids": [h.levels[2]]}));
            let mut levels = vec![h.levels[1]];
            for z in [3000 + step, 3100 + 2 * step] {
                levels.push(run(&mut h.s, "level", json!({"elevation": z}))["id"].as_u64().unwrap());
            }
            run(&mut h.s, "level_head", json!({"view": h.section, "levels": levels, "end": "right", "jog": true}));
            let ups: Vec<f64> =
                levels.iter().filter_map(|l| level_heads::ends_of(&h.s.model, h.section, l).end(End::Right).jog.map(|j| j.up)).collect();
            assert!(ups.iter().all(|up| up.abs() >= 0.5), "{step}: {ups:?}");
            assert!(step < 600 || ups.is_empty(), "{step}: clear already: {ups:?}");
        }
    }

    #[test]
    fn heads_not_named_or_jogged_already_stay_and_the_rest_fit_round_them() {
        let mut h = house();
        let [_, plate, upper] = h.levels;
        let mut add = |z: i32| run(&mut h.s, "level", json!({"elevation": z}))["id"].as_u64().unwrap();
        let (low, high) = (add(2900), add(3300));
        run(&mut h.s, "level_head", json!({"view": h.section, "levels": [upper], "end": "right", "jog": {"up": 6}}));
        let was = heads_up(&h.s.model, h.section, &[plate, upper]);
        run(&mut h.s, "level_head", json!({"view": h.section, "levels": [high, upper, low], "end": "right", "jog": true}));
        assert_eq!(heads_up(&h.s.model, h.section, &[plate, upper]).len(), was.len());
        let own = |l: Id| level_heads::ends_of(&h.s.model, h.section, l).end(End::Right).jog.map(|j| j.up);
        assert_eq!((own(plate), own(upper)), (None, Some(6.0)));
        let up = heads_up(&h.s.model, h.section, &[low, plate, upper, high]);
        assert!(up.windows(2).all(|w| w[0].0 < w[1].1), "{up:?}");
        // No room between two that stay: clear all the same, wherever there is some.
        let between = run(&mut h.s, "level", json!({"elevation": 3100}))["id"].as_u64().unwrap();
        let below = run(&mut h.s, "level", json!({"elevation": 0}))["id"].as_u64().unwrap();
        run(&mut h.s, "level_head", json!({"view": h.section, "levels": [below, between], "end": "right", "jog": true}));
        let mut up = heads_up(&h.s.model, h.section, &[low, plate, between, upper, high]);
        up.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(up.windows(2).all(|w| w[0].0 < w[1].1), "{up:?}");
    }

    #[test]
    fn a_long_jog_on_a_short_line_stays_on_it() {
        let mut h = house();
        run(&mut h.s, "level_type", json!({"name": "Level Head", "heads": "both"}));
        run(&mut h.s, "level_head", json!({"view": h.section, "levels": "all", "jog": {"bend": 300, "knee": 290, "up": 20}}));
        let (line, _) = level(&drawn(&h.s.model, h.section).0, h.levels[1]);
        assert!(line.windows(2).all(|w| w[0].0 <= w[1].0 + 0.01), "never back over itself: {line:?}");
    }

    #[test]
    fn bad_input_is_refused_with_what_to_fix() {
        let mut h = house();
        let before = h.s.model.clone();
        let v = h.section;
        for (p, says) in [
            (json!({"levels": "all"}), "`view` is required"),
            (json!({"view": "Level 1", "levels": "all"}), "isn't a section"),
            (json!({"view": v}), "`levels`"),
            (json!({"view": v, "levels": ["Attic"]}), "Upper Floor"),
            (json!({"view": v, "levels": [v]}), "isn't a level"),
            (json!({"view": v, "levels": "all", "end": "top"}), "left, right or both"),
            (json!({"view": v, "levels": "all", "on": "yes"}), "`on`"),
            (json!({"view": v, "levels": "all", "jog": 4}), "`jog`"),
            (json!({"view": v, "levels": "all", "jog": {"rise": 4}}), "`rise`"),
            (json!({"view": v, "levels": "all", "jog": {"up": 1e9}}), "`up`"),
            (json!({"view": v, "levels": "all", "jog": {"up": 0}}), "`up`"),
            (json!({"view": v, "levels": "all", "jog": {"bend": 2, "knee": 5}}), "`knee`"),
            (json!({"view": v, "levels": "all", "jog": {"knee": -5}}), "`knee`"),
        ] {
            let e = fails(&mut h.s, "level_head", p.clone());
            assert!(e.contains(says), "{p}: {e}");
        }
        assert!(h.s.model == before);
    }

    #[test]
    fn a_deleted_levels_heads_go_with_it_and_undo_brings_them_back() {
        let mut h = house();
        let upper = h.levels[2];
        run(&mut h.s, "level_head", json!({"view": h.section, "levels": [upper], "end": "left", "on": true}));
        let heads = |m: &Model| level_heads::of_element(&m.elements[&h.section]).unwrap().len();
        run(&mut h.s, "delete", json!({"ids": [upper]}));
        assert_eq!(heads(&h.s.model), 0);
        run(&mut h.s, "undo", json!({}));
        assert_eq!(heads(&h.s.model), 1);
        // A copied view keeps them.
        let copy = run(&mut h.s, "duplicate_view", json!({"view": h.section}))["id"].as_u64().unwrap();
        assert_eq!(sides(&h.s.model, copy, upper), [true, true]);
    }

    #[test]
    fn a_callout_has_heads_of_its_own() {
        let mut h = house();
        let [_, plate, _] = h.levels;
        run(&mut h.s, "level_head", json!({"view": h.section, "levels": [plate], "end": "left", "on": true}));
        let detail = run(&mut h.s, "detail_view", json!({"view": h.section, "region": [[500, 2500], [3500, 3600]], "scale": 20}))["id"]
            .as_u64()
            .unwrap();
        assert!(!level_heads::shows(&h.s.model, detail, plate, End::Left));
        run(&mut h.s, "level_head", json!({"view": detail, "levels": [plate], "on": true}));
        assert!(level_heads::shows(&h.s.model, detail, plate, End::Left));
        assert_eq!(sides(&h.s.model, detail, plate), [true, true]);
    }

    /// Where the model's origin and its title stand on the sheet, mm, and the frame.
    fn on_paper(s: &Session, id: Id) -> (P2, P2, Viewport) {
        let Some(Element::Viewport(vp)) = s.model.elements.get(id) else { panic!("a viewport") };
        let (view, corner) = sheet::frame(&s.model, id).unwrap();
        let q = view.px(P2(0.0, 0.0));
        let paper = s.model.sheet_paper(vp.sheet).unwrap();
        let at = P2(f64::from(q.0 + corner.0) / sheet::DENSITY, paper.1 - f64::from(q.1 + corner.1) / sheet::DENSITY);
        // The frame turns about its middle.
        let (sin, cos) = vp.angle.to_radians().sin_cos();
        let d = at - vp.at;
        let at = vp.at + P2(d.0 * cos - d.1 * sin, d.0 * sin + d.1 * cos);
        (at, sheet::title_bounds(&s.model, id).unwrap()[0], vp.clone())
    }

    #[test]
    fn the_drawing_and_its_title_stay_where_they_are_on_a_sheet() {
        for angle in [0, 90] {
            let mut h = house();
            run(&mut h.s, "family", serde_json::from_str(include_str!("fixtures/title_block.json")).unwrap());
            run(&mut h.s, "sheet", json!({"number": "A1", "name": "Sections", "title_block": "Test Title Block: A1"}));
            run(&mut h.s, "place", json!({"sheet": "A1", "view": h.section, "at": [400, 300], "angle": angle}));
            let id = *h.s.model.elements.iter().find(|(_, e)| matches!(e, Element::Viewport(_))).unwrap().0;
            let (model, title, was) = on_paper(&h.s, id);
            let near = |a: P2, b: P2| (a.0 - b.0).abs() < 0.25 && (a.1 - b.1).abs() < 0.25;
            for (command, p) in [
                ("level_head", json!({"view": h.section, "levels": "all", "end": "left", "on": true})),
                ("level_head", json!({"view": h.section, "levels": "all", "end": "right", "on": false})),
                ("level_head", json!({"view": h.section, "levels": ["Upper Floor"], "end": "left", "jog": {"up": 60, "bend": 70}})),
                ("level_head", json!({"view": h.section, "levels": "all", "on": null, "jog": false})),
                ("level_type", json!({"name": "Level Head", "heads": "both"})),
                ("level_type", json!({"name": "Level Head", "heads": "right"})),
            ] {
                run(&mut h.s, command, p.clone());
                let (m, t, vp) = on_paper(&h.s, id);
                assert!(near(m, model), "{angle}°, {p}: the model went from {model:?} to {m:?}");
                assert!(near(t, title), "{angle}°, {p}: the title went from {title:?} to {t:?}");
                let there = p["on"].is_null() && p["jog"] == json!(false) || p["heads"] == json!("right");
                assert_eq!(near(vp.at, was.at) && near(vp.title_offset, was.title_offset), there, "{angle}°, {p}: {vp:?}");
            }
        }
    }

    #[test]
    fn whatever_changes_the_heads_the_drawing_stays_where_it_is_on_a_sheet() {
        for angle in [0, 90] {
            let mut h = house();
            let [first, plate, upper] = h.levels;
            // The walls reach past every level, so that only its head goes with one deleted.
            run(&mut h.s, "wall", json!({"points": [[0, 3000], [2000, 3000]], "height": 5000}));
            run(&mut h.s, "level_type", json!({"name": "Both Ends", "like": "Level Head", "heads": "both"}));
            run(&mut h.s, "level_head", json!({"view": h.section, "levels": [upper], "end": "right", "jog": {"up": 80, "bend": 90}}));
            run(&mut h.s, "family", serde_json::from_str(include_str!("fixtures/title_block.json")).unwrap());
            run(&mut h.s, "sheet", json!({"number": "A1", "name": "Sections", "title_block": "Test Title Block: A1"}));
            run(&mut h.s, "place", json!({"sheet": "A1", "view": h.section, "at": [400, 300], "angle": angle}));
            let id = *h.s.model.elements.iter().find(|(_, e)| matches!(e, Element::Viewport(_))).unwrap().0;
            let (model, title, mut was) = on_paper(&h.s, id);
            let near = |a: P2, b: P2| (a.0 - b.0).abs() < 0.25 && (a.1 - b.1).abs() < 0.25;
            for (command, p) in [
                ("modify", json!({"ids": [first, plate], "type": "Both Ends"})),
                ("modify", json!({"ids": [plate], "name": "The plate of the upper floor's outer walls"})),
                ("delete", json!({"ids": [upper]})),
                ("undo", json!({})),
            ] {
                run(&mut h.s, command, p.clone());
                let (m, t, vp) = on_paper(&h.s, id);
                assert!(near(m, model), "{angle}°, {command} {p}: the model went from {model:?} to {m:?}");
                assert!(near(t, title), "{angle}°, {command} {p}: the title went from {title:?} to {t:?}");
                assert!(!near(vp.at, was.at), "{angle}°, {command} {p}: its frame has another room");
                was = vp;
            }
            // Moved by hand, it is where it was put.
            run(&mut h.s, "modify", json!({"ids": [id], "at": [420, 310]}));
            assert_eq!(on_paper(&h.s, id).2.at, P2(420.0, 310.0));
        }
    }

    #[test]
    fn the_view_has_room_for_the_heads_it_shows() {
        let mut h = house();
        let inside = |m: &Model| {
            let v = render::section_fit(m, h.section, 1200, 700);
            let d = render::section(m, h.section, v);
            let all = h.levels.map(|l| level(&d, l).1);
            all.iter().flatten().flatten().all(|[lo, hi]| lo.0 >= 0.0 && lo.1 >= 0.0 && hi.0 <= 1200.0 && hi.1 <= 700.0)
        };
        assert!(inside(&h.s.model));
        run(&mut h.s, "level_type", json!({"name": "Level Head", "heads": "both", "text_size": 5}));
        assert!(inside(&h.s.model), "both sides");
        run(&mut h.s, "level_head", json!({"view": h.section, "levels": ["Upper Floor"], "jog": {"up": 80, "bend": 30}}));
        assert!(inside(&h.s.model), "and up");
    }

    #[test]
    fn a_heading_family_at_the_left_is_the_rights_mirror_image() {
        let mut h = house();
        let family = json!({
            "name": "House Level", "category": "annotation",
            "parameters": [{"name": "Name", "kind": "text", "instance": true, "value": "?"}],
            "types": {"Standard": {}},
            "symbols": [
                {"line": [[0, 0], [6, 4], [6, -1]]},
                {"text": {"at": [8, 1], "height": 2.5, "value": "{Name}"}}
            ]
        });
        run(&mut h.s, "family", family);
        run(
            &mut h.s,
            "level_type",
            json!({"name": "Level Head", "heads": "both", "symbol": "annotation_family",
                "heading": {"family": {"family": "House Level", "offset": [2, 0], "bindings": {"Name": "{name}"}}}}),
        );
        let (d, _) = drawn(&h.s.model, h.section);
        let (line, [left, right]) = level(&d, h.levels[1]);
        let (a, b, left, right) = (line[0], *line.last().unwrap(), left.unwrap(), right.unwrap());
        assert!((a.0 - left[1].0 - (right[0].0 - b.0)).abs() < 0.6, "its offset turned: {left:?} {right:?}");
        assert!((a.0 - left[0].0 - (right[1].0 - b.0)).abs() < 3.0, "as wide: {left:?} {right:?}");
        assert!((left[0].1 - right[0].1).abs() < 0.6 && (left[1].1 - right[1].1).abs() < 0.6, "upright: {left:?} {right:?}");
    }
}
