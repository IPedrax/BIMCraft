//! Pictures placed in a plan or on a sheet from a picture's bytes, as a paste gives them (`image {data}`).

#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::geom::P2;
    use bimcraft_core::model::{Element, Model, PlacedImage};
    use bimcraft_core::render::{self, Drawing, Prim, View};
    use bimcraft_core::{photos, sheet};
    use serde_json::{Value, json};

    const PLAN: u64 = 100000;
    const RED: [u8; 3] = [220, 20, 20];
    const BLUE: [u8; 3] = [20, 20, 220];
    const WHITE: [u8; 3] = [255, 255, 255];

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
    }

    fn fails(s: &mut Session, id: &str, p: Value) -> String {
        let before = s.model.clone();
        let e = s.execute(id, &p).expect_err(&format!("{id} should fail"));
        assert!(s.model == before, "a refused command changed the project");
        e
    }

    /// `w` by `h` px, the left half `left` and the right half `right`, as a paste gives it.
    fn data(w: usize, h: usize, left: [u8; 3], right: [u8; 3]) -> String {
        let pixel = |i: usize| if i % w < w / 2 { left } else { right };
        let rgba: Vec<u8> = (0..w * h).flat_map(|i| pixel(i).into_iter().chain([255])).collect();
        photos::placed_pixels(w, h, &rgba).unwrap()
    }

    fn placed(s: &Session, v: &Value) -> PlacedImage {
        match s.model.elements.get(v["id"].as_u64().unwrap()) {
            Some(Element::Image(im)) => im.clone(),
            other => panic!("{other:?}"),
        }
    }

    /// A project with sheet A101 and its id.
    fn with_sheet() -> (Session, u64) {
        let mut s = Session::new();
        let id = run(&mut s, "sheet", json!({"name": "Site"}))["id"].as_u64().unwrap();
        (s, id)
    }

    fn colour(d: &Drawing, p: P2) -> [u8; 3] {
        let pm = tiny_skia::Pixmap::decode_png(&render::png(d).unwrap()).unwrap();
        let (x, y) = d.view.px(p);
        let c = pm.pixel(x as u32, y as u32).unwrap();
        [c.red(), c.green(), c.blue()]
    }

    fn on_sheet(s: &Session, id: u64, p: P2) -> [u8; 3] {
        colour(&sheet::draw(&s.model, id).unwrap(), p)
    }

    fn in_plan(s: &Session, id: u64, p: P2) -> [u8; 3] {
        let view = View { angle: 0.0, scale: 0.1, cx: p.0, cy: p.1, width: 400, height: 400 };
        colour(&render::draw(&s.model, id, view), p)
    }

    #[test]
    fn pasted_bytes_are_drawn_on_a_sheet_where_they_are_put() {
        let (mut s, id) = with_sheet();
        let v = run(&mut s, "image", json!({"data": data(96, 48, RED, BLUE), "view": "A101", "at": [200, 150]}));
        let im = placed(&s, &v);
        assert_eq!((im.level, im.view), (None, Some(s.model.guid(id))));
        assert!((im.width - 25.4).abs() < 1e-9, "96 px are an inch of paper: {}", im.width);
        assert_eq!(s.model.images[&im.picture].name(), "Pasted picture");
        assert_eq!(on_sheet(&s, id, P2(195.0, 150.0)), RED);
        assert_eq!(on_sheet(&s, id, P2(205.0, 154.0)), BLUE);
        assert_eq!(on_sheet(&s, id, P2(205.0, 158.0)), WHITE, "past its top");
        // Picked where it is, and nowhere else.
        let d = sheet::draw(&s.model, id).unwrap();
        let at = |p: P2| d.pick(d.view.px(p), 1.0);
        assert_eq!(at(P2(195.0, 150.0)), v["id"].as_u64());
        assert_ne!(at(P2(195.0, 160.0)), v["id"].as_u64());
        // Moved as anything on a sheet is, and mirrored.
        run(&mut s, "move", json!({"ids": [v["id"]], "by": [0, 50]}));
        assert_eq!(on_sheet(&s, id, P2(195.0, 200.0)), RED);
        run(&mut s, "mirror", json!({"ids": [v["id"]], "axis": [[200, 0], [200, 100]], "copy": false}));
        assert_eq!(on_sheet(&s, id, P2(195.0, 200.0)), BLUE);
        // Saved and read again it is the same.
        let again = bimcraft_core::model::Model::read(&s.model.to_json().unwrap()).unwrap().0;
        assert_eq!(again.elements.get(v["id"].as_u64().unwrap()), s.model.elements.get(v["id"].as_u64().unwrap()));
    }

    #[test]
    fn a_sheets_picture_lies_over_its_views_and_under_its_lines_unless_in_front() {
        let (mut s, id) = with_sheet();
        run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]]}));
        run(&mut s, "place", json!({"sheet": "A101", "view": PLAN, "at": [200, 150]}));
        let v = run(&mut s, "image", json!({"data": data(96, 96, RED, RED), "view": id, "at": [200, 150]}));
        assert_eq!(on_sheet(&s, id, P2(200.0, 150.0)), RED, "a view's paper doesn't hide it");
        run(&mut s, "detail_line", json!({"view": id, "start": [150, 152], "end": [250, 152]}));
        assert_ne!(on_sheet(&s, id, P2(200.0, 152.0)), RED, "a line over it");
        run(&mut s, "modify", json!({"ids": [v["id"]], "front": true}));
        assert_eq!(on_sheet(&s, id, P2(200.0, 152.0)), RED, "in front of the line");
    }

    #[test]
    fn pasted_in_a_plan_it_shows_in_that_plan_alone() {
        let mut s = Session::new();
        let other = run(&mut s, "duplicate_view", json!({"view": "Level 1"}))["id"].as_u64().unwrap();
        let v = run(&mut s, "image", json!({"data": data(40, 20, RED, BLUE), "view": other, "at": [500, 0], "width": 4000}));
        assert_eq!(in_plan(&s, other, P2(-500.0, 0.0)), RED);
        assert_eq!(in_plan(&s, other, P2(1500.0, 0.0)), BLUE);
        assert_eq!(in_plan(&s, PLAN, P2(-500.0, 0.0)), WHITE);
        // A duplicate with its detailing has it, and a view deleted takes it along.
        let twin = run(&mut s, "duplicate_view", json!({"view": other, "mode": "detailing"}))["id"].as_u64().unwrap();
        assert_eq!(in_plan(&s, twin, P2(-500.0, 0.0)), RED);
        run(&mut s, "delete", json!({"ids": [other]}));
        assert!(s.model.elements.get(v["id"].as_u64().unwrap()).is_none());
        assert_eq!(in_plan(&s, twin, P2(-500.0, 0.0)), RED);
    }

    #[test]
    fn a_drawing_holds_no_pixels_of_a_placed_picture_until_they_are_asked_for() {
        let mut s = Session::new();
        run(&mut s, "image", json!({"data": data(40, 20, RED, BLUE), "width": 4000}));
        // Zoomed in on its right half: what is in the view, of the picture itself.
        let view = View { angle: 0.0, scale: 1.0, cx: 1000.0, cy: 0.0, width: 400, height: 400 };
        let d = render::draw(&s.model, PLAN, view);
        let (w, h, rgba, full) = d
            .prims
            .iter()
            .find_map(|p| match p {
                Prim::Image { width, height, rgba, full: Some(full), .. } => Some((*width, *height, rgba, full.clone())),
                _ => None,
            })
            .expect("a picture");
        assert_eq!((w, h, rgba.len()), (400, 400, 0));
        assert!((full.part[0] - 0.7).abs() < 1e-6 && (full.part[2] - 0.8).abs() < 1e-6, "{:?}", full.part);
        assert_eq!(Prim::pixels(w, h, rgba, &Some(full)).len(), 400 * 400 * 4);
    }

    #[test]
    fn a_plan_takes_in_the_pictures_beside_its_building() {
        let (mut s, sheet) = with_sheet();
        run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]]}));
        let other = run(&mut s, "duplicate_view", json!({"view": "Level 1"}))["id"].as_u64().unwrap();
        let bare = render::plan_fit(&s.model, other, 800, 800, false);
        // 9 m north of the wall, in Level 1's own plan alone.
        run(&mut s, "image", json!({"data": data(400, 200, RED, BLUE), "view": PLAN, "at": [3000, 9000], "width": 4000}));
        assert_eq!(render::plan_fit(&s.model, other, 800, 800, false), bare, "a plan it isn't in");
        let d = render::plan(&s.model, PLAN, 800, 800);
        assert_eq!([colour(&d, P2(1100.0, 9900.0)), colour(&d, P2(4900.0, 8100.0))], [RED, BLUE], "corner to corner");
        // On a sheet, and of the region that names it, whole.
        assert!(printed(&mut s, sheet, json!({})).is_empty());
        run(&mut s, "place", json!({"sheet": "A101", "view": PLAN, "at": [200, 150]}));
        assert_eq!(printed(&mut s, sheet, json!({})), [(400, 200)]);
        assert_eq!(printed(&mut s, PLAN, json!({"region": [500, 7500, 5500, 10500]})), [(400, 200)]);
    }

    /// The pictures' widths and heights in the PDF of sheet `id` printed as `page` says.
    fn printed(s: &mut Session, id: u64, page: Value) -> Vec<(u32, u32)> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.pdf");
        run(s, "export", json!({"format": "pdf", "view": id, "path": path, "page": page}));
        let file = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
        let after = |t: &str, k: &str| t.split(k).nth(1).and_then(|v| v.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok());
        file.split("/Subtype/Image").skip(1).filter_map(|t| Some((after(t, "/Width ")?, after(t, "/Height ")?))).collect()
    }

    #[test]
    fn a_print_holds_a_picture_at_its_own_size_in_grey_and_of_a_region_too() {
        let (mut s, id) = with_sheet();
        // 1600 px over 120 mm: 300 to the inch are 1417, and 945 in 80 mm of it.
        run(&mut s, "image", json!({"data": data(1600, 1200, RED, BLUE), "view": id, "at": [250, 180], "width": 120}));
        let near = |got: &[(u32, u32)], w: u32, h: u32| got.len() == 1 && got[0].0.abs_diff(w) < 8 && got[0].1.abs_diff(h) < 8;
        for page in [json!({}), json!({"colour": "grey"}), json!({"colour": "black"})] {
            let got = printed(&mut s, id, page.clone());
            assert!(near(&got, 1417, 1063), "{page}: {got:?}");
        }
        // A project opened again has all of it still.
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.bimc");
        run(&mut s, "save", json!({"path": file}));
        run(&mut s, "open", json!({"path": file}));
        let shown = run(&mut s, "elements", json!({"category": "image"}));
        assert!(shown.to_string().contains("\"size\":[1600,1200]"), "{shown}");
        let got = printed(&mut s, id, json!({}));
        assert!(near(&got, 1417, 1063), "opened again: {got:?}");
        let got = printed(&mut s, id, json!({"region": [230, 150, 330, 210]}));
        assert!(near(&got, 945, 709), "{got:?}");
        // No more than it has.
        run(&mut s, "image", json!({"data": data(200, 100, RED, BLUE), "view": id, "at": [100, 180], "width": 50}));
        assert!(printed(&mut s, id, json!({})).contains(&(200, 100)));
    }

    #[test]
    fn the_same_bytes_are_one_picture_and_a_deleted_paste_leaves_none() {
        let (mut s, id) = with_sheet();
        let held = s.model.images.len();
        let a = run(&mut s, "image", json!({"data": data(8, 8, RED, BLUE), "view": id, "at": [100, 100]}));
        let b = run(&mut s, "image", json!({"data": data(8, 8, RED, BLUE), "at": [0, 0]}));
        assert_eq!((a["picture"].clone(), s.model.images.len()), (b["picture"].clone(), held + 1));
        let c = run(&mut s, "image", json!({"data": data(8, 8, BLUE, RED), "at": [0, 0]}));
        assert_eq!(s.model.images[c["picture"].as_str().unwrap()].name(), "Pasted picture 2");
        run(&mut s, "delete", json!({"ids": [a["id"], c["id"]]}));
        assert_eq!(s.model.images.len(), held + 1, "one is still placed");
        run(&mut s, "delete", json!({"ids": [b["id"]]}));
        assert_eq!(s.model.images.len(), held);
        run(&mut s, "undo", json!({}));
        assert_eq!(s.model.images.len(), held + 1);
        assert_eq!(in_plan(&s, PLAN, P2(-10.0, 0.0)), RED, "undone, it is there with its picture");
        // The sheet goes, and what was on it.
        run(&mut s, "image", json!({"data": data(8, 8, BLUE, BLUE), "view": id}));
        run(&mut s, "delete", json!({"ids": [id]}));
        assert_eq!(s.model.images.len(), held + 1);
    }

    #[test]
    fn copied_from_a_plan_onto_a_sheet_it_is_as_big_on_paper() {
        let (mut s, id) = with_sheet();
        let v = run(&mut s, "image", json!({"data": data(40, 20, RED, BLUE), "view": PLAN, "width": 4000}));
        let scale = bimcraft_core::graphics::scale_of(&s.model, PLAN);
        let text = run(&mut s, "copy_to_clipboard", json!({"ids": [v["id"]], "view": PLAN}))["clipboard"].clone();
        let p = run(&mut s, "paste", json!({"clipboard": text, "view": id, "at": [200, 150]}));
        let im = placed(&s, &json!({"id": p["ids"][0]}));
        assert_eq!((im.level, im.at), (None, P2(200.0, 150.0)));
        assert!((im.width - 4000.0 / scale).abs() < 1e-6, "{}", im.width);
        let text = run(&mut s, "copy_to_clipboard", json!({"ids": p["ids"], "view": id}))["clipboard"].clone();
        let back = run(&mut s, "paste", json!({"clipboard": text, "view": PLAN, "at": [0, 9000]}));
        let im = placed(&s, &json!({"id": back["ids"][0]}));
        assert_eq!((im.level, im.view), (Some(s.model.guid(PLAN)), Some(s.model.guid(PLAN))));
        assert!((im.width - 4000.0).abs() < 1e-6, "{}", im.width);
    }

    #[test]
    fn what_isnt_a_picture_or_has_no_place_is_refused_and_says_what_to_do() {
        let (mut s, id) = with_sheet();
        let ok = data(8, 8, RED, BLUE);
        let gif = photos::given("x", b"GIF89a\x01\x00\x01\x00\x00\x00\x00;")["png"].clone();
        for (p, says) in [
            (json!({"data": "not base64!"}), "base64"),
            (json!({"data": 7}), "base64"),
            (json!({"data": ""}), "PNG"),
            (json!({"data": gif}), "PNG"),
            (json!({"data": "A".repeat((32 << 20) + 1)}), "smaller"),
            (json!({"data": ok, "path": "a.png"}), "one of"),
            (json!({"data": ok, "picture": "img-1"}), "one of"),
            (json!({"data": ok, "link": true}), "`path`"),
            (json!({"data": ok, "page": 2}), "PDF"),
            (json!({"data": ok, "view": id, "level": "Level 1"}), "no level"),
            (json!({"data": ok, "view": id, "snaps": true}), "snaps"),
            (json!({"data": ok, "view": id, "width": -1}), "width"),
            (json!({"data": ok, "view": id, "at": [1e300, 0]}), ""),
            (json!({"data": ok, "view": 999}), "view"),
        ] {
            let e = fails(&mut s, "image", p);
            assert!(e.contains(says), "{says}: {e}");
        }
        // An image is in a level's plans or on a sheet, whatever a file or `modify` says.
        let v = run(&mut s, "image", json!({"data": ok, "view": id}));
        fails(&mut s, "modify", json!({"ids": [v["id"]], "view": null}));
        fails(&mut s, "modify", json!({"ids": [v["id"]], "view": PLAN}));
        assert!(fails(&mut s, "modify", json!({"ids": [v["id"]], "level": PLAN})).contains("no level"));
        assert!(fails(&mut s, "modify", json!({"ids": [v["id"]], "snaps": true})).contains("snaps"));
    }

    #[test]
    fn a_file_with_a_sheets_picture_is_of_a_format_older_builds_call_newer() {
        let (mut s, id) = with_sheet();
        run(&mut s, "image", json!({"data": data(8, 8, RED, BLUE), "view": "A101"}));
        let text = s.model.to_json().unwrap();
        let mut file: Value = serde_json::from_str(&text).unwrap();
        assert!(file["format"].as_u64().unwrap() >= 41, "a build of 40 can't read a picture without a level: {}", file["format"]);
        let (m, left_out) = Model::read(&text).unwrap();
        assert!(left_out.is_empty(), "{left_out:?}");
        let on = |m: &Model| m.elements.values().filter(|e| matches!(e, Element::Image(im) if im.view == Some(m.guid(id)))).count();
        assert_eq!(on(&m), 1);

        // And a file of 40, its picture in a plan, opens as it was.
        let mut s = Session::new();
        run(&mut s, "image", json!({"data": data(8, 8, RED, BLUE), "view": PLAN}));
        file = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        file["format"] = json!(40);
        let (m, left_out) = Model::read(&file.to_string()).unwrap();
        assert!(left_out.is_empty() && m.elements == s.model.elements, "{left_out:?}");
    }

    #[test]
    fn a_picture_past_the_most_a_project_holds_is_refused() {
        let mut s = Session::new();
        for i in s.model.images.len()..256 {
            run(&mut s, "image", json!({"data": data(8, 8, [i as u8, 1, 2], RED)}));
        }
        assert!(fails(&mut s, "image", json!({"data": data(8, 8, BLUE, BLUE)})).contains("256"));
    }

    #[test]
    fn bytes_read_no_file_so_a_guest_and_a_plugin_may_give_them() {
        use bimcraft_core::cowork::{Place, place};
        let given = json!({"data": data(8, 8, RED, BLUE)});
        assert!(bimcraft_core::engine::touches_files(bimcraft_core::engine::find("image").unwrap(), &given).is_none());
        assert_eq!(place("image", &given), Place::Host);
        assert!(matches!(place("image", &json!({"path": "a.png"})), Place::Refused(_)));
    }

    #[test]
    fn a_large_opaque_photo_is_kept_as_a_jpeg() {
        let mut x = 1_u32;
        let noise: Vec<u8> = (0..1200 * 1200)
            .flat_map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let [a, b, c, _] = x.to_be_bytes();
                [a, b, c, 255]
            })
            .collect();
        let mut s = Session::new();
        let v = run(&mut s, "image", json!({"data": photos::placed_pixels(1200, 1200, &noise).unwrap()}));
        assert!(s.model.images[v["picture"].as_str().unwrap()].is_jpeg());
        let v = run(&mut s, "image", json!({"data": data(1200, 1200, RED, BLUE)}));
        assert!(!s.model.images[v["picture"].as_str().unwrap()].is_jpeg());
    }

    /// A house's front wall, 4 m long and 3 m tall, and an elevation looking at it from the south.
    fn with_elevation() -> (Session, u64) {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "height": 3000}));
        let id = run(&mut s, "section", json!({"start": [-6000, -2000], "end": [10000, -2000], "depth": 5000}))["id"].as_u64().unwrap();
        (s, id)
    }

    /// The colour of section `id` at `at`, along its line and up, in its PNG.
    fn in_section(s: &Session, id: u64, at: P2) -> [u8; 3] {
        let view = View { angle: 0.0, scale: 0.05, cx: at.0, cy: at.1, width: 300, height: 300 };
        let pm = tiny_skia::Pixmap::decode_png(&render::section_png(&s.model, id, view).unwrap()).unwrap();
        let (x, y) = view.px(at);
        let c = pm.pixel(x as u32, y as u32).unwrap();
        [c.red(), c.green(), c.blue()]
    }

    #[test]
    fn a_picture_in_a_section_stands_behind_the_model_or_in_front_of_it() {
        let (mut s, id) = with_elevation();
        // Along the line from its start: the wall stands from 6000 to 10000.
        let (wall, sky) = (P2(7000.0, 1333.0), P2(3000.0, 1333.0));
        let (wall_was, view) =
            (in_section(&s, id, wall), json!({"data": data(96, 48, RED, RED), "view": id, "at": [6000, 1000], "width": 12000}));
        assert_eq!(in_section(&s, id, sky), WHITE);
        let v = run(&mut s, "image", view);
        let im = placed(&s, &v);
        assert_eq!((im.level, im.view, im.front), (None, Some(s.model.guid(id)), false));
        assert_eq!((in_section(&s, id, wall), in_section(&s, id, sky)), (wall_was, RED), "behind the wall, and seen beside it");
        // On a sheet too, in the drawing and the PDF.
        let sheet_id = run(&mut s, "sheet", json!({"name": "Front"}))["id"].as_u64().unwrap();
        run(&mut s, "place", json!({"sheet": sheet_id, "view": id, "at": [300, 200], "scale": 100}));
        let d = sheet::draw(&s.model, sheet_id).unwrap();
        let red = |d: &Drawing| {
            let pm = tiny_skia::Pixmap::decode_png(&render::png(d).unwrap()).unwrap();
            pm.pixels().iter().filter(|c| [c.red(), c.green(), c.blue()] == RED).count()
        };
        let behind = red(&d);
        assert!(behind > 1000, "{behind}");
        // On screen, where the wall's edges are lines, its face hides as much of the picture.
        let on_screen = red(&sheet::draw_on_screen(&s.model, sheet_id, &mut sheet::Busy::default()).unwrap());
        assert!(on_screen.abs_diff(behind) * 30 < behind, "{on_screen} {behind}");
        run(&mut s, "modify", json!({"id": v["id"], "front": true}));
        assert_eq!((in_section(&s, id, wall), in_section(&s, id, sky)), (RED, RED), "in front, over the wall");
        assert!(red(&sheet::draw(&s.model, sheet_id).unwrap()) > behind);
        // One over the roof: the section takes it in.
        let sun = run(&mut s, "image", json!({"data": data(8, 8, BLUE, BLUE), "view": id, "at": [6000, 20000], "width": 4000}));
        let fit = render::section_fit(&s.model, id, 400, 400);
        assert!(fit.px(P2(6000.0, 22000.0)).1 >= 0.0, "{fit:?}");
        run(&mut s, "delete", json!({"ids": [sun["id"]]}));
        assert!(render::section_fit(&s.model, id, 400, 400).px(P2(6000.0, 22000.0)).1 < 0.0);
        // It is that section's own: gone with it, and in no plan.
        assert!(
            render::draw(&s.model, PLAN, View { angle: 0.0, scale: 0.05, cx: 0.0, cy: 0.0, width: 400, height: 400 })
                .prims
                .iter()
                .all(|p| !matches!(p, Prim::Image { .. }))
        );
        let e = fails(&mut s, "modify", json!({"id": v["id"], "snaps": true}));
        assert!(e.contains("snaps"), "{e}");
        run(&mut s, "delete", json!({"ids": [id]}));
        assert!(s.model.elements.get(v["id"].as_u64().unwrap()).is_none());
    }

    #[test]
    fn a_section_with_no_picture_behind_is_drawn_as_it_was() {
        let (mut s, id) = with_elevation();
        let view = View { angle: 0.0, scale: 0.05, cx: 8000.0, cy: 1500.0, width: 400, height: 300 };
        assert!(render::section_behind(&s.model, id, view).is_none());
        run(&mut s, "image", json!({"data": data(96, 48, RED, RED), "view": id, "front": true}));
        assert!(render::section_behind(&s.model, id, view).is_none(), "one in front leaves the picture whole");
        run(&mut s, "image", json!({"data": data(96, 48, RED, RED), "view": id}));
        assert!(render::section_behind(&s.model, id, view).is_some());
        // Nor does a picture behind, out of sight, change a pixel.
        let (mut s, id) = with_elevation();
        let bare = render::section_png(&s.model, id, view).unwrap();
        run(&mut s, "image", json!({"data": data(8, 8, RED, RED), "view": id, "at": [900000, 0], "width": 100}));
        assert!(render::section_behind(&s.model, id, view).is_some());
        assert_eq!(render::section_png(&s.model, id, view).unwrap(), bare);
    }

    #[test]
    fn a_detail_shows_its_own_picture_where_its_parent_would() {
        let (mut s, id) = with_elevation();
        let detail = run(&mut s, "detail_view", json!({"parent": id, "region": [[6500, 500], [8200, 2200]]}))["id"].as_u64().unwrap();
        let v =
            run(&mut s, "image", json!({"data": data(96, 96, RED, RED), "view": detail, "at": [7000, 1333], "width": 1000, "front": true}));
        assert_eq!(placed(&s, &v).level, None);
        // The detail's own view starts where its region does.
        assert_eq!(in_section(&s, detail, P2(500.0, 1333.0)), RED);
        assert_ne!(in_section(&s, id, P2(7000.0, 1333.0)), RED, "not in the section it is a detail of");
        // Room enough round it for a detail to be a small part of.
        run(&mut s, "wall", json!({"points": [[0, 6000], [4000, 6000]]}));
        let plan = run(&mut s, "detail_view", json!({"parent": PLAN, "region": [[-900, -900], [900, 300]]}))["id"].as_u64().unwrap();
        let v = run(&mut s, "image", json!({"data": data(96, 96, BLUE, BLUE), "view": plan, "at": [0, -400], "width": 800}));
        assert_eq!(placed(&s, &v).level, Some(s.model.guid(PLAN)));
        assert_eq!(in_plan(&s, plan, P2(100.0, -400.0)), BLUE);
        assert_eq!(in_plan(&s, PLAN, P2(100.0, -400.0)), WHITE);
    }

    #[test]
    fn a_picture_turns_and_mirrors_about_any_line() {
        let (mut s, _) = with_sheet();
        let v = run(&mut s, "image", json!({"data": data(80, 40, RED, BLUE), "view": PLAN, "width": 4000}));
        let id = v["id"].clone();
        run(&mut s, "rotate", json!({"ids": [id], "about": [0, 0], "angle": 90}));
        assert_eq!(placed(&s, &v).angle, 90.0);
        // Its left is now at the bottom.
        assert_eq!((in_plan(&s, PLAN, P2(0.0, -1500.0)), in_plan(&s, PLAN, P2(0.0, 1500.0))), (RED, BLUE));
        assert_eq!(in_plan(&s, PLAN, P2(1500.0, 0.0)), WHITE);
        let d = render::draw(&s.model, PLAN, View { angle: 0.0, scale: 0.1, cx: 0.0, cy: 0.0, width: 600, height: 600 });
        assert_eq!(d.pick(d.view.px(P2(0.0, 1800.0)), 1.0), id.as_u64());
        assert_ne!(d.pick(d.view.px(P2(1800.0, 0.0)), 1.0), id.as_u64());
        // About the line x = y: what was at the bottom comes to the left.
        run(&mut s, "mirror", json!({"ids": [id], "axis": [[0, 0], [1000, 1000]], "copy": false}));
        assert_eq!((in_plan(&s, PLAN, P2(-1500.0, 0.0)), in_plan(&s, PLAN, P2(1500.0, 0.0))), (RED, BLUE));
        assert_eq!(placed(&s, &v).angle, 0.0);
        run(&mut s, "modify", json!({"id": id, "angle": 30}));
        let (sin, cos) = 30f64.to_radians().sin_cos();
        assert_eq!(in_plan(&s, PLAN, P2(-1800.0 * cos, -1800.0 * sin)), RED);
        assert_eq!(in_plan(&s, PLAN, P2(1800.0 * cos, 1800.0 * sin)), BLUE);
        assert!(s.execute("modify", &json!({"id": id, "angle": 1e300})).is_err());
    }

    #[test]
    fn a_turned_picture_is_cut_to_its_views_frame_on_a_sheet() {
        // Where red is on a drawing: its box, px.
        let red = |d: &Drawing| {
            let pm = tiny_skia::Pixmap::decode_png(&render::png(d).unwrap()).unwrap();
            let at = (0..)
                .zip(pm.pixels())
                .filter(|(_, c)| [c.red(), c.green(), c.blue()] == RED)
                .map(|(i, _)| (i % pm.width(), i / pm.width()));
            at.fold([u32::MAX, u32::MAX, 0, 0], |[a, b, c, d], (x, y)| [a.min(x), b.min(y), c.max(x), d.max(y)])
        };
        let (mut s, section) = with_elevation();
        run(&mut s, "crop", json!({"view": PLAN, "region": [[-1000, -1000], [5000, 3000]]}));
        run(&mut s, "crop", json!({"view": section, "region": [[1000, -500], [9000, 5000]]}));
        for (view, front) in [(section, true), (section, false), (PLAN, true), (PLAN, false)] {
            let sheet_id = run(&mut s, "sheet", json!({}))["id"].as_u64().unwrap();
            run(&mut s, "place", json!({"sheet": sheet_id, "view": view, "at": [300, 200], "scale": 100}));
            let v = run(
                &mut s,
                "image",
                json!({"data": data(64, 64, RED, RED), "view": view, "at": [4000, 1500], "width": 40000, "front": front}),
            );
            let frame = red(&sheet::draw(&s.model, sheet_id).unwrap());
            assert!(frame[2] > frame[0] + 100 && frame[3] > frame[1] + 50, "{frame:?}");
            run(&mut s, "modify", json!({"id": v["id"], "angle": 30}));
            let d = sheet::draw(&s.model, sheet_id).unwrap();
            let now = red(&d);
            assert!(now.iter().zip(frame).all(|(a, b)| a.abs_diff(b) <= 1), "{view} {front}: {now:?} past {frame:?}");
            // Outside the frame nothing is picked either.
            let cut = d.prims.iter().any(|p| matches!(p, Prim::Image { full: Some(f), .. } if f.cut.is_some()));
            assert!(cut, "{view} {front}");
            run(&mut s, "delete", json!({"ids": [v["id"], sheet_id]}));
        }
        // Part of it in the view stays where it is, whatever cuts it.
        let v = run(
            &mut s,
            "image",
            json!({"data": data(80, 40, RED, BLUE), "view": PLAN, "at": [5000, 1000], "width": 4000, "front": true, "angle": 90}),
        );
        assert_eq!((in_plan(&s, PLAN, P2(4500.0, -500.0)), in_plan(&s, PLAN, P2(4500.0, 2500.0))), (RED, BLUE));
        assert_eq!(in_plan(&s, PLAN, P2(5500.0, -500.0)), WHITE, "past the plan's crop");
        run(&mut s, "modify", json!({"id": v["id"], "angle": 725}));
        assert_eq!(placed(&s, &v).angle, 5.0);
    }

    #[test]
    fn refusals_name_what_is_wrong_with_a_crop_an_angle_and_a_view() {
        let (mut s, _) = with_sheet();
        let with = |k: &str, v: Value| {
            let mut p = json!({"data": data(8, 8, RED, RED)});
            p[k] = v;
            p
        };
        for (k, v, says) in [
            ("crop", json!([0.9, 0, 0.9, 0]), "`crop`"),
            ("angle", json!("up"), "degrees"),
            ("view", json!("Section 9"), "no plan, section, elevation, detail or sheet is named `Section 9`"),
        ] {
            let e = fails(&mut s, "image", with(k, v));
            assert!(e.contains(says) && !e.contains("width"), "{k}: {e}");
        }
    }

    #[test]
    fn mirrored_both_ways_a_turned_picture_is_only_turned() {
        let (mut s, _) = with_sheet();
        let v = run(&mut s, "image", json!({"data": data(80, 40, RED, BLUE), "view": PLAN, "width": 4000, "angle": 30}));
        let mirror = |s: &mut Session, end: [i32; 2]| run(s, "mirror", json!({"ids": [v["id"]], "axis": [[0, 0], end], "copy": false}));
        mirror(&mut s, [0, 1000]);
        mirror(&mut s, [1000, 0]);
        let im = placed(&s, &v);
        assert!((im.angle + 150.0).abs() < 1e-3 && !im.flip_x && !im.flip_y, "{im:?}");
        let (sin, cos) = 30f64.to_radians().sin_cos();
        assert_eq!(in_plan(&s, PLAN, P2(1800.0 * cos, 1800.0 * sin)), RED);
    }

    #[test]
    fn a_cropped_picture_keeps_what_is_left_where_it_was() {
        let (mut s, _) = with_sheet();
        let v = run(&mut s, "image", json!({"data": data(80, 40, RED, BLUE), "view": PLAN, "width": 4000}));
        let id = v["id"].clone();
        run(&mut s, "modify", json!({"id": id, "crop": [0.25, 0, 0, 0.5]}));
        let im = placed(&s, &v);
        assert_eq!((im.width, im.at), (3000.0, P2(500.0, 500.0)), "1 m off its left, 1 m off its foot");
        assert!((im.height(&s.model).unwrap() - 1000.0).abs() < 1e-9);
        assert_eq!((in_plan(&s, PLAN, P2(-700.0, 500.0)), in_plan(&s, PLAN, P2(700.0, 500.0))), (RED, BLUE), "the rest where it was");
        assert_eq!((in_plan(&s, PLAN, P2(-1500.0, 500.0)), in_plan(&s, PLAN, P2(700.0, -500.0))), (WHITE, WHITE));
        // Turned and mirrored the same, and whole again where it was.
        run(&mut s, "rotate", json!({"ids": [id], "about": [0, 0], "angle": 180}));
        assert_eq!((in_plan(&s, PLAN, P2(700.0, -500.0)), in_plan(&s, PLAN, P2(1500.0, -500.0))), (RED, WHITE));
        run(&mut s, "mirror", json!({"ids": [id], "axis": [[0, 0], [0, 1000]], "copy": false}));
        assert_eq!((in_plan(&s, PLAN, P2(-700.0, -500.0)), in_plan(&s, PLAN, P2(-1500.0, -500.0))), (RED, WHITE));
        run(&mut s, "modify", json!({"id": id, "crop": null}));
        let im = placed(&s, &v);
        assert!((im.width - 4000.0).abs() < 1e-6 && im.at.dist(P2(0.0, 0.0)) < 1e-6 && im.crop.is_none(), "{im:?}");
        for crop in [json!([0.5, 0, 0.5, 0]), json!([-0.1, 0, 0, 0]), json!([0, 0, 0]), json!("half")] {
            fails(&mut s, "modify", json!({"id": id, "crop": crop}));
        }
    }

    fn in_drafting(s: &Session, id: u64, p: P2) -> [u8; 3] {
        colour(&render::drafting(&s.model, id, render::drafting_fit(&s.model, id, 800, 500)), p)
    }

    #[test]
    fn a_drafting_views_picture_lies_under_its_drawing_unless_in_front() {
        let (mut s, page) = with_sheet();
        let id = run(&mut s, "drafting_view", json!({"name": "Eave", "scale": 5}))["id"].as_u64().unwrap();
        let v = run(&mut s, "image", json!({"data": data(200, 100, RED, BLUE), "view": id, "at": [100, 50], "width": 200}));
        assert_eq!((placed(&s, &v).level, placed(&s, &v).view), (None, Some(s.model.guid(id))));
        let [lo, hi] = render::drafting_extent(&s.model, id).unwrap();
        assert_eq!((lo, hi), (P2(-1000.0, -1000.0), P2(1200.0, 1100.0)), "its extent takes the picture in");
        assert_eq!([50.0, 150.0, 400.0].map(|x| in_drafting(&s, id, P2(x, 50.0))), [RED, BLUE, WHITE]);
        // A solid region over it, until it is brought to the front.
        let square = json!([[[0, 0], [100, 0]], [[100, 0], [100, 100]], [[100, 100], [0, 100]], [[0, 100], [0, 0]]]);
        run(&mut s, "filled_region", json!({"view": id, "sketch": square}));
        assert_ne!(in_drafting(&s, id, P2(50.0, 50.0)), RED);
        run(&mut s, "modify", json!({"id": v["id"], "front": true}));
        assert_eq!(in_drafting(&s, id, P2(50.0, 50.0)), RED);
        // On a sheet, at the view's scale.
        run(&mut s, "place", json!({"sheet": page, "view": id, "at": [200, 150]}));
        let d = sheet::draw(&s.model, page).unwrap();
        let wide =
            d.prims.iter().find_map(|p| if let Prim::Image { width, .. } = p { Some(f64::from(*width) / d.view.scale) } else { None });
        assert!(wide.is_some_and(|w| (w - 40.0).abs() < 1.0), "{wide:?}");
        // Its own `front` orders it, not Arrange.
        let pic = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Image(_))).unwrap().0.to_owned();
        let e = fails(&mut s, "arrange", json!({"ids": [pic], "to": "front"}));
        assert!(e.contains("is an image: draw order is for"), "{e}");
        // Duplicated with it, and gone with it.
        let copy = run(&mut s, "duplicate_view", json!({"view": id}))["id"].as_u64().unwrap();
        assert_eq!(in_drafting(&s, copy, P2(50.0, 50.0)), RED);
        run(&mut s, "delete", json!({"ids": [copy]}));
        assert_eq!(s.model.elements.values().filter(|e| matches!(e, Element::Image(_))).count(), 1);
    }

    #[test]
    fn a_picture_copied_between_a_sheet_and_a_drafting_view_stays_as_big_on_paper() {
        let (mut s, page) = with_sheet();
        let id = run(&mut s, "drafting_view", json!({"name": "Eave", "scale": 5}))["id"].as_u64().unwrap();
        let v = run(&mut s, "image", json!({"data": data(60, 30, RED, BLUE), "view": page, "at": [200, 100], "width": 60}));
        run(&mut s, "copy_to_clipboard", json!({"ids": [v["id"]], "view": page}));
        let there = run(&mut s, "paste", json!({"mode": "manual", "view": id, "at": [0, 0]}));
        let im = placed(&s, &json!({"id": there["ids"][0]}));
        assert_eq!((im.view, im.width, im.front), (Some(s.model.guid(id)), 300.0, false));
        run(&mut s, "copy_to_clipboard", json!({"ids": [there["ids"][0]], "view": id}));
        let back = run(&mut s, "paste", json!({"mode": "manual", "view": page, "at": [100, 100]}));
        assert_eq!(placed(&s, &json!({"id": back["ids"][0]})).width, 60.0);
        // It shows no model, and takes none.
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]]}))["ids"][0].clone();
        run(&mut s, "copy_to_clipboard", json!({"ids": [wall], "view": PLAN}));
        let e = fails(&mut s, "paste", json!({"mode": "manual", "view": id, "at": [0, 0]}));
        assert!(e.contains("drafting view"), "{e}");
    }

    #[test]
    fn a_reference_callout_has_no_drawing_to_put_a_picture_in() {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
        let id = run(&mut s, "drafting_view", json!({"name": "Eave"}))["id"].clone();
        let mark = json!({"parent": "Level 1", "region": [[1000, 1000], [3000, 3000]], "drafting": id});
        let mark = run(&mut s, "detail_view", mark)["id"].clone();
        fails(&mut s, "image", json!({"data": data(60, 30, RED, BLUE), "view": mark}));
    }
}
