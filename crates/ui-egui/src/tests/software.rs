//! The window drawn on the processor (`software::raster`) against egui-wgpu's drawing of the same frames: the start page, the
//! sample's plan, its 3D view and a sheet, side by side. A runner with no graphics adapter has nothing to compare with, and says
//! so. The two differ where egui-wgpu's test target blends in linear light (anti-aliased edges, text) and where the card's
//! texture filtering rounds otherwise; what is filled, where, and in what colour, must match.

use super::*;
use crate::software::raster::Raster;
use egui::TexturesDelta;
use egui_kittest::TestRenderer;

/// kittest's renderer, drawing with the processor's raster.
pub(super) struct Processor(pub(super) Raster);

impl TestRenderer for Processor {
    fn handle_delta(&mut self, delta: &mut TexturesDelta) {
        self.0.set_textures(delta);
        self.0.free_textures(delta);
    }

    fn render(&mut self, ctx: &egui::Context, output: &egui::FullOutput) -> Result<image::RgbaImage, String> {
        let ppp = ctx.pixels_per_point();
        let size = ctx.content_rect().size() * ppp;
        let (w, h) = (size.x.round() as usize, size.y.round() as usize);
        let primitives = ctx.tessellate(output.shapes.clone(), ppp);
        let mut px = vec![0u32; w * h];
        self.0.draw(&mut px, w, h, ppp, egui::Color32::from_rgb(12, 12, 12), &primitives);
        let bytes = px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]).collect();
        image::RgbaImage::from_raw(w as u32, h as u32, bytes).ok_or_else(|| "the picture's size".to_string())
    }
}

/// The app on `script`, at 1280 × 800, drawn by `renderer`, after `then`.
fn window(script: &str, renderer: Option<Processor>, then: &dyn Fn(&mut Harness<BimApp>)) -> image::RgbaImage {
    let mut s = Session::new();
    s.script(script).unwrap();
    let builder = Harness::builder()
        .with_accessibility_check(false)
        .allow_missing_glyphs()
        .with_size([1280.0, 800.0])
        .with_max_steps(64)
        .with_step_dt(0.25);
    let mut h = match renderer {
        Some(r) => builder.renderer(r).build_ui_state(|ui, app: &mut BimApp| app.show(ui), BimApp::new(s)),
        None => builder.build_ui_state(|ui, app: &mut BimApp| app.show(ui), BimApp::new(s)),
    };
    h.run();
    then(&mut h);
    h.run();
    h.render().unwrap()
}

/// The pixels where any channel differs by more than `by`, and the share of the picture they are.
fn differing(a: &image::RgbaImage, b: &image::RgbaImage, by: u8) -> (usize, f64) {
    assert_eq!(a.dimensions(), b.dimensions());
    let n = a.pixels().zip(b.pixels()).filter(|(p, q)| (0..3).any(|i| p.0[i].abs_diff(q.0[i]) > by)).count();
    (n, n as f64 / f64::from(a.width() * a.height()))
}

fn compare(name: &str, script: &str, then: &dyn Fn(&mut Harness<BimApp>)) {
    let card = window(script, None, then);
    let cpu = window(script, Some(Processor(Raster::new(2))), then);
    if let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") {
        let _ = card.save(std::path::Path::new(&folder).join(format!("software-{name}-card.png")));
        let _ = cpu.save(std::path::Path::new(&folder).join(format!("software-{name}-cpu.png")));
    }
    // Far apart (a fill missing, a wrong colour) is rare; a little apart (edges, text, filtering) is allowed more.
    let (far, far_share) = differing(&card, &cpu, 64);
    let (near, near_share) = differing(&card, &cpu, 16);
    eprintln!(
        "{name}: {far} pixels differ by more than 64 ({:.3} %), {near} by more than 16 ({:.3} %)",
        far_share * 100.0,
        near_share * 100.0
    );
    assert!(far_share < 0.002, "{name}: {far} pixels far apart");
    assert!(near_share < 0.02, "{name}: {near} pixels apart");
}

