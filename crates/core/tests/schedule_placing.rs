//! A schedule shown another way on one sheet: without its title or headings, or fitted to a width.

#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::geom::P2;
    use bimcraft_core::model::{Element, Id, Viewport};
    use bimcraft_core::sheet::{self, placing};
    use serde_json::{Value, json};

    fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd}: {e}"))
    }

    /// Four doors in a schedule on two sheets, and its viewports.
    fn placed() -> (Session, Id, Id) {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [12000, 0]]}));
        for i in 0..4 {
            run(&mut s, "door", json!({"at": [1500 + 2500 * i, 0], "mark": format!("a door numbered {i}")}));
        }
        run(&mut s, "schedule", json!({"name": "Doors", "category": "door", "fields": ["Mark", "Width", "Height"], "sort": ["Mark"]}));
        let on = |s: &mut Session, n: &str| {
            run(s, "sheet", json!({"number": n, "name": n}));
            run(s, "place", json!({"sheet": n, "view": "Doors", "at": [200, 200]}))["id"].as_u64().unwrap()
        };
        let (a, b) = (on(&mut s, "A-1"), on(&mut s, "A-2"));
        (s, a, b)
    }

    fn viewport(s: &Session, id: Id) -> Viewport {
        let Some(Element::Viewport(v)) = s.model.elements.get(id) else { panic!("a viewport") };
        v.clone()
    }

    fn size(s: &Session, id: Id) -> P2 {
        sheet::viewport_size(&s.model, &viewport(s, id)).unwrap()
    }

    fn corner(s: &Session, id: Id) -> P2 {
        sheet::corners(&s.model, id).unwrap()[0]
    }

    fn near(a: P2, b: P2) -> bool {
        a.dist(b) < 0.11
    }

    #[test]
    fn it_goes_without_its_title_and_headings_on_one_sheet_and_not_on_the_other() {
        let (mut s, a, b) = placed();
        let (was, at) = (size(&s, a), corner(&s, a));
        run(&mut s, "modify", json!({"id": a, "table": {"title": false}}));
        let untitled = size(&s, a);
        assert!(untitled.1 < was.1 - 3.0 && near(corner(&s, a), at), "{was:?} {untitled:?}");
        run(&mut s, "modify", json!({"id": a, "table": {"title": false, "headings": false}}));
        assert!(size(&s, a).1 < untitled.1 - 3.0);
        assert_eq!(size(&s, b), was, "the other sheet's stays");
        let words = |s: &Session, sheet: &str| sheet::draw(&s.model, s.model.sheet_numbered(sheet).unwrap()).unwrap().prims.len();
        assert!(words(&s, "A-1") < words(&s, "A-2"));
        run(&mut s, "modify", json!({"id": a, "table": null}));
        assert!(size(&s, a) == was && near(corner(&s, a), at));
    }

    #[test]
    fn it_is_fitted_to_a_width_and_its_texts_wrap() {
        let (mut s, a, _) = placed();
        let was = size(&s, a);
        run(&mut s, "modify", json!({"id": a, "table": {"width_mm": 40}}));
        let l = placing::columns(&s.model, a).unwrap();
        assert!((l.edges[3] - 40.0).abs() < 0.1 && l.edges.len() == 4, "{l:?}");
        assert!(size(&s, a).1 > was.1 + 5.0, "taller, its marks on more lines");
        for (table, why) in [(json!({"width_mm": 1}), "5"), (json!({"width": 100}), "width"), (json!({"title": "no"}), "boolean")] {
            let e = s.execute("modify", &json!({"id": a, "table": table})).unwrap_err();
            assert!(e.contains(why), "{e}");
        }
        let level = s.model.elements.iter().find(|(_, e)| e.category() == "level").map(|(id, _)| *id).unwrap();
        let e = s.execute("place", &json!({"sheet": "A-1", "view": level, "table": {"title": false}})).unwrap_err();
        assert!(e.contains("schedule"), "{e}");
    }

    #[test]
    fn a_column_made_wider_leaves_its_corner_where_it_was() {
        let (mut s, a, _) = placed();
        let at = corner(&s, a);
        let fields = json!([{"name": "Mark", "width_mm": 90}, "Width", "Height"]);
        run(&mut s, "schedule", json!({"name": "Doors", "fields": fields}));
        let l = placing::columns(&s.model, a).unwrap();
        assert!((l.edges[1] - 90.0).abs() < 0.1 && near(corner(&s, a), at) && near(l.corner, at), "{l:?} {at:?}");
        run(&mut s, "modify", json!({"id": a, "angle": 90}));
        let l = placing::columns(&s.model, a).unwrap();
        assert!(near(l.corner, corner(&s, a)) && near(l.within(l.out(30.0, 12.0)), P2(30.0, 12.0)), "{l:?}");
    }

    #[test]
    fn one_carried_on_counts_its_rows_as_each_part_stands() {
        let (mut s, a, _) = placed();
        let tall = size(&s, a).1;
        // As tall as the title, the headings and two rows; without its title it holds another.
        run(&mut s, "modify", json!({"id": a, "split": {"height": tall - 2.0 * (tall / 6.0), "blocks": 1}}));
        let left = |s: &Session| sheet::split::left(&s.model, a).unwrap().rows;
        let with = left(&s);
        run(&mut s, "modify", json!({"id": a, "table": {"title": false}}));
        assert!(left(&s) < with, "{with} left, then {}", left(&s));
        let next = run(&mut s, "place", json!({"sheet": "A-1", "continues": a, "at": [350, 200]}));
        assert_eq!((next["rows_left"].as_u64(), viewport(&s, next["id"].as_u64().unwrap()).table.title), (Some(0), Some(false)));
    }
}
