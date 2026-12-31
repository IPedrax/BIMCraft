//! Cropped sections, elevations and their details on a sheet (issue 1036): the crop stands centred where the view is placed, its
//! frame keeps room only for what is drawn round it, and nothing past the crop is painted over its neighbours. Nor does what any
//! view leaves blank cover the view beside it.
#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use bimcraft_core::engine::Session;
    use bimcraft_core::geom::P2;
    use bimcraft_core::render::{PAPER, POCHE, Prim};
    use bimcraft_core::sheet::{self, DENSITY};

    fn run(s: &mut Session, name: &str, p: Value) -> Value {
        s.execute(name, &p).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    fn id(v: &Value) -> u64 {
        v["id"].as_u64().unwrap()
    }

    /// A wall on a floor, a section across them named `name` cropped to `region` at 1 : 10, and its id.
    fn section(s: &mut Session, name: &str, region: [[f64; 2]; 2]) -> u64 {
        let v = id(&run(s, "section", json!({"start": [3000, -600], "end": [3000, 600], "name": name, "depth": 300})));
        run(s, "crop", json!({"view": v, "region": region}));
        run(s, "scale", json!({"view": v, "scale": 10}));
        v
    }

    fn house() -> Session {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]]}));
        run(&mut s, "floor", json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]]}));
        let family = serde_json::from_str(include_str!("fixtures/title_block.json")).unwrap();
        run(&mut s, "family", family);
        run(&mut s, "sheet", json!({"number": "A1", "name": "Details", "title_block": "Test Title Block: A3"}));
        s
    }

    fn place(s: &mut Session, view: u64, at: [f64; 2]) -> u64 {
        id(&run(s, "place", json!({"sheet": "A1", "view": view, "at": at, "title_visible": false})))
    }

    /// Where point `p` of viewport `vp`'s view comes on the paper, mm from its bottom left corner.
    fn on_paper(s: &Session, vp: u64, p: P2) -> P2 {
        let (view, (ox, oy)) = sheet::frame(&s.model, vp).unwrap();
        let (x, y) = view.px(p);
        P2(f64::from(ox + x) / DENSITY, 297.0 - f64::from(oy + y) / DENSITY)
    }

    /// Whether two points on paper are the same, to a pixel of the sheet.
    fn near(a: P2, b: P2) -> bool {
        a.dist(b) < 1.0 / DENSITY
    }

    const TOP: [[f64; 2]; 2] = [[200.0, 2300.0], [1000.0, 3100.0]];
    const BASE: [[f64; 2]; 2] = [[200.0, -300.0], [1000.0, 500.0]];

    /// A picture behind the building runs past the crop in the section; on the sheet it is cut there, as the section's own is.
    #[test]
    fn a_picture_behind_a_cropped_section_covers_nothing_past_the_crop() {
        let mut s = house();
        let v = section(&mut s, "Back", BASE);
        let vp = place(&mut s, v, [150.0, 150.0]);
        let red = [220, 20, 20, 255].repeat(32 * 32);
        let data = bimcraft_core::photos::placed_pixels(32, 32, &red).unwrap();
        run(&mut s, "image", json!({"data": data, "view": v, "at": [400, 100], "width": 3000, "front": false}));
        let sheet = s.model.sheet_numbered("A1").unwrap();
        let d = sheet::draw(&s.model, sheet).unwrap();
        let pm = tiny_skia::Pixmap::decode_png(&bimcraft_core::render::png(&d).unwrap()).unwrap();
        let red_at = |p: P2| {
            let on = on_paper(&s, vp, p);
            let px = pm.pixel((on.0 * DENSITY) as u32, ((297.0 - on.1) * DENSITY) as u32).unwrap();
            px.red() > 200 && px.green() < 60
        };
        // Along the line from the crop's own start: inside the crop, 800 mm wide; and 100 mm past each of its sides.
        assert!(red_at(P2(50.0, 450.0)) || red_at(P2(750.0, 450.0)), "it shows inside the crop");
        for p in [P2(-100.0, 100.0), P2(900.0, 100.0), P2(400.0, -400.0), P2(400.0, 600.0)] {
            assert!(!red_at(p), "it shows past the crop at {p:?}");
        }
    }

    #[test]
    fn a_cropped_sections_crop_is_centred_where_it_is_placed_whatever_shows_round_it() {
        for (levels, grid) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut s = house();
            if grid {
                run(&mut s, "grid", json!({"start": [-1000, 0], "end": [7000, 0]}));
            }
            let v = section(&mut s, "Wall top", TOP);
            if !levels {
                run(&mut s, "graphics", json!({"view": v, "hide": ["level"]}));
            }
            let vp = place(&mut s, v, [150.0, 220.0]);
            // Along the section from its cropped start, and up.
            let middle = on_paper(&s, vp, P2(400.0, 2700.0));
            assert!(near(middle, P2(150.0, 220.0)), "levels {levels}, grid {grid}: {middle:?}");
            let P2(w, h) = sheet::size(&s.model, v, 10.0).unwrap();
            // The crop's 80 mm and 12 mm either side; more only for the names of levels, and for grids past it.
            assert_eq!((w - 104.0).abs() < 0.5, !levels, "levels {levels}, grid {grid}: {w} wide");
            assert_eq!((h - 104.0).abs() < 0.5, !grid, "levels {levels}, grid {grid}: {h} high");
        }
    }

    /// Level 1 and Level 2 are out of this crop, so none is named past its end.
    #[test]
    fn levels_out_of_the_crop_take_no_room() {
        let mut s = house();
        let v = section(&mut s, "Middle", [[200.0, 1000.0], [1000.0, 1800.0]]);
        assert!((sheet::size(&s.model, v, 10.0).unwrap().0 - 104.0).abs() < 0.5);
    }

    /// What viewports paint their paper and their pictures over, mm on paper: its least and greatest corners, by viewport.
    fn painted(s: &Session, vp: u64) -> [P2; 2] {
        let sheet = s.model.elements.iter().find(|(_, e)| matches!(e, bimcraft_core::model::Element::Sheet(_))).map(|(id, _)| *id).unwrap();
        let d = sheet::draw(&s.model, sheet).unwrap();
        let vp = s.model.elements.id(vp).unwrap();
        let mut pts: Vec<(f32, f32)> = Vec::new();
        for (prim, owner) in d.prims.iter().zip(&d.owners) {
            match prim {
                _ if *owner != Some(vp) => {}
                Prim::Fill { rings, color } if *color == PAPER => pts.extend(rings.iter().flatten()),
                Prim::Image { at, width, height, .. } => pts.extend([*at, (at.0 + *width as f32, at.1 + *height as f32)]),
                _ => {}
            }
        }
        let mm = |x: f32| f64::from(x) / DENSITY;
        let fold = |f: fn(f32, f32) -> f32, from: f32| pts.iter().fold((from, from), |a, p| (f(a.0, p.0), f(a.1, p.1)));
        let (lo, hi) = (fold(f32::min, f32::MAX), fold(f32::max, f32::MIN));
        [P2(mm(lo.0), 297.0 - mm(hi.1)), P2(mm(hi.0), 297.0 - mm(lo.1))]
    }

    #[test]
    fn a_cropped_section_paints_nothing_past_its_crop_over_the_view_beside_it() {
        let mut s = house();
        let (top, base) = (section(&mut s, "Wall top", TOP), section(&mut s, "Wall base", BASE));
        // With a grid through both, their frames run into each other: only what is drawn crosses.
        run(&mut s, "grid", json!({"start": [-1000, 0], "end": [7000, 0]}));
        let up = place(&mut s, top, [150.0, 220.0]);
        let down = place(&mut s, base, [150.0, 120.0]);
        for (vp, y) in [(up, 220.0), (down, 120.0)] {
            let [lo, hi] = painted(&s, vp);
            let slack = 2.0 / DENSITY;
            assert!(lo.0 >= 110.0 - slack && hi.0 <= 190.0 + slack, "{lo:?} to {hi:?}");
            assert!(lo.1 >= y - 40.0 - slack && hi.1 <= y + 40.0 + slack, "{lo:?} to {hi:?}");
        }
        // The upper section's wall is still there at the foot of its crop, which the lower one's frame reaches over.
        let sheet = s.model.elements.iter().find(|(_, e)| matches!(e, bimcraft_core::model::Element::Sheet(_))).map(|(id, _)| *id).unwrap();
        let d = sheet::draw(&s.model, sheet).unwrap();
        let image = tiny_skia::Pixmap::decode_png(&bimcraft_core::render::png(&d).unwrap()).unwrap();
        let foot = on_paper(&s, up, P2(350.0, 2320.0));
        let (x, y) = d.view.px(foot);
        let c = image.pixel(x as u32, y as u32).unwrap();
        assert_eq!((c.red(), c.green(), c.blue()), (POCHE.0, POCHE.1, POCHE.2), "the wall cut at {foot:?}");
    }

    /// A drafting view `name` at 1 : 10, cropped to 80 x 48 mm of paper if `crop`: a line across it and an upright one at its right
    /// end. Its id.
    fn drafting(s: &mut Session, name: &str, crop: bool) -> u64 {
        let mut p = json!({"name": name, "scale": 10});
        if crop {
            p["crop"] = json!([[-400, -240], [400, 240]]);
        }
        let v = id(&run(s, "drafting_view", p));
        run(s, "detail_line", json!({"view": v, "start": [-380, 0], "end": [380, 0]}));
        run(s, "detail_line", json!({"view": v, "start": [380, -60], "end": [380, 60]}));
        v
    }

    fn drawn(s: &Session) -> bimcraft_core::render::Drawing {
        sheet::draw(&s.model, s.model.sheet_numbered("A1").unwrap()).unwrap()
    }

    /// Two details 6 mm apart: the room round each, 12 mm where it is cropped and more where it isn't, runs over the other's lines.
    #[test]
    fn what_a_drafting_view_leaves_blank_hides_nothing_of_the_view_beside_it() {
        for crop in [true, false] {
            let mut s = house();
            let (a, b) = (drafting(&mut s, "Left", crop), drafting(&mut s, "Right", crop));
            let (left, right) = (place(&mut s, a, [100.0, 150.0]), place(&mut s, b, [186.0, 150.0]));
            let d = drawn(&s);
            let image = tiny_skia::Pixmap::decode_png(&bimcraft_core::render::png(&d).unwrap()).unwrap();
            let inked = |vp: u64, p: P2| {
                let (x, y) = d.view.px(on_paper(&s, vp, p));
                (-1..=1).any(|i| (-1..=1).any(|j| image.pixel((x as i32 + i) as u32, (y as i32 + j) as u32).unwrap().red() < 200))
            };
            for vp in [left, right] {
                for p in [P2(-375.0, 0.0), P2(0.0, 0.0), P2(370.0, 0.0), P2(380.0, -50.0), P2(380.0, 50.0)] {
                    assert!(inked(vp, p), "cropped {crop}, viewport {vp}: nothing at {p:?}");
                }
                assert!(!inked(vp, P2(0.0, 100.0)), "blank over the line");
            }
            // A click takes the view it is over: cropped, each up to the edge of its own crop.
            let picked = |vp: u64, p: P2| d.pick(d.view.px(on_paper(&s, vp, p)), 2.0);
            assert_eq!(picked(right, P2(-390.0, 100.0)), Some(right));
            if crop {
                assert_eq!(picked(left, P2(390.0, 100.0)), Some(left));
            }
        }
    }

    /// A view turned on its sheet has its paper turned with it.
    #[test]
    fn a_turned_drafting_views_paper_turns_with_it() {
        let mut s = house();
        let v = drafting(&mut s, "Turned", true);
        let vp = id(&run(&mut s, "place", json!({"sheet": "A1", "view": v, "at": [150, 150], "angle": 90, "title_visible": false})));
        let [lo, hi] = painted(&s, vp);
        assert!((hi.0 - lo.0 - 48.0).abs() < 0.5 && (hi.1 - lo.1 - 80.0).abs() < 0.5, "{lo:?} to {hi:?}");
    }

    /// A schedule over a drawing is read over its own paper, as before.
    #[test]
    fn a_table_keeps_its_paper_over_the_view_under_it() {
        let mut s = house();
        let v = drafting(&mut s, "Under", true);
        let under = place(&mut s, v, [150.0, 150.0]);
        let table = id(&run(&mut s, "place", json!({"sheet": "A1", "view": "Wall Schedule", "at": [150, 150]})));
        let d = drawn(&s);
        let of = |vp: u64, what: fn(&Prim) -> bool| {
            let at = |i: usize| d.owners[i] == Some(vp) && what(&d.prims[i]);
            (0..d.prims.len()).filter(|i| at(*i)).collect::<Vec<_>>()
        };
        let lines = of(under, |p| matches!(p, Prim::Line { .. }));
        let paper = of(table, |p| matches!(p, Prim::Fill { color, .. } if *color == PAPER));
        assert!(lines.last().unwrap() < paper.first().unwrap(), "{lines:?}, {paper:?}");
    }

    /// A detail of a section is cropped to its fragment, and frames as a cropped section does.
    #[test]
    fn a_detail_of_a_section_is_centred_and_paints_its_fragment_only() {
        let mut s = house();
        let v = id(&run(&mut s, "section", json!({"start": [3000, -2000], "end": [3000, 5000]})));
        let detail = id(&run(&mut s, "detail_view", json!({"parent": v, "region": [[1600, 2300], [2400, 3100]], "scale": 10})));
        let vp = place(&mut s, detail, [150.0, 150.0]);
        // Drawn from its fragment's start, so the wall, 2000 mm along its parent, is in its middle.
        assert!(near(on_paper(&s, vp, P2(400.0, 2700.0)), P2(150.0, 150.0)));
        let [lo, hi] = painted(&s, vp);
        assert!(near(P2((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0), P2(150.0, 150.0)), "{lo:?} to {hi:?}");
        assert!((hi.0 - lo.0 - 80.0).abs() < 0.5 && (hi.1 - lo.1 - 80.0).abs() < 0.5, "{lo:?} to {hi:?}");
    }

    #[test]
    fn a_cropped_sections_title_starts_at_its_crop_whether_or_not_it_names_levels() {
        let mut s = house();
        let v = section(&mut s, "Wall top", TOP);
        let vp = id(&run(&mut s, "place", json!({"sheet": "A1", "view": v, "at": [150, 220]})));
        let left = |s: &Session| sheet::title_bounds(&s.model, s.model.elements.id(vp).unwrap()).unwrap()[0].0;
        assert!((left(&s) - 110.0).abs() < 0.3, "{}", left(&s));
        run(&mut s, "graphics", json!({"view": v, "hide": ["level"]}));
        assert!((left(&s) - 110.0).abs() < 0.3, "{}", left(&s));
    }

    /// A viewport whose level heads take another room moves so that its drawing stays: a cropped section's stays by its crop.
    #[test]
    fn a_level_renamed_moves_neither_a_cropped_section_nor_its_title() {
        let mut s = house();
        let v = section(&mut s, "Wall top", TOP);
        let vp = id(&run(&mut s, "place", json!({"sheet": "A1", "view": v, "at": [150, 220]})));
        let stands =
            |s: &Session| (on_paper(s, vp, P2(400.0, 2700.0)), sheet::title_bounds(&s.model, s.model.elements.id(vp).unwrap()).unwrap()[0]);
        let (was, wide) = (stands(&s), sheet::size(&s.model, v, 10.0).unwrap().0);
        let two = s.model.levels()[1].0;
        run(&mut s, "modify", json!({"id": two, "name": "Second floor, finished, over the garage"}));
        assert!(sheet::size(&s.model, v, 10.0).unwrap().0 > wide + 10.0, "the longer name takes more room");
        let now = stands(&s);
        assert!(near(now.0, was.0) && near(now.1, was.1), "{was:?} to {now:?}");
    }
}
