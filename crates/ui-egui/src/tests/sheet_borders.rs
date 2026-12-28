//! A view, a schedule or a table on a sheet under the pointer or selected: a border round it, its own colours kept.

use super::*;

const SCRIPT: &str = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
section {"start": [-1000, 3000], "end": [9000, 3000]}
sheet {"name": "Plans"}
place {"sheet": "A101", "view": "Level 1", "at": [150, 150], "scale": 100}
place {"sheet": "A101", "view": "Wall Schedule", "at": [330, 150]}"#;

/// The sheet open, drawn on the processor.
fn sheet() -> (Harness<'static, BimApp>, Id) {
    let mut h = software::drawn(SCRIPT, crate::style::Profile::Rev, false, false);
    let sheet = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    for _ in 0..3 {
        h.run();
    }
    (h, sheet)
}

/// Viewport `id`'s frame in the picture's pixels (left, top, right, bottom), a picture `k` pixels a point.
fn frame(h: &Harness<BimApp>, id: Id, k: f32) -> [f32; 4] {
    let c = bimcraft_core::sheet::corners(&h.state().session.model, id).unwrap();
    let (a, b) = (h.state().screen(c[0]), h.state().screen(c[2]));
    [a.x * k, a.y * k, b.x * k, b.y * k]
}

fn near(p: &image::Rgba<u8>, c: egui::Color32) -> bool {
    p.0[..3].iter().zip([c.r(), c.g(), c.b()]).all(|(a, b)| a.abs_diff(b) <= 6)
}

/// Whether the two pictures are the same everywhere `inset` pixels inside `frame`, but within `clear` pixels of `pointer`, where
/// the picture has the pointer's arrow.
fn same_inside(a: &image::RgbaImage, b: &image::RgbaImage, frame: [f32; 4], inset: f32, pointer: (f32, f32), clear: f32) -> bool {
    let [l, t, r, bottom] = frame.map(|v| v.round() as u32);
    let inset = inset as u32;
    let away = |x: u32, y: u32| (x as f32 - pointer.0).abs() > clear || (y as f32 - pointer.1).abs() > clear;
    (t + inset..bottom - inset).all(|y| (l + inset..r - inset).all(|x| !away(x, y) || a.get_pixel(x, y) == b.get_pixel(x, y)))
}

#[test]
fn a_view_on_a_sheet_under_the_pointer_keeps_its_colours_inside_a_border() {
    let (mut h, _) = sheet();
    let ink = &crate::style::CANVAS_LIGHT;
    for (n, vp) in ids(&h, "viewport").into_iter().enumerate() {
        h.hover_at(egui::pos2(2.0, 2.0));
        h.run();
        let plain = h.render().unwrap();
        let k = plain.width() as f32 / 1280.0;
        let at = frame(&h, vp, k);
        // Just outside the frame's top edge, at its middle.
        let edge = |p: &image::RgbaImage| *p.get_pixel(((at[0] + at[2]) / 2.0) as u32, (at[1] - 1.5 * k) as u32);
        assert!(!near(&edge(&plain), ink.hover) && !near(&edge(&plain), ink.accent), "{n}: no border at rest");
        // Over its bottom right corner, the arrow clear of most of it.
        let over = (at[2] - 6.0 * k, at[3] - 6.0 * k);
        h.hover_at(egui::pos2(over.0 / k, over.1 / k));
        h.run();
        let hovered = h.render().unwrap();
        assert!(near(&edge(&hovered), ink.hover), "{n}: a border in the hover colour, {:?}", edge(&hovered));
        assert!(same_inside(&plain, &hovered, at, 2.0 * k, over, 40.0 * k), "{n}: what the view draws is as it was");
        // Selected, the pointer away: the same border in the selection's colour.
        h.state_mut().selection = vec![vp];
        h.hover_at(egui::pos2(2.0, 2.0));
        h.run();
        let selected = h.render().unwrap();
        assert!(near(&edge(&selected), ink.accent), "{n}: a border in the selection's colour, {:?}", edge(&selected));
        assert!(same_inside(&plain, &selected, at, 8.0 * k, (2.0 * k, 2.0 * k), 40.0 * k), "{n}: what the view draws is as it was");
        h.state_mut().selection.clear();
    }
}

#[test]
fn the_frames_are_worked_out_with_the_drawing_and_not_as_the_pointer_moves() {
    let (mut h, sheet) = sheet();
    let was = std::sync::Arc::clone(h.state().paper.frames());
    assert_eq!(was.len(), 2, "the view and the schedule");
    let c = paper_centre_of(&h, sheet);
    for step in 0..12 {
        h.hover_at(h.state().screen(bimcraft_core::geom::P2(c.0 - 100.0 + 20.0 * f64::from(step), c.1)));
        h.run();
    }
    assert!(std::sync::Arc::ptr_eq(h.state().paper.frames(), &was), "moving the pointer over the views makes nothing anew");
}

fn paper_centre_of(h: &Harness<BimApp>, id: Id) -> bimcraft_core::geom::P2 {
    let size = h.state().session.model.sheet_paper(id).unwrap();
    bimcraft_core::geom::P2(size.0 / 2.0, size.1 / 2.0)
}

/// Screenshots for a look (not a check): `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui sheet_border_shots -- --ignored`.
/// The sample house's first sheet, light and dark: its plan under the pointer, selected, its title under the pointer, its
/// schedule under the pointer, and the plan under the pointer zoomed in.
#[test]
#[ignore = "writes pictures: BIMCRAFT_SHOTS=folder"]
fn sheet_border_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    for (look, dark) in [("light", false), ("dark", true)] {
        let mut h = software::drawn(SAMPLE, crate::style::Profile::Rev, dark, false);
        let sheet = ids(&h, "sheet")[0];
        h.state_mut().open_sheet(Sheet::Paper(sheet));
        let save = |h: &mut Harness<BimApp>, name: &str| {
            for _ in 0..3 {
                h.run();
            }
            let _ = h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}-{look}.png")));
        };
        save(&mut h, "0-at-rest");
        let (plan, schedule) = (ids(&h, "viewport")[0], ids(&h, "viewport")[1]);
        let middle = |h: &Harness<BimApp>, id: Id| {
            let c = bimcraft_core::sheet::corners(&h.state().session.model, id).unwrap();
            h.state().screen(bimcraft_core::geom::P2((c[0].0 + c[2].0) / 2.0, (c[0].1 + c[2].1) / 2.0))
        };
        let at = middle(&h, plan);
        h.hover_at(at);
        save(&mut h, "1-view-hovered");
        h.state_mut().selection = vec![plan];
        h.hover_at(egui::pos2(2.0, 2.0));
        save(&mut h, "2-view-selected");
        h.state_mut().selection.clear();
        let [lo, hi] = bimcraft_core::sheet::title_bounds(&h.state().session.model, plan).unwrap();
        let title = h.state().screen(bimcraft_core::geom::P2((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0));
        h.hover_at(title);
        save(&mut h, "3-title-hovered");
        let at = middle(&h, schedule);
        h.hover_at(at);
        save(&mut h, "4-schedule-hovered");
        let at = middle(&h, plan);
        h.hover_at(at);
        for _ in 0..3 {
            h.event(Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0.0, 120.0),
                phase: TouchPhase::Move,
                modifiers: Modifiers::NONE,
                source: egui::MouseWheelSource::Unknown,
            });
            h.run();
        }
        save(&mut h, "5-view-hovered-zoomed-in");
    }
}