#[test]
fn the_processor_draws_the_window_as_the_graphics_card_does() {
    if crate::gpu::headless().is_none() {
        eprintln!("no graphics adapter here: nothing to compare the processor's drawing with");
        return;
    }
    compare("start", "", &|h| h.state_mut().show_start_page());
    compare("plan", SAMPLE, &|_| {});
    compare("3d", SAMPLE, &|h| press(h, "Default 3D View"));
    compare("sheet", SAMPLE, &|h| {
        let sheet = ids(h, "sheet")[0];
        h.state_mut().open_sheet(Sheet::Paper(sheet));
    });
}

#[test]
fn on_the_processor_a_view_moved_shows_the_last_drawing_until_a_worker_makes_the_next() {
    let mut s = Session::new();
    s.script(SAMPLE).unwrap();
    let mut app = BimApp::new(s);
    app.drawn_on_processor = Some("a test".into());
    let Sheet::Plan(level) = app.sheet else { panic!("the sample opens on a plan") };
    let ctx = egui::Context::default();
    let mut i = 0u32;
    let mut step = |app: &mut BimApp| {
        let side = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let mut raw = egui::RawInput { screen_rect: Some(side), time: Some(f64::from(i) * 10.0), ..Default::default() };
        raw.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(1.0);
        i += 1;
        // What the frame changed of the textures goes nowhere here (egui checks, in a debug build, that it isn't dropped unapplied).
        ctx.run_ui(raw, |ui| app.show(ui)).textures_delta.clear();
    };
    let settled = |app: &mut BimApp, step: &mut dyn FnMut(&mut BimApp)| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while app.canvas.drawing.shown_drawing().map(|d| d.view) != app.canvas.current_view(level) {
            assert!(std::time::Instant::now() < deadline, "the worker published nothing");
            std::thread::sleep(std::time::Duration::from_millis(5));
            step(app);
        }
    };
    for _ in 0..4 {
        step(&mut app);
    }
    settled(&mut app, &mut step);
    let first = app.canvas.drawing.shown_drawing().unwrap();
    app.canvas.show(level, P2(1000.0, 1000.0), P2(6000.0, 5000.0));
    step(&mut app);
    assert!(Arc::ptr_eq(&first, &app.canvas.drawing.shown_drawing().unwrap()), "the frame that moved doesn't wait for a drawing");
    settled(&mut app, &mut step);
    assert!(!Arc::ptr_eq(&first, &app.canvas.drawing.shown_drawing().unwrap()), "the worker's drawing replaced it");
}

/// Screenshots of Wall: Sweep for a look (not a check): `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui sweep_shots -- --ignored`.
#[test]
#[ignore]
fn sweep_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let script = r#"wall {"points": [[0,0],[8000,0],[8000,5000]], "height": 3000}
family {"name": "Crown", "category": "profile", "types": {"6 in": {}}, "profile": [{"start": [0, 0], "end": [40, 0]}, {"start": [40, 0], "end": [60, 30]}, {"start": [60, 30], "end": [110, 60]}, {"start": [110, 60], "end": [150, 120]}, {"start": [150, 120], "end": [150, 150]}, {"start": [150, 150], "end": [0, 150]}, {"start": [0, 150], "end": [0, 0]}]}"#;
    for (name, vertical, place) in [("horizontal", false, false), ("vertical", true, false), ("placed", false, true)] {
        let shot = window(script, Some(Processor(Raster::new(2))), &|h| {
            press(h, "Default 3D View");
            for _ in 0..4 {
                h.run();
            }
            h.state_mut().set_tool(Tool::WallSweep);
            h.state_mut().sweep_vertical = vertical;
            let at = h.state().screen3([4000.0, -100.0, if vertical { 1500.0 } else { 2300.0 }]);
            for _ in 0..4 {
                h.hover_at(at);
                h.run();
            }
            if place {
                click_at(h, at);
                let at = h.state().screen3([8100.0, 2500.0, 2300.0]);
                for _ in 0..4 {
                    h.hover_at(at);
                    h.run();
                }
            }
        });
        let _ = shot.save(std::path::Path::new(&folder).join(format!("wall-sweep-{name}.png")));
    }
    // In a section looking at the south wall: one placed, the next following the cursor.
    let script = format!("{script}\nsection {{\"start\": [-1000, -3000], \"end\": [9000, -3000], \"name\": \"South\"}}");
    let shot = window(&script, Some(Processor(Raster::new(2))), &|h| {
        let view = {
            let m = &h.state().session.model;
            m.elements.iter().find_map(|(k, e)| matches!(e, Element::Section(_)).then_some(*k)).unwrap()
        };
        h.state_mut().open_sheet(Sheet::Section(view));
        h.state_mut().set_tool(Tool::WallSweep);
        h.run();
        let point = |h: &Harness<BimApp>, q: [f64; 3]| {
            let m = &h.state().session.model;
            let shown = h.state().canvas.view(view).unwrap();
            let (cam, _) = bimcraft_core::render::section_camera(m, view, shown).unwrap();
            let (x, y, _) = cam.project(q);
            h.state().canvas.rect.min + egui::vec2(x as f32, y as f32)
        };
        let at = point(h, [3000.0, -100.0, 2700.0]);
        for _ in 0..3 {
            h.hover_at(at);
            h.run();
        }
        click_at(h, at);
        let at = point(h, [5000.0, -100.0, 900.0]);
        for _ in 0..4 {
            h.hover_at(at);
            h.run();
        }
    });
    let _ = shot.save(std::path::Path::new(&folder).join("wall-sweep-section.png"));
}

