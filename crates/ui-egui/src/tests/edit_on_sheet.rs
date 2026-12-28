//! Editing a view on its sheet (`onsheet.rs`): in by a double click, every tool as in the view's tab, the sheet round it still.

use super::*;

/// A house 8 by 6 m, on sheet A1 at 1 : 100 or the scale given, and the sheet open.
fn on_sheet(step: f32, scale: f64) -> (Harness<'static, BimApp>, Id, Id) {
    let script = format!(
        "{BOX}\nsheet {{\"number\": \"A1\", \"name\": \"Plans\", \"title_block\": \"none\"}}\nplace {{\"sheet\": \"A1\", \"view\": \"Level 1\", \"scale\": {scale}, \"at\": [200, 150]}}"
    );
    let mut h = app_at(&script, step);
    let sheet = find(&h, |e| matches!(e, Element::Sheet(_)));
    let viewport = find(&h, |e| matches!(e, Element::Viewport(_)));
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    (h, sheet, viewport)
}

/// Where paper point `p` is on screen, read from the sheet's camera.
fn paper_px(h: &Harness<BimApp>, sheet: Id, p: P2) -> Pos2 {
    let c = &h.state().canvas;
    c.rect.min + egui::Vec2::from(c.view(sheet).unwrap().px(p))
}

/// Goes in by a double click on the middle of the viewport.
fn go_in(h: &mut Harness<BimApp>, sheet: Id) {
    h.run_steps(15);
    let at = paper_px(h, sheet, P2(200.0, 150.0));
    double_click_at(h, at);
    h.run();
}

fn select(h: &mut Harness<BimApp>, ids: &[Id]) {
    h.state_mut().selection = ids.to_vec();
    h.run();
}

fn at(h: &Harness<BimApp>, viewport: Id) -> P2 {
    let Some(Element::Viewport(v)) = h.state().session.model.elements.get(viewport) else { panic!() };
    v.at
}

fn level(h: &Harness<BimApp>) -> Id {
    h.state().session.model.levels()[0].0
}

#[test]
fn a_double_click_goes_into_a_view_on_its_sheet_and_one_outside_comes_back() {
    let (mut h, sheet, viewport) = on_sheet(0.05, 100.0);
    let tabs = h.state().views.clone();
    // Where the plan's origin is on the sheet, before going in.
    let (frame, corner) = bimcraft_core::sheet::frame(&h.state().session.model, viewport).unwrap();
    let paper = h.state().session.model.sheet_paper(sheet).unwrap();
    let (x, y) = frame.px(P2(0.0, 0.0));
    let d = bimcraft_core::sheet::DENSITY;
    let on_paper = P2(f64::from(corner.0 + x) / d, paper.1 - f64::from(corner.1 + y) / d);
    let was = paper_px(&h, sheet, on_paper);
    go_in(&mut h, sheet);
    let a = h.state();
    assert_eq!(a.sheet, Sheet::Plan(level(&h)), "the tools work in the plan");
    assert_eq!((a.tab_sheet(), &a.views), (Sheet::Paper(sheet), &tabs), "on the sheet's own tab, and no tab is opened");
    assert_eq!(a.tab_name_through(Sheet::Paper(sheet)).as_deref(), Some("A1 · Level 1"));
    let now = a.screen(P2(0.0, 0.0));
    assert!((now - was).length() < 1.5, "the plan stands where the sheet showed it: {was} then, {now} now");
    // Esc, as often as a hand presses it, stays.
    for _ in 0..3 {
        key(&mut h, Key::Escape);
    }
    assert!(h.state().through.is_some());
    h.run_steps(15);
    let outside = paper_px(&h, sheet, P2(20.0, 20.0));
    double_click_at(&mut h, outside);
    h.run();
    assert_eq!((h.state().sheet, h.state().through), (Sheet::Paper(sheet), None));
}

