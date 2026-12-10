//! Title block families in the desktop (stage 1 of `docs/titleblock-families-plan.md`): New Family > Title Blocks asks for
//! the paper, a named size or a custom one, landscape or portrait, and opens the Family Editor on that paper with the
//! standard's border and title box; its canvas is the paper, outlined and never printed, its drawing area dashed; Family
//! Category and Parameters has its Folding Marks and Drawing Area; and it loads into a project.
use super::family_views::editor;
use super::*;
use bimcraft_core::family::Category;
use bimcraft_core::geom::P2;

/// The window on a blank project, New Family > Title Blocks asked.
fn asked() -> Harness<'static, BimApp> {
    let mut h = app("");
    h.set_size(vec2(1600., 1000.));
    h.state_mut().new_family(Category::TitleBlock);
    h.run();
    h
}

fn asking(h: &Harness<BimApp>) -> bool {
    h.state().new_title_block.is_some()
}

/// The open family's draft, built.
fn draft(h: &Harness<BimApp>) -> bimcraft_core::family::Family {
    editor(h).draft_family().unwrap()
}

/// Sheet Size's drop-down set to `size`.
fn size(h: &mut Harness<BimApp>, size: &str) {
    let combo = h.get_by_role_and_label(Role::ComboBox, "Sheet Size");
    let from = combo.rect().center();
    combo.click();
    h.run();
    // The list may hold it below its fold (Custom is last): scrolled to, as a user would.
    if let Some(n) = h.get_all_by_label(size).min_by(|a, b| a.rect().center().distance(from).total_cmp(&b.rect().center().distance(from))) {
        n.scroll_to_me();
    }
    h.run();
    let pos = h.get_all_by_label(size).map(|n| n.rect().center()).min_by(|a, b| a.distance(from).total_cmp(&b.distance(from)));
    click_at(h, pos.unwrap());
}

#[test]
fn a_new_title_block_asks_for_its_paper_and_starts_on_it_with_the_standards_border() {
    let mut h = asked();
    assert!(asking(&h), "the paper is asked for first");
    assert!(h.state().active_family().is_none(), "nothing is open while it asks");
    size(&mut h, "A1");
    pick(&mut h, Role::RadioButton, "Portrait");
    press(&mut h, "OK");
    assert!(!asking(&h));
    let f = draft(&h);
    assert_eq!(f.category, Category::TitleBlock);
    assert_eq!(f.types.keys().collect::<Vec<_>>(), ["A1 Portrait"]);
    assert_eq!(f.paper("A1 Portrait"), Some(P2(594.0, 841.0)));
    assert_eq!(f.symbols.len(), 2, "the border and the title box");
    // Its one view is the paper, named for it.
    assert!(h.state().family_title().is_some_and(|t| t.contains("Title Block")), "{:?}", h.state().family_title());
}

#[test]
fn a_custom_paper_is_its_width_by_its_height_and_one_a_sheet_cant_take_is_refused_saying_so() {
    let mut h = asked();
    size(&mut h, "Custom");
    type_into(&mut h, "Width (mm)", "900");
    type_into(&mut h, "Height (mm)", "50");
    press(&mut h, "OK");
    assert!(asking(&h), "50 mm is less than a sheet takes: it stays open");
    assert!(h.query_by_label_contains("isn't a paper").is_some());
    type_into(&mut h, "Height (mm)", "400");
    press(&mut h, "OK");
    let f = draft(&h);
    assert_eq!(f.types.keys().collect::<Vec<_>>(), ["900 x 400"]);
    assert_eq!(f.paper("900 x 400"), Some(P2(900.0, 400.0)));
}

#[test]
fn cancel_opens_nothing() {
    let mut h = asked();
    press(&mut h, "Cancel");
    assert!(!asking(&h));
    assert!(h.state().active_family().is_none());
}

#[test]
fn its_folding_marks_and_drawing_area_are_in_family_category_and_parameters() {
    let mut h = asked();
    press(&mut h, "OK");
    press(&mut h, "Family Category and Parameters");
    let last = |h: &Harness<BimApp>, label: &str| {
        h.get_all_by_label(label).max_by(|a, b| a.rect().center().x.total_cmp(&b.rect().center().x)).map(|n| n.rect().center()).unwrap()
    };
    let at = last(&h, "Folding Marks");
    click_at(&mut h, at);
    let at = last(&h, "Drawing Area Left");
    click_at(&mut h, at);
    h.event(egui::Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND });
    h.event(egui::Event::Text("30".into()));
    h.run();
    press(&mut h, "OK");
    let f = draft(&h);
    assert!(!f.folding_marks, "no folding marks");
    let [lo, _] = f.drawing_area_of("A3").unwrap().unwrap();
    assert_eq!(lo.0, 30.0);
}

#[test]
fn a_title_block_loads_into_the_project() {
    let mut h = asked();
    press(&mut h, "OK");
    press(&mut h, "Load into Project");
    let m = &h.state().session.model;
    let (_, f) = m.families.iter().find(|(_, f)| f.is_title_block()).expect("loaded");
    assert_eq!(f.paper("A3"), Some(P2(420.0, 297.0)));
}

/// A new A3 title block's canvas, and the dialog that asks for its paper, in the three looks, to look at: run with
/// `BIMCRAFT_TITLE_BLOCK_DUMP` a folder.
#[test]
fn a_title_block_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_TITLE_BLOCK_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap_or_else(|e| panic!("{e}"));
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let save = |h: &mut Harness<BimApp>, what: &str| {
            let picture = h.render().unwrap_or_else(|e| panic!("{e}"));
            picture.save(std::path::Path::new(&folder).join(format!("{what}-{name}.png"))).unwrap_or_else(|e| panic!("{e}"));
        };
        let mut h = app("");
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.set_size(vec2(1600., 1000.));
        h.state_mut().new_family(Category::TitleBlock);
        h.run();
        save(&mut h, "new-title-block");
        press(&mut h, "OK");
        h.run_steps(10);
        save(&mut h, "title-block-canvas");
    }
}