/// The app on `script` in `profile`, dark or light, its canvas light in a dark interface or not, drawn on the processor: for
/// looking at the window in each look where no graphics adapter is.
pub(super) fn drawn(script: &str, profile: crate::style::Profile, dark: bool, light_canvas: bool) -> Harness<'static, BimApp> {
    let mut s = Session::new();
    s.script(script).unwrap();
    s.mark_saved();
    let mut app = BimApp::new(s);
    if profile == crate::style::Profile::Rev {
        (app.profile, app.docking) = (profile, crate::dock::Docking::revit());
    }
    app.light_canvas = light_canvas;
    let mut h = Harness::builder()
        .with_size([1280.0, 800.0])
        .with_max_steps(32)
        .with_step_dt(0.25)
        .renderer(Processor(Raster::new(2)))
        .build_ui_state(|ui, app: &mut BimApp| app.show(ui), app);
    h.ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    h.run();
    h
}

/// Screenshots of a profile family's outline locked to its planes in the Family Editor, for a look (not a check):
/// `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui profile_constraint_shots -- --ignored`. A 1x board, 3/4" by 3-1/2",
/// each line locked to a plane and the planes labelled Thickness and Width.
#[test]
#[ignore]
fn profile_constraint_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let (t, w) = (19.05, 88.9);
    let (face, top) = ("44444444-4444-4444-8444-000000000001", "44444444-4444-4444-8444-000000000002");
    let (bottom, out, up, back) = (
        "55555555-5555-4555-8555-000000000001",
        "55555555-5555-4555-8555-000000000002",
        "55555555-5555-4555-8555-000000000003",
        "55555555-5555-4555-8555-000000000004",
    );
    let plane =
        |g: &str, n: &str, a: [f64; 3], b: [f64; 3]| serde_json::json!({"guid": g, "name": n, "start": a, "end": b, "up": [0, 0, 1]});
    let lock = |a: serde_json::Value, b: serde_json::Value| serde_json::json!({"view": "plan", "refs": [a, b], "at": [0, 0, 0], "locked": [{"segment": 0, "length": 0}], "alignment": true});
    let (lr, fb) = (bimcraft_core::family::CENTER_LEFT_RIGHT, bimcraft_core::family::CENTER_FRONT_BACK);
    let board = serde_json::json!({"name": "1x Board", "category": "profile",
        "parameters": [{"name": "Thickness", "kind": "length", "value": t}, {"name": "Width", "kind": "length", "value": w}],
        "types": {"1x4": {}, "1x8": {"Width": 184.15}},
        "ref_planes": [plane(face, "Face", [t, -60.0, 0.0], [t, 160.0, 0.0]), plane(top, "Top", [-60.0, w, 0.0], [80.0, w, 0.0])],
        "profile": [{"guid": bottom, "start": [0, 0], "end": [t, 0]}, {"guid": out, "start": [t, 0], "end": [t, w]},
                    {"guid": up, "start": [t, w], "end": [0, w]}, {"guid": back, "start": [0, w], "end": [0, 0]}],
        "dimensions": [
            {"view": "plan", "refs": [{"plane": lr}, {"plane": face}], "at": [0, -30, 0], "label": "Thickness"},
            {"view": "plan", "refs": [{"plane": fb}, {"plane": top}], "at": [-40, 0, 0], "label": "Width"},
            lock(serde_json::json!({"plane": lr}), serde_json::json!({"profile": back})),
            lock(serde_json::json!({"plane": fb}), serde_json::json!({"profile": bottom})),
            lock(serde_json::json!({"plane": face}), serde_json::json!({"profile": out})),
            lock(serde_json::json!({"plane": top}), serde_json::json!({"profile": up}))]});
    let script = format!("units {{\"length\": \"ft-in\", \"area\": \"ft2\"}}\nfamily {board}");
    for (name, dark) in [("light", false), ("dark", true)] {
        let mut h = drawn(&script, crate::style::Profile::Rev, dark, false);
        h.state_mut().edit_family("1x Board");
        for _ in 0..6 {
            h.run();
        }
        // A profile opens framed on its lines and planes (`views::profile_room`): no zoom needed.
        // The pointer kept off the board, so it hides none of it.
        h.hover_at(egui::pos2(1150.0, 680.0));
        h.run();
        if let Ok(shot) = h.render() {
            let _ = shot.save(std::path::Path::new(&folder).join(format!("profile-constraints-{name}.png")));
        }
    }
}