#[test]
fn a_wall_drawn_on_the_sheet_is_in_the_model_and_moves_nothing() {
    let (mut h, sheet, viewport) = on_sheet(0.05, 100.0);
    go_in(&mut h, sheet);
    let origin = h.state().screen(P2(0.0, 0.0));
    let walls = ids(&h, "wall").len();
    h.state_mut().set_tool(Tool::Wall(Vec::new()));
    h.run();
    // Past the plan's edge, where its frame has to grow.
    for p in [P2(2000.0, 9000.0), P2(12000.0, 9000.0)] {
        h.run_steps(15);
        let px = h.state().screen(p);
        click_at(&mut h, px);
    }
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    let made = ids(&h, "wall");
    assert_eq!(made.len(), walls + 1, "one wall more: {}", h.state().status.text);
    let w = h.state().session.model.wall(*made.last().unwrap()).unwrap().clone();
    assert!(w.start.dist(P2(2000.0, 9000.0)) < 60.0 && w.end.dist(P2(12000.0, 9000.0)) < 60.0, "{:?} {:?}", w.start, w.end);
    assert!(h.state().through.is_some());
    let still = h.state().screen(P2(0.0, 0.0));
    assert!((still - origin).length() < 1.5, "what was drawn stays: {origin} then, {still} now");
    assert!(at(&h, viewport).dist(P2(200.0, 150.0)) > 1.0, "its frame grew to one side");
    // Undo and Redo stay in the view.
    for (command, count) in [("undo", walls), ("redo", walls + 1)] {
        h.state_mut().run(command, json!({}));
        h.run();
        assert_eq!((ids(&h, "wall").len(), h.state().through.is_some()), (count, true), "{command}");
        assert!((h.state().screen(P2(0.0, 0.0)) - origin).length() < 1.5, "{command}");
    }
}

#[test]
fn zooming_inside_zooms_the_paper_and_leaves_the_views_tab_as_it_was() {
    let (mut h, sheet, _) = on_sheet(0.05, 100.0);
    let plan = level(&h);
    h.state_mut().open_sheet(Sheet::Plan(plan));
    h.run();
    h.state_mut().canvas.zoom(plan, 3.0);
    let own = h.state().canvas.view(plan).unwrap();
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    go_in(&mut h, sheet);
    let paper = h.state().canvas.view(sheet).unwrap().scale;
    h.state_mut().zoom_view(2.0);
    h.run();
    assert!((h.state().canvas.view(sheet).unwrap().scale / paper - 2.0).abs() < 1e-6);
    assert!((h.state().canvas.view(plan).unwrap().scale - paper * 2.0 / 100.0).abs() < 1e-9);
    h.state_mut().fit();
    h.run();
    assert!((h.state().canvas.view(sheet).unwrap().scale / paper - 1.0).abs() < 0.05, "Zoom to Fit fits the sheet");
    h.state_mut().open_sheet(Sheet::Plan(plan));
    h.run();
    let back = h.state().canvas.view(plan).unwrap();
    assert_eq!((back.scale, back.cx, back.cy), (own.scale, own.cx, own.cy));
    assert_eq!(h.state().through, None, "opening another view finishes first");
}

#[test]
fn a_view_placed_at_another_scale_is_drawn_at_that_one() {
    let (mut h, sheet, _) = on_sheet(0.05, 50.0);
    let plan = level(&h);
    assert_eq!(bimcraft_core::graphics::scale_of(&h.state().session.model, plan), 100.0);
    go_in(&mut h, sheet);
    let drawn = h.state_mut().view_model();
    assert_eq!(bimcraft_core::graphics::scale_of(&drawn, plan), 50.0);
    assert_eq!(bimcraft_core::graphics::scale_of(&h.state().session.model, plan), 100.0, "the project's own is as it was");
    h.state_mut().leave_view();
    let drawn = h.state_mut().view_model();
    assert_eq!(bimcraft_core::graphics::scale_of(&drawn, plan), 100.0);
}

