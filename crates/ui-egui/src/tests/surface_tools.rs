//! The Site tab's surface tools and its Analysis panel, driven as a user drives them.

use super::*;

/// A toposolid over a 10 m square rising 2 m to the east, its points every 2.5 m, selected.
fn on_slope() -> (Harness<'static, BimApp>, Id) {
    let mut points = Vec::new();
    for i in 0..=4 {
        for j in 0..=4 {
            let (x, y) = (i as f64 * 2500.0, j as f64 * 2500.0);
            points.push(json!([x, y, 0.2 * x]));
        }
    }
    let script =
        format!("toposolid {}", json!({"boundary": [[0, 0], [10000, 0], [10000, 10000], [0, 10000]], "points": points, "interval": 500}));
    let mut h = app(&script);
    let id = ids(&h, "toposolid")[0];
    h.state_mut().selection = vec![id];
    h.run();
    (h, id)
}

fn ground_z(h: &Harness<BimApp>, id: Id, q: P2) -> f64 {
    bimcraft_core::site::ground::Ground::of(&h.state().session.model, Some(id)).at(q).map_or(f64::NAN, |(_, z, _)| z)
}

#[test]
fn ground_height_reads_under_the_cursor_and_a_click_keeps_the_reading() {
    let (mut h, _) = on_slope();
    press(&mut h, "Site");
    press(&mut h, "Surface Tools");
    press(&mut h, "Ground Height");
    assert_eq!(h.state().tool, Tool::GroundHeight);
    // The ground at x = 5 m stands 1 m high, rises at 20 % and falls west.
    assert_eq!(h.state().ground_reading(P2(5000.0, 5000.0)).as_deref(), Some("1000  ·  20.0 %  ·  270°"));
    assert_eq!(h.state().ground_reading(P2(50000.0, 5000.0)), None);
    click(&mut h, P2(5000.0, 5000.0));
    assert!(h.state().status.text.contains("1000") && h.state().status.text.contains("20.0 %"), "{}", h.state().status.text);
    assert_eq!(h.state().tool, Tool::GroundHeight, "the tool stays on for the next reading");
    h.state_mut().ground_height_click(P2(50000.0, 5000.0));
    assert_eq!(h.state().status.text, "No ground under that point.");
}

#[test]
fn grade_between_points_makes_the_ground_one_grade_at_the_slope_typed() {
    let (mut h, id) = on_slope();
    press(&mut h, "Site");
    press(&mut h, "Surface Tools");
    press(&mut h, "Grade Between Points");
    assert_eq!(h.state().tool, Tool::Grade(id, None));
    type_into(&mut h, "Slope %:", "5");
    click(&mut h, P2(2500.0, 2500.0));
    assert_eq!(h.state().tool, Tool::Grade(id, Some(P2(2500.0, 2500.0))));
    let steps = h.state().session.history().len();
    click(&mut h, P2(7500.0, 2500.0));
    assert_eq!(h.state().session.history().len(), steps + 1, "{}", h.state().status.text);
    // From the 500 mm the ground had at the start, 5 % over 5 m: 750 mm at the end, 625 half way.
    assert!((ground_z(&h, id, P2(2500.0, 2500.0)) - 500.0).abs() < 0.05);
    assert!((ground_z(&h, id, P2(7500.0, 2500.0)) - 750.0).abs() < 0.05, "{}", ground_z(&h, id, P2(7500.0, 2500.0)));
    assert!((ground_z(&h, id, P2(5000.0, 2500.0)) - 625.0).abs() < 0.05);
    assert!(h.state().status.text.contains("5.00 %"), "{}", h.state().status.text);
    assert_eq!(h.state().tool, Tool::Grade(id, None), "ready for the next grade");
    // Escape takes back a start, then leaves the tool.
    click(&mut h, P2(2500.0, 7500.0));
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Grade(id, None));
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
}