/// Screenshots of a cornice drawn in a CAD program (`BIMCRAFT_CORNICE`, its outline's lines as JSON) in the Family Editor's
/// plan, its back, bottom, face and top locked to planes and Projection and Height labelled, light and dark
/// (`BIMCRAFT_SHOTS`). The drawing is a user's, so it isn't kept here.
#[test]
#[ignore = "writes screenshots of a user's drawing: BIMCRAFT_SHOTS=dir BIMCRAFT_CORNICE=profile.json"]
fn cornice_constraint_shots() {
    let (Ok(folder), Ok(path)) = (std::env::var("BIMCRAFT_SHOTS"), std::env::var("BIMCRAFT_CORNICE")) else { return };
    let Ok(lines) = std::fs::read_to_string(path).map(|t| serde_json::from_str::<serde_json::Value>(&t)) else { return };
    let Ok(lines) = lines else { return };
    let inch = 25.4;
    let (face, top) = ("44444444-4444-4444-8444-0000000000c1", "44444444-4444-4444-8444-0000000000c2");
    let line = |n: u32| serde_json::json!({"profile": format!("c0c0c0c0-0000-4000-8000-{n:012}")});
    let plane =
        |g: &str, n: &str, a: [f64; 3], b: [f64; 3]| serde_json::json!({"guid": g, "name": n, "start": a, "end": b, "up": [0, 0, 1]});
    let lock = |a: serde_json::Value, b: serde_json::Value| serde_json::json!({"view": "plan", "refs": [a, b], "at": [0, 0, 0], "locked": [{"segment": 0, "length": 0}], "alignment": true});
    let (lr, fb) = (bimcraft_core::family::CENTER_LEFT_RIGHT, bimcraft_core::family::CENTER_FRONT_BACK);
    let cornice = serde_json::json!({"name": "Cornice", "category": "profile",
        "parameters": [{"name": "Projection", "kind": "length", "value": 8.5 * inch}, {"name": "Height", "kind": "length", "value": 11.25 * inch}],
        "types": {"11-1/4\"": {}, "12\"": {"Projection": 9.0 * inch, "Height": 12.0 * inch}},
        "ref_planes": [plane(face, "Face", [8.5 * inch, -inch, 0.0], [8.5 * inch, 12.5 * inch, 0.0]),
                       plane(top, "Top", [-inch, 11.25 * inch, 0.0], [9.5 * inch, 11.25 * inch, 0.0])],
        "profile": lines,
        "dimensions": [
            {"view": "plan", "refs": [{"plane": lr}, {"plane": face}], "at": [0, -0.6 * inch, 0], "label": "Projection"},
            {"view": "plan", "refs": [{"plane": fb}, {"plane": top}], "at": [-0.6 * inch, 0, 0], "label": "Height"},
            lock(serde_json::json!({"plane": lr}), line(18)),
            lock(serde_json::json!({"plane": fb}), line(17)),
            lock(serde_json::json!({"plane": face}), line(26)),
            lock(serde_json::json!({"plane": top}), line(25))]});
    let script = format!("units {{\"length\": \"ft-in\", \"area\": \"ft2\"}}\nfamily {cornice}");
    for (name, dark) in [("light", false), ("dark", true)] {
        let mut h = drawn(&script, crate::style::Profile::Rev, dark, false);
        h.state_mut().edit_family("Cornice");
        for _ in 0..6 {
            h.run();
        }
        // Zoomed in on the cornice, which the plan's datums dwarf.
        for _ in 0..2 {
            let Some(at) = h.state().active_family().and_then(|ed| ed.views.screen_of([4.25 * inch, 5.6 * inch, 0.0])) else { break };
            h.hover_at(at);
            h.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, 240.0),
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::NONE,
                source: egui::MouseWheelSource::Unknown,
            });
            h.run();
        }
        if let Ok(shot) = h.render() {
            let _ = shot.save(std::path::Path::new(&folder).join(format!("cornice-constraints-{name}.png")));
        }
    }
}

