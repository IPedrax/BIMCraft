//! Viewport titles on sheets: their defaults, place, offset, margin, visibility, text type, bounds and export.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::geom::P2;
    use bimcraft_core::model::{Element, Id, Model, TitleAlign, Viewport};
    use bimcraft_core::render::{self, Drawing, Prim};
    use bimcraft_core::sheet;
    use bimcraft_core::text::{self, TEXT_TYPE_FIELDS, TextType};
    use bimcraft_core::viewport::{DEFAULT_VIEWPORT, ViewportType};
    use serde_json::{Value, json};

    const WALLS: &str = r#"wall {"points":[[0,0],[6000,0],[6000,4000],[0,4000]],"closed":true}"#;

    fn project() -> (Session, Id) {
        let mut s = Session::new();
        s.script(&format!(
            "{WALLS}\nsheet {{\"number\":\"A101\",\"name\":\"Titles\",\"title_block\":\"none\"}}\nplace {{\"sheet\":\"A101\",\"view\":\"Level 1\",\"at\":[150,150],\"scale\":100}}"
        ))
        .unwrap();
        let id = match s.model.elements.iter().find(|(_, e)| matches!(e, Element::Viewport(_))) {
            Some((id, _)) => *id,
            None => panic!("a viewport was placed"),
        };
        (s, id)
    }

    fn sheet_id(s: &Session) -> Id {
        s.model.sheet_numbered("A101").unwrap()
    }

    fn viewport(s: &Session, id: Id) -> Viewport {
        match s.model.elements.get(id) {
            Some(Element::Viewport(v)) => v.clone(),
            e => panic!("{id} is {e:?}"),
        }
    }

    fn vtype(s: &Session, id: Id) -> bimcraft_core::viewport::ViewportType {
        let vp = viewport(s, id);
        s.model.viewport_types.get(&vp.type_name).cloned().unwrap_or_default()
    }

    fn drawing(s: &Session) -> Drawing {
        sheet::draw(&s.model, sheet_id(s)).unwrap()
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    fn bounds_close(a: [P2; 2], b: [P2; 2]) -> bool {
        close(a[0].0, b[0].0) && close(a[0].1, b[0].1) && close(a[1].0, b[1].0) && close(a[1].1, b[1].1)
    }

    fn title_prims(d: &Drawing, id: Id) -> usize {
        d.owners.iter().filter(|o| **o == Some(id)).count()
    }

    fn owner_prims(d: &Drawing, id: Id) -> Vec<&Prim> {
        d.prims.iter().zip(&d.owners).filter_map(|(p, o)| (*o == Some(id)).then_some(p)).collect()
    }

    /// The legacy title's box: left bound + 12 mm, bottom bound - 12 mm, top bound - 3.5 mm.
    fn legacy_bounds(s: &Session, vp: &Viewport) -> [P2; 2] {
        let P2(w, h) = sheet::size(&s.model, vp.view, vp.scale).unwrap();
        let (sin, cos) = vp.angle.to_radians().sin_cos();
        let (sin, cos) = (sin.abs(), cos.abs());
        let across = w / 2.0 * cos + h / 2.0 * sin;
        let up = w / 2.0 * sin + h / 2.0 * cos;
        let left = vp.at.0 - across;
        let bottom = vp.at.1 - up;
        [P2(left + 12.0, bottom - 12.0), P2(left + 12.0 + 1.0, bottom - 3.5)]
    }

    #[test]
    fn legacy_defaults_match_the_previous_title_and_write_no_new_fields() {
        let (s, id) = project();
        let vp = viewport(&s, id);
        let ty = vtype(&s, id);
        assert_eq!(vp.type_name, bimcraft_core::viewport::DEFAULT_VIEWPORT);
        assert_eq!(ty, bimcraft_core::viewport::ViewportType::default());
        assert!(ty.title_visible);
        assert!(ty.title_scale_visible);
        assert!(ty.title_rule_visible);
        assert_eq!(ty.title_rule_extra, 10.0);
        assert_eq!(ty.title_alignment, TitleAlign::Left);
        assert_eq!(ty.title_margin, 12.0);
        assert_eq!(vp.title_offset, P2(0.0, 0.0), "the title's position starts on the viewport");
        assert_eq!(ty.title_format, None);
        assert_eq!(ty.title_text, "{View Name}");
        assert_eq!(ty.title_source, bimcraft_core::viewport::TitleSource::Standard);
        assert_eq!(ty.title_family, None);
        assert_eq!(sheet::title_text(&s.model, id).as_deref(), Some("Level 1"));
        let value = serde_json::to_value(&vp).unwrap();
        assert_eq!(value["type"], json!("Title and Scale"));
        for key in [
            "title_visible",
            "title_scale_visible",
            "title_rule_visible",
            "title_rule_extra",
            "title_alignment",
            "title_margin",
            "title_type",
            "title_text",
        ] {
            assert!(value.get(key).is_none(), "`{key}` is left out of the viewport: {value}");
        }
        assert!(value.get("title_offset").is_none(), "a zero viewport title offset is left out: {value}");
        let b = sheet::title_bounds(&s.model, id).unwrap();
        let old = legacy_bounds(&s, &vp);
        assert!(close(b[0].0, old[0].0) && close(b[0].1, old[0].1), "legacy left/bottom: {b:?} vs {old:?}");
        assert!(close(b[1].1, old[1].1), "legacy top: {b:?} vs {old:?}");
        let d = drawing(&s);
        assert!(title_prims(&d, id) > 0, "legacy title primitives are drawn");
        // The rule is a horizontal line on the old place: bottom - 8 mm.
        let P2(_, h) = sheet::size(&s.model, vp.view, vp.scale).unwrap();
        let bottom = vp.at.1 - h / 2.0;
        let paper = s.model.sheet_paper(sheet_id(&s)).unwrap();
        let rule_px_y = ((paper.1 - (bottom - 8.0)) * sheet::DENSITY) as f32;
        assert!(
            owner_prims(&d, id).iter().any(|p| matches!(p, Prim::Line { pts, .. } if pts.len() == 2 && (pts[0].1 - pts[1].1).abs() < 0.5 && (pts[0].1 - rule_px_y).abs() < 1.0)),
            "the old rule line stays at bottom - 8 mm"
        );
    }

    #[test]
    fn margin_and_offset_move_only_the_title_and_offset_is_from_the_base_place() {
        let (mut s, id) = project();
        let vp = viewport(&s, id);
        let original = sheet::title_bounds(&s.model, id).unwrap();
        let at_before = vp.at;
        let frame_before = sheet::size(&s.model, vp.view, vp.scale).unwrap();
        let P2(w, _) = frame_before;
        let left = at_before.0 - w / 2.0;

        s.execute("modify", &json!({"ids":[id], "title_margin": 0})).unwrap();
        let zero = sheet::title_bounds(&s.model, id).unwrap();
        assert!(close(zero[0].0, left), "margin 0 starts at the turned frame's left bound: {zero:?}");
        assert_eq!(viewport(&s, id).at, at_before, "the viewport itself stays");

        s.execute("modify", &json!({"ids":[id], "title_offset": [-30, -15]})).unwrap();
        let moved = sheet::title_bounds(&s.model, id).unwrap();
        assert!(close(moved[0].0, zero[0].0 - 30.0) && close(moved[0].1, zero[0].1 - 15.0), "offset [-30,-15]: {moved:?}");
        assert_eq!(viewport(&s, id).at, at_before, "the viewport stays while its title moves");
        assert_eq!(viewport(&s, id).title_offset, P2(-30.0, -15.0), "the offset lives on the viewport itself");

        // Changing the base place keeps the manual offset.
        s.execute("modify", &json!({"ids":[id], "title_margin": 30})).unwrap();
        let shifted_base = sheet::title_bounds(&s.model, id).unwrap();
        assert!(close(shifted_base[0].0, left + 30.0 - 30.0) && close(shifted_base[0].1, zero[0].1 - 15.0));

        s.execute("modify", &json!({"ids":[id], "title_offset": [0, 0]})).unwrap();
        s.execute("modify", &json!({"ids":[id], "title_margin": 12})).unwrap();
        assert!(bounds_close(sheet::title_bounds(&s.model, id).unwrap(), original), "offset [0,0] and margin 12 returns to the base place");
        assert_eq!(viewport(&s, id).type_name, DEFAULT_VIEWPORT, "matching defaults return to the default type");
        assert_eq!(viewport(&s, id).title_offset, P2(0.0, 0.0));
        assert_eq!(sheet::size(&s.model, viewport(&s, id).view, viewport(&s, id).scale), Some(frame_before));

        assert!(s.execute("modify", &json!({"ids":[id], "title_margin": -1})).is_err());
        assert!(s.execute("modify", &json!({"ids":[id], "title_offset": [0]})).is_err());
        assert!(s.execute("modify", &json!({"ids":[id], "title_offset": ["a", 0]})).is_err());
        assert!(s.execute("modify", &json!({"ids":[id], "title_type": "NoSuchType"})).is_err());
    }

    #[test]
    fn title_offset_is_each_viewports_own_and_not_its_types() {
        let (mut s, id) = project();
        s.execute("duplicate_view", &json!({"view":"Level 1","name":"Plan 2"})).unwrap();
        let p2 = s.execute("place", &json!({"sheet":"A101","view":"Plan 2","at":[320,150],"scale":100})).unwrap();
        let vp2 = p2["id"].as_u64().unwrap();
        assert_eq!(viewport(&s, id).type_name, DEFAULT_VIEWPORT);
        assert_eq!(viewport(&s, vp2).type_name, DEFAULT_VIEWPORT);
        let before = sheet::title_bounds(&s.model, vp2).unwrap();
        s.execute("modify", &json!({"ids":[id], "title_offset":[10, -5]})).unwrap();
        assert_eq!(viewport(&s, id).title_offset, P2(10.0, -5.0));
        assert_eq!(viewport(&s, vp2).title_offset, P2(0.0, 0.0), "the other viewport's title stays put");
        assert_eq!(viewport(&s, id).type_name, DEFAULT_VIEWPORT, "no type is made for a title position");
        assert_eq!(viewport(&s, vp2).type_name, DEFAULT_VIEWPORT);
        assert_eq!(sheet::title_bounds(&s.model, vp2).unwrap(), before);
        assert!(
            s.execute("viewport_type", &json!({"name":DEFAULT_VIEWPORT, "title_offset":[1, 2]})).is_err(),
            "a viewport type has no title_offset"
        );
        // A legacy null resets the viewport's position to its base place.
        s.execute("modify", &json!({"ids":[id], "title_offset":null})).unwrap();
        assert_eq!(viewport(&s, id).title_offset, P2(0.0, 0.0));
    }

    #[test]
    fn hidden_title_is_absent_from_drawing_bounds_and_footprint() {
        let (mut s, id) = project();
        let before_d = drawing(&s);
        let before_prims = title_prims(&before_d, id);
        let before_bounds = sheet::title_bounds(&s.model, id).unwrap();
        s.execute("modify", &json!({"ids":[id], "title_visible": false})).unwrap();
        assert!(!vtype(&s, id).title_visible);
        assert!(sheet::title_bounds(&s.model, id).is_none(), "a hidden title has no box");
        let after_d = drawing(&s);
        assert!(title_prims(&after_d, id) < before_prims, "hidden title primitives are not drawn");
        s.execute("modify", &json!({"ids":[id], "title_visible": true})).unwrap();
        let back_d = drawing(&s);
        assert_eq!(title_prims(&back_d, id), before_prims, "showing it again restores the title");
        assert!(bounds_close(sheet::title_bounds(&s.model, id).unwrap(), before_bounds));
    }

    #[test]
    fn a_schedule_has_no_viewport_title_and_rejects_title_fields() {
        let (mut s, id) = project();
        assert!(s.execute("place", &json!({"sheet":"A101","view":"Room Schedule","title_visible":false})).is_err());
        assert!(s.execute("place", &json!({"sheet":"A101","view":"Room Schedule","title_scale_visible":false})).is_err());
        assert!(s.execute("place", &json!({"sheet":"A101","view":"Room Schedule","title_rule_visible":false})).is_err());
        assert!(s.execute("place", &json!({"sheet":"A101","view":"Room Schedule","title_rule_extra":0})).is_err());
        assert!(s.execute("place", &json!({"sheet":"A101","view":"Room Schedule","title_alignment":"right"})).is_err());
        let schedule = s.execute("place", &json!({"sheet":"A101","view":"Room Schedule","at":[10,10]})).unwrap()["id"].as_u64().unwrap();
        assert!(s.execute("modify", &json!({"ids":[schedule], "title_visible": false})).is_err());
        assert!(s.execute("modify", &json!({"ids":[schedule], "title_scale_visible": false})).is_err());
        assert!(s.execute("modify", &json!({"ids":[schedule], "title_rule_visible": false})).is_err());
        assert!(s.execute("modify", &json!({"ids":[schedule], "title_rule_extra": 0})).is_err());
        assert!(s.execute("modify", &json!({"ids":[schedule], "title_alignment": "right"})).is_err());
        assert!(s.execute("modify", &json!({"ids":[schedule], "title_type": "2.5mm"})).is_err());
        assert!(s.execute("modify", &json!({"ids":[schedule], "title_text": "{View Name}"})).is_err());
        // A plan accepts every title field.
        s.execute(
            "modify",
            &json!({"ids":[id], "title_type": null, "title_margin": 0, "title_scale_visible": false,
                    "title_rule_visible": false, "title_rule_extra": 0, "title_alignment": "right"}),
        )
        .unwrap();
        let vp = vtype(&s, id);
        assert!(!vp.title_scale_visible);
        assert!(!vp.title_rule_visible);
        assert_eq!(vp.title_rule_extra, 0.0);
        assert_eq!(vp.title_alignment, TitleAlign::Right);
    }

    #[test]
    fn title_text_template_fills_view_parameters_and_stays_one_line() {
        let (mut s, id) = project();
        // Every built-in parameter of the plan is listed with its value for the tooltip.
        let params: Vec<(String, String)> = sheet::title_parameters(&s.model, id);
        let value = |name: &str| params.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone());
        assert_eq!(value("View Name").as_deref(), Some("Level 1"));
        assert_eq!(value("View Scale").as_deref(), Some("1 : 100"));
        assert_eq!(value("Detail Level").as_deref(), Some("Fine"));
        assert_eq!(value("Visual Style").as_deref(), Some("Shaded"));
        assert_eq!(value("Rotation").as_deref(), Some("0°"));
        assert_eq!(value("Associated Level").as_deref(), Some("Level 1"));
        assert!(params.iter().all(|(n, _)| !n.is_empty()), "every listed parameter has a name: {params:?}");

        let default_bounds = sheet::title_bounds(&s.model, id).unwrap();
        s.execute("modify", &json!({"ids":[id], "title_text": "{View Name} — {View Scale} — {Detail Level}"})).unwrap();
        assert_eq!(sheet::title_text(&s.model, id).as_deref(), Some("Level 1 — 1 : 100 — Fine"));
        let long_bounds = sheet::title_bounds(&s.model, id).unwrap();
        assert!(long_bounds[1].0 > default_bounds[1].0 + 10.0, "a longer title widens the rule and bounds: {long_bounds:?}");
        assert_eq!(vtype(&s, id).title_text, "{View Name} — {View Scale} — {Detail Level}");

        // Case and spaces inside the braces do not matter; an unknown field stays as written.
        s.execute("modify", &json!({"ids":[id], "title_text": "{view name} / { VISUAL STYLE } / {Nope}"})).unwrap();
        assert_eq!(sheet::title_text(&s.model, id).as_deref(), Some("Level 1 / Shaded / {Nope}"));
        s.execute("modify", &json!({"ids":[id], "title_text": "{View Name} ({Number})"})).unwrap();
        // A plan has no Number, so the field stays as written; a section's number fills it.
        assert_eq!(sheet::title_text(&s.model, id).as_deref(), Some("Level 1 ({Number})"));

        // One line, bounded length only.
        assert!(s.execute("modify", &json!({"ids":[id], "title_text": "two\nlines"})).is_err());
        assert!(s.execute("modify", &json!({"ids":[id], "title_text": "x".repeat(2000)})).is_err());

        // A section keeps its old detail-number prefix while using the default template; a template of its own replaces it.
        let cut = s.execute("section", &json!({"name": "Cut", "number": "А", "start": [-100, 4000], "end": [6100, 4000]})).unwrap()["id"]
            .as_u64()
            .unwrap();
        let placed =
            s.execute("place", &json!({"sheet": "A101", "view": cut, "at": [200, 200], "scale": 100, "detail_number": 3})).unwrap();
        let sec_vp = placed["id"].as_u64().unwrap();
        assert_eq!(placed["title_text"], json!("{View Name}"));
        assert_eq!(sheet::title_text(&s.model, sec_vp).as_deref(), Some("3 Cut"));
        s.execute("modify", &json!({"ids":[sec_vp], "title_text": "{Detail Number} - {Number} - {View Name} ({Type})"})).unwrap();
        let rendered = sheet::title_text(&s.model, sec_vp).unwrap();
        assert!(rendered.starts_with("3 - А - Cut ("), "{rendered}");
    }

    #[test]
    fn text_type_fields_border_metrics_and_descriptor_coverage() {
        let (mut s, id) = project();
        s.execute(
            "text_type",
            &json!({"name":"Title Iso","font":"IBM Plex Sans","size":3.5,"bold":true,"italic":true,"underline":true,
                    "width_factor":1.2,"color":"#123456","border":true,"border_offset":1.0,"border_pen":15}),
        )
        .unwrap();
        s.execute("modify", &json!({"ids":[id], "title_type":"Title Iso"})).unwrap();
        let vp = viewport(&s, id);
        let tt = s.model.text_types["Title Iso"].clone();
        let scale_tt = tt.scaled(2.0 / 3.0);
        assert!(close(scale_tt.size, 3.5 * 2.0 / 3.0));
        assert_eq!((scale_tt.font.as_str(), scale_tt.bold, scale_tt.italic, scale_tt.underline), ("IBM Plex Sans", true, true, true));
        assert_eq!(
            (scale_tt.width_factor, scale_tt.color, scale_tt.border, scale_tt.border_offset, scale_tt.border_pen),
            (1.2, [0x12, 0x34, 0x56], true, 1.0, bimcraft_core::pen::Pen(15))
        );
        let d = drawing(&s);
        let text_count = owner_prims(&d, id).iter().filter(|p| matches!(p, Prim::Text { .. })).count();
        assert!(text_count >= 2, "name and scale are typed text with fallback primitives: {text_count}");
        assert!(
            owner_prims(&d, id).iter().any(|p| matches!(p, Prim::Line { pts, closed, .. } if *closed && pts.len() >= 4)),
            "the border is drawn as a ring"
        );
        let bounds = sheet::title_bounds(&s.model, id).unwrap();
        let P2(w, h) = sheet::size(&s.model, vp.view, vp.scale).unwrap();
        let left = vp.at.0 - w / 2.0;
        let bottom = vp.at.1 - h / 2.0;
        assert!(bounds[0].0 <= left + 12.0 - 1.0 + 1e-6, "border reaches left of the text: {bounds:?}");
        assert!(bounds[0].1 < bottom - 12.0 + 1.0, "scale border reaches below the old bottom: {bounds:?}");
        assert!(render::png(&d).is_ok());

        // Every serialized key of TextType is in the shared descriptor, and scaled() keeps them all.
        let all = TextType {
            font: "IBM Plex Sans".into(),
            size: 3.5,
            bold: true,
            italic: true,
            underline: true,
            width_factor: 1.2,
            all_caps: true,
            letter_spacing: 1.5,
            color: [1, 2, 3],
            border: true,
            border_offset: 2.0,
            border_pen: bimcraft_core::pen::Pen(6),
            background: bimcraft_core::dims::Background::Opaque,
            leader_arrowhead: bimcraft_core::spots::Arrowhead::Dot,
            arrowhead_size: 3.0,
            line_spacing: 1.25,
            paragraph_spacing: 0.5,
        };
        let value = serde_json::to_value(&all).unwrap();
        let mut keys: Vec<&str> = value.as_object().unwrap().keys().map(String::as_str).collect();
        let mut fields: Vec<&str> = TEXT_TYPE_FIELDS.iter().map(|f| f.key()).collect();
        keys.sort();
        fields.sort();
        assert_eq!(keys, fields, "the descriptor covers every formatting field of TextType");
        let builtin = text::builtin_title();
        assert_eq!((builtin.font.as_str(), builtin.size), ("BIMCraft Lettering", 3.0));
    }

    #[test]
    fn legacy_title_type_copies_formatting_without_a_reference() {
        let (mut s, id) = project();
        s.execute("text_type", &json!({"name":"Title Iso","font":"IBM Plex Sans","size":3.5})).unwrap();
        s.execute("modify", &json!({"ids":[id], "title_type":"Title Iso"})).unwrap();
        let ty = vtype(&s, id);
        assert_eq!(ty.title_format.as_ref().map(|t| (t.font.as_str(), t.size)), Some(("IBM Plex Sans", 3.5)));
        // Renaming or deleting the project text type leaves the copied formatting untouched: no reference is held.
        s.execute("text_type", &json!({"name":"Title Iso","rename":"Title A3"})).unwrap();
        assert_eq!(vtype(&s, id).title_format.as_ref().unwrap().font, "IBM Plex Sans");
        s.execute("text_type", &json!({"name":"Title A3","delete":true})).unwrap();
        assert!(!s.model.text_types.contains_key("Title A3"));
        assert_eq!(vtype(&s, id).title_format.as_ref().unwrap().font, "IBM Plex Sans");
        // The legacy alias with null resets the title format to the built-in lettering.
        s.execute("modify", &json!({"ids":[id], "title_type": null})).unwrap();
        assert_eq!(vtype(&s, id).title_format, None);
    }

    #[test]
    fn query_and_persistence_keep_the_title_fields() {
        let (mut s, id) = project();
        s.execute("text_type", &json!({"name":"Title Iso","font":"IBM Plex Sans","size":3.5})).unwrap();
        s.execute(
            "modify",
            &json!({"ids":[id], "title_visible":false, "title_scale_visible":false, "title_rule_visible":false,
                    "title_rule_extra":14.5, "title_alignment":"right", "title_margin":0, "title_offset":[-10,5],
                    "title_type":"Title Iso", "title_text":"{View Name} — {View Scale}"}),
        )
        .unwrap();
        let info = bimcraft_core::element_json(&s.model, id);
        let element = &info;
        assert_eq!(element["title"], json!("Level 1"), "the old title key remains the view's name");
        assert_eq!(element["title_source"], json!("standard"));
        assert_eq!(element["title_family"], Value::Null);
        assert_eq!(element["title_visible"], json!(false));
        assert_eq!(element["title_scale_visible"], json!(false));
        assert_eq!(element["title_rule_visible"], json!(false));
        assert_eq!(element["title_rule_extra"], json!(14.5));
        assert_eq!(element["title_alignment"], json!("right"));
        assert_eq!(element["title_margin"], json!(0.0));
        assert_eq!(element["title_offset"], json!([-10.0, 5.0]));
        assert!(element.get("title_type").is_none(), "no legacy text type key is reported");
        assert_eq!(element["title_format"]["font"], json!("IBM Plex Sans"));
        assert_eq!(element["title_format"]["size"], json!(3.5));
        assert_eq!(element["title_text"], json!("{View Name} — {View Scale}"));
        assert_eq!(element["title_rendered"], json!("Level 1 — 1 : 100"));

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("titles.bimcraft");
        s.execute("save", &json!({"path": path})).unwrap();
        let mut opened = Session::new();
        opened.execute("open", &json!({"path": path})).unwrap();
        let vp = viewport(&opened, id);
        let ty = vtype(&opened, id);
        assert_eq!(
            (
                vp.type_name.as_str(),
                vp.title_offset,
                ty.title_visible,
                ty.title_scale_visible,
                ty.title_rule_visible,
                ty.title_rule_extra,
                ty.title_alignment,
                ty.title_margin,
                ty.title_format.as_ref().map(|t| (t.font.as_str(), t.size)),
                ty.title_text.as_str()
            ),
            (
                "Viewport Title",
                P2(-10.0, 5.0),
                false,
                false,
                false,
                14.5,
                TitleAlign::Right,
                0.0,
                Some(("IBM Plex Sans", 3.5)),
                "{View Name} — {View Scale}"
            )
        );
        assert_eq!(
            render::png(&drawing(&opened)).unwrap(),
            render::png(&drawing(&s)).unwrap(),
            "native reopening preserves the printed sheet"
        );
    }

    #[test]
    fn automatic_placement_uses_the_title_state() {
        let (mut s, id) = project();
        s.execute("text_type", &json!({"name":"Big Title","font":"IBM Plex Sans","size":8.0,"bold":true})).unwrap();
        s.execute("modify", &json!({"ids":[id], "title_type":"Big Title"})).unwrap();
        s.execute("duplicate_view", &json!({"view":"Level 1","name":"Plan 2"})).unwrap();
        let placed = s.execute("place", &json!({"sheet":"A101","view":"Plan 2","scale":100})).unwrap();
        let second = placed["id"].as_u64().unwrap();
        let bounds: Vec<[P2; 2]> = [id, second].iter().map(|i| sheet::title_bounds(&s.model, *i).unwrap()).collect();
        let f = |b: [P2; 2]| [b[0].0, b[0].1, b[1].0, b[1].1];
        let (a, b) = (f(bounds[0]), f(bounds[1]));
        assert!(a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1], "new titles must not overprint: {a:?} vs {b:?}");
        // Hiding a title lets the next viewport take the room it left; existing viewports stay where they are.
        let before_at = viewport(&s, id).at;
        s.execute("modify", &json!({"ids":[id], "title_visible":false})).unwrap();
        assert_eq!(viewport(&s, id).at, before_at);
    }

    #[test]
    fn hidden_scale_line_is_absent_from_drawing_bounds_and_footprint() {
        let (mut s, id) = project();
        let vp = viewport(&s, id);
        let P2(_, h) = sheet::size(&s.model, vp.view, vp.scale).unwrap();
        let bottom = vp.at.1 - h / 2.0;
        let shown_d = drawing(&s);
        let shown_prims = title_prims(&shown_d, id);
        let shown_bounds = sheet::title_bounds(&s.model, id).unwrap();
        assert!(close(shown_bounds[0].1, bottom - 12.0), "the shown scale reaches bottom - 12 mm: {shown_bounds:?}");

        s.execute("modify", &json!({"ids":[id], "title_scale_visible": false})).unwrap();
        let vp_after = viewport(&s, id);
        let ty_after = vtype(&s, id);
        assert!(!ty_after.title_scale_visible);
        assert_ne!(vp_after.type_name, bimcraft_core::viewport::DEFAULT_VIEWPORT, "the edit picks a type with the scale off");
        assert_eq!((vp_after.at, vp_after.scale, vp_after.angle), (vp.at, vp.scale, vp.angle), "the viewport itself stays");
        let hidden_d = drawing(&s);
        assert!(title_prims(&hidden_d, id) < shown_prims, "the automatic scale line strokes are left out");
        let hidden_bounds = sheet::title_bounds(&s.model, id).unwrap();
        assert!(close(hidden_bounds[0].0, shown_bounds[0].0), "left edge unchanged: {hidden_bounds:?} vs {shown_bounds:?}");
        assert!(hidden_bounds[1].0 <= shown_bounds[1].0 + 1e-6, "the hidden scale cannot widen the box");
        assert!(close(hidden_bounds[0].1, bottom - 8.0), "the box ends at the rule: {hidden_bounds:?}");
        assert!(close(hidden_bounds[1].1, shown_bounds[1].1), "top unchanged: {hidden_bounds:?}");

        // The name and rule stay at their old places.
        let paper = s.model.sheet_paper(sheet_id(&s)).unwrap();
        let rule_px_y = ((paper.1 - (bottom - 8.0)) * sheet::DENSITY) as f32;
        assert!(
            owner_prims(&hidden_d, id).iter().any(|p| matches!(p, Prim::Line { pts, .. } if pts.len() == 2 && (pts[0].1 - pts[1].1).abs() < 0.5 && (pts[0].1 - rule_px_y).abs() < 1.0)),
            "the rule stays at bottom - 8 mm"
        );
        assert_ne!(render::png(&hidden_d).unwrap(), render::png(&shown_d).unwrap(), "the sheet drawing changes");

        let value = serde_json::to_value(&vp_after).unwrap();
        assert_eq!(value["type"], json!(vp_after.type_name), "the viewport names its type");
        assert!(value.get("title_scale_visible").is_none(), "title settings are the type's, not the viewport's: {value}");
        assert!(!s.model.viewport_types[&vp_after.type_name].title_scale_visible, "the type holds the off value");

        s.execute("modify", &json!({"ids":[id], "title_scale_visible": true})).unwrap();
        assert_eq!(viewport(&s, id).type_name, bimcraft_core::viewport::DEFAULT_VIEWPORT, "matching defaults share the default type");
        assert!(vtype(&s, id).title_scale_visible);
        assert!(bounds_close(sheet::title_bounds(&s.model, id).unwrap(), shown_bounds), "showing it again restores the box");
        let back_d = drawing(&s);
        assert_eq!(render::png(&back_d).unwrap(), render::png(&shown_d).unwrap(), "showing it again restores the sheet");
        let value = serde_json::to_value(viewport(&s, id)).unwrap();
        assert!(value.get("title_scale_visible").is_none(), "no title field is on the viewport: {value}");
    }

    #[test]
    fn typed_scale_line_and_border_leave_the_bounds_when_hidden() {
        let (mut s, id) = project();
        s.execute(
            "text_type",
            &json!({"name":"Title Boxed","font":"IBM Plex Sans","size":3.5,"bold":true,"border":true,"border_offset":1.0,"border_pen":15}),
        )
        .unwrap();
        s.execute("modify", &json!({"ids":[id], "title_type":"Title Boxed"})).unwrap();
        let shown_d = drawing(&s);
        let shown_texts = owner_prims(&shown_d, id).iter().filter(|p| matches!(p, Prim::Text { .. })).count();
        assert!(shown_texts >= 2, "the name and the scale are typed text: {shown_texts}");
        let shown_bounds = sheet::title_bounds(&s.model, id).unwrap();

        s.execute("modify", &json!({"ids":[id], "title_scale_visible": false})).unwrap();
        let hidden_d = drawing(&s);
        let hidden_texts = owner_prims(&hidden_d, id).iter().filter(|p| matches!(p, Prim::Text { .. })).count();
        assert_eq!(hidden_texts + 1, shown_texts, "only the scale text is left out");
        let hidden_bounds = sheet::title_bounds(&s.model, id).unwrap();
        assert!(
            hidden_bounds[0].1 > shown_bounds[0].1 + 0.5,
            "the scale text and its border no longer reach below the name: {hidden_bounds:?} vs {shown_bounds:?}"
        );
        assert_eq!(
            vtype(&s, id).title_format.as_ref().map(|t| (t.font.as_str(), t.border)),
            Some(("IBM Plex Sans", true)),
            "the format stays"
        );

        s.execute("modify", &json!({"ids":[id], "title_scale_visible": true})).unwrap();
        assert!(bounds_close(sheet::title_bounds(&s.model, id).unwrap(), shown_bounds), "showing it again restores the typed scale");
        let back_texts = owner_prims(&drawing(&s), id).iter().filter(|p| matches!(p, Prim::Text { .. })).count();
        assert_eq!(back_texts, shown_texts);
    }

    #[test]
    fn scale_option_keeps_name_rule_template_scale_and_survives_hidden_title() {
        let (mut s, id) = project();
        let vp = viewport(&s, id);
        let P2(_, h) = sheet::size(&s.model, vp.view, vp.scale).unwrap();
        let bottom = vp.at.1 - h / 2.0;
        let shown_bounds = sheet::title_bounds(&s.model, id).unwrap();

        // place accepts the field and reports it; the automatic line stays out of its box.
        let bad = s.execute("place", &json!({"sheet":"A101","view":"Plan 2","at":[10,10],"title_scale_visible": 1})).unwrap_err();
        assert!(bad.contains("title_scale_visible"), "a non-boolean is refused for the field: {bad}");
        s.execute("duplicate_view", &json!({"view":"Level 1","name":"Plan 2"})).unwrap();
        let placed =
            s.execute("place", &json!({"sheet":"A101","view":"Plan 2","at":[320,150],"scale":100,"title_scale_visible":false})).unwrap();
        assert_eq!(placed["title_scale_visible"], json!(false));
        let second = placed["id"].as_u64().unwrap();
        assert!(!vtype(&s, second).title_scale_visible);
        assert!(sheet::title_bounds(&s.model, second).unwrap()[0].1 > sheet::title_bounds(&s.model, id).unwrap()[0].1);

        // The template's {View Scale} still fills the name line while the automatic line is hidden.
        s.execute("modify", &json!({"ids":[id], "title_text":"{View Name} — {View Scale}", "title_scale_visible": false})).unwrap();
        assert_eq!(sheet::title_text(&s.model, id).as_deref(), Some("Level 1 — 1 : 100"));
        let templated = sheet::title_bounds(&s.model, id).unwrap();
        assert!(templated[1].0 > shown_bounds[1].0 + 1.0, "the wider name still widens the box: {templated:?}");
        assert!(close(templated[0].1, bottom - 8.0), "the box ends at the rule: {templated:?}");
        let d = drawing(&s);
        let prims_before = title_prims(&d, id);
        assert!(prims_before > 0, "the name and rule are drawn");

        // Hiding the whole title keeps the scale setting for when it shows again.
        s.execute("modify", &json!({"ids":[id], "title_visible": false})).unwrap();
        assert!(sheet::title_bounds(&s.model, id).is_none());
        let hidden_d = drawing(&s);
        assert!(title_prims(&hidden_d, id) < prims_before, "the whole title is left out");
        s.execute("modify", &json!({"ids":[id], "title_visible": true})).unwrap();
        assert!(!vtype(&s, id).title_scale_visible, "Show Scale stays off when the title comes back");
        let back = sheet::title_bounds(&s.model, id).unwrap();
        assert!(close(back[0].1, bottom - 8.0), "the scale line stays hidden after showing the title: {back:?}");
        assert!(close(back[0].0, shown_bounds[0].0), "the left edge stays where the margin puts it");

        // Bad values are errors and leave the model as it was.
        assert!(s.execute("modify", &json!({"ids":[id], "title_scale_visible": "no"})).is_err());
        assert!(s.execute("modify", &json!({"ids":[id], "title_scale_visible": 1})).is_err());
        assert!(!vtype(&s, id).title_scale_visible);
    }

    fn horizontal_rule(d: &Drawing, id: Id, rule_y: f64, paper_h: f64) -> Option<(f32, f32)> {
        let rule_px_y = ((paper_h - rule_y) * sheet::DENSITY) as f32;
        owner_prims(d, id).iter().find_map(|p| match p {
            Prim::Line { pts, .. } if pts.len() == 2 && (pts[0].1 - pts[1].1).abs() < 0.5 && (pts[0].1 - rule_px_y).abs() < 1.0 => {
                Some((pts[0].0, pts[1].0))
            }
            _ => None,
        })
    }

    #[test]
    fn rule_visibility_extra_and_alignment_place_the_name_and_line() {
        let (mut s, id) = project();
        let vp = viewport(&s, id);
        let P2(w, h) = sheet::size(&s.model, vp.view, vp.scale).unwrap();
        let left = vp.at.0 - w / 2.0;
        let bottom = vp.at.1 - h / 2.0;
        let x = left + 12.0;
        let paper = s.model.sheet_paper(sheet_id(&s)).unwrap();
        let rule_y = bottom - 8.0;

        // Baseline: hide only the scale, so the box is the name and the rule; box width is rule_len.
        s.execute("modify", &json!({"ids":[id], "title_scale_visible": false})).unwrap();
        let rule_bounds = sheet::title_bounds(&s.model, id).unwrap();
        let rule_len = rule_bounds[1].0 - rule_bounds[0].0;
        assert!(close(rule_bounds[0].0, x) && close(rule_bounds[0].1, rule_y), "rule box left/bottom: {rule_bounds:?}");
        assert!(close(rule_bounds[1].1, bottom - 3.5), "name top: {rule_bounds:?}");
        let rule_d = drawing(&s);
        let (l, r) = horizontal_rule(&rule_d, id, rule_y, paper.1).expect("the rule is drawn");
        assert!(((r - l) as f64 - rule_len * sheet::DENSITY).abs() <= 1.5, "rule length follows the box: {l}..{r} vs {rule_len}");

        // A wider extra lengthens the rule by the same amount and keeps its left end.
        s.execute("modify", &json!({"ids":[id], "title_rule_extra": 30})).unwrap();
        let wide_bounds = sheet::title_bounds(&s.model, id).unwrap();
        assert!(close(wide_bounds[0].0, x), "the rule still starts at the margin");
        assert!(close(wide_bounds[1].0, rule_bounds[1].0 + 20.0), "20 mm more rule: {wide_bounds:?} vs {rule_bounds:?}");
        let wide_rule_len = rule_len + 20.0;
        let (l, r) = horizontal_rule(&drawing(&s), id, rule_y, paper.1).expect("the wider rule is drawn");
        assert!(((r - l) as f64 - wide_rule_len * sheet::DENSITY).abs() <= 1.5, "the drawn rule is 30 mm wider than the name");

        // Without the rule and the scale, the box is the name alone; the alignment shifts it inside the rule's length.
        s.execute("modify", &json!({"ids":[id], "title_rule_visible": false})).unwrap();
        let no_rule_d = drawing(&s);
        assert!(horizontal_rule(&no_rule_d, id, rule_y, paper.1).is_none(), "a hidden rule is not drawn");
        assert!(owner_prims(&no_rule_d, id).iter().any(|p| matches!(p, Prim::Line { .. })), "the name is still drawn");
        let left_bounds = sheet::title_bounds(&s.model, id).unwrap();
        assert!(close(left_bounds[0].0, x), "left aligned name starts at the rule's left end: {left_bounds:?}");
        assert!(close(left_bounds[0].1, bottom - 6.5) && close(left_bounds[1].1, bottom - 3.5), "the name's own height: {left_bounds:?}");
        let name_w = left_bounds[1].0 - left_bounds[0].0;

        s.execute("modify", &json!({"ids":[id], "title_alignment": "center"})).unwrap();
        let center_bounds = sheet::title_bounds(&s.model, id).unwrap();
        assert!(close(center_bounds[0].0, x + 15.0), "centred in the 30 mm wider rule: {center_bounds:?}");
        assert!(close(center_bounds[1].0 - center_bounds[0].0, name_w), "same name width");

        s.execute("modify", &json!({"ids":[id], "title_alignment": "right"})).unwrap();
        let right_bounds = sheet::title_bounds(&s.model, id).unwrap();
        assert!(close(right_bounds[0].0, x + 30.0), "right aligned name ends at the rule's right end: {right_bounds:?}");
        assert!(close(right_bounds[1].0 - right_bounds[0].0, name_w), "same name width");

        // Showing the rule again restores the full box at the rule's span; the name keeps its right alignment.
        s.execute("modify", &json!({"ids":[id], "title_rule_visible": true})).unwrap();
        assert!(bounds_close(sheet::title_bounds(&s.model, id).unwrap(), wide_bounds), "rule on restores its box");
        let (l, r) = horizontal_rule(&drawing(&s), id, rule_y, paper.1).expect("the rule returns");
        assert!(((r - l) as f64 - wide_rule_len * sheet::DENSITY).abs() <= 1.5);

        // A project text type shifts the same way (width from its measured layout, not the rule).
        s.execute("text_type", &json!({"name":"Align Type","font":"IBM Plex Sans","size":3.5})).unwrap();
        s.execute("modify", &json!({"ids":[id], "title_type":"Align Type", "title_rule_visible": false, "title_alignment":"left"}))
            .unwrap();
        let typed_left = sheet::title_bounds(&s.model, id).unwrap();
        s.execute("modify", &json!({"ids":[id], "title_alignment":"center"})).unwrap();
        let typed_center = sheet::title_bounds(&s.model, id).unwrap();
        assert!(
            close(typed_center[0].0 - typed_left[0].0, 15.0),
            "typed centred shifts by half the extra: {typed_center:?} vs {typed_left:?}"
        );
        s.execute("modify", &json!({"ids":[id], "title_alignment":"right"})).unwrap();
        let typed_right = sheet::title_bounds(&s.model, id).unwrap();
        assert!(
            close(typed_right[0].0 - typed_left[0].0, 30.0),
            "typed right shifts by the whole extra: {typed_right:?} vs {typed_left:?}"
        );
        assert!(close(typed_right[1].0 - typed_right[0].0, typed_left[1].0 - typed_left[0].0), "same typed name width");

        // Values are refused with meaningful errors and leave the model unchanged.
        assert!(s.execute("modify", &json!({"ids":[id], "title_rule_extra": -1})).is_err());
        assert!(s.execute("modify", &json!({"ids":[id], "title_rule_extra": "wide"})).is_err());
        assert!(s.execute("modify", &json!({"ids":[id], "title_alignment": "diagonal"})).is_err());
        assert!(s.execute("modify", &json!({"ids":[id], "title_rule_visible": "no"})).is_err());
        let vp = vtype(&s, id);
        assert!(!vp.title_rule_visible && vp.title_rule_extra == 30.0 && vp.title_alignment == TitleAlign::Right);
    }

    #[test]
    fn alignment_also_places_the_scale_line() {
        let (mut s, id) = project();
        let vp = viewport(&s, id);
        let P2(w, _) = sheet::size(&s.model, vp.view, vp.scale).unwrap();
        let x = vp.at.0 - w / 2.0 + 12.0;
        // A short name with no extra rule width: the scale is wider, so its move shows in the title box.
        s.execute(
            "modify",
            &json!({"ids":[id], "title_text":"I", "title_rule_extra":0, "title_alignment":"left",
                    "title_scale_visible":false}),
        )
        .unwrap();
        let name_box = sheet::title_bounds(&s.model, id).unwrap();
        let name_w = name_box[1].0 - name_box[0].0;
        s.execute("modify", &json!({"ids":[id], "title_scale_visible": true})).unwrap();
        let left = sheet::title_bounds(&s.model, id).unwrap();
        assert!(close(left[0].0, x), "left-aligned texts start at the rule's left end: {left:?}");
        let scale_w = left[1].0 - left[0].0;
        assert!(scale_w > name_w + 0.5, "the scale is wider than the short name: {scale_w} vs {name_w}");

        s.execute("modify", &json!({"ids":[id], "title_alignment": "center"})).unwrap();
        let center = sheet::title_bounds(&s.model, id).unwrap();
        assert!(close(center[0].0, x + (name_w - scale_w) / 2.0), "the wide scale is centred on the rule: {center:?}");
        assert!(close((center[0].0 + center[1].0) / 2.0, x + name_w / 2.0), "its middle is the rule's middle: {center:?}");

        s.execute("modify", &json!({"ids":[id], "title_alignment": "right"})).unwrap();
        let right = sheet::title_bounds(&s.model, id).unwrap();
        assert!(close(right[1].0, x + name_w), "the scale ends at the rule's right end: {right:?}");
        assert!(close(right[0].0, x + name_w - scale_w), "the wider scale extends left of it: {right:?}");
    }

    #[test]
    fn place_takes_rule_fields_and_reports_them() {
        let (mut s, _id) = project();
        let bad = s.execute("place", &json!({"sheet":"A101","view":"Plan 2","title_alignment":"diagonal"})).unwrap_err();
        assert!(bad.contains("title_alignment"), "{bad}");
        let bad = s.execute("place", &json!({"sheet":"A101","view":"Plan 2","title_rule_extra": -2})).unwrap_err();
        assert!(bad.contains("title_rule_extra"), "{bad}");
        s.execute("duplicate_view", &json!({"view":"Level 1","name":"Plan 2"})).unwrap();
        let placed = s
            .execute(
                "place",
                &json!({"sheet":"A101","view":"Plan 2","at":[320,150],"scale":100,
                        "title_rule_visible":false, "title_rule_extra":25.5, "title_alignment":"center",
                        "title_offset":[7.5,-3.0]}),
            )
            .unwrap();
        assert_eq!(placed["title_rule_visible"], json!(false));
        assert_eq!(placed["title_rule_extra"], json!(25.5));
        assert_eq!(placed["title_alignment"], json!("center"));
        assert_eq!(placed["title_offset"], json!([7.5, -3.0]));
        let vp_id = placed["id"].as_u64().unwrap();
        let vp = vtype(&s, vp_id);
        assert!(!vp.title_rule_visible && vp.title_rule_extra == 25.5 && vp.title_alignment == TitleAlign::Center);
        assert_eq!(viewport(&s, vp_id).title_offset, P2(7.5, -3.0), "the offset is the new viewport's own");
    }

    #[test]
    fn viewport_type_command_makes_edits_renames_and_deletes_types() {
        let (mut s, id) = project();
        let listed = s.execute("viewport_type", &json!({})).unwrap();
        assert_eq!(listed["types"].as_object().unwrap().len(), 1);
        assert_eq!(
            listed["types"][DEFAULT_VIEWPORT],
            serde_json::to_value(ViewportType::default()).unwrap(),
            "the project starts with its one title type"
        );

        s.execute("text_type", &json!({"name":"Title Iso","font":"IBM Plex Sans","size":3.5})).unwrap();
        let made = s
            .execute(
                "viewport_type",
                &json!({"name":"Detail", "like":DEFAULT_VIEWPORT, "title_scale_visible":false, "title_rule_visible":false,
                        "title_rule_extra":0, "title_alignment":"right", "title_margin":0,
                        "title_type":"Title Iso", "title_text":"{View Name} ({View Scale})"}),
            )
            .unwrap();
        assert_eq!(made["name"], json!("Detail"));
        assert_eq!(made["type"], serde_json::to_value(&s.model.viewport_types["Detail"]).unwrap());
        assert_eq!(s.model.viewport_types.len(), 2);
        assert_eq!(s.model.viewport_types[DEFAULT_VIEWPORT], ViewportType::default(), "making another leaves the default alone");
        assert!(s.execute("viewport_type", &json!({"name":"Bad","like":"NoSuch"})).is_err(), "a new type needs a `like` that exists");
        assert!(
            s.execute("viewport_type", &json!({"name":"Detail", "title_offset":[-5, 6]})).is_err(),
            "title_offset is not a viewport type's"
        );

        // Assigning it to a viewport and rendering read its settings; the title position is the viewport's own.
        s.execute("modify", &json!({"ids":[id], "type":"Detail"})).unwrap();
        assert_eq!(viewport(&s, id).type_name, "Detail");
        assert_eq!(viewport(&s, id).title_offset, P2(0.0, 0.0));
        s.execute("modify", &json!({"ids":[id], "title_offset":[-5, 6]})).unwrap();
        let info = bimcraft_core::element_json(&s.model, id);
        assert_eq!(info["type"], json!("Detail"));
        assert_eq!(info["title_scale_visible"], json!(false));
        assert_eq!(info["title_alignment"], json!("right"));
        assert_eq!(info["title_offset"], json!([-5.0, 6.0]), "the offset is the viewport's");
        assert_eq!(info["title_format"]["font"], json!("IBM Plex Sans"));
        assert_eq!(info["title_format"]["size"], json!(3.5));
        assert_eq!(info["title_rendered"], json!("Level 1 (1 : 100)"));

        // Editing the type changes every viewport of it.
        s.execute("duplicate_view", &json!({"view":"Level 1","name":"Plan 2"})).unwrap();
        let p2 = s.execute("place", &json!({"sheet":"A101","view":"Plan 2","type":"Detail","at":[320,150],"scale":100})).unwrap();
        let vp2 = p2["id"].as_u64().unwrap();
        assert_eq!(viewport(&s, vp2).type_name, "Detail");
        s.execute("viewport_type", &json!({"name":"Detail", "title_visible":false, "title_margin":4})).unwrap();
        assert_eq!(viewport(&s, id).type_name, "Detail");
        assert_eq!(viewport(&s, vp2).type_name, "Detail");
        assert!(sheet::title_bounds(&s.model, id).is_none() && sheet::title_bounds(&s.model, vp2).is_none());
        assert_eq!(bimcraft_core::element_json(&s.model, vp2)["title_margin"], json!(4.0));

        // Rename: the viewports and the library entry follow.
        let entry = s.model.library.id(&bimcraft_core::library::Kind::ViewportType, "Detail");
        assert!(entry.is_some(), "a viewport type is a library entry");
        s.execute("viewport_type", &json!({"name":"Detail", "rename":"Detail A"})).unwrap();
        assert_eq!(viewport(&s, id).type_name, "Detail A");
        assert_eq!(viewport(&s, vp2).type_name, "Detail A");
        assert!(!s.model.viewport_types.contains_key("Detail") && s.model.viewport_types.contains_key("Detail A"));
        assert_eq!(s.model.library.id(&bimcraft_core::library::Kind::ViewportType, "Detail A"), entry, "the rename keeps the entry's id");
        assert!(
            s.execute("viewport_type", &json!({"name":"Detail A","rename":DEFAULT_VIEWPORT})).is_err(),
            "a rename onto an existing type is refused"
        );

        // A type in use, and a text type a viewport type's title uses, cannot be deleted.
        let err = s.execute("viewport_type", &json!({"name":"Detail A","delete":true})).unwrap_err();
        assert!(err.contains("is of viewport type `Detail A`"), "{err}");
        assert!(s.model.viewport_types.contains_key("Detail A"));
        // The title formatting is the type's own, so the project text type is free to be deleted.
        s.execute("text_type", &json!({"name":"Title Iso","delete":true})).unwrap();
        assert!(!s.model.text_types.contains_key("Title Iso"));
        assert_eq!(vtype(&s, id).title_format.as_ref().unwrap().font, "IBM Plex Sans");

        // Moving the viewports off it lets it be deleted; an unknown name says there is none.
        s.execute("modify", &json!({"ids":[id, vp2], "type":DEFAULT_VIEWPORT})).unwrap();
        let deleted = s.execute("viewport_type", &json!({"name":"Detail A","delete":true})).unwrap();
        assert_eq!(deleted["deleted"], json!("Detail A"));
        assert!(!s.model.viewport_types.contains_key("Detail A"));
        let err = s.execute("viewport_type", &json!({"name":"Detail A","delete":true})).unwrap_err();
        assert!(err.contains("no viewport type"), "{err}");

        // The last type stays even when unused; an unused one before it can go.
        s.execute("viewport_type", &json!({"name":"Spare","like":DEFAULT_VIEWPORT})).unwrap();
        s.execute("modify", &json!({"ids":[id, vp2], "type":"Spare"})).unwrap();
        s.execute("viewport_type", &json!({"name":DEFAULT_VIEWPORT,"delete":true})).unwrap();
        s.execute("delete", &json!({"ids":[id, vp2]})).unwrap();
        let err = s.execute("viewport_type", &json!({"name":"Spare","delete":true})).unwrap_err();
        assert!(err.contains("last viewport type"), "{err}");
        assert_eq!(s.model.viewport_types.len(), 1);
    }

    #[test]
    fn place_takes_a_viewport_type_and_inline_title_settings_make_or_pick_one() {
        let (mut s, id) = project();
        s.execute("duplicate_view", &json!({"view":"Level 1","name":"Plan 2"})).unwrap();
        s.execute("duplicate_view", &json!({"view":"Level 1","name":"Plan 3"})).unwrap();
        s.execute("duplicate_view", &json!({"view":"Level 1","name":"Plan 4"})).unwrap();
        s.execute("viewport_type", &json!({"name":"No Scale", "title_scale_visible":false})).unwrap();
        let err = s.execute("place", &json!({"sheet":"A101","view":"Plan 2","type":"Nope"})).unwrap_err();
        assert!(err.contains("no viewport type `Nope`"), "{err}");
        let p2 = s.execute("place", &json!({"sheet":"A101","view":"Plan 2","type":"No Scale","at":[320,150],"scale":100})).unwrap();
        assert_eq!(p2["type"], json!("No Scale"));
        assert_eq!(p2["title_scale_visible"], json!(false));
        let vp2 = p2["id"].as_u64().unwrap();
        assert_eq!(viewport(&s, vp2).type_name, "No Scale");
        assert!(
            sheet::title_bounds(&s.model, vp2).unwrap()[0].1 > sheet::title_bounds(&s.model, id).unwrap()[0].1,
            "the placed viewport has no automatic scale line"
        );

        // Title settings given to `place` make a type for that place when none has them, leaving the existing types alone.
        let p3 = s
            .execute("place", &json!({"sheet":"A101","view":"Plan 3","at":[150,240],"scale":100, "title_visible":false, "title_margin":30}))
            .unwrap();
        assert_eq!(p3["type"], json!("Viewport Title"));
        assert_eq!(p3["title_visible"], json!(false));
        assert_eq!(p3["title_margin"], json!(30.0));
        let vp3 = p3["id"].as_u64().unwrap();
        assert_eq!(viewport(&s, vp3).type_name, "Viewport Title");
        assert!(!s.model.viewport_types["Viewport Title"].title_visible);
        assert_eq!(s.model.viewport_types["Viewport Title"].title_margin, 30.0);
        assert_eq!(s.model.viewport_types[DEFAULT_VIEWPORT], ViewportType::default(), "the default type is unchanged");
        assert!(s.model.viewport_types["No Scale"].title_visible, "the other type is unchanged");
        assert_eq!(viewport(&s, id).type_name, DEFAULT_VIEWPORT);
        assert_eq!(viewport(&s, vp2).type_name, "No Scale");

        // The same inline settings again pick the type already made.
        let p4 = s
            .execute("place", &json!({"sheet":"A101","view":"Plan 4","at":[330,240],"scale":100, "title_visible":false, "title_margin":30}))
            .unwrap();
        assert_eq!(p4["type"], json!("Viewport Title"));
        assert_eq!(viewport(&s, p4["id"].as_u64().unwrap()).type_name, "Viewport Title");
        assert_eq!(s.model.viewport_types.len(), 3);
    }

    #[test]
    fn legacy_title_modify_and_place_settings_pick_types_per_viewport() {
        let (mut s, id) = project();
        s.execute("duplicate_view", &json!({"view":"Level 1","name":"Plan 2"})).unwrap();
        let p2 = s.execute("place", &json!({"sheet":"A101","view":"Plan 2","type":DEFAULT_VIEWPORT,"at":[320,150],"scale":100})).unwrap();
        let vp2 = p2["id"].as_u64().unwrap();
        s.execute("modify", &json!({"ids":[id], "title_visible":false})).unwrap();
        let t1 = viewport(&s, id).type_name.clone();
        assert_ne!(t1, DEFAULT_VIEWPORT);
        assert!(!s.model.viewport_types[&t1].title_visible);
        assert_eq!(viewport(&s, vp2).type_name, DEFAULT_VIEWPORT, "the other viewport keeps its type");
        assert!(s.model.viewport_types[DEFAULT_VIEWPORT].title_visible);

        // One edit on viewports of different types gives both the type that has the new settings.
        s.execute("modify", &json!({"ids":[id, vp2], "title_visible":false, "title_margin":4})).unwrap();
        assert_eq!(viewport(&s, id).type_name, viewport(&s, vp2).type_name);
        let shared = viewport(&s, id).type_name.clone();
        assert!(!s.model.viewport_types[&shared].title_visible && s.model.viewport_types[&shared].title_margin == 4.0);

        // Back to the defaults returns to the default type; the made types stay in the project.
        s.execute("modify", &json!({"ids":[id], "title_visible":true, "title_margin":12})).unwrap();
        assert_eq!(viewport(&s, id).type_name, DEFAULT_VIEWPORT);
        assert_eq!(viewport(&s, vp2).type_name, shared);
        assert!(s.model.viewport_types.contains_key(&t1));

        // An offset is the viewport's own: a legacy edit moves only that viewport's title, not its type.
        let types = s.model.viewport_types.clone();
        let type_before = viewport(&s, id).type_name.clone();
        s.execute("modify", &json!({"ids":[id], "title_offset":[3, 4]})).unwrap();
        assert_eq!(viewport(&s, id).title_offset, P2(3.0, 4.0));
        assert_eq!(viewport(&s, id).type_name, type_before, "the viewport keeps its type");
        assert_eq!(viewport(&s, vp2).type_name, shared, "the other viewport keeps its type");
        assert_eq!(viewport(&s, vp2).title_offset, P2(0.0, 0.0), "the other viewport's title stays put");
        assert_eq!(s.model.viewport_types, types, "no type is made or changed for a title position");

        // Invalid legacy values are refused, leaving types and offsets as they were.
        let types = s.model.viewport_types.clone();
        let offsets = [id, vp2].map(|v| viewport(&s, v).title_offset);
        assert!(s.execute("modify", &json!({"ids":[id], "title_visible":"no"})).is_err());
        assert!(s.execute("modify", &json!({"ids":[id], "title_margin":-1})).is_err());
        assert!(s.execute("modify", &json!({"ids":[id], "title_offset":[0]})).is_err());
        assert!(s.execute("modify", &json!({"ids":[id], "title_offset":["a", 0]})).is_err());
        assert_eq!(s.model.viewport_types, types);
        assert_eq!([id, vp2].map(|v| viewport(&s, v).title_offset), offsets, "a refused edit leaves offsets as they were");
    }

    #[test]
    fn a_file_from_before_viewport_types_makes_them_from_its_viewports() {
        // A file without viewport types and with no title settings gives its viewport the default type.
        let (s, id) = project();
        let mut plain: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        plain.as_object_mut().unwrap().remove("viewport_types");
        plain["library"].as_object_mut().unwrap().retain(|_, v| !v.to_string().contains("viewport-type"));
        plain["elements"][id.to_string()].as_object_mut().unwrap().remove("type");
        let (plain_model, left_out) = Model::read(&plain.to_string()).unwrap();
        assert!(left_out.is_empty(), "{left_out:?}");
        assert_eq!(plain_model.check(), Ok(()));
        assert_eq!(plain_model.viewport_types.len(), 1);
        assert!(plain_model.viewport_types.contains_key(DEFAULT_VIEWPORT));
        match plain_model.elements.get(id) {
            Some(Element::Viewport(v)) => assert_eq!(v.type_name, DEFAULT_VIEWPORT),
            _ => panic!(),
        }
        assert!(plain_model.library_in_step(), "the default type is a library entry");

        // Old per-viewport title fields make types: equal settings share one type; different ones make another.
        let (mut s, id) = project();
        s.execute("duplicate_view", &json!({"view":"Level 1","name":"Plan 2"})).unwrap();
        s.execute("duplicate_view", &json!({"view":"Level 1","name":"Plan 3"})).unwrap();
        let p2 = s.execute("place", &json!({"sheet":"A101","view":"Plan 2","at":[320,150],"scale":100})).unwrap();
        let vp2 = p2["id"].as_u64().unwrap();
        let p3 = s.execute("place", &json!({"sheet":"A101","view":"Plan 3","at":[150,240],"scale":100})).unwrap();
        let vp3 = p3["id"].as_u64().unwrap();
        let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        file.as_object_mut().unwrap().remove("viewport_types");
        file["library"].as_object_mut().unwrap().retain(|_, v| !v.to_string().contains("viewport-type"));
        for (vp_id, visible, margin, margin_offset) in
            [(id, false, 0.0, P2(0.0, 0.0)), (vp2, false, 0.0, P2(0.0, 0.0)), (vp3, false, 5.0, P2(7.0, -3.0))]
        {
            let e = file["elements"][vp_id.to_string()].as_object_mut().unwrap();
            e.remove("type");
            e.insert("title_visible".into(), json!(visible));
            e.insert("title_scale_visible".into(), json!(false));
            e.insert("title_rule_visible".into(), json!(false));
            e.insert("title_rule_extra".into(), json!(14.5));
            e.insert("title_alignment".into(), json!("right"));
            e.insert("title_margin".into(), json!(margin));
            if margin_offset != P2(0.0, 0.0) {
                e.insert("title_offset".into(), json!([margin_offset.0, margin_offset.1]));
            }
            e.insert("title_text".into(), json!("{View Name} — {View Scale}"));
        }
        let (m, left_out) = Model::read(&file.to_string()).unwrap();
        assert!(left_out.is_empty(), "{left_out:?}");
        assert_eq!(m.check(), Ok(()));
        let mut names: Vec<&str> = m.viewport_types.keys().map(String::as_str).collect();
        names.sort();
        assert_eq!(names, vec!["Title and Scale", "Viewport Title", "Viewport Title 2"]);
        let ty = &m.viewport_types["Viewport Title"];
        assert!(!ty.title_visible && !ty.title_scale_visible && !ty.title_rule_visible);
        assert_eq!(ty.title_rule_extra, 14.5);
        assert_eq!(ty.title_alignment, TitleAlign::Right);
        assert_eq!((ty.title_margin, ty.title_format.is_none(), ty.title_text.as_str()), (0.0, true, "{View Name} — {View Scale}"));
        let ty2 = &m.viewport_types["Viewport Title 2"];
        assert_eq!(ty2.title_margin, 5.0);
        assert_eq!((ty2.title_visible, ty2.title_alignment), (false, TitleAlign::Right));
        for (vp_id, want, offset) in
            [(id, "Viewport Title", P2(0.0, 0.0)), (vp2, "Viewport Title", P2(0.0, 0.0)), (vp3, "Viewport Title 2", P2(7.0, -3.0))]
        {
            match m.elements.get(vp_id) {
                Some(Element::Viewport(v)) => {
                    assert_eq!(v.type_name, want);
                    assert_eq!(v.title_offset, offset, "the old offset stays on the viewport");
                }
                _ => panic!(),
            }
        }
        assert!(m.library_in_step(), "the made types are library entries");
        // Saving it again writes the types and no old title field.
        let saved = m.to_json().unwrap();
        let doc: Value = serde_json::from_str(&saved).unwrap();
        assert!(doc["viewport_types"]["Viewport Title"].is_object());
        assert!(doc["viewport_types"]["Viewport Title 2"].is_object());
        for (vp_id, want, offset) in
            [(id, "Viewport Title", None), (vp2, "Viewport Title", None), (vp3, "Viewport Title 2", Some([7.0, -3.0]))]
        {
            let e = doc["elements"][vp_id.to_string()].as_object().unwrap();
            // A file names a library entry by its GUID.
            let want_guid = m.library.guid(&bimcraft_core::library::Kind::ViewportType, want).map(|g| g.to_string());
            assert_eq!(e.get("type").and_then(Value::as_str).map(String::from), want_guid);
            for key in [
                "title_visible",
                "title_scale_visible",
                "title_rule_visible",
                "title_rule_extra",
                "title_alignment",
                "title_margin",
                "title_type",
                "title_text",
            ] {
                assert!(e.get(key).is_none(), "the old `{key}` is not written: {e:?}");
            }
            let want_offset = offset.map(|o| json!(o));
            assert_eq!(e.get("title_offset"), want_offset.as_ref(), "only a non-zero viewport offset is written: {e:?}");
        }
    }

    #[test]
    fn a_files_title_offset_stays_on_the_viewport_and_a_types_offset_moves_to_its_viewports() {
        let (mut s, id) = project();
        s.execute("viewport_type", &json!({"name":"Detail", "title_margin":4})).unwrap();
        s.execute("modify", &json!({"ids":[id], "type":"Detail"})).unwrap();
        let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        // A file that held the offset on the viewport keeps it there and its type unchanged.
        file["elements"][id.to_string()].as_object_mut().unwrap().insert("title_offset".into(), json!([2, 3]));
        let (m, left_out) = Model::read(&file.to_string()).unwrap();
        assert!(left_out.is_empty(), "{left_out:?}");
        assert_eq!(m.check(), Ok(()));
        match m.elements.get(id) {
            Some(Element::Viewport(v)) => {
                assert_eq!(v.type_name, "Detail");
                assert_eq!(v.title_offset, P2(2.0, 3.0));
            }
            _ => panic!(),
        }
        assert_eq!(m.viewport_types["Detail"].title_margin, 4.0);
        assert!(m.library_in_step());

        // A type an earlier build wrote with an offset gives it to every viewport of it; the type keeps none.
        let (mut s, id) = project();
        s.execute("duplicate_view", &json!({"view":"Level 1","name":"Plan 2"})).unwrap();
        s.execute("viewport_type", &json!({"name":"Detail", "title_margin":4})).unwrap();
        s.execute("modify", &json!({"ids":[id], "type":"Detail"})).unwrap();
        let p2 = s.execute("place", &json!({"sheet":"A101","view":"Plan 2","type":"Detail","at":[320,150],"scale":100})).unwrap();
        let vp2 = p2["id"].as_u64().unwrap();
        let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        file["viewport_types"]["Detail"].as_object_mut().unwrap().insert("title_offset".into(), json!([7, -3]));
        let (m, left_out) = Model::read(&file.to_string()).unwrap();
        assert!(left_out.is_empty(), "{left_out:?}");
        assert_eq!(m.check(), Ok(()));
        for vp_id in [id, vp2] {
            match m.elements.get(vp_id) {
                Some(Element::Viewport(v)) => {
                    assert_eq!(v.type_name, "Detail");
                    assert_eq!(v.title_offset, P2(7.0, -3.0), "the type's offset moved to its viewport");
                }
                _ => panic!(),
            }
        }
        assert_eq!(m.viewport_types["Detail"].title_margin, 4.0);
        let saved: Value = serde_json::from_str(&m.to_json().unwrap()).unwrap();
        assert!(saved["viewport_types"]["Detail"].get("title_offset").is_none(), "the type no longer holds an offset");
        assert_eq!(saved["elements"][id.to_string()]["title_offset"], json!([7.0, -3.0]));
        assert_eq!(saved["elements"][vp2.to_string()]["title_offset"], json!([7.0, -3.0]));
    }

    #[test]
    fn title_format_is_held_by_the_viewport_type() {
        let (mut s, id) = project();
        let before = render::png(&drawing(&s)).unwrap();
        let made = s
            .execute(
                "viewport_type",
                &json!({"name":"Fancy","title_format":{"font":"BIMCraft Lettering","size":4.0,"bold":true,"color":[10,20,30]}}),
            )
            .unwrap();
        assert_eq!(made["type"]["title_format"]["bold"], json!(true));
        assert_eq!(made["type"]["title_format"]["size"], json!(4.0));
        s.execute("modify", &json!({"ids":[id], "type":"Fancy"})).unwrap();
        let ty = vtype(&s, id);
        let format = ty.title_format.as_ref().expect("the title format is the type's own");
        assert!(format.bold);
        assert_eq!((format.size, format.font.as_str(), format.color), (4.0, "BIMCraft Lettering", [10, 20, 30]));
        assert!(s.model.text_types.keys().all(|n| !n.starts_with("View Title")));
        assert_ne!(render::png(&drawing(&s)).unwrap(), before);
        let info = bimcraft_core::element_json(&s.model, id);
        assert_eq!(info["title_format"]["bold"], json!(true));
        assert_eq!(info["title_format"]["size"], json!(4.0));

        // A legacy title_type copies its project text type into title_format.
        s.execute("text_type", &json!({"name":"Title Iso","font":"IBM Plex Sans","size":3.5})).unwrap();
        s.execute("modify", &json!({"ids":[id], "title_type":"Title Iso"})).unwrap();
        let current = viewport(&s, id).type_name.clone();
        let ty = vtype(&s, id);
        assert_eq!(ty.title_format.as_ref().unwrap().font, "IBM Plex Sans");
        // A file from before title_format was stored on its type, naming a project text type in title_type, copies it on read.
        let mut legacy: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        let legacy_ty = legacy["viewport_types"][current.as_str()].as_object_mut().unwrap();
        legacy_ty.remove("title_format");
        legacy_ty.insert("title_type".into(), json!("Title Iso"));
        let (migrated, left_out) = Model::read(&legacy.to_string()).unwrap();
        assert!(left_out.is_empty(), "{left_out:?}");
        assert_eq!(migrated.viewport_types[&current].title_format.as_ref().unwrap().font, "IBM Plex Sans");
        let saved_ty = serde_json::to_value(&migrated.viewport_types[&current]).unwrap();
        assert!(saved_ty.get("title_type").is_none(), "the legacy field is not kept in the type: {saved_ty}");

        s.execute("viewport_type", &json!({"name":current,"title_format":{"font":"IBM Plex Sans","size":5.0,"italic":true}})).unwrap();
        let ty = vtype(&s, id);
        assert!(ty.title_format.as_ref().unwrap().italic);
        assert_eq!(ty.title_format.as_ref().unwrap().size, 5.0);
        assert_eq!(s.model.text_types["Title Iso"].size, 3.5, "the project text type is untouched");

        let saved = s.model.to_json().unwrap();
        assert!(saved.contains("\"title_format\""));
        let (m, left_out) = Model::read(&saved).unwrap();
        assert!(left_out.is_empty(), "{left_out:?}");
        assert!(m.viewport_types[&current].title_format.as_ref().unwrap().italic);
        assert!(serde_json::to_value(&m.viewport_types[&current]).unwrap().get("title_type").is_none());

        // A bad format is refused and leaves the type as it was.
        assert!(s.execute("viewport_type", &json!({"name":current,"title_format":{"size":-1}})).is_err());
        assert_eq!(vtype(&s, id).title_format.as_ref().unwrap().size, 5.0);
    }

    #[test]
    fn a_viewport_title_can_be_an_annotation_family_bound_to_view_values() {
        let (mut s, id) = project();
        s.execute(
            "family",
            &json!({
                "name":"Title Tag","category":"annotation",
                "parameters":[{"name":"Name","kind":"text","instance":true,"value":""},
                              {"name":"Scale","kind":"text","instance":true,"value":""}],
                "types":{"Standard":{}},
                "symbols":[
                    {"text":{"at":[0,0],"height":3,"value":"{Name}"}},
                    {"line":[[0,-2],[40,-2]]},
                    {"text":{"at":[0,-5],"height":2,"value":"{Scale}"}}
                ]
            }),
        )
        .unwrap();
        let made = s.execute("viewport_type", &json!({"name":"Family Title","title_source":"family","title_family":"Title Tag"})).unwrap();
        assert_eq!(made["type"]["title_source"], json!("family"));
        assert_eq!(made["type"]["title_family"]["family"], json!("Title Tag"));
        assert_eq!(made["type"]["title_family"]["bindings"], json!({"Name":"{View Name}","Scale":"{View Scale}"}));
        s.execute("modify", &json!({"ids":[id], "type":"Family Title"})).unwrap();
        let info = bimcraft_core::element_json(&s.model, id);
        assert_eq!(info["title_source"], json!("family"));
        assert_eq!(info["title_family"]["family"], json!("Title Tag"));

        let vp = viewport(&s, id);
        let P2(w, h) = sheet::size(&s.model, vp.view, vp.scale).unwrap();
        let left = vp.at.0 - w / 2.0;
        let bottom = vp.at.1 - h / 2.0;
        let [lo, hi] = sheet::title_bounds(&s.model, id).unwrap();
        assert!(close(lo.0, left + 12.0), "the family is anchored at the title base place: {lo:?} {hi:?}");
        assert!(
            close(lo.1, bottom - 6.0) && close(hi.1, bottom + 1.5),
            "its texts, each in the middle of its point's height, set its box: {lo:?} {hi:?}"
        );
        assert!(hi.0 - lo.0 >= 39.0, "the family line sets its width: {lo:?} {hi:?}");
        let family_png = render::png(&drawing(&s)).unwrap();
        assert!(title_prims(&drawing(&s), id) > 0, "the family draws the title");

        // A binding reads the view's values: a longer name widens the family title.
        s.execute(
            "viewport_type",
            &json!({"name":"Family Title","title_family":{"family":"Title Tag","type":"Standard",
                    "bindings":{"Name":"Name: {View Name} / Scale: {View Scale} / Detail: {Detail Level} / Style: {Visual Style}",
                                "Scale":"{Detail Level}"}}}),
        )
        .unwrap();
        let [lo2, hi2] = sheet::title_bounds(&s.model, id).unwrap();
        assert!(hi2.0 > hi.0 + 10.0, "the longer bound name widens the family title: {lo:?} {hi:?} -> {lo2:?} {hi2:?}");
        assert_ne!(render::png(&drawing(&s)).unwrap(), family_png);
        assert_eq!(vtype(&s, id).title_family.as_ref().unwrap().bindings["Scale"], "{Detail Level}");

        // The family is drawn whatever the hidden standard title says; the standard title ignores the family.
        s.execute("viewport_type", &json!({"name":"Family Title","title_visible":false})).unwrap();
        let hidden_standard = sheet::title_bounds(&s.model, id).unwrap();
        assert!(bounds_close(hidden_standard, [lo2, hi2]), "the family title stays when the standard title is hidden");
        s.execute("viewport_type", &json!({"name":"Family Title","title_source":"standard","title_text":"{View Name}"})).unwrap();
        let info = bimcraft_core::element_json(&s.model, id);
        assert_eq!(info["title_source"], json!("standard"));
        assert_eq!(info["title_family"]["family"], json!("Title Tag"), "the family is kept while standard is chosen");
        assert!(sheet::title_bounds(&s.model, id).is_none(), "the standard Show Title is still off");
        s.execute("viewport_type", &json!({"name":"Family Title","title_visible":true})).unwrap();
        let standard_bounds = sheet::title_bounds(&s.model, id).unwrap();
        assert!(
            close(standard_bounds[0].1, bottom - 12.0) && close(standard_bounds[1].1, bottom - 3.5),
            "the standard title is drawn: {standard_bounds:?}"
        );
        assert!(!bounds_close(standard_bounds, [lo2, hi2]));
        s.execute("viewport_type", &json!({"name":"Family Title","title_source":"family"})).unwrap();
        assert!(bounds_close(sheet::title_bounds(&s.model, id).unwrap(), [lo2, hi2]), "switching back draws the family again");

        // `place` takes a family title inline, making a type with the family for the new viewport.
        s.execute("duplicate_view", &json!({"view":"Level 1","name":"Plan 2"})).unwrap();
        let p2 = s
            .execute(
                "place",
                &json!({"sheet":"A101","view":"Plan 2","at":[320,150],"scale":100,
                        "title_source":"family","title_family":"Title Tag"}),
            )
            .unwrap();
        assert_eq!(p2["title_source"], json!("family"));
        assert_eq!(p2["title_family"]["family"], json!("Title Tag"));
        let vp2 = p2["id"].as_u64().unwrap();
        assert_eq!(vtype(&s, vp2).title_source, bimcraft_core::viewport::TitleSource::Family);
        assert!(sheet::title_bounds(&s.model, vp2).is_some());
    }

    #[test]
    fn a_title_familys_frame_follows_its_texts_alignment() {
        let (mut s, id) = project();
        s.execute("text_type", &json!({"name":"Title Scale","size":2.5})).unwrap();
        s.execute(
            "family",
            &json!({
                "name":"Centred Title","category":"annotation",
                "parameters":[{"name":"Name","kind":"text","instance":true,"value":""},
                              {"name":"Scale","kind":"text","instance":true,"value":""}],
                "types":{"Standard":{}},
                "text_types":{"Title Name":{"size":5}},
                "symbols":[
                    {"text":{"at":[0,0],"height":5,"value":"{Name}","align":"center","valign":"top","text_type":"Title Name"}},
                    {"text":{"at":[0,-7.5],"height":2.5,"value":"{Scale}","align":"center","valign":"top","text_type":"Title Scale"}}
                ]
            }),
        )
        .unwrap();
        s.execute("viewport_type", &json!({"name":"Centred","title_source":"family","title_family":"Centred Title"})).unwrap();
        s.execute("modify", &json!({"ids":[id], "type":"Centred"})).unwrap();
        let vp = viewport(&s, id);
        let P2(w, h) = sheet::size(&s.model, vp.view, vp.scale).unwrap();
        let point = P2(vp.at.0 - w / 2.0 + 12.0, vp.at.1 - h / 2.0);
        let [lo, hi] = sheet::title_bounds(&s.model, id).unwrap();
        assert!(((lo.0 + hi.0) / 2.0 - point.0).abs() < 0.5 && hi.0 - lo.0 > 5.0, "as far each side of {point:?}: {lo:?} {hi:?}");
        assert!(hi.1 < point.1 + 1.5 && lo.1 < point.1 - 9.0, "both lines hang under {point:?}: {lo:?} {hi:?}");
    }

    #[test]
    fn a_title_family_must_be_an_annotation_family_with_valid_bindings() {
        let (mut s, _id) = project();
        let err = s.execute("viewport_type", &json!({"name":"F","title_source":"family"})).unwrap_err();
        assert!(err.contains("no annotation families"), "{err}");
        s.execute(
            "family",
            &json!({"name":"Box","category":"generic","types":{"A":{}},
                    "forms":[{"profile":[[0,0],[100,0],[100,100],[0,100]],"from":0,"to":100}]}),
        )
        .unwrap();
        let err = s.execute("viewport_type", &json!({"name":"F","title_source":"family","title_family":"Box"})).unwrap_err();
        assert!(err.contains("isn't an annotation family"), "{err}");
        s.execute(
            "family",
            &json!({
                "name":"Tag","category":"annotation",
                "parameters":[{"name":"Name","kind":"text","instance":true,"value":""},
                              {"name":"Width","kind":"length","instance":true,"value":10}],
                "types":{"A":{}},
                "symbols":[{"text":{"at":[0,0],"height":3,"value":"{Name}"}}]
            }),
        )
        .unwrap();
        let err = s.execute("viewport_type", &json!({"name":"F","title_source":"family","title_family":"Nope"})).unwrap_err();
        assert!(err.contains("there's no family `Nope`"), "{err}");
        s.execute(
            "viewport_type",
            &json!({"name":"F","title_source":"family","title_family":{"family":"Tag","bindings":{"Name":"{View Name}"}}}),
        )
        .unwrap();
        let err = s.execute("viewport_type", &json!({"name":"F","title_family":{"family":"Tag","bindings":{"Nope":"x"}}})).unwrap_err();
        assert!(err.contains("has no parameter `Nope`"), "{err}");
        let err = s
            .execute("viewport_type", &json!({"name":"F","title_family":{"family":"Tag","bindings":{"Width":"{View Name}"}}}))
            .unwrap_err();
        assert!(err.contains("not text"), "{err}");
        let err =
            s.execute("viewport_type", &json!({"name":"F","title_family":{"family":"Tag","bindings":{"Name":"two\nlines"}}})).unwrap_err();
        assert!(err.contains("one line"), "{err}");
        let err = s.execute("viewport_type", &json!({"name":"F","title_source":"diagonal"})).unwrap_err();
        assert!(err.contains("title_source"), "{err}");
        // A family title without one named takes the first annotation family.
        s.execute("viewport_type", &json!({"name":"Second","title_source":"family"})).unwrap();
        assert_eq!(s.model.viewport_types["Second"].title_family.as_ref().unwrap().family, "Tag");
    }

    #[test]
    fn a_sheets_drawing_lists_each_views_frame_and_title_box() {
        let (mut s, id) = project();
        s.script(r#"modify {"ids": ["VP"], "angle": 30}"#.replace("\"VP\"", &id.to_string()).as_str()).unwrap();
        s.script(r#"table {"view": "A101", "at": [40, 270], "rows": [["Door", "Width"], ["D1", "900"]]}"#).unwrap();
        let d = sheet::draw(&s.model, sheet_id(&s)).unwrap();
        assert_eq!(d.frames.len(), 2, "the view and the table");
        let view = d.frames.iter().find(|f| f.id == id).unwrap();
        assert_eq!(view.corners, sheet::corners(&s.model, id).unwrap(), "the turned frame, as `corners` gives it");
        assert_eq!(view.title, sheet::title_bounds(&s.model, id), "its title's box");
        let table = d.frames.iter().find(|f| f.id != id).unwrap();
        assert_eq!((table.corners[0], table.title), (P2(40.0, 270.0), None));
        assert!(table.corners[2].0 > 40.0 && table.corners[2].1 < 270.0, "{:?}", table.corners);
    }
}