#[test]
fn a_viewport_taken_away_a_turned_one_and_the_buttons() {
    let (mut h, sheet, viewport) = on_sheet(0.05, 100.0);
    go_in(&mut h, sheet);
    // The chip in the Options Bar.
    h.get_by_label("Finish Editing View").click();
    h.run();
    assert_eq!((h.state().sheet, h.state().through), (Sheet::Paper(sheet), None));
    // Gone under the hand: by an agent, or Undo.
    go_in(&mut h, sheet);
    h.state_mut().run("delete", json!({"ids": [viewport]}));
    h.run();
    assert_eq!((h.state().sheet, h.state().through), (Sheet::Paper(sheet), None));
    h.state_mut().run("undo", json!({}));
    h.run();
    // Turned, it opens in its tab.
    h.state_mut().run("modify", json!({"ids": [viewport], "angle": 90}));
    h.run();
    go_in(&mut h, sheet);
    assert_eq!((h.state().sheet, h.state().through), (Sheet::Plan(level(&h)), None));
}

#[test]
fn the_right_click_menu_edits_opens_and_finishes() {
    use crate::context::Action;
    let (mut h, sheet, viewport) = on_sheet(0.05, 100.0);
    let has = |h: &Harness<BimApp>, a: Action| h.state().context_items().iter().flatten().any(|i| i.action == a);
    select(&mut h, &[viewport]);
    assert!(has(&h, Action::EditOnSheet) && has(&h, Action::OpenPlaced) && !has(&h, Action::FinishView));
    assert!(h.state_mut().enter_view(viewport));
    h.run();
    assert!(has(&h, Action::FinishView));
    h.state_mut().leave_view();
    h.run();
    assert_eq!(h.state().sheet, Sheet::Paper(sheet));
    assert!(h.state_mut().open_placed(viewport));
    assert_eq!((h.state().sheet, h.state().through), (Sheet::Plan(level(&h)), None));
}

#[test]
fn a_sheet_beside_another_view_is_edited_in_its_pane() {
    let (mut h, sheet, _) = on_sheet(0.05, 100.0);
    h.state_mut().tile_views();
    h.run();
    let tabs = h.state().views.clone();
    assert!(tabs.len() >= 2);
    let viewport = find(&h, |e| matches!(e, Element::Viewport(_)));
    assert!(h.state_mut().enter_view(viewport));
    h.run();
    h.run();
    let a = h.state();
    assert_eq!((a.sheet, a.tab_sheet(), &a.views), (Sheet::Plan(level(&h)), Sheet::Paper(sheet), &tabs));
    // The plan is drawn in the sheet's pane, not in its own tab's.
    let pane = a.active_rect();
    assert!(pane.contains(a.canvas.rect.center()) && a.canvas.framed.is_some());
}

#[test]
fn a_drafting_view_is_drawn_in_on_the_sheet() {
    let script =
        "drafting_view {\"name\": \"Eave\", \"scale\": 10}\nsheet {\"number\": \"A1\", \"name\": \"Details\", \"title_block\": \"none\"}";
    let mut h = app_at(script, 0.05);
    let sheet = find(&h, |e| matches!(e, Element::Sheet(_)));
    let view = find(&h, |e| matches!(e, Element::DraftingView(_)));
    h.state_mut().run("detail_line", json!({"view": view, "points": [[0, 0], [600, 0], [600, 400]]}));
    h.state_mut().run("place", json!({"sheet": "A1", "view": view, "at": [200, 150]}));
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    go_in(&mut h, sheet);
    assert_eq!((h.state().sheet, h.state().tab_sheet()), (Sheet::Drafting(view), Sheet::Paper(sheet)));
    let origin = h.state().screen(P2(0.0, 0.0));
    let before = h.state().session.model.elements.values().filter(|e| matches!(e, Element::DetailLine(_))).count();
    h.state_mut().set_tool(Tool::DetailLine(Vec::new()));
    for p in [P2(100.0, 100.0), P2(100.0, 900.0)] {
        h.run_steps(15);
        let px = h.state().screen(p);
        click_at(&mut h, px);
    }
    key(&mut h, Key::Escape);
    let lines = |h: &Harness<BimApp>| h.state().session.model.elements.values().filter(|e| matches!(e, Element::DetailLine(_))).count();
    assert!(lines(&h) > before, "{}", h.state().status.text);
    assert!((h.state().screen(P2(0.0, 0.0)) - origin).length() < 1.5);
}

