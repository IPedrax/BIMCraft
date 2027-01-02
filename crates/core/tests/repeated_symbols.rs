//! A repeating detail draws the symbols of the group it repeats: each as the same symbol is drawn placed by itself there, in a
//! plan, a section and a sheet.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::geom::P2;
    use bimcraft_core::model::Id;
    use bimcraft_core::render::{self, Drawing, Prim, View};
    use bimcraft_core::sheet;
    use serde_json::{Value, json};

    /// A millimetre a fifth of a pixel, round (1000, 1000).
    const VIEW: View = View { angle: 0.0, scale: 0.2, cx: 1000.0, cy: 1000.0, width: 1000, height: 1000 };

    fn run(s: &mut Session, command: &str, params: Value) -> Value {
        s.execute(command, &params).unwrap_or_else(|e| panic!("{command} {params}: {e}"))
    }

    fn id(v: &Value) -> Id {
        v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
    }

    fn level(s: &Session) -> Id {
        s.model.levels().first().unwrap_or_else(|| panic!("no level")).0
    }

    /// A session with group type `Sample`, one symbol of family `Mark` about its origin: a dot, a line and a letter, in the
    /// paper's millimetres, or with `options` as they say. Its plan is at 1 : 50, where the model's pens and the annotation's differ.
    fn sample(options: Value) -> Session {
        let dot = json!({"dot": {"centre": [0, 0], "radius": 0.5}});
        let letter = json!({"text": {"at": [1, 2], "height": 2, "value": "A"}});
        sample_of(options, json!([dot, {"line": [[0, 0], [3, 1]]}, letter]))
    }

    fn sample_of(options: Value, symbols: Value) -> Session {
        let mut s = Session::new();
        let types = json!({"Default": {}});
        run(&mut s, "family", json!({"name": "Mark", "category": "annotation", "options": options, "types": types, "symbols": symbols}));
        run(&mut s, "scale", json!({"view": "Level 1", "scale": 50}));
        let a = id(&run(&mut s, "annotation", json!({"view": "Level 1", "family": "Mark", "at": [0, 0]})));
        let group = id(&run(&mut s, "create_group", json!({"name": "Sample", "ids": [a], "origin": [0, 0]})));
        run(&mut s, "delete", json!({"ids": [group]}));
        s
    }

    fn repeat(s: &mut Session, view: &Value, start: [f64; 2], end: [f64; 2], spacing: f64) -> Id {
        let r = run(s, "repeating_detail", json!({"view": view, "type": "Sample", "start": start, "end": end, "spacing": spacing}));
        id(&r)
    }

    fn symbol(s: &mut Session, view: &Value, at: [f64; 2], angle: f64) -> Id {
        id(&run(s, "annotation", json!({"view": view, "family": "Mark", "at": at, "angle": angle})))
    }

    /// A fill or a line drawn: its points, px, its width, and what it is and its colour.
    #[derive(Debug)]
    struct Mark {
        pts: Vec<(f32, f32)>,
        width: f32,
        ink: String,
    }

    /// What `of` draws.
    fn marks(d: &Drawing, of: Id) -> Vec<Mark> {
        (d.prims.iter().zip(&d.owners))
            .filter(|(_, o)| **o == Some(of))
            .map(|(p, _)| match p {
                Prim::Fill { rings, color } => {
                    Mark { pts: rings.iter().flatten().copied().collect(), width: 0.0, ink: format!("fill {color:?}") }
                }
                Prim::Line { pts, width, color, .. } => Mark { pts: pts.clone(), width: *width, ink: format!("line {color:?}") },
                _ => panic!("neither a fill nor a line"),
            })
            .collect()
    }

    /// That `repeated` draws at each of `places` what the symbol `one`, placed at `at`, draws there.
    fn assert_repeats(d: &Drawing, (one, at): (Id, [f64; 2]), repeated: Id, places: &[[f64; 2]]) {
        let (single, all) = (marks(d, one), marks(d, repeated));
        assert!(single.len() >= 3, "the symbol placed by itself: {single:?}");
        assert_eq!(all.len(), single.len() * places.len(), "a symbol at each of {places:?}");
        let about = |pts: &[(f32, f32)], p: [f64; 2]| -> Vec<(f32, f32)> {
            let (x, y) = d.view.px(P2(p[0], p[1]));
            pts.iter().map(|q| (q.0 - x, q.1 - y)).collect()
        };
        for (drawn, place) in all.chunks(single.len()).zip(places) {
            for (a, b) in drawn.iter().zip(&single) {
                let (p, q) = (about(&a.pts, *place), about(&b.pts, at));
                let same = p.len() == q.len() && p.iter().zip(&q).all(|(p, q)| (p.0 - q.0).abs() < 0.05 && (p.1 - q.1).abs() < 0.05);
                assert!(same, "at {place:?}: {p:?}, where the symbol by itself is {q:?}");
                assert!((a.width - b.width).abs() < 1e-4, "at {place:?} a line {} px wide, {} by itself", a.width, b.width);
                assert_eq!(a.ink, b.ink, "at {place:?}");
            }
        }
    }

    const ALONG: [[f64; 2]; 5] = [[100.0, 400.0], [350.0, 400.0], [600.0, 400.0], [850.0, 400.0], [1100.0, 400.0]];

    #[test]
    fn a_plan_draws_a_generic_annotation_at_every_repeat() {
        let mut s = sample(json!({}));
        let plan = json!("Level 1");
        let one = symbol(&mut s, &plan, [1000.0, 0.0], 0.0);
        let r = repeat(&mut s, &plan, [100.0, 400.0], [1100.0, 400.0], 250.0);
        assert_repeats(&render::draw(&s.model, level(&s), VIEW), (one, [1000.0, 0.0]), r, &ALONG);
        // At its place in the draw order too, once the view's details are arranged.
        run(&mut s, "arrange", json!({"ids": [r], "to": "back"}));
        assert_repeats(&render::draw(&s.model, level(&s), VIEW), (one, [1000.0, 0.0]), r, &ALONG);
    }

    #[test]
    fn a_detail_item_repeats_at_the_models_size() {
        let mut s = sample(json!({"scale_with_view": false}));
        let plan = json!("Level 1");
        let one = symbol(&mut s, &plan, [1000.0, 0.0], 0.0);
        let r = repeat(&mut s, &plan, [100.0, 400.0], [1100.0, 400.0], 250.0);
        assert_repeats(&render::draw(&s.model, level(&s), VIEW), (one, [1000.0, 0.0]), r, &ALONG);
    }

    #[test]
    fn each_repeat_is_turned_along_the_line() {
        let mut s = sample(json!({}));
        let plan = json!("Level 1");
        let one = symbol(&mut s, &plan, [1000.0, 0.0], 90.0);
        let r = repeat(&mut s, &plan, [0.0, 0.0], [0.0, 1000.0], 500.0);
        assert_repeats(&render::draw(&s.model, level(&s), VIEW), (one, [1000.0, 0.0]), r, &[[0.0, 0.0], [0.0, 500.0], [0.0, 1000.0]]);
    }

    #[test]
    fn a_section_draws_them() {
        let mut s = sample(json!({}));
        let v = id(&run(&mut s, "section", json!({"start": [0, 0], "end": [2000, 0]})));
        run(&mut s, "scale", json!({"view": v, "scale": 50}));
        let view = json!(v);
        let one = symbol(&mut s, &view, [1000.0, 1000.0], 0.0);
        let r = repeat(&mut s, &view, [100.0, 400.0], [1100.0, 400.0], 250.0);
        assert_repeats(&render::section(&s.model, v, VIEW), (one, [1000.0, 1000.0]), r, &ALONG);
    }

    #[test]
    fn a_sheet_draws_them_at_the_papers_size() {
        let mut s = sample(json!({}));
        let on = id(&run(&mut s, "sheet", json!({"number": "S1", "name": "Details", "title_block": "none"})));
        let view = json!(on);
        let one = id(&run(&mut s, "annotation", json!({"sheet": "S1", "family": "Mark", "at": [50, 50]})));
        let r = repeat(&mut s, &view, [100.0, 100.0], [140.0, 100.0], 20.0);
        let d = sheet::draw(&s.model, on).unwrap_or_else(|| panic!("no sheet"));
        assert_repeats(&d, (one, [50.0, 50.0]), r, &[[100.0, 100.0], [120.0, 100.0], [140.0, 100.0]]);
    }

    #[test]
    fn a_view_is_framed_round_the_symbols_it_repeats() {
        let mut s = sample_of(json!({}), json!([{"line": [[-60, -60], [60, 60]]}]));
        let r = repeat(&mut s, &json!("Level 1"), [0.0, 0.0], [1000.0, 0.0], 500.0);
        let d = sheet::draw_view(&s.model, level(&s), 50.0).unwrap_or_else(|| panic!("nothing framed"));
        let drawn = marks(&d, r);
        assert_eq!(drawn.len(), 3);
        let (w, h) = (d.view.width as f32, d.view.height as f32);
        for (x, y) in drawn.iter().flat_map(|k| &k.pts) {
            assert!((0.0..=w).contains(x) && (0.0..=h).contains(y), "({x}, {y}) is off the {w} x {h} picture");
        }
    }
}
