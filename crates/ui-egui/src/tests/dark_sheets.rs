//! Dark Sheets: a sheet drawn dark where the canvas is, on screen only. White until the user ticks it (View > Dark Mode), and
//! white again on a light canvas; what is exported is the core's, which never hears of it.

use super::light_canvas::app_keeping_uploads;
use super::*;
use crate::settings::Settings;
use crate::style::{CANVAS_LIGHT, DARK};
use bimcraft_core::render::{PAPER, Part, Prim, Rgb};
use egui::epaint::ColorMode;
use egui::{Color32, Shape};

/// A plan and a section on a sheet.
fn sheet() -> String {
    format!(
        "{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000], \"name\": \"Cut\"}}\nsheet {{\"name\": \"Plans\"}}\n\
         place {{\"sheet\": \"A101\", \"view\": \"Level 1\"}}\nplace {{\"sheet\": \"A101\", \"view\": \"Cut\"}}"
    )
}

/// View > Dark Mode > the look named `label`.
fn pick_look(h: &mut Harness<BimApp>, label: &str) {
    press(h, "View");
    press(h, "Dark Mode");
    pick(h, Role::RadioButton, label);
}

/// View > Dark Mode > Dark Sheets, ticked or cleared, and the menu shut.
fn tick_dark_sheets(h: &mut Harness<BimApp>) {
    press(h, "View");
    press(h, "Dark Mode");
    pick(h, Role::CheckBox, "Dark Sheets");
    h.key_press(egui::Key::Escape);
    h.run();
}

fn open(h: &mut Harness<BimApp>) -> Id {
    let sheet = ids(h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    sheet
}

/// What the last frame painted of the sheet: its paper's fill, and the colours of the fills and strokes drawn over it.
fn painted(h: &Harness<BimApp>) -> (Color32, Vec<Color32>, Vec<Color32>) {
    fn walk(s: &Shape, fills: &mut Vec<Color32>, strokes: &mut Vec<Color32>) {
        match s {
            Shape::Path(p) => {
                fills.push(p.fill);
                if let ColorMode::Solid(c) = p.stroke.color {
                    strokes.push(c);
                }
            }
            Shape::LineSegment { stroke, .. } => strokes.push(stroke.color),
            // A picture's mesh is tinted white to show as it is: no fill.
            Shape::Mesh(m) if m.texture_id == egui::TextureId::default() => fills.extend(m.vertices.iter().map(|v| v.color)),
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, fills, strokes)),
            _ => {}
        }
    }
    // The paper: the rectangle the frame fills right after the desk it lies on, in the same clip.
    let shapes = &h.output().shapes;
    let desk = crate::style::pal().desk;
    let desk = (0..shapes.len().saturating_sub(1))
        .rev()
        .find(|&i| {
            matches!(&shapes[i].shape, Shape::Rect(r) if r.fill == desk)
                && matches!(&shapes[i + 1].shape, Shape::Rect(_))
                && shapes[i + 1].clip_rect == shapes[i].clip_rect
        })
        .expect("the desk, and the paper on it");
    let clip = shapes[desk].clip_rect;
    let Shape::Rect(paper) = &shapes[desk + 1].shape else { panic!("the paper follows its desk") };
    let (mut fills, mut strokes) = (Vec::new(), Vec::new());
    shapes[desk + 2..].iter().filter(|c| c.clip_rect == clip).for_each(|c| walk(&c.shape, &mut fills, &mut strokes));
    (paper.fill, fills, strokes)
}