/// Screenshots of a profile family's Insert and Annotate tabs in the Family Editor (`BIMCRAFT_SHOTS`): Import CAD, and the
/// Symbolic Line tool, light.
#[test]
#[ignore = "writes screenshots: BIMCRAFT_SHOTS=dir"]
fn profile_import_tab_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let script = r#"family {"name": "Trim", "category": "profile", "types": {"A": {}}, "profile": [{"start": [0, 0], "end": [25.4, 0]}, {"start": [25.4, 0], "end": [25.4, 50.8]}, {"start": [25.4, 50.8], "end": [0, 50.8]}, {"start": [0, 50.8], "end": [0, 0]}], "symbols": [{"line": [[0, 0], [25.4, 50.8]]}, {"line": [[25.4, 0], [0, 50.8]]}]}"#;
    for (name, tab) in [("insert", crate::editor::DocTab::Insert), ("annotate", crate::editor::DocTab::Annotate)] {
        let mut h = drawn(script, crate::style::Profile::Rev, false, false);
        h.state_mut().edit_family("Trim");
        for _ in 0..4 {
            h.run();
        }
        if let Some(ed) = h.state_mut().active_family_mut() {
            ed.doc_tab = tab;
        }
        for _ in 0..4 {
            h.run();
        }
        if let Ok(shot) = h.render() {
            let _ = shot.save(std::path::Path::new(&folder).join(format!("profile-tab-{name}.png")));
        }
    }
}