#[test]
fn interpolate_point_takes_two_known_points_then_places_one_between() {
    let (mut h, id) = on_slope();
    // Two points of the ground raised, so the line through them is not the ground's own.
    h.state_mut().run("add_point", json!({"id": id, "at": [2500, 5000], "z": 2000, "absolute": true})).unwrap();
    h.state_mut().run("add_point", json!({"id": id, "at": [7500, 5000], "z": 3000, "absolute": true})).unwrap();
    h.state_mut().selection = vec![id];
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Surface Tools");
    press(&mut h, "Interpolate Point");
    click(&mut h, P2(2500.0, 5000.0));
    click(&mut h, P2(7500.0, 5000.0));
    assert_eq!(h.state().tool, Tool::InterpolatePoint(id, vec![P2(2500.0, 5000.0), P2(7500.0, 5000.0)]));
    let steps = h.state().session.history().len();
    click(&mut h, P2(5000.0, 5000.0));
    assert_eq!(h.state().session.history().len(), steps + 1, "{}", h.state().status.text);
    assert!((ground_z(&h, id, P2(5000.0, 5000.0)) - 2500.0).abs() < 0.05, "{}", ground_z(&h, id, P2(5000.0, 5000.0)));
    assert!(h.state().status.text.contains("Point added at height 2500"), "{}", h.state().status.text);
    // The two points stay picked: another click places another point on the same line, past its end too.
    assert_eq!(h.state().tool, Tool::InterpolatePoint(id, vec![P2(2500.0, 5000.0), P2(7500.0, 5000.0)]));
    click(&mut h, P2(8500.0, 5000.0));
    assert_eq!(h.state().session.history().len(), steps + 2, "{}", h.state().status.text);
    assert!((ground_z(&h, id, P2(8500.0, 5000.0)) - 3200.0).abs() < 0.05, "{}", ground_z(&h, id, P2(8500.0, 5000.0)));
    // Each step says what to click, in the Options Bar as in the status bar; Esc lets the points go one by one, then the tool.
    assert!(h.query_by_label_contains("Step 3 of 3").is_some());
    key(&mut h, Key::Escape);
    assert!(h.query_by_label_contains("Step 2 of 3").is_some());
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::InterpolatePoint(id, Vec::new()));
    assert!(h.query_by_label_contains("Step 1 of 3").is_some());
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
}

#[test]
fn floor_from_toposolid_sketches_a_floor_that_lies_on_the_ground() {
    let (mut h, id) = on_slope();
    press(&mut h, "Site");
    press(&mut h, "Surface Tools");
    press(&mut h, "Floor from Toposolid");
    assert!(h.query_by_label("Modify | Create Floor from Toposolid").is_some());
    type_into(&mut h, "Offset from Ground:", "100");
    press(&mut h, "Rectangle");
    click(&mut h, P2(1500.0, 1500.0));
    click(&mut h, P2(8500.0, 6500.0));
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let floors = ids(&h, "floor");
    assert_eq!(floors.len(), 1, "{}", h.state().status.text);
    assert_eq!(h.state().selection, floors);
    // Its top is the ground's and 100: at x = 5 m, 1.1 m.
    let m = &h.state().session.model;
    let f = m.shapeable(floors[0]).unwrap();
    let top = |q: P2| m.floor_top(&f).at(q) + m.shape_height(&f, q);
    for q in [P2(1500.0, 1500.0), P2(5000.0, 4000.0), P2(8500.0, 6500.0), P2(3300.0, 2200.0)] {
        assert!((top(q) - (0.2 * q.0 + 100.0)).abs() < 0.05, "at {q:?}: {}", top(q));
    }
    // Shape by Topography, on the floor selected, lays it on the ground again after it was flattened.
    h.state_mut().run("reset_shape", json!({"id": floors[0]})).unwrap();
    h.state_mut().selection = floors.clone();
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Surface Tools");
    press(&mut h, "Shape by Topography");
    let m = &h.state().session.model;
    let f = m.shapeable(floors[0]).unwrap();
    assert!(
        (m.floor_top(&f).at(P2(5000.0, 4000.0)) + m.shape_height(&f, P2(5000.0, 4000.0)) - 1000.0).abs() < 0.05,
        "{}",
        h.state().status.text
    );
    assert!(h.state().status.text.contains("Laid on the ground"), "{}", h.state().status.text);
    let _ = id;
}