#[test]
fn an_elevation_and_a_section_are_edited_on_the_sheet() {
    for (kind, view) in [
        ("elevation", "elevation {\"reference\": [[0, 0], [8000, 0]], \"at\": [4000, -3000], \"name\": \"South\"}"),
        ("section", "section {\"start\": [-500, 3000], \"end\": [8500, 3000], \"name\": \"South\"}"),
    ] {
        let script = format!(
            "{BOX}\n{view}\nsheet {{\"number\": \"A1\", \"name\": \"Fronts\", \"title_block\": \"none\"}}\nplace {{\"sheet\": \"A1\", \"view\": \"South\", \"scale\": 100, \"at\": [200, 150]}}"
        );
        let mut h = app_at(&script, 0.05);
        let sheet = find(&h, |e| matches!(e, Element::Sheet(_)));
        let id = find(&h, |e| matches!(e, Element::Section(_) | Element::Elevation(_)));
        h.state_mut().open_sheet(Sheet::Paper(sheet));
        h.run();
        go_in(&mut h, sheet);
        assert_eq!((h.state().sheet, h.state().tab_sheet()), (Sheet::Section(id), Sheet::Paper(sheet)), "{kind}");
        // A wall taller and longer than the frame: what was drawn stays where it was.
        let origin = h.state().screen(P2(2000.0, 1000.0));
        h.state_mut().run("wall", json!({"points": [[0, 0], [0, 6000], [20000, 6000]], "height": 9000}));
        h.run();
        let still = h.state().screen(P2(2000.0, 1000.0));
        assert!((still - origin).length() < 1.5, "{kind}: {origin} then, {still} now");
        assert!(h.state().canvas.clip(h.state().canvas.rect).is_positive());
        h.state_mut().leave_view();
        h.run();
        assert_eq!(h.state().sheet, Sheet::Paper(sheet));
    }
}