#[test]
fn a_sheet_is_white_in_the_dark_theme_until_dark_sheets_is_ticked_and_white_again_on_a_light_canvas() {
    for profile in [crate::style::Profile::Rev, crate::style::Profile::BimCraft] {
        let mut h = harness(&sheet(), 0.25, profile);
        open(&mut h);
        pick_look(&mut h, "Dark");
        let wall = Color32::from_gray(25);
        let (paper, _, strokes) = painted(&h);
        assert_eq!(paper, Color32::WHITE, "{profile:?}: white as it prints, as ever");
        assert!(!crate::style::sheets_dark());
        assert!(strokes.iter().any(|c| c.r() < 60 && c.r() == c.g()), "{profile:?}: its ink as drawn: {strokes:?}");
        tick_dark_sheets(&mut h);
        assert!(h.state().dark_sheets && crate::style::sheets_dark());
        let ground = crate::canvas::color(PAPER);
        let (paper, fills, strokes) = painted(&h);
        assert!(ground.r() < 40);
        assert_eq!(paper, ground, "{profile:?}: the paper is the dark canvas's ground");
        assert!(strokes.iter().any(|c| c.r() > 200 && c.r() == c.g()), "{profile:?}: ink reads light on it: {strokes:?}");
        assert!(!strokes.contains(&wall), "{profile:?}: no ink is left as it prints: {strokes:?}");
        assert!(!fills.contains(&Color32::WHITE), "{profile:?}: nor any white of the paper's");
        // A light canvas in a dark interface keeps its sheets white, ticked or not.
        pick_look(&mut h, "Dark UI, Light Canvas");
        assert!(h.state().dark_sheets && !crate::style::sheets_dark());
        assert_eq!(painted(&h).0, Color32::WHITE, "{profile:?}");
        pick_look(&mut h, "Light");
        assert_eq!(painted(&h).0, Color32::WHITE, "{profile:?}");
        pick_look(&mut h, "Dark");
        assert_eq!(painted(&h).0, ground, "{profile:?}: and dark again with the canvas");
        tick_dark_sheets(&mut h);
        assert!(!h.state().dark_sheets);
        assert_eq!(painted(&h).0, Color32::WHITE, "{profile:?}: cleared, white");
    }
}

#[test]
fn on_a_dark_sheet_what_is_hovered_or_selected_is_lit_in_the_dark_palette() {
    let mut h = app(&sheet());
    open(&mut h);
    let vp = ids(&h, "viewport")[0];
    let Some(Element::Viewport(v)) = h.state().session.model.elements.get(vp) else { panic!("viewport") };
    let at = h.state().screen(v.at);
    h.ctx.set_theme(egui::Theme::Dark);
    h.hover_at(at);
    h.run();
    h.run();
    // A view is lit by a border round it.
    let (_, _, strokes) = painted(&h);
    assert!(strokes.contains(&CANVAS_LIGHT.hover) && !strokes.contains(&DARK.hover), "white paper, #568");
    h.state_mut().dark_sheets = true;
    h.run();
    h.run();
    let (_, _, strokes) = painted(&h);
    assert!(strokes.contains(&DARK.hover) && !strokes.contains(&CANVAS_LIGHT.hover), "dark paper takes the dark palette's");
    h.state_mut().selection = vec![vp];
    h.run();
    let (_, _, strokes) = painted(&h);
    assert!(strokes.contains(&DARK.accent) && !strokes.contains(&CANVAS_LIGHT.accent), "selected too");
}

