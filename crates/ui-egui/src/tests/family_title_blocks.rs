//! Title block families in the desktop (stage 1 of `docs/titleblock-families-plan.md`): New Family > Title Blocks opens the
//! Family Editor on one type of the standard's paper, its border and title box drawn and its edges reference planes held to
//! it; the paper is its Sheet Width and Sheet Height, changed in Family Types as any family's parameters, another size another
//! type; its canvas is the paper, outlined whatever tool is on and snapped to, never printed, its drawing area dashed; Family
//! Category and Parameters has its Folding Marks and Drawing Area; and it loads into a project.
use super::family_box_select::drag_family;
use super::family_views::{click_family, editor};
use super::*;
use bimcraft_core::family::Category;
use bimcraft_core::family::revision_table::Say;
use bimcraft_core::family::title_block::{SHEET_RIGHT, SHEET_TOP};
use bimcraft_core::geom::P2;
use egui_kittest::kittest::NodeT;

/// The window on a blank project, a new title block open.
fn opened() -> Harness<'static, BimApp> {
    let mut h = app("");
    h.set_size(vec2(1600., 1000.));
    h.state_mut().new_family(Category::TitleBlock);
    h.run();
    h
}

/// The open family's draft, built.
fn draft(h: &Harness<BimApp>) -> bimcraft_core::family::Family {
    editor(h).draft_family().unwrap()
}

#[test]
fn a_new_title_block_opens_on_the_standards_paper_with_its_border_and_its_edges_planes() {
    let h = opened();
    let f = draft(&h);
    assert_eq!(f.category, Category::TitleBlock);
    assert_eq!(f.types.keys().collect::<Vec<_>>(), ["A3"], "one type, the standard's paper");
    assert_eq!(f.paper("A3"), Some(P2(420.0, 297.0)));
    assert_eq!(f.symbols.len(), 2, "the border and the title box");
    for name in [SHEET_RIGHT, SHEET_TOP] {
        assert!(f.planes.iter().any(|p| p.name == name), "{name}: a plane on the paper's edge");
    }
    assert_eq!(f.dimensions.iter().filter(|d| d.label.is_some()).count(), 2, "held to Sheet Width and Sheet Height");
    // Its one view is the paper, named for it.
    assert!(h.state().family_title().is_some_and(|t| t.contains("Title Block")), "{:?}", h.state().family_title());
}

#[test]
fn its_paper_is_changed_in_family_types_and_another_size_is_another_type() {
    let mut h = opened();
    press(&mut h, "Family Types");
    type_into(&mut h, "Parameter Value Sheet Width", "594");
    type_into(&mut h, "Parameter Value Sheet Height", "841");
    press(&mut h, "New Type");
    type_into(&mut h, "Name:", "A1");
    press_near(&mut h, "OK", "Name:");
    type_into(&mut h, "Parameter Value Sheet Width", "841");
    type_into(&mut h, "Parameter Value Sheet Height", "594");
    press(&mut h, "OK");
    let f = draft(&h);
    assert_eq!(f.paper("A3"), Some(P2(594.0, 841.0)), "the first type's paper, changed");
    assert_eq!(f.paper("A1"), Some(P2(841.0, 594.0)), "a type of its own size");
    // The border follows each: its top right corner under the paper's.
    let v = f.values("A1", &Default::default()).unwrap();
    let marks = bimcraft_core::family::annotation::marks_indexed(&f, &v).unwrap();
    let far = marks
        .iter()
        .filter_map(|(_, m)| match m {
            bimcraft_core::family::annotation::PaperMark::Line { pts, .. } => pts.iter().map(|p| p.0).reduce(f64::max),
            _ => None,
        })
        .fold(0.0, f64::max);
    assert!(far > 800.0 && far < 841.0, "the border's right side inside A1's: {far}");
}

#[test]
fn a_paper_a_sheet_cant_take_is_refused_saying_so() {
    let mut h = opened();
    press(&mut h, "Family Types");
    type_into(&mut h, "Parameter Value Sheet Width", "50");
    press(&mut h, "OK");
    assert!(editor(&h).dialog.is_some(), "50 mm is less than a sheet takes: Family Types stays open");
    assert!(h.query_by_label_contains("a sheet's side is").is_some(), "it says why");
}

#[test]
fn the_paper_stays_outlined_while_a_tool_draws_and_a_line_snaps_to_its_corner() {
    let mut h = opened();
    // A line from inside the paper to near its top right corner lands on the corner.
    press(&mut h, "Create");
    h.get_all_by_label("Line").find(|n| n.accesskit_node().role() == Role::Button).unwrap().click();
    h.run();
    assert!(editor(&h).views.symbol.is_some(), "the line tool is on");
    click_family(&mut h, [200.0, 150.0, 0.0]);
    click_family(&mut h, [419.0, 296.0, 0.0]);
    key(&mut h, egui::Key::Enter);
    let f = draft(&h);
    let end = f.symbols.last().and_then(|s| s.line.last()).cloned().expect("a line drawn");
    assert_eq!(serde_json::to_value(end).unwrap(), serde_json::json!([420.0, 297.0]), "the paper's corner");
}

