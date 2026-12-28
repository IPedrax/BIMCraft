//! A placed schedule's cells on the paper, as the sheet draws them, and where it stays as cells written in it change its size.

#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::geom::P2;
    use bimcraft_core::model::{Element, Id};
    use bimcraft_core::sheet::{self, split};
    use serde_json::{Value, json};

    fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
    }

    /// `n` walls, each its own mark, in a schedule by mark with a total, on a sheet as `more` says.
    fn walls(n: usize, more: Value) -> (Session, Id, Id) {
        let mut s = Session::new();
        run(&mut s, "parameter", json!({"name": "Mark", "kind": "text", "categories": ["wall"]}));
        for i in 0..n {
            let y = i as f64 * 1000.0;
            let w = run(&mut s, "wall", json!({"points": [[0.0, y], [4000.0, y]]}))["ids"][0].clone();
            run(&mut s, "modify", json!({"id": w, "params": {"Mark": format!("W{i:02}")}}));
        }
        let sc = json!({"name": "Walls", "category": "wall", "fields": ["Mark", {"name": "Length", "total": true}], "sort": ["Mark"]});
        run(&mut s, "schedule", sc);
        let sheet = run(&mut s, "sheet", json!({"number": "A1", "name": "Lists", "title_block": "none"}))["id"].as_u64().unwrap();
        let mut place = json!({"sheet": sheet, "view": "Walls", "at": [200, 150]});
        for (k, v) in more.as_object().unwrap() {
            place[k] = v.clone();
        }
        let viewport = run(&mut s, "place", place)["id"].as_u64().unwrap();
        (s, sheet, viewport)
    }

    /// The top left corner of the viewport on its paper, mm.
    fn corner(s: &Session, viewport: Id) -> P2 {
        sheet::corners(&s.model, viewport).unwrap()[0]
    }

    /// The rules the sheet draws across viewport `vp`, px from its top: what its cells must stand between.
    fn rules(s: &Session, sheet: Id, vp: Id) -> Vec<(f32, f32, f32)> {
        let (_, (ox, oy)) = sheet::frame(&s.model, vp).unwrap();
        let d = sheet::draw(&s.model, sheet).unwrap();
        let mut out = Vec::new();
        for p in &d.prims {
            if let bimcraft_core::render::Prim::Line { pts, .. } = p
                && let [a, b] = pts.as_slice()
                && a.1 == b.1
            {
                out.push((a.0 - ox, b.0 - ox, a.1 - oy));
            }
        }
        out
    }

    #[test]
    fn each_cell_stands_where_the_sheet_draws_it_in_every_block() {
        let (s, sheet, vp) = walls(10, json!({"split": {"blocks": 3}}));
        let cells = split::cells(&s.model, vp).unwrap();
        assert_eq!(cells.rows().collect::<Vec<_>>(), (0..10).collect::<Vec<_>>(), "every wall, and not the total");
        let rules = rules(&s, sheet, vp);
        let mut lefts: Vec<i32> = Vec::new();
        for r in 0..10 {
            let [x0, y0, x1, y1] = cells.cell(r, 0).unwrap();
            assert!(x1 > x0 && y1 > y0);
            // The rule over it: under a block's last row stands the block's frame.
            let over = rules.iter().any(|(a, b, y)| (y - y0).abs() < 1.6 && *a <= x0 + 1.6 && *b >= x1 - 1.6);
            assert!(over, "row {r}: no rule is drawn over {x0},{y0} to {x1},{y1}");
            assert_eq!(cells.at((x0 + x1) / 2.0, (y0 + y1) / 2.0), Some((r, 0)));
            let [x2, _, x3, _] = cells.cell(r, 1).unwrap();
            assert_eq!(cells.at((x2 + x3) / 2.0, (y0 + y1) / 2.0), Some((r, 1)));
            lefts.push(x0 as i32);
        }
        lefts.dedup();
        assert_eq!(lefts.len(), 3, "in three blocks: {lefts:?}");
        assert_eq!(cells.at(2.0, 2.0), None, "the title is no cell");
        let [.., x1, y1] = cells.cell(0, 1).unwrap();
        assert_eq!(cells.at(x1 + 5.0, y1 - 1.0), None, "nor is what is between two blocks");
        assert!(cells.cell(10, 0).is_none() && cells.cell(0, 2).is_none());
        assert!(cells.lettering(0) > 1.0);
    }

    #[test]
    fn a_viewport_that_carries_a_schedule_on_has_only_the_rows_it_shows() {
        let (mut s, sheet, first) = walls(10, json!({"split": {"blocks": 1, "height": 30.0}}));
        let on = run(&mut s, "place", json!({"sheet": sheet, "continues": first}))["id"].as_u64().unwrap();
        let of = |id: Id| split::cells(&s.model, id).unwrap().rows().collect::<Vec<_>>();
        let (a, b) = (of(first), of(on));
        assert!(!a.is_empty() && !b.is_empty());
        assert_eq!(b.first(), Some(&(a.last().unwrap() + 1)), "{a:?} then {b:?}");
    }

    #[test]
    fn a_plan_a_wall_and_an_empty_schedule_have_no_cells() {
        let (mut s, sheet, vp) = walls(1, json!({}));
        let plan = run(&mut s, "place", json!({"sheet": sheet, "view": "Level 1", "at": [400, 300]}))["id"].as_u64().unwrap();
        assert!(split::cells(&s.model, plan).is_none());
        let wall = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).unwrap();
        assert!(split::cells(&s.model, wall).is_none());
        run(&mut s, "delete", json!({"ids": [wall]}));
        assert_eq!(split::cells(&s.model, vp).unwrap().rows().len(), 0);
    }

    /// The corner a schedule hangs from stays when what is typed makes it wider or gives it a row more, whichever command did.
    #[test]
    fn a_schedule_grows_from_its_top_left_corner() {
        for angle in [0.0, 90.0] {
            let (mut s, _, vp) = walls(3, json!({"angle": angle}));
            let was = corner(&s, vp);
            let near = |s: &Session, what: &str| {
                let now = corner(s, vp);
                assert!(now.dist(was) < 0.01, "{what} at {angle}: from {was:?} to {now:?}");
            };
            let wide = |s: &Session| {
                let Some(Element::Viewport(v)) = s.model.elements.get(vp) else { panic!() };
                sheet::viewport_size(&s.model, v).unwrap()
            };
            let narrow = wide(&s);
            let wall = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).unwrap();
            let long = "A mark much longer than any the schedule had before";
            run(&mut s, "schedule_edit", json!({"schedule": "Walls", "set": [{"ids": [wall], "field": "Mark", "value": long}]}));
            assert!(wide(&s).0 > narrow.0 + 5.0, "it is wider: {narrow:?}, {:?}", wide(&s));
            near(&s, "a cell typed");
            run(&mut s, "wall", json!({"points": [[0, 9000], [4000, 9000]]}));
            assert!(wide(&s).1 > narrow.1 + 1.0);
            near(&s, "a row more");
            run(&mut s, "undo", json!({}));
            run(&mut s, "undo", json!({}));
            assert_eq!(wide(&s), narrow);
            near(&s, "undone");
        }
    }
}
