//! Photos in schedules: a parameter of kind `image`, whose value is a picture of the project's.

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bimcraft_core::engine::Session;
    use bimcraft_core::{photos, schedule};
    use serde_json::{Value, json};

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
    }

    fn fails(s: &mut Session, id: &str, p: Value) -> String {
        let before = s.model.clone();
        let e = s.execute(id, &p).expect_err(&format!("{id} {p} should fail"));
        assert!(s.model == before, "a refused command changed the project");
        e
    }

    fn data(name: &str) -> String {
        format!("{}/testdata/{name}", env!("CARGO_MANIFEST_DIR"))
    }

    fn base64(name: &str) -> String {
        photos::given(name, &std::fs::read(data(name)).unwrap())["png"].as_str().unwrap().to_string()
    }

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Temp {
            Temp(std::env::temp_dir().join(format!("bimcraft-photos-{}-{name}", std::process::id())))
        }
        fn path(&self) -> &str {
            self.0.to_str().unwrap()
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    /// Three walls, two of them of one type, with a photo of each and one of each type, and a schedule of both.
    fn walls() -> (Session, Vec<u64>) {
        let mut s = Session::new();
        let ids = [("Interior - 100mm", 0), ("Interior - 100mm", 3000), ("Generic - 200mm", 6000)]
            .map(|(t, y)| run(&mut s, "wall", json!({"points": [[0, y], [5000, y]], "type": t}))["ids"][0].as_u64().unwrap());
        run(&mut s, "parameter", json!({"name": "Photo", "kind": "image", "categories": ["wall"]}));
        run(&mut s, "parameter", json!({"name": "Type Photo", "kind": "image", "scope": "type", "categories": ["wall"]}));
        run(
            &mut s,
            "schedule",
            json!({"name": "Walls", "category": "wall", "fields": ["Photo", "Type", "Type Photo"], "sort": [{"field": "Type"}]}),
        );
        (s, ids.to_vec())
    }

    fn table(s: &Session) -> schedule::Table {
        let id = schedule::named(&s.model, "Walls").unwrap();
        let Some(bimcraft_core::model::Element::Schedule(sc)) = s.model.elements.get(id) else { panic!() };
        schedule::table(&s.model, sc).unwrap()
    }

    #[test]
    fn a_photo_goes_in_a_cell_as_a_file_its_name_or_its_bytes_and_follows_its_row() {
        let (mut s, ids) = walls();
        let before = s.model.images.len();
        let got = run(&mut s, "picture", json!({"path": data("corner.webp"), "name": "Sofa"}));
        assert_eq!((&got["name"], &got["size"]), (&json!("Sofa"), &json!([32, 16])));
        let id = got["picture"].as_str().unwrap().to_string();
        run(&mut s, "modify", json!({"id": ids[0], "params": {"Photo": "Sofa"}}));
        run(&mut s, "modify", json!({"id": ids[1], "params": {"Photo": id}}));
        // A type's photo, given as the bytes the window has: every element of the type shows it.
        let out = run(
            &mut s,
            "schedule_edit",
            json!({"schedule": "Walls", "set": [{"id": ids[0], "field": "Type Photo", "value": {"name": "Chair", "png": base64("corner-turned.jpg")}}]}),
        );
        assert_eq!(out["types"][0]["elements"], 2, "{out}");
        assert_eq!(out["changed"][0]["value"], "Chair", "{out}");
        assert_eq!(s.model.images.len(), before + 2);
        // The cells say the pictures' names, and each row finds its own.
        let t = table(&s);
        assert_eq!(t.columns[0].kind, schedule::Kind::Image);
        assert_eq!(t.rows[1], [json!("Sofa"), json!("Interior - 100mm"), json!("Chair")]);
        assert_eq!(t.rows[0], [json!(null), json!("Generic - 200mm"), json!(null)]);
        let row = t.ids[1].clone();
        assert_eq!(photos::of_row(&s.model, &row, "Photo").map(|(p, _)| p), Some(id.as_str()));
        assert_eq!(photos::of_row(&s.model, &row, "Type Photo").map(|(_, p)| p.size()), Some((32, 16)));
        // A row of elements with different photos shows none; of one photo, that one.
        assert!(photos::of_row(&s.model, &[ids[0], ids[2]], "Photo").is_none());
        assert!(photos::of_row(&s.model, &[ids[0], ids[1]], "Photo").is_some());
        // Taken off the type, nothing uses it and it leaves the project; undone, it is back.
        run(&mut s, "schedule_edit", json!({"schedule": "Walls", "set": [{"id": ids[1], "field": "Type Photo", "value": null}]}));
        assert_eq!(s.model.images.len(), before + 1);
        run(&mut s, "undo", json!({}));
        assert_eq!(table(&s).rows[1][2], json!("Chair"));
        // One brought in and not used yet stays while another cell is given its own.
        let spare = run(&mut s, "picture", json!({"path": data("gradient.jpg")}))["picture"].as_str().unwrap().to_string();
        let chair = json!({"name": "Chair", "png": base64("corner-turned.jpg")});
        run(&mut s, "schedule_edit", json!({"schedule": "Walls", "set": [{"id": ids[2], "field": "Photo", "value": chair}]}));
        assert!(s.model.images.contains_key(&spare));
        // Put in its place by `modify`, and on a type let go by `type_parameter`: what nothing shows leaves too.
        run(&mut s, "modify", json!({"id": ids[2], "params": {"Photo": spare}}));
        assert_eq!(s.model.images.len(), before + 3);
        run(&mut s, "modify", json!({"id": ids[2], "params": {"Photo": null}}));
        assert!(!s.model.images.contains_key(&spare));
        let of_type = |v: Value| json!({"category": "wall", "type": "Interior - 100mm", "values": {"Type Photo": v}});
        run(&mut s, "type_parameter", of_type(json!({"name": "Chair", "png": base64("corner-turned.jpg")})));
        assert_eq!(s.model.images.len(), before + 2);
        run(&mut s, "type_parameter", of_type(json!(null)));
        assert_eq!(s.model.images.len(), before + 1);
        // Two photos changed about in one command: neither is lost between the cells.
        run(&mut s, "modify", json!({"id": ids[2], "params": {"Photo": {"name": "Lamp", "png": base64("corner-turned.jpg")}}}));
        let lamp = s.model.images.iter().find(|(_, p)| p.name() == "Lamp").map(|(id, _)| id.clone()).unwrap();
        let swap = json!([{"id": ids[2], "field": "Photo", "value": {"picture": id}},
            {"ids": [ids[0], ids[1]], "field": "Photo", "value": {"picture": lamp}}]);
        let out = run(&mut s, "schedule_edit", json!({"schedule": "Walls", "set": swap}));
        assert_eq!((out["changed"].as_array().unwrap().len(), out["refused"].as_array().unwrap().len()), (3, 0), "{out}");
        run(&mut s, "undo", json!({}));
        // One element's off keeps the picture the other still shows.
        run(&mut s, "schedule_edit", json!({"schedule": "Walls", "set": [{"id": ids[0], "field": "Photo", "value": ""}]}));
        assert_eq!(table(&s).rows.iter().filter(|r| r[0] == json!("Sofa")).count(), 1);
    }

    #[test]
    fn what_is_no_picture_is_refused_and_says_why() {
        let (mut s, ids) = walls();
        let cell = |v: Value| json!({"schedule": "Walls", "set": [{"id": ids[0], "field": "Photo", "value": v}]});
        for (v, says) in [
            (json!("Nothing"), "no picture `Nothing`"),
            (json!(3), "a picture is its id"),
            (json!({"png": "AAAA"}), "neither a PNG, a JPEG nor a WebP"),
            (json!({"png": "%%"}), "base64"),
            (json!({"png": base64("corner.webp"), "path": "x"}), "`path` isn't one"),
            (json!({"picture": "img-gone"}), "no picture `img-gone`"),
        ] {
            let e = fails(&mut s, "schedule_edit", cell(v.clone()));
            assert!(e.contains(says), "{v}: {e}");
        }
        let e = fails(&mut s, "modify", json!({"id": ids[0], "params": {"Photo": {"picture": "img-gone"}}}));
        assert!(e.contains("doesn't hold"), "{e}");
        let e = fails(&mut s, "parameter", json!({"name": "Swatch", "kind": "image", "categories": ["material"]}));
        assert!(e.contains("holds no picture"), "{e}");
        let e = fails(&mut s, "picture", json!({"path": data("nothing.jpg")}));
        assert!(e.contains("nothing.jpg"), "{e}");
        // No formula reads a photo; a filter reads its name.
        let e = fails(&mut s, "schedule", json!({"name": "Walls", "fields": ["Photo", {"name": "Twice", "formula": "Photo * 2"}]}));
        assert!(e.contains("is a picture"), "{e}");
        run(&mut s, "schedule_edit", cell(json!({"name": "Oak", "png": base64("corner.webp")})));
        run(&mut s, "schedule", json!({"name": "Walls", "filters": [{"field": "Photo", "op": "begins-with", "value": "oa"}]}));
        assert_eq!(table(&s).rows.len(), 1);
    }

    #[test]
    fn a_photo_is_saved_with_the_project_copied_into_another_and_known_to_be_used() {
        let (mut s, ids) = walls();
        for (field, file) in [("Photo", "corner.webp"), ("Type Photo", "corner-turned.jpg")] {
            let v = json!({"name": field, "png": base64(file)});
            run(&mut s, "schedule_edit", json!({"schedule": "Walls", "set": [{"id": ids[0], "field": field, "value": v}]}));
        }
        let file = Temp::new("saved.bimc");
        run(&mut s, "save", json!({"path": file.path()}));
        let mut again = Session::new();
        run(&mut again, "open", json!({"path": file.path()}));
        assert_eq!(table(&again).rows, table(&s).rows);
        let row = table(&again).ids[1].clone();
        assert_eq!(photos::of_row(&again.model, &row, "Photo"), photos::of_row(&s.model, &table(&s).ids[1], "Photo"));
        // Purge leaves both, and takes one nothing shows.
        let spare = run(&mut again, "picture", json!({"path": data("gradient.jpg")}))["picture"].as_str().unwrap().to_string();
        run(&mut again, "purge", json!({"kinds": ["picture"]}));
        assert!(!again.model.images.contains_key(&spare));
        assert_eq!(table(&again).rows, table(&s).rows);
        // Into another project, by copy.
        let mut other = Session::new();
        run(&mut other, "insert", json!({"path": file.path()}));
        let shown: Vec<_> = other.model.elements.iter().filter(|(_, e)| e.category() == "wall").map(|(id, _)| *id).collect();
        assert!(shown.iter().any(|id| photos::of_row(&other.model, &[*id], "Photo").is_some_and(|(_, p)| p.name() == "Photo")));
        assert_eq!(shown.iter().filter(|id| photos::of_row(&other.model, &[**id], "Type Photo").is_some()).count(), 2);
    }

    #[test]
    fn a_sheet_draws_the_photo_whole_in_a_row_tall_enough_and_its_pdf_prints_it_fine() {
        let (mut s, ids) = walls();
        run(&mut s, "sheet", json!({"number": "A1", "name": "Walls", "size": "A3", "title_block": "none"}));
        run(&mut s, "place", json!({"sheet": "A1", "view": "Walls", "at": [100, 250]}));
        let sheet = s.model.elements.iter().find(|(_, e)| e.category() == "sheet").map(|(id, _)| *id).unwrap();
        let photos_on = |s: &Session| -> Vec<(u32, u32, usize)> {
            let d = bimcraft_core::sheet::draw(&s.model, sheet).unwrap();
            let of = d.prims.iter().filter_map(|p| match p {
                bimcraft_core::render::Prim::Image { width, height, rgba, full, .. } if full.is_some() => {
                    Some((*width, *height, rgba.as_chunks::<4>().0.iter().filter(|p| p[0] > 150 && p[2] < 90).count()))
                }
                _ => None,
            });
            of.collect()
        };
        assert!(photos_on(&s).is_empty());
        let v = json!({"name": "Sofa", "png": base64("corner.webp")});
        run(&mut s, "schedule_edit", json!({"schedule": "Walls", "set": [{"id": ids[0], "field": "Photo", "value": v}]}));
        let [(w, h, red)] = photos_on(&s)[..] else { panic!("one photo") };
        // Twice as wide as tall, as it is, filling a column 30 mm wide at 5 px a mm; a quarter of it red.
        assert!((140..=165).contains(&w) && w.abs_diff(2 * h) <= 1, "{w} by {h}");
        assert!((red as f64 / f64::from(w * h) - 0.25).abs() < 0.04, "{red}");
        // A row and a column of their own sizes keep them, and the photo fits.
        run(
            &mut s,
            "schedule",
            json!({"name": "Walls", "fields": [{"name": "Photo", "width_mm": 60}, "Type"], "appearance": {"row_height_mm": 10}}),
        );
        let [(w, h, _)] = photos_on(&s)[..] else { panic!("one photo") };
        assert!((40..=50).contains(&h) && w.abs_diff(2 * h) <= 1, "{w} by {h}");
        let pdf = Temp::new("sheet.pdf");
        run(&mut s, "render", json!({"view": "A1", "path": pdf.path()}));
        assert!(std::fs::read(&pdf.0).unwrap().starts_with(b"%PDF"));
    }
}