#[test]
fn a_dark_sheets_view_picture_is_made_dark_once_and_neither_drawn_nor_loaded_again_by_a_pan() {
    // The edges of a section and of a hidden line view are lines on a sheet; the view's shadows are a picture under them.
    let view = "visual_style {\"style\": \"hidden_line\", \"view\": \"{3D}\"}\n\
                graphic_display_options {\"view\": \"{3D}\", \"ambient_shadows\": true}\nplace {\"sheet\": \"A101\", \"view\": \"{3D}\"}";
    let (mut h, uploads) = app_keeping_uploads(&format!("{}\n{view}", sheet()));
    open(&mut h);
    let white = uploads.last(&h, "sheet picture").expect("the 3D view's picture");
    assert_eq!(white.pixels().first(), Some(&Color32::WHITE), "its paper, as drawn");
    let drawn = h.state().paper.drawing().expect("the sheet's drawing");
    h.ctx.set_theme(egui::Theme::Dark);
    h.run();
    assert!(uploads.last(&h, "sheet picture").is_none(), "a white sheet in the dark theme keeps its pictures");
    h.state_mut().dark_sheets = true;
    h.run();
    h.run();
    let dark = uploads.last(&h, "sheet picture").expect("the picture, for dark paper");
    assert_eq!(dark.pixels().first(), Some(&crate::canvas::color(PAPER)), "its paper is the sheet's");
    assert_eq!(dark.pixels().len(), white.pixels().len());
    assert!(dark.pixels().iter().all(|c| *c != Color32::WHITE), "no white is left in it");
    assert!(Arc::ptr_eq(&drawn, &h.state().paper.drawing().unwrap()), "the look changed, not the drawing: it is not made again");
    // A pan and a zoom move what is kept.
    let middle = h.state().screen(P2(200.0, 150.0));
    h.hover_at(middle);
    h.event(egui::Event::MouseWheel {
        source: egui::MouseWheelSource::Unknown,
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, 2.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    h.run();
    h.run();
    assert!(uploads.last(&h, "sheet picture").is_none(), "no picture is loaded again");
    assert!(Arc::ptr_eq(&drawn, &h.state().paper.drawing().unwrap()), "and nothing is drawn again");
    h.state_mut().dark_sheets = false;
    h.run();
    h.run();
    assert_eq!(uploads.last(&h, "sheet picture").expect("white again").pixels().first(), Some(&Color32::WHITE));
}

#[test]
fn a_dark_sheet_turns_a_views_lines_over_keeps_a_shaded_views_colours_and_leaves_a_photo_alone() {
    use crate::paper::{Pictured, for_dark};
    crate::style::set_canvas(true, None);
    let ground = crate::canvas::color(PAPER);
    let (white, black, red) = ([255, 255, 255, 255], [0, 0, 0, 255], [200, 30, 30, 255]);
    let rgba: Vec<u8> = [white, black, red].concat();
    let lines = for_dark(Pictured::Lines, &rgba).expect("a section's picture is turned over");
    assert_eq!(lines[0], ground);
    assert_eq!(lines[1], crate::canvas::color(Rgb(0, 0, 0)));
    assert!(lines[1].r() > 200, "black ink reads light");
    let shaded = for_dark(Pictured::Shaded, &rgba).expect("a shaded view takes the paper's ground");
    assert_eq!((shaded[0], shaded[2]), (ground, Color32::from_rgb(200, 30, 30)), "the model shaded as ever");
    assert!(for_dark(Pictured::Photo, &rgba).is_none(), "a photo is the user's: as it is");
    crate::style::set_canvas(false, None);
}

/// A section's scan is a picture behind its lines, told by its part: its points keep their colours. A section too busy for lines is
/// a picture of them, turned over.
#[test]
fn a_dark_sheet_tells_a_sections_scan_from_a_picture_of_its_lines() {
    use crate::paper::{Pictured, pictured};
    let h = app(&sheet());
    let m = &h.state().session.model;
    let of = |name: &str| {
        let shows = |e: &Element| matches!(e, Element::Viewport(v) if m.view_name(v.view) == Some(name));
        m.elements.iter().find(|(_, e)| shows(e)).map(|(id, _)| *id)
    };
    let image = Prim::Image { at: (0.0, 0.0), width: 1, height: 1, rgba: vec![255; 4], ink: false, angle: 0.0, full: None };
    assert!(of("Cut").is_some());
    assert_eq!(pictured(m, of("Cut"), Part::Picture, &image), Pictured::Shaded);
    assert_eq!(pictured(m, of("Cut"), Part::Projection, &image), Pictured::Lines);
    assert_eq!(pictured(m, None, Part::Picture, &image), Pictured::Photo);
}

#[test]
fn dark_sheets_is_kept_in_the_settings_file_and_a_file_without_it_or_with_nonsense_keeps_sheets_as_they_were() {
    let mut h = app("");
    h.state_mut().use_settings(tempfile::tempdir().unwrap().path().join("settings.json"));
    let base = h.state().settings_kept.clone().unwrap();
    assert!(!base.dark_sheets, "white sheets unless asked");
    let on = Settings { dark_sheets: true, ..base.clone() };
    assert_eq!(on.to_json()["dark_sheets"], json!(true));
    assert!(Settings::from_json(&on.to_json(), base.clone()).dark_sheets);
    assert!(!Settings::from_json(&json!({}), base.clone()).dark_sheets, "an older file");
    for hostile in [json!("yes"), json!(1), json!(null), json!([true]), json!({})] {
        let v = json!({"dark_sheets": hostile});
        assert!(!Settings::from_json(&v, base.clone()).dark_sheets, "{hostile}");
        assert!(Settings::from_json(&v, on.clone()).dark_sheets, "{hostile}");
    }
    // Ticked in the window, it is what the file is given.
    h.state_mut().dark_sheets = true;
    h.run();
    assert!(h.state().settings_kept.as_ref().unwrap().dark_sheets);
}

/// Screenshots of a sheet white and dark, for a look (not a check): `BIMCRAFT_SHOTS=/dir BIMCRAFT_PHOTO=/a.png cargo test -p
/// bimcraft-ui-egui dark_sheet_shots -- --ignored`. A title block, a plan with a photo beside it, a section, a 3D view and a schedule.
#[test]
#[ignore]
fn dark_sheet_shots() {
    use super::software::Processor;
    use crate::software::raster::Raster;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let photo = std::env::var("BIMCRAFT_PHOTO").unwrap_or_default();
    let lines = [
        r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}"#.to_string(),
        r#"wall {"points": [[4500,0],[4500,6000]]}"#.into(),
        r#"door {"at": [2000, 0]}"#.into(),
        r#"door {"at": [4500, 3000]}"#.into(),
        r#"window {"at": [6200, 0]}"#.into(),
        r#"window {"at": [8000, 3000]}"#.into(),
        r#"window {"at": [2200, 6000]}"#.into(),
        r#"floor {"points": [[0,0],[8000,0],[8000,6000],[0,6000]]}"#.into(),
        r#"roof {"points": [[-500,-500],[8500,-500],[8500,6500],[-500,6500]], "level": "Level 2"}"#.into(),
        r#"room {"point": [2000, 3000], "name": "Living"}"#.into(),
        r#"room {"point": [6200, 3000], "name": "Bedroom"}"#.into(),
        format!("image {}", json!({"path": photo, "at": [6250, 4200], "width": 2700, "front": true})),
        r#"section {"start": [-1000, 3000], "end": [9000, 3000], "name": "Cut"}"#.into(),
        r#"schedule {"name": "Wall Schedule", "category": "walls", "fields": ["Type", "Length"]}"#.into(),
        title_block_family(),
        r#"sheet {"name": "Plans", "title_block": "Test Title Block: A3"}"#.into(),
        r#"place {"sheet": "A101", "view": "Level 1", "at": [120, 190], "scale": 100}"#.into(),
        r#"place {"sheet": "A101", "view": "Cut", "at": [110, 75], "scale": 100}"#.into(),
        r#"place {"sheet": "A101", "view": "{3D}", "at": [290, 200], "scale": 100}"#.into(),
        r#"place {"sheet": "A101", "view": "Wall Schedule", "at": [290, 90]}"#.into(),
    ];
    for profile in [crate::style::Profile::Rev, crate::style::Profile::BimCraft] {
        for (name, theme, light_canvas, dark_sheets) in [
            ("1-light", egui::Theme::Light, false, false),
            ("2-dark-white-sheet", egui::Theme::Dark, false, false),
            ("3-dark-dark-sheet", egui::Theme::Dark, false, true),
            ("4-dark-ui-light-canvas-ticked", egui::Theme::Dark, true, true),
        ] {
            let mut s = Session::new();
            for line in &lines {
                if let Err(e) = s.script(line) {
                    eprintln!("left out: {line:.60}: {e}");
                }
            }
            s.mark_saved();
            let mut app = BimApp::new(s);
            if profile == crate::style::Profile::Rev {
                (app.profile, app.docking) = (profile, crate::dock::Docking::revit());
            }
            (app.light_canvas, app.dark_sheets) = (light_canvas, dark_sheets);
            let mut h = Harness::builder()
                .with_size([1280.0, 800.0])
                .with_max_steps(32)
                .with_step_dt(0.25)
                .renderer(Processor(Raster::new(2)))
                .build_ui_state(|ui, app: &mut BimApp| app.show(ui), app);
            h.ctx.set_theme(theme);
            h.run();
            let sheet = ids(&h, "sheet")[0];
            h.state_mut().open_sheet(Sheet::Paper(sheet));
            for _ in 0..4 {
                h.run();
            }
            h.render().unwrap().save(format!("{folder}/{profile:?}-{name}.png")).unwrap();
            if dark_sheets && !light_canvas {
                press(&mut h, "View");
                press(&mut h, "Dark Mode");
                h.render().unwrap().save(format!("{folder}/{profile:?}-menu.png")).unwrap();
            }
        }
    }
}
