//! Numbered viewports through the command, native file and drawing paths.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::model::{Element, Id};
    use bimcraft_core::render::{self, Drawing, Part, View};
    use bimcraft_core::sheet;
    use serde_json::{Value, json};

    fn project() -> Session {
        let mut s = Session::new();
        for (cmd, args) in [
            ("wall", json!({"points":[[0,0],[1000,0]]})),
            ("section", json!({"name":"Cut","start":[0,0],"end":[1000,0]})),
            ("section", json!({"name":"Other","start":[0,250],"end":[1000,250]})),
            ("sheet", json!({"number":"A301","name":"Sections","title_block":"none"})),
            ("sheet", json!({"number":"A302","name":"More sections","title_block":"none"})),
        ] {
            s.execute(cmd, &args).unwrap();
        }
        s
    }

    fn plan(s: &Session) -> Drawing {
        render::draw(
            &s.model,
            s.model.view_named("Level 1").unwrap(),
            View { scale: 0.05, cx: 500.0, cy: 0.0, width: 640, height: 480, angle: 0.0 },
        )
    }

    #[test]
    fn section_placement_numbers_round_trip_and_collisions_roll_back() {
        let mut s = project();
        let vp = s.execute("place", &json!({"sheet":"A301","view":"Cut","detail_number":3})).unwrap()["id"].as_u64().unwrap();
        let snapshot = s.model.to_json().unwrap();
        for (cmd, args) in [
            ("place", json!({"sheet":"A301","view":"Other","detail_number":3})),
            ("copy", json!({"id":vp,"by":[10,0]})),
            ("place", json!({"sheet":"A302","view":"Other","detail_number":0})),
            ("place", json!({"sheet":"A302","view":"Other","detail_number":1.5})),
            ("place", json!({"sheet":"A302","view":"Wall Schedule","detail_number":2})),
        ] {
            let error = s.execute(cmd, &args).unwrap_err();
            // A viewport isn't copied at all since it can turn: the copy is refused before its number is.
            assert!(error.contains("detail_number") || error.contains("a viewport isn't copied"), "{cmd}: {error}");
            assert_eq!(s.model.to_json().unwrap(), snapshot, "{cmd} must roll back");
        }
        let repeated = s.execute("place", &json!({"sheet":"A302","view":"Cut","detail_number":4})).unwrap_err();
        assert!(repeated.contains("a view goes on one sheet"), "{repeated}");
        assert_eq!(s.model.to_json().unwrap(), snapshot);
        s.execute("place", &json!({"sheet":"A302","view":"Other","detail_number":3})).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("numbered.bimcraft");
        s.execute("save", &json!({"path":path})).unwrap();
        let mut reopened = Session::new();
        let opened = reopened.execute("open", &json!({"path":path})).unwrap();
        assert!(opened.get("left_out").is_none(), "{opened}");
        let file: Value = serde_json::from_str(&reopened.model.to_json().unwrap()).unwrap();
        assert_eq!(file["elements"][vp.to_string()]["detail_number"], 3);
    }

    #[test]
    fn modify_rejects_a_duplicate_detail_number_without_changing_the_model() {
        let mut s = project();
        s.execute("place", &json!({"sheet":"A301","view":"Cut","detail_number":3})).unwrap();
        let other = s.execute("place", &json!({"sheet":"A301","view":"Other","detail_number":4})).unwrap();
        let snapshot = s.model.to_json().unwrap();
        let error = s.execute("modify", &json!({"id":other["id"],"detail_number":3})).unwrap_err();
        assert!(error.contains("`detail_number` 3 is already used on sheet A301"), "{error}");
        assert_eq!(s.model.to_json().unwrap(), snapshot, "modify must roll back");
    }

    fn number_of(s: &Session, vp: Id) -> Option<u64> {
        let Some(Element::Viewport(v)) = s.model.elements.get(vp) else { panic!("{vp} isn't a viewport") };
        v.detail_number
    }

    /// The number is the viewport's: any view with a title has one, once on a sheet, whatever code the view has of its own.
    #[test]
    fn a_drafting_views_number_on_its_sheet_is_apart_from_its_own_code() {
        let mut s = project();
        let id = |v: Value| v["id"].as_u64().unwrap();
        let (a, b) = (
            id(s.execute("drafting_view", &json!({"name":"Edge","number":"DR-07"})).unwrap()),
            id(s.execute("drafting_view", &json!({"name":"Corner"})).unwrap()),
        );
        for v in [a, b] {
            s.execute("detail_line", &json!({"view":v,"start":[0,0],"end":[1000,0]})).unwrap();
        }
        let vp = id(s.execute("place", &json!({"sheet":"A301","view":a,"at":[100,100],"detail_number":3})).unwrap());
        assert_eq!(sheet::title_text(&s.model, vp).as_deref(), Some("3 Edge"));
        // One number once on a sheet, and as often as there are sheets.
        let snapshot = s.model.to_json().unwrap();
        let e = s.execute("place", &json!({"sheet":"A301","view":b,"detail_number":3})).unwrap_err();
        assert!(e.contains("`detail_number` 3 is already used on sheet A301"), "{e}");
        assert_eq!(s.model.to_json().unwrap(), snapshot);
        let other = id(s.execute("place", &json!({"sheet":"A302","view":b,"detail_number":3})).unwrap());
        // A plan is numbered too; the next free number is no one's.
        let plan = id(s.execute("place", &json!({"sheet":"A301","view":"Level 1","detail_number":1})).unwrap());
        assert_eq!([vp, other, plan].map(|v| number_of(&s, v)), [Some(3), Some(3), Some(1)]);
        // Moved, turned, and its view renumbered and renamed, it is still the third there.
        s.execute("move", &json!({"ids":[vp],"by":[40,25]})).unwrap();
        s.execute("rotate", &json!({"ids":[vp],"about":[140,125],"angle":90})).unwrap();
        s.execute("drafting_view", &json!({"id":a,"number":"DR-12","name":"Roof edge"})).unwrap();
        assert_eq!(number_of(&s, vp), Some(3));
        assert_eq!(sheet::title_text(&s.model, vp).as_deref(), Some("3 Roof edge"));
        // A title that says both.
        s.execute("modify", &json!({"id":vp,"title_text":"{Detail Number} - {View Name} ({Number})"})).unwrap();
        assert_eq!(sheet::title_text(&s.model, vp).as_deref(), Some("3 - Roof edge (DR-12)"));
        // Saved and read again.
        let read = bimcraft_core::model::Model::read(&s.model.to_json().unwrap()).unwrap();
        assert!(matches!(read.0.elements.get(vp), Some(Element::Viewport(v)) if v.detail_number == Some(3)));
    }

    #[test]
    fn a_schedule_has_no_number_on_its_sheet() {
        let mut s = project();
        let vp = s.execute("place", &json!({"sheet":"A301","view":"Cut","detail_number":3})).unwrap()["id"].as_u64().unwrap();
        let e = s.execute("place", &json!({"sheet":"A301","view":"Wall Schedule","detail_number":4})).unwrap_err();
        assert!(e.contains("a schedule has no title on its sheet to number"), "{e}");
        // A plan put where a numbered section stood keeps its number; a schedule drops it.
        s.execute("replace_view", &json!({"sheet":"A301","view":"Cut","with":"Level 1"})).unwrap();
        assert_eq!(number_of(&s, vp), Some(3));
        s.execute("place", &json!({"sheet":"A302","view":"Wall Schedule"})).unwrap();
        s.execute("replace_view", &json!({"sheet":"A301","view":"Level 1","with":"Wall Schedule"})).unwrap();
        assert_eq!(number_of(&s, vp), None);
    }

    /// A callout's mark prints where the view it opens is drawn, its own fragment's or a drafting view's, as a section's head does.
    #[test]
    fn a_callouts_mark_prints_the_number_and_the_sheet_of_the_view_it_opens() {
        for drafting in [true, false] {
            let mut s = project();
            let mut p = json!({"parent":"Level 1","region":[[400,-150],[600,150]]});
            if drafting {
                p["drafting"] = s.execute("drafting_view", &json!({"name":"Edge"})).unwrap()["id"].clone();
                s.execute("detail_line", &json!({"view":p["drafting"],"start":[0,0],"end":[1000,0]})).unwrap();
            }
            let mark = s.execute("detail_view", &p).unwrap()["id"].as_u64().unwrap();
            let view = p["drafting"].as_u64().unwrap_or(mark);
            let bare = plan(&s);
            let vp = s.execute("place", &json!({"sheet":"A301","view":view})).unwrap()["id"].clone();
            assert_eq!(render::svg(&plan(&s)), render::svg(&bare), "on a sheet, without a number there");
            // What it letters past its own number: the reference, as wide as it is anywhere, in a line of its own over the circle.
            let reference = |s: &Session| {
                let (was, now) = (head_ink(&bare, mark), head_ink(&plan(s), mark));
                assert_eq!(now[..was.len()], was[..], "the circle's number stays");
                let pts: Vec<(f32, f32)> = now[was.len()..].concat();
                let bottom = |pts: &[(f32, f32)]| pts.iter().fold(f32::MIN, |y, p| y.max(p.1));
                let top = |pts: &[(f32, f32)]| pts.iter().fold(f32::MAX, |y, p| y.min(p.1));
                assert!(bottom(&pts) < top(&was.concat()), "over the circle's number");
                let (lo, hi) = pts.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.0), hi.max(p.0)));
                (now.len() - was.len(), hi - lo)
            };
            s.execute("modify", &json!({"id":vp,"detail_number":3})).unwrap();
            let short = reference(&s);
            s.execute("modify", &json!({"id":vp,"detail_number":333})).unwrap();
            let long = reference(&s);
            assert!(long.1 > short.1 && long.0 > short.0, "{short:?}, {long:?}");
            let sheet = s.model.sheet_numbered("A301").unwrap();
            s.execute("modify", &json!({"id":sheet,"number":"A3011"})).unwrap();
            assert!(reference(&s).1 > long.1);
            s.execute("delete", &json!({"ids":[vp]})).unwrap();
            assert_eq!(render::svg(&plan(&s)), render::svg(&bare));
        }
    }

    // Lettering is drawn as polylines, not text nodes.
    fn head_ink(d: &Drawing, cut: Id) -> Vec<Vec<(f32, f32)>> {
        d.paint_prims().filter(|(i, _)| d.owners[*i] == Some(cut) && d.parts[*i] == Part::Text).map(|(_, p)| p.points()).collect()
    }

    #[test]
    fn section_reference_tracks_number_changes_and_viewport_deletion() {
        let mut s = project();
        let cut = s.model.view_named("Cut").unwrap();
        let original = plan(&s);
        let name = head_ink(&original, cut);
        assert!(!name.is_empty());
        let placed = s.execute("place", &json!({"sheet":"A301","view":"Cut","detail_number":3})).unwrap();
        let vp = placed["id"].as_u64().unwrap();
        let sh = s.model.sheet_numbered("A301").unwrap();
        let check_reference = |s: &Session, reference: &str| {
            let mut plain = project();
            // An unnumbered section with the reference as its name, moved 14 px below the original name.
            plain.execute("modify", &json!({"id":cut,"name":reference,"start":[0,-280],"end":[1000,-280]})).unwrap();
            let expected = [name.clone(), head_ink(&plan(&plain), cut)].concat();
            assert_eq!(head_ink(&plan(s), cut), expected);
        };
        check_reference(&s, "3/A301");
        let mut plain = project();
        plain.execute("modify", &json!({"id":cut,"name":"3 Cut"})).unwrap();
        plain.execute("place", &json!({"sheet":"A301","view":cut,"at":placed["at"]})).unwrap();
        assert_eq!(render::svg(&sheet::draw(&s.model, sh).unwrap()), render::svg(&sheet::draw(&plain.model, sh).unwrap()));
        s.execute("modify", &json!({"id":vp,"detail_number":null})).unwrap();
        assert!(matches!(s.model.elements.get(vp), Some(Element::Viewport(v)) if v.detail_number.is_none()));
        assert_eq!(render::svg(&plan(&s)), render::svg(&original));
        s.execute("modify", &json!({"id":vp,"detail_number":7})).unwrap();
        s.execute("modify", &json!({"id":sh,"number":"A303"})).unwrap();
        check_reference(&s, "7/A303");
        s.execute("delete", &json!({"ids":[vp]})).unwrap();
        assert_eq!(render::svg(&plan(&s)), render::svg(&original));
    }

    #[test]
    fn unnumbered_format_21_file_keeps_its_plan_and_sheet_ink() {
        let mut s = project();
        let original = render::svg(&plan(&s));
        let vp = s.execute("place", &json!({"sheet":"A301","view":"Cut"})).unwrap()["id"].as_u64().unwrap();
        let sh = s.model.sheet_numbered("A301").unwrap();
        let before = render::svg(&sheet::draw(&s.model, sh).unwrap());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("unnumbered.bimcraft");
        let file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        assert_eq!(file["format"], bimcraft_core::model::FORMAT);
        assert!(file["elements"][vp.to_string()].get("detail_number").is_none());
        std::fs::write(&path, file.to_string()).unwrap();
        let opened = s.execute("open", &json!({"path":path,"discard_current":true})).unwrap();
        assert!(opened.get("left_out").is_none(), "{opened}");
        assert_eq!(render::svg(&plan(&s)), original);
        assert_eq!(render::svg(&sheet::draw(&s.model, sh).unwrap()), before);
    }

    #[test]
    fn place_warns_when_only_the_numbered_title_reaches_off_paper() {
        let mut s = project();
        let cut = s.model.view_named("Cut").unwrap();
        let width = sheet::size(&s.model, cut, 1000.0).unwrap().0;
        let mut args = json!({"sheet":"A301","view":"Cut","scale":1000,"at":[415.0 - width / 2.0,150]});
        let unnumbered = s.execute("place", &args).unwrap();
        assert!(unnumbered.get("warning").is_none(), "{unnumbered}");
        s.execute("delete", &json!({"id":unnumbered["id"]})).unwrap();
        args["detail_number"] = json!(1234567890);
        let numbered = s.execute("place", &args).unwrap();
        assert!(numbered["warning"].as_str().is_some_and(|w| w.contains("reach past")), "{numbered}");
    }
}