#[test]
fn the_rest_of_the_sheet_is_drawn_again_off_the_windows_thread() {
    let (mut h, sheet, _) = on_sheet(0.05, 100.0);
    go_in(&mut h, sheet);
    h.state_mut().run("wall", json!({"points": [[1000, 1000], [3000, 1000]], "height": 3000}));
    h.run_steps(2);
    let model = std::sync::Arc::clone(&h.state().session.model);
    assert!(!h.state().paper.current(&model, sheet), "not while the hand draws");
    for _ in 0..200 {
        h.step();
        if h.state().paper.current(&model, sheet) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the sheet was never drawn again");
}

/// Pictures for people, to the folder `BIMCRAFT_SHOTS`: `cargo test edit_on_sheet_shots -- --ignored`.
#[test]
#[ignore = "writes pictures, on a graphics adapter"]
fn edit_on_sheet_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let save = |h: &mut Harness<BimApp>, name: &str| {
        h.run_steps(20);
        std::thread::sleep(std::time::Duration::from_millis(600));
        h.run_steps(20);
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}.png"))).unwrap();
    };
    let script = format!(
        "{BOX}\nwall {{\"points\": [[5000, 0], [5000, 6000]], \"height\": 3000}}\ndoor {{\"at\": [2000, 0]}}\nwindow {{\"at\": [6500, 0]}}\ndoor {{\"at\": [5000, 3000]}}\nroom {{\"point\": [2000, 3000], \"name\": \"Living\"}}\nroom {{\"point\": [6500, 3000], \"name\": \"Kitchen\"}}\nelevation {{\"reference\": [[0, 0], [8000, 0]], \"at\": [4000, -1200], \"name\": \"South\"}}\nsheet {{\"number\": \"A101\", \"name\": \"Plans\"}}\nplace {{\"sheet\": \"A101\", \"view\": \"Level 1\", \"scale\": 50, \"at\": [140, 195]}}\nplace {{\"sheet\": \"A101\", \"view\": \"South\", \"scale\": 100, \"at\": [140, 50]}}\nplace {{\"sheet\": \"A101\", \"view\": \"Room Schedule\", \"at\": [330, 240]}}"
    );
    for (look, theme) in [("light", egui::Theme::Light), ("dark", egui::Theme::Dark)] {
        for (layout, profile) in [("ribbon", crate::style::Profile::Rev), ("palette", crate::style::Profile::BimCraft)] {
            let mut h = harness_in(&script, 0.05, profile, [1500.0, 950.0]);
            h.ctx.set_theme(theme);
            let sheet = find(&h, |e| matches!(e, Element::Sheet(_)));
            let viewport = ids(&h, "viewport")[0];
            h.state_mut().open_sheet(Sheet::Paper(sheet));
            save(&mut h, &format!("{look}-{layout}-1-sheet"));
            assert!(h.state_mut().enter_view(viewport));
            save(&mut h, &format!("{look}-{layout}-2-inside"));
            let wall = *ids(&h, "wall").last().unwrap();
            select(&mut h, &[wall]);
            save(&mut h, &format!("{look}-{layout}-3-wall"));
            h.state_mut().leave_view();
            h.run();
            let viewport = ids(&h, "viewport")[1];
            assert!(h.state_mut().enter_view(viewport));
            save(&mut h, &format!("{look}-{layout}-4-elevation"));
        }
    }
}

#[test]
fn what_is_edited_in_the_view_is_finished_before_the_view() {
    let (mut h, sheet, _) = on_sheet(0.05, 100.0);
    go_in(&mut h, sheet);
    let plan = Sheet::Plan(level(&h));
    assert!(h.query_by_label("Finish Editing View").is_some(), "the way out is offered");
    let level = level(&h);
    h.state_mut().begin_contour(crate::contour::ContourTarget::Floor { level });
    h.run();
    assert!(h.state().sketch.is_some());
    assert!(h.query_by_label("Finish Editing View").is_none(), "one Finish at a time: the sketch's");
    let outside = paper_px(&h, sheet, P2(20.0, 20.0));
    double_click_at(&mut h, outside);
    h.run();
    assert_eq!((h.state().sheet, h.state().tab_sheet()), (plan, Sheet::Paper(sheet)), "still in the view on its sheet");
    h.state_mut().sketch = None;
    let wall = find(&h, |e| matches!(e, Element::Wall(_)));
    select(&mut h, &[wall]);
    assert!(h.state_mut().run("create_group", json!({"ids": [wall], "name": "One"})).is_some(), "{}", h.state().status.text);
    let group = find(&h, |e| matches!(e, Element::ModelGroup(_)));
    assert!(h.state_mut().run("edit_group", json!({"id": group})).is_some(), "{}", h.state().status.text);
    h.run();
    assert!(h.state().editing_group().is_some());
    assert!(h.query_by_label("Finish Editing View").is_none(), "nor beside Edit Group's");
}

#[test]
fn what_was_picked_in_the_view_stays_picked_on_coming_out() {
    let (mut h, sheet, _) = on_sheet(0.05, 100.0);
    go_in(&mut h, sheet);
    let wall = find(&h, |e| matches!(e, Element::Wall(_)));
    select(&mut h, &[wall]);
    h.get_by_label("Finish Editing View").click();
    h.run();
    assert_eq!((h.state().sheet, h.state().selection.clone()), (Sheet::Paper(sheet), vec![wall]));
}