/// New Family's profile templates, in both layouts and the Light and Dark looks: the dialog with Profiles picked and its
/// templates under it, then each template but the blank one open in the Family Editor (`BIMCRAFT_SHOTS`).
#[test]
#[ignore = "writes screenshots: BIMCRAFT_SHOTS=dir"]
fn profile_template_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let save = |h: &mut Harness<'static, BimApp>, name: String| {
        if let Ok(shot) = h.render() {
            let _ = shot.save(std::path::Path::new(&folder).join(name));
        }
    };
    for layout in crate::style::Profile::ALL {
        let l = if layout == crate::style::Profile::Rev { "rev" } else { "bimcraft" };
        for dark in [false, true] {
            let look = if dark { "dark" } else { "light" };
            let mut h = drawn("", layout, dark, false);
            h.state_mut().new_family_dialog = Some(crate::editor::Template::Of(bimcraft_core::family::Category::Profile));
            h.state_mut().new_profile_template = crate::editor::PROFILE_TEMPLATES[1];
            for _ in 0..4 {
                h.run();
            }
            save(&mut h, format!("new-family-profiles-{l}-{look}.png"));
            for template in &crate::editor::PROFILE_TEMPLATES[1..] {
                let mut h = drawn("", layout, dark, false);
                h.state_mut().new_profile(template);
                for _ in 0..6 {
                    h.run();
                }
                let slug = template.trim_start_matches("Profile - ").to_lowercase().replace(' ', "-");
                save(&mut h, format!("profile-template-{slug}-{l}-{look}.png"));
            }
        }
    }
}

/// A profile family's Revit-style ribbon and Import CAD's dialog, in the Light and Dark looks: the Create tab (Line and its
/// Subcategory), the outline selected (Modify | Lines, Convert Lines) and the layers of a drawing being brought in.
#[test]
#[ignore = "writes screenshots: BIMCRAFT_SHOTS=dir"]
fn profile_lines_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let script = r#"family {"name": "Trim", "category": "profile", "types": {"A": {}}, "profile": [{"start": [0, 0], "end": [25.4, 0]}, {"start": [25.4, 0], "end": [25.4, 50.8]}, {"start": [25.4, 50.8], "end": [0, 50.8]}, {"start": [0, 50.8], "end": [0, 0]}], "symbols": [{"line": [[0, 0], [25.4, 50.8]]}]}"#;
    let mut dxf = String::from("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    for (layer, a, b) in [("A-DETL", [0.0, 0.0], [1.0, 0.0]), ("A-DETL", [1.0, 0.0], [1.0, 2.0]), ("BLOCKING", [0.0, 0.0], [1.0, 2.0])] {
        dxf.push_str(&format!("0\nLINE\n8\n{layer}\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n", a[0], a[1], b[0], b[1]));
    }
    dxf.push_str("0\nTEXT\n8\nA-ANNO\n10\n0\n20\n3\n40\n0.125\n1\nBOARD\n0\nENDSEC\n0\nEOF\n");
    let path = std::env::temp_dir().join(format!("bimcraft-shot-cornice-{}.dxf", std::process::id()));
    std::fs::write(&path, dxf).unwrap();
    // Dark with a light canvas too: the editor's canvas takes its colours from the canvas, its ribbon from the window.
    for (look, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-light-canvas", true, true)] {
        for shot in ["create", "modify-lines", "one-line", "import-cad"] {
            let mut h = drawn(script, crate::style::Profile::Rev, dark, light_canvas);
            h.state_mut().edit_family("Trim");
            for _ in 0..4 {
                h.run();
            }
            let doc = h.state().active_doc();
            if let Some(ed) = h.state_mut().active_family_mut() {
                match shot {
                    "create" => ed.doc_tab = crate::editor::DocTab::Create,
                    "modify-lines" => {
                        ed.select_form(0);
                        ed.doc_tab = crate::editor::DocTab::Context;
                    }
                    // One line of the outline picked, as a click on it picks it.
                    "one-line" => {
                        let side = ed.draft_family().ok().and_then(|f| f.forms.first().and_then(|f| f.sketch.get(1)).map(|l| l.guid));
                        if let Some(g) = side {
                            ed.click_outline_line(g, crate::editor::select_box::How::Replace);
                        }
                        ed.doc_tab = crate::editor::DocTab::Context;
                    }
                    _ => ed.doc_tab = crate::editor::DocTab::Insert,
                }
            }
            if shot == "import-cad"
                && let Some(doc) = doc
            {
                h.state_mut().open_cad_dialog(doc, path.clone());
            }
            for _ in 0..4 {
                h.run();
            }
            if let Ok(img) = h.render() {
                let _ = img.save(std::path::Path::new(&folder).join(format!("profile-{shot}-{look}.png")));
            }
        }
    }
}