#[test]
fn its_folding_marks_and_drawing_area_are_in_family_category_and_parameters() {
    let mut h = opened();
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
    let mut h = opened();
    press(&mut h, "Load into Project");
    let m = &h.state().session.model;
    let (_, f) = m.families.iter().find(|(_, f)| f.is_title_block()).expect("loaded");
    assert_eq!(f.paper("A3"), Some(P2(420.0, 297.0)));
}

/// A new A3 title block's canvas, and the same with Symbolic Line on, in the three looks, to look at: run with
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
        h.run_steps(10);
        save(&mut h, "title-block-canvas");
        press(&mut h, "Create");
        h.get_all_by_label("Text").find(|n| n.accesskit_node().role() == Role::Button).unwrap().click();
        h.run_steps(5);
        save(&mut h, "title-block-text-tool");
    }
}

#[test]
fn a_revision_table_is_sorted_turned_hides_a_column_and_is_dragged_to_a_height() {
    let mut h = opened();
    press(&mut h, "Create");
    press(&mut h, "Revision Table");
    click_family(&mut h, [250.0, 60.0, 0.0]);
    let table = |h: &Harness<BimApp>| draft(h).symbols.last().and_then(|s| s.revisions.clone()).expect("a revision table");
    choose(&mut h, "Sort by Sequence", "Descending");
    choose(&mut h, "Height", "User Defined");
    let tall = |h: &Harness<BimApp>| serde_json::to_value(table(h).tall).unwrap().as_f64().unwrap();
    assert!(table(&h).descending && tall(&h) == 66.0, "its headings and ten rows: {}", tall(&h));
    type_into(&mut h, "Table Height", "30");
    key(&mut h, egui::Key::Enter);
    // Its far edge's middle, up from the corner: dragged along the edge it keeps its height, across it changes.
    drag_family(&mut h, [300.0, 90.0, 0.0], [303.0, 102.0, 0.0], Modifiers::NONE, egui::PointerButton::Primary);
    assert!((tall(&h) - 42.0).abs() < 1.0, "{}", tall(&h));
    assert_eq!(serde_json::to_value(&table(&h).at).unwrap(), serde_json::json!([250.0, 60.0]), "its corner stays");
    choose(&mut h, "Rotation on Sheet", "90° Counterclockwise");
    assert_eq!(table(&h).rotation, 90);
    h.get_by_label("Hide Date").scroll_to_me();
    h.run();
    press(&mut h, "Hide Date");
    assert_eq!(table(&h).columns.iter().map(|c| c.hidden).collect::<Vec<_>>(), [false, false, true]);
}

#[test]
fn a_revision_table_is_placed_by_its_corner_and_its_properties_say_the_rest() {
    let mut h = opened();
    press(&mut h, "Create");
    press(&mut h, "Revision Table");
    click_family(&mut h, [250.0, 60.0, 0.0]);
    assert!(editor(&h).views.symbol.is_none(), "one click places it");
    let table = |h: &Harness<BimApp>| draft(h).symbols.last().and_then(|s| s.revisions.clone()).expect("a revision table");
    let t = table(&h);
    assert!(t.up && t.headings, "up, with headings");
    assert_eq!(t.columns.len(), 3);
    assert!(t.text_type.is_some(), "in one of the family's text types");
    // Selected: its columns and which way it grows are its Properties'.
    type_into(&mut h, "Description Width", "80");
    key(&mut h, egui::Key::Enter);
    assert_eq!(serde_json::to_value(&table(&h).columns[1].width).unwrap(), 80.0);
    type_into(&mut h, "Description Heading", "REVISION");
    assert_eq!(table(&h).columns[1].heading.as_deref(), Some("REVISION"));
    assert_eq!(h.get_by_label("Date Heading").value().as_deref(), Some("Date"), "the default is there to read");
    assert_eq!(table(&h).columns[2].heading, None, "and isn't the column's own");
    // A column's row: its alignment's menu, and the button that moves it before the one above.
    h.get_by_label("Move Date Before").scroll_to_me();
    h.run();
    press(&mut h, "Date Align");
    press(&mut h, "Right");
    press(&mut h, "Move Date Before");
    let said: Vec<_> = table(&h).columns.iter().map(|c| c.say).collect();
    assert_eq!(said, [Say::Number, Say::Date, Say::Description]);
    assert_eq!(table(&h).columns[1].align, bimcraft_core::family::Align::Right);
    // The whole row is in the palette, none of it past its edge.
    let row = h.get_by_label("Move Date Before").rect();
    let edge = h.get_by_role_and_label(Role::Button, "Edit Type").rect().right();
    assert!(row.right() <= edge + 1.0, "{row:?} past {edge}");
    h.get_by_label("Issued By").scroll_to_me();
    h.run();
    press(&mut h, "Issued By");
    assert_eq!(table(&h).columns.len(), 4, "a column more");
    h.get_all_by_label("Grows").last().unwrap().scroll_to_me();
    h.run();
    press(&mut h, "Grows");
    press(&mut h, "Downward");
    assert!(!table(&h).up);
    press(&mut h, "Load into Project");
    let m = &h.state().session.model;
    assert!(m.families.values().any(|f| f.symbols.iter().any(|s| s.revisions.is_some())), "in the project");
}