#[test]
fn analysis_colours_are_set_for_the_view_their_bands_edited_and_a_legend_placed() {
    let (mut h, _) = on_slope();
    press(&mut h, "Site");
    assert_eq!(h.state().analysis_kind(), None);
    // Nothing coloured yet: no bands to edit, no legend to place.
    terrain(&mut h);
    assert!(is_disabled(&h, Role::Button, "Edit Bands…") && is_disabled(&h, Role::Button, "Analysis Legend"));
    pick(&mut h, Role::RadioButton, "Elevation");
    assert_eq!(h.state().analysis_kind().as_deref(), Some("elevation"));
    // Edit Bands opens on the six made for the ground (0 to 2 m in steps of 500 mm).
    terrain(&mut h);
    press(&mut h, "Edit Bands…");
    let rows = h.state().bands_listed().expect("the box");
    assert_eq!(h.state().bands_error(), None);
    assert_eq!(rows.len(), 6);
    assert_eq!(rows[0], ("0".to_string(), "500".to_string()));
    // OK stores them as the view's own.
    press(&mut h, "OK");
    assert!(h.state().bands_listed().is_none(), "{}", h.state().status.text);
    let level = h.state().session.model.levels()[0].0;
    let kept = bimcraft_core::graphics::graphics_of(&h.state().session.model, level).and_then(|g| g.surface_analysis.clone()).unwrap();
    assert_eq!(kept.bands.len(), 6);
    assert_eq!((kept.bands[0].from, kept.bands[0].to), (0.0, 500.0));
    // A legend placed with a click lists them.
    terrain(&mut h);
    press(&mut h, "Analysis Legend");
    assert_eq!(h.state().tool, Tool::AnalysisLegend);
    click(&mut h, P2(11000.0, 9000.0));
    assert_eq!(h.state().tool, Tool::Modify);
    let legends: Vec<Id> =
        h.state().session.model.elements.iter().filter(|(_, e)| matches!(e, Element::Table(_))).map(|(id, _)| *id).collect();
    assert_eq!(legends.len(), 1, "{}", h.state().status.text);
    assert_eq!(h.state().selection, legends);
    match h.state().session.model.elements.get(legends[0]) {
        Some(Element::Table(t)) => {
            assert_eq!(t.rows.len(), 6);
            assert_eq!(t.columns[0].heading, "Elevation");
        }
        other => panic!("{other:?}"),
    }
    // Slope in place of elevation; the legend follows. None turns the colours off.
    press(&mut h, "Site");
    terrain(&mut h);
    pick(&mut h, Role::RadioButton, "Slope");
    assert_eq!(h.state().analysis_kind().as_deref(), Some("slope"));
    match h.state().session.model.elements.get(legends[0]) {
        Some(Element::Table(t)) => assert_eq!(t.columns[0].heading, "Slope"),
        other => panic!("{other:?}"),
    }
    pick(&mut h, Role::RadioButton, "None");
    assert_eq!(h.state().analysis_kind(), None);
    // The box stays open while the view's switches are flipped, and shows the ground's numbers beside them.
    assert!(h.state().terrain_analysis_open());
    assert!(h.query_by_label("Numbers of the Ground").is_some());
    assert_eq!(h.query_all_by_label("Cut and Fill").count(), 2, "the colours' choice, and the numbers' heading");
    press(&mut h, "Close");
    assert!(!h.state().terrain_analysis_open());
}

/// The Site tab's surface tools in the three looks, written to `BIMCRAFT_SITE_DUMP` when it is set (nothing otherwise):
/// the ground coloured by elevation with its legend, the Surface Tools list, and the Edit Bands box.
#[test]
fn surface_tools_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SITE_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for look in ["Light", "Dark", "Dark UI, Light Canvas"] {
        let (mut h, id) = on_slope();
        h.state_mut().run("add_point", json!({"id": id, "at": [6000, 6000], "offset": 900})).unwrap();
        let level = h.state().session.model.levels()[0].0;
        h.state_mut().run("graphics", json!({"view": level, "surface_analysis": {"kind": "elevation"}})).unwrap();
        h.state_mut().run("legend", json!({"view": level, "at": [11000, 9500], "kind": "surface_analysis"})).unwrap();
        press(&mut h, "View");
        press(&mut h, "Dark Mode");
        pick(&mut h, Role::RadioButton, look);
        h.state_mut().selection = vec![id];
        press(&mut h, "Site");
        let tag = look.replace([' ', ','], "");
        let save = |h: &mut Harness<BimApp>, name: &str| {
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("surface-{tag}-{name}.png"))).unwrap();
        };
        save(&mut h, "analysis");
        press(&mut h, "Surface Tools");
        save(&mut h, "tools");
        press(&mut h, "Grade Between Points");
        click(&mut h, P2(2500.0, 2500.0));
        save(&mut h, "grade");
        key(&mut h, Key::Escape);
        key(&mut h, Key::Escape);
        h.state_mut().selection = vec![id];
        press(&mut h, "Site");
        terrain(&mut h);
        save(&mut h, "analysis-list");
        press(&mut h, "Edit Bands…");
        save(&mut h, "bands");
        press(&mut h, "Cancel");
    }
}

