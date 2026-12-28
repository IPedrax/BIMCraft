//! What is drawn of a view on a sheet stays where it is on the paper when the view's frame grows or shrinks.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::geom::P2;
    use bimcraft_core::model::{Element, Id};
    use bimcraft_core::sheet;
    use serde_json::{Value, json};

    fn run(s: &mut Session, command: &str, p: Value) -> Value {
        s.execute(command, &p).unwrap_or_else(|e| panic!("{command} {p}: {e}"))
    }

    /// A wall 8 m long in an empty project, and a sheet.
    fn project() -> Session {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "height": 3000}));
        run(&mut s, "sheet", json!({"number": "A1", "name": "Sheet", "title_block": "none"}));
        s
    }

    fn place(s: &mut Session, view: &Value, angle: f64) -> Id {
        run(s, "place", json!({"sheet": "A1", "view": view, "scale": 100, "at": [200, 150], "angle": angle}))["id"].as_u64().unwrap()
    }

    /// Where point `p` of the view is on its paper, mm, the viewport's turn about its middle in it.
    fn on_paper(s: &Session, id: Id, p: P2) -> P2 {
        let Some(Element::Viewport(vp)) = s.model.elements.get(id) else { panic!("no viewport {id}") };
        let (v, _) = sheet::frame(&s.model, id).unwrap();
        let (x, y) = v.px(p);
        let d = P2(f64::from(x) - f64::from(v.width) / 2.0, f64::from(v.height) / 2.0 - f64::from(y)) * (1.0 / sheet::DENSITY);
        let (sin, cos) = vp.angle.to_radians().sin_cos();
        vp.at + P2(d.0 * cos - d.1 * sin, d.0 * sin + d.1 * cos)
    }

    #[track_caller]
    fn near(a: P2, b: P2, what: &str) {
        assert!((a.0 - b.0).abs() < 0.25 && (a.1 - b.1).abs() < 0.25, "{what}: went from {b:?} to {a:?}");
    }

    #[test]
    fn a_plan_stays_still_when_walls_go_past_its_edge() {
        for angle in [0.0, 90.0, 30.0] {
            let mut s = project();
            let id = place(&mut s, &json!("Level 1"), angle);
            let was = on_paper(&s, id, P2(0.0, 0.0));
            let wall = run(&mut s, "wall", json!({"points": [[0, 0], [0, 6000]], "height": 3000}))["ids"][0].clone();
            near(on_paper(&s, id, P2(0.0, 0.0)), was, "a wall drawn up");
            run(&mut s, "wall", json!({"points": [[0, 0], [-9000, -4000]], "height": 3000}));
            near(on_paper(&s, id, P2(0.0, 0.0)), was, "a wall drawn down and left");
            run(&mut s, "delete", json!({"ids": [wall]}));
            near(on_paper(&s, id, P2(0.0, 0.0)), was, "a wall deleted");
            run(&mut s, "undo", json!({}));
            run(&mut s, "undo", json!({}));
            run(&mut s, "undo", json!({}));
            let Some(Element::Viewport(vp)) = s.model.elements.get(id) else { panic!() };
            assert_eq!(vp.at, P2(200.0, 150.0), "undone, it is where it was put");
        }
    }

    #[test]
    fn a_plan_stays_still_when_its_crop_is_dragged() {
        let mut s = project();
        run(&mut s, "crop", json!({"view": "Level 1", "region": [[-1000, -1000], [9000, 5000]]}));
        let id = place(&mut s, &json!("Level 1"), 0.0);
        let was = on_paper(&s, id, P2(0.0, 0.0));
        run(&mut s, "crop", json!({"view": "Level 1", "region": [[-1000, -1000], [15000, 5000]]}));
        near(on_paper(&s, id, P2(0.0, 0.0)), was, "the crop's right edge dragged");
    }

    #[test]
    fn an_elevation_and_a_section_stay_still() {
        for kind in ["elevation", "section"] {
            let mut s = project();
            let p = match kind {
                "elevation" => json!({"reference": [[0, 0], [8000, 0]], "at": [4000, -3000]}),
                _ => json!({"start": [0, -2000], "end": [8000, -2000]}),
            };
            let view = run(&mut s, kind, p)["id"].clone();
            let id = place(&mut s, &view, 0.0);
            // By the height and the far end of the wall, which measure along the section's own line.
            let along = |s: &Session, x: f64| {
                let g = s.model.section_geometry(view.as_u64().unwrap()).unwrap();
                P2((P2(x, 0.0) - g.start).dot((g.end - g.start).unit()), 0.0)
            };
            let was = on_paper(&s, id, along(&s, 8000.0));
            run(&mut s, "wall", json!({"points": [[8000, 0], [14000, 0]], "height": 9000}));
            near(on_paper(&s, id, along(&s, 8000.0)), was, &format!("{kind}, a taller wall farther out"));
            run(&mut s, "level", json!({"name": "Roof", "elevation": 15000}));
            near(on_paper(&s, id, along(&s, 8000.0)), was, &format!("{kind}, a level over all"));
        }
    }

    #[test]
    fn a_drafting_view_stays_still_and_its_title_makes_way() {
        let mut s = project();
        let view = run(&mut s, "drafting_view", json!({"name": "Detail", "scale": 10}))["id"].clone();
        run(&mut s, "detail_line", json!({"view": view, "points": [[0, 0], [500, 0], [500, 300]]}));
        let id = place(&mut s, &view, 0.0);
        let was = on_paper(&s, id, P2(0.0, 0.0));
        let title = sheet::title_bounds(&s.model, id).unwrap();
        run(&mut s, "detail_line", json!({"view": view, "points": [[0, 0], [0, 2000]]}));
        near(on_paper(&s, id, P2(0.0, 0.0)), was, "a line drawn up");
        near(sheet::title_bounds(&s.model, id).unwrap()[0], title[0], "the title, with nothing drawn on its side");
        run(&mut s, "detail_line", json!({"view": view, "points": [[0, 0], [0, -4000]]}));
        near(on_paper(&s, id, P2(0.0, 0.0)), was, "a line drawn down");
        let foot = on_paper(&s, id, P2(0.0, -4000.0));
        assert!(sheet::title_bounds(&s.model, id).unwrap()[1].1 < foot.1, "the title stands under what was drawn");
    }

    #[test]
    fn a_viewport_moved_by_hand_goes_where_it_is_put() {
        let mut s = project();
        let id = place(&mut s, &json!("Level 1"), 0.0);
        run(&mut s, "modify", json!({"ids": [id], "at": [120, 90]}));
        let Some(Element::Viewport(vp)) = s.model.elements.get(id) else { panic!() };
        assert_eq!(vp.at, P2(120.0, 90.0));
    }
}
