//! One schedule on many sheets: it goes once on each, and every other view on one.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::model::{Element, Id};
    use bimcraft_core::sheet;
    use serde_json::{Value, json};

    fn run(s: &mut Session, command: &str, params: Value) -> Value {
        s.execute(command, &params).unwrap_or_else(|e| panic!("{command} {params}: {e}"))
    }

    fn id(v: &Value) -> Id {
        v["id"].as_u64().unwrap()
    }

    fn viewports(s: &Session) -> Vec<Id> {
        s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Viewport(_))).map(|(id, _)| *id).collect()
    }

    /// Two sheets, and a schedule of a room on both.
    fn set() -> (Session, Id) {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
        run(&mut s, "room", json!({"point": [4000, 3000], "name": "Kitchen"}));
        run(&mut s, "sheet", json!({"number": "A101"}));
        run(&mut s, "sheet", json!({"number": "A201"}));
        let sc = id(&run(&mut s, "schedule", json!({"name": "Areas", "category": "room", "fields": ["Name", "Area"]})));
        run(&mut s, "place", json!({"sheet": "A101", "view": sc, "at": [200, 150]}));
        run(&mut s, "place", json!({"sheet": "A201", "view": sc, "at": [100, 100], "angle": 90}));
        (s, sc)
    }

    fn picture(s: &mut Session, sheet: &str) -> Value {
        run(s, "render", json!({"view": sheet}))["pngBase64"].clone()
    }

    #[test]
    fn a_schedule_on_two_sheets_is_one_schedule() {
        let (mut s, _) = set();
        let before = [picture(&mut s, "A101"), picture(&mut s, "A201")];
        let on: Vec<_> = viewports(&s).iter().map(|v| sheet::corners(&s.model, *v).unwrap()).collect();
        run(&mut s, "schedule", json!({"name": "Areas", "fields": ["Name", {"name": "Area", "width_mm": 80}]}));
        assert_ne!(before[0], picture(&mut s, "A101"));
        assert_ne!(before[1], picture(&mut s, "A201"));
        for (v, was) in viewports(&s).iter().zip(on) {
            assert_ne!(sheet::corners(&s.model, *v).unwrap(), was, "each one's frame is the table's");
        }
    }

    #[test]
    fn once_on_a_sheet_and_a_plan_on_one_sheet() {
        let (mut s, sc) = set();
        let e = s.execute("place", &json!({"sheet": "A201", "view": sc})).unwrap_err();
        assert!(e.contains("Areas is on sheet A201 already; a schedule goes once on a sheet"), "{e}");
        run(&mut s, "place", json!({"sheet": "A101", "view": "Level 1"}));
        let e = s.execute("place", &json!({"sheet": "A201", "view": "Level 1"})).unwrap_err();
        assert!(e.contains("is on sheet A101 already; a view goes on one sheet"), "{e}");
        assert_eq!(viewports(&s).len(), 3);
        // Taken off one sheet, it stays on the other and may come back.
        let second = viewports(&s)[1];
        run(&mut s, "delete", json!({"ids": [second]}));
        assert_eq!(viewports(&s).len(), 2);
        run(&mut s, "place", json!({"sheet": "A201", "view": sc}));
    }

    #[test]
    fn deleting_it_takes_it_off_every_sheet_and_one_undo_brings_it_back() {
        let (mut s, sc) = set();
        run(&mut s, "delete", json!({"ids": [sc]}));
        assert!(viewports(&s).is_empty());
        run(&mut s, "undo", json!({}));
        assert_eq!(viewports(&s).len(), 2);
        // A sheet deleted takes its own copy only.
        let a201 =
            s.model.elements.iter().find(|(_, e)| matches!(e, Element::Sheet(sh) if sh.number == "A201")).map(|(id, _)| *id).unwrap();
        run(&mut s, "delete", json!({"ids": [a201]}));
        assert_eq!(viewports(&s).len(), 1);
        assert!(s.model.elements.get(sc).is_some());
    }

    #[test]
    fn a_file_keeps_it_on_both() {
        let (mut s, _) = set();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("set.bimc");
        run(&mut s, "save", json!({"path": path}));
        let mut again = Session::new();
        run(&mut again, "open", json!({"path": path}));
        assert_eq!(viewports(&again).len(), 2);
        assert_eq!(picture(&mut s, "A201"), picture(&mut again, "A201"));
        run(&mut s, "save", json!({"path": folder.path().join("set.pdf")}));
    }

    #[test]
    fn many_sheets_are_checked_as_one() {
        let mut s = Session::new();
        let sc = id(&run(&mut s, "schedule", json!({"name": "Areas", "category": "room"})));
        for n in 0..40 {
            run(&mut s, "sheet", json!({"number": format!("A{n}")}));
            run(&mut s, "place", json!({"sheet": format!("A{n}"), "view": sc}));
        }
        s.model.check().unwrap();
        assert_eq!(viewports(&s).len(), 40);
    }

    #[test]
    fn a_change_of_units_reaches_the_table_a_sheet_kept() {
        let (mut s, sc) = set();
        let Some(Element::Schedule(found)) = s.model.elements.get(sc).cloned() else { panic!() };
        let kept = |s: &Session| bimcraft_core::schedule::table_kept(&s.model, Some(sc), &found).unwrap();
        let first = kept(&s);
        assert!(std::sync::Arc::ptr_eq(&first, &kept(&s)), "two sheets make it once");
        run(&mut s, "units", json!({"length": "ft-in"}));
        assert_eq!(kept(&s).rows, bimcraft_core::schedule::table(&s.model, &found).unwrap().rows);
    }
}