#[test]
fn the_site_tab_keeps_every_panel_in_sight_at_the_windows_usual_width() {
    // The tab is as wide as its tools: one too many and the last panels fold into lists, their buttons out of sight.
    let (mut h, _) = on_slope();
    press(&mut h, "Site");
    for tool in [
        "Toposolid",
        "Create from Import",
        "Import Toposurface",
        "Property Line",
        "Sub-Divide",
        "Simplify Surface",
        "Label Contours",
        "Graded Region",
        "Excavate",
        "Remove Excavation",
        "Surface Tools",
        "Hardscape",
        "Curb",
        "Terrain Analysis",
        "Place Plant",
        "Planting Area",
        "Hedge",
        "Season",
        "Plants",
        "Scatter",
        "Number",
        "Step Walls",
        "Import from OpenStreetMap",
        "Build Shell",
    ] {
        assert!(h.query_by_label(tool).is_some(), "{tool} is not on the Site tab at this width");
    }
}

/// A survey point of [`on_slope`]'s ground held and dragged from `from` to `to`, not let go yet: where the cursor is.
fn hold(h: &mut Harness<BimApp>, from: P2, to: P2) -> egui::Pos2 {
    let (a, b) = (h.state().screen(from), h.state().screen(to));
    h.hover_at(a);
    h.run();
    h.event(egui::Event::PointerButton { pos: a, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    h.run();
    for t in [0.5, 1.0] {
        h.hover_at(a + (b - a) * t);
        h.run();
    }
    b
}

fn let_go(h: &mut Harness<BimApp>, at: egui::Pos2) {
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    h.run();
}

#[test]
fn a_ground_points_drag_shows_its_contours_live_and_changes_that_point_alone() {
    let (mut h, id) = on_slope();
    topmost(&mut h, "Modify | Toposolids");
    press(&mut h, "Modify Sub Elements");
    let at = |h: &Harness<BimApp>, q: P2| {
        let shape = field(h, id, "shape");
        shape["points"].as_array().unwrap().iter().filter(|p| p["at"] == json!([q.0, q.1])).count()
    };
    let steps = h.state().session.steps(false).len();
    let b = hold(&mut h, P2(5000.0, 5000.0), P2(6000.0, 5600.0));
    let to = h.state().shape_preview.as_ref().expect("held").shape.points.iter().map(|p| p.at).find(|q| q.dist(P2(6000.0, 5600.0)) < 200.0);
    let to = to.expect("the point follows the cursor");
    // Its contours where it would leave them, only round it, and nothing done yet.
    let change = h.state().shape_cache.shown().expect("what the drag changes");
    assert!(!change.contours.is_empty() && !change.creases.is_empty());
    let near = |e: &[[f64; 3]; 2]| e.iter().all(|p| (p[0] - 5000.0).abs() <= 2600.0 && (p[1] - 5000.0).abs() <= 2600.0);
    assert!(change.contours.iter().chain(&change.creases).all(near), "a drag changes what is round its point only");
    assert_eq!((h.state().session.steps(false).len(), at(&h, P2(5000.0, 5000.0))), (steps, 1), "not until it is let go");
    let_go(&mut h, b);
    assert_eq!((h.state().session.steps(false).len(), at(&h, P2(5000.0, 5000.0)), at(&h, to)), (steps + 1, 0, 1), "one step");
    assert!(h.state().shape_preview.is_none());
}

/// A held drag beside an open pit: its contours stop at the pit's edge, as the plan's and the model's do.
#[test]
fn a_held_drag_draws_no_contour_over_an_open_pit() {
    // A type with no Contour Display of its own: a line every 250 mm, none of them through a point of the ground.
    let plain = json!({"category": "toposolid", "name": "Generic - 300mm", "thickness": 300, "layers": [], "contours": []});
    let points: Vec<_> =
        (0..25).map(|k| (f64::from(k / 5) * 2500.0, f64::from(k % 5) * 2500.0)).map(|(x, y)| json!([x, y, 0.2 * x + 130.0])).collect();
    let ground = json!({"boundary": [[0, 0], [10000, 0], [10000, 10000], [0, 10000]], "points": points, "interval": 250});
    let mut h = app(&format!("type {plain}\ntoposolid {ground}"));
    let id = ids(&h, "toposolid")[0];
    let slab = json!({"boundary": [[5500, 3000], [7000, 3000], [7000, 4500], [5500, 4500]], "offset": -1000});
    let slab = h.state_mut().session.execute("floor", &slab).unwrap()["id"].clone();
    h.state_mut().session.execute("excavate", &json!({"id": id, "by": [slab], "open": true})).unwrap();
    h.state_mut().selection = vec![id];
    h.run();
    topmost(&mut h, "Modify | Toposolids");
    press(&mut h, "Modify Sub Elements");
    let b = hold(&mut h, P2(5000.0, 5000.0), P2(6000.0, 5600.0));
    let over_the_pit = |a: P2, b: P2| {
        (1..20).any(|k| {
            let q = a + (b - a) * (f64::from(k) / 20.0);
            (5510.0..6990.0).contains(&q.0) && (3010.0..4490.0).contains(&q.1)
        })
    };
    // The ground's own contours, whole, would run over it as the point is held.
    let shape = h.state().shape_preview.as_ref().expect("held").shape.clone();
    let m = &h.state().session.model;
    let Some(Element::Toposolid(t)) = m.elements.get(id) else { panic!("no ground") };
    let held = bimcraft_core::model::Toposolid { shape, ..t.clone() };
    let whole = bimcraft_core::site::contours::lines(m, &held);
    assert!(whole.iter().flat_map(|c| &c.lines).any(|(a, b)| over_the_pit(*a, *b)), "{whole:?} of {:?}", held.shape.points);
    let change = h.state().shape_cache.shown().expect("what the drag changes");
    assert!(!change.contours.is_empty());
    assert!(!change.contours.iter().any(|[a, b]| over_the_pit(P2(a[0], a[1]), P2(b[0], b[1]))), "{:?}", change.contours);
    let_go(&mut h, b);
}

#[test]
fn a_grounds_marks_and_picks_are_kept_while_the_cursor_moves_and_worked_out_again_after_an_edit() {
    let (mut h, id) = on_slope();
    topmost(&mut h, "Modify | Toposolids");
    press(&mut h, "Modify Sub Elements");
    for three_d in [false, true] {
        if three_d {
            press(&mut h, "Default 3D View");
        }
        // Opening a view and undoing leave the tool.
        h.state_mut().selection = vec![id];
        h.state_mut().set_tool(crate::Tool::ModifySubElements);
        h.run();
        assert_eq!(h.state().shaping(), Some(id));
        let kept = |h: &mut Harness<BimApp>| {
            let m = std::sync::Arc::clone(&h.state().session.model);
            let f = m.shapeable(id).unwrap();
            h.state_mut().shape_cache.marks(&m, id, &f)
        };
        let before = kept(&mut h);
        let c = if three_d { h.state().orbit.rect.center() } else { h.state().canvas.rect.center() };
        for k in 0..4 {
            h.hover_at(c + egui::vec2(10.0 * k as f32, 5.0));
            h.run();
        }
        assert!(std::rc::Rc::ptr_eq(&before, &kept(&mut h)), "a move of the cursor works nothing out again (3D: {three_d})");
        let at = before.picks.handles[0].0;
        h.state_mut().change_shape(id, &[json!({"from": [at.0, at.1], "z": 4321})]);
        h.run();
        let after = kept(&mut h);
        assert!(!std::rc::Rc::ptr_eq(&before, &after), "an edit does");
        assert_ne!(before.picks.handles[0].1, after.picks.handles[0].1);
        h.state_mut().run("undo", json!({}));
    }
}

/// Edit mode on a survey of thousands of points, and a drag held on it: with `BIMCRAFT_SITE_DUMP` set to a folder.
#[test]
fn big_survey_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SITE_DUMP") else { return };
    let mut points = Vec::new();
    for i in 0..=70 {
        for j in 0..=70 {
            let (x, y) = (f64::from(i) * 1000.0, f64::from(j) * 1000.0);
            points.push(json!([x, y, 1500.0 * (x / 11000.0).sin() + 1200.0 * (y / 9000.0).cos()]));
        }
    }
    let ground = json!({"boundary": [[0, 0], [70000, 0], [70000, 70000], [0, 70000]], "points": points, "interval": 250});
    for look in ["Light", "Dark", "Dark UI, Light Canvas"] {
        let mut h = app(&format!("toposolid {ground}"));
        h.set_size(egui::vec2(1280.0, 800.0));
        press(&mut h, "View");
        press(&mut h, "Dark Mode");
        pick(&mut h, Role::RadioButton, look);
        let id = ids(&h, "toposolid")[0];
        h.state_mut().selection = vec![id];
        h.run();
        topmost(&mut h, "Modify | Toposolids");
        press(&mut h, "Modify Sub Elements");
        let tag = look.replace([' ', ','], "");
        let save = |h: &mut Harness<BimApp>, name: &str| {
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("survey-{tag}-{name}.png"))).unwrap();
        };
        save(&mut h, "edit");
        let b = hold(&mut h, P2(35000.0, 35000.0), P2(35700.0, 35400.0));
        save(&mut h, "held");
        let_go(&mut h, b);
    }
}
