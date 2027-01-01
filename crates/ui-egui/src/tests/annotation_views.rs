//! Each annotation tool makes what it makes in the view it is used in (issue 681): a level's plan, a plan view of it, either's
//! ceiling plan, a callout of the plan, a section and an elevation; never in another view of the same level.

use super::*;

const ROOM: &str = r#"
wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
column {"at": [2000, 3000]}
floor {"boundary": [[0,0],[8000,0],[8000,6000],[0,6000]]}
section {"name": "Across", "start": [4000,-2000], "end": [4000,8000]}
elevation {"name": "South", "start": [0,-3000], "end": [8000,-3000]}
"#;

/// The annotation made since `before`, of category `cat`: exactly one.
fn made(h: &Harness<BimApp>, cat: &str, before: &[Id]) -> Id {
    let new: Vec<Id> = ids(h, cat).into_iter().filter(|id| !before.contains(id)).collect();
    assert_eq!(new.len(), 1, "one {cat} made in {:?}: {} ({:?})", h.state().sheet, h.state().status.text, h.state().tool);
    new[0]
}

/// Element `id` is in view `view`, its ceiling plan when `ceiling`, and so drawn there.
fn in_view(h: &Harness<BimApp>, id: Id, view: Id, ceiling: bool, what: &str) {
    let m = &h.state().session.model;
    let e = m.elements.get(id).unwrap_or_else(|| panic!("{what}: {id} is gone"));
    assert_eq!(m.annotation_plan(e), Some(m.guid(view)), "{what} {id} is in view {view}");
    assert_eq!(bimcraft_core::model::Model::annotation_ceiling(e), ceiling, "{what} {id}: in the ceiling plan is {ceiling}");
    assert!(m.annotation_in(e, view, ceiling), "{what} {id} is drawn in the view it was made in");
}

/// How many lines the last frame painted in a preview's ink.
fn sketched(h: &Harness<BimApp>) -> usize {
    fn walk(s: &egui::Shape, n: &mut usize) {
        match s {
            egui::Shape::Path(p) if p.stroke.color == egui::epaint::ColorMode::Solid(crate::style::pal().accent) => *n += 1,
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, n)),
            _ => {}
        }
    }
    let mut n = 0;
    h.output().shapes.iter().for_each(|c| walk(&c.shape, &mut n));
    n
}

fn tool(h: &mut Harness<BimApp>, t: Tool) {
    h.state_mut().set_tool(t);
    h.run();
}

/// Each tool in turn, in the view on screen, at points of it (a plan's x and y, or a section's along and up).
fn annotate(h: &mut Harness<BimApp>, view: Id, ceiling: bool, plan: bool, label: &str) {
    // A detail line.
    let before = ids(h, "line");
    tool(h, Tool::DetailLine(Vec::new()));
    click(h, P2(1000.0, 1000.0));
    click(h, P2(3000.0, 1000.0));
    key(h, Key::Escape);
    key(h, Key::Escape);
    in_view(h, made(h, "line", &before), view, ceiling, &format!("{label}: detail line"));
    // A note.
    let before = ids(h, "text");
    tool(h, Tool::Text);
    click(h, P2(5000.0, 1500.0));
    h.event(Event::Text("N".into()));
    h.run();
    key(h, Key::Enter);
    key(h, Key::Escape);
    in_view(h, made(h, "text", &before), view, ceiling, &format!("{label}: text"));
    // A filled region.
    let before = ids(h, "region");
    shortcut(h, "FR");
    press(h, "Rectangle");
    click(h, P2(5000.0, 2000.0));
    click(h, P2(6000.0, 2500.0));
    press(h, "Finish Edit Mode");
    key(h, Key::Escape);
    in_view(h, made(h, "region", &before), view, ceiling, &format!("{label}: filled region"));
    // A spot elevation.
    let before = ids(h, "spot");
    tool(h, Tool::Spot);
    click(h, P2(6500.0, 4500.0));
    key(h, Key::Escape);
    in_view(h, made(h, "spot", &before), view, ceiling, &format!("{label}: spot elevation"));
    if plan {
        // A dimension between the south and north walls, placed off the floor (a click on it would take it as a reference);
        // a tag on the column.
        let before = ids(h, "dimension");
        tool(h, Tool::Dimension(DimMode::Aligned, Vec::new()));
        // The walls' outer halves: the floor's edge lies on their centre lines.
        click(h, P2(4000.0, -60.0));
        click(h, P2(4000.0, 6060.0));
        click(h, P2(10000.0, 3000.0));
        key(h, Key::Escape);
        in_view(h, made(h, "dimension", &before), view, ceiling, &format!("{label}: dimension"));
        let before = ids(h, "tag");
        tool(h, Tool::Tag);
        click(h, P2(2000.0, 3000.0));
        key(h, Key::Escape);
        in_view(h, made(h, "tag", &before), view, ceiling, &format!("{label}: tag"));
    } else {
        // A dimension from the floor's top (in the section; in the elevation, Level 1's line) up to Level 2's line.
        let before = ids(h, "dimension");
        tool(h, Tool::Dimension(DimMode::Aligned, Vec::new()));
        let top = h.state().session.model.levels()[1].1.elevation;
        click(h, P2(5000.0, 0.0));
        click(h, P2(5000.0, top));
        click(h, P2(9000.0, top / 2.0));
        key(h, Key::Escape);
        in_view(h, made(h, "dimension", &before), view, ceiling, &format!("{label}: dimension"));
        // A tag on the south wall, which both see (issue 894): its head where the click is, as Revit's.
        let before = ids(h, "tag");
        tool(h, Tool::Tag);
        // Its own prompt, not the plans-only one.
        let prompt = h.state().prompt();
        assert!(prompt.contains("tag it here") && !prompt.contains("plan views"), "{label}: {prompt}");
        // Over the wall, the tag a click would place is sketched there; over empty paper, nothing is.
        h.hover_at(h.state().screen(P2(2000.0, 1500.0)));
        h.run();
        let over = sketched(h);
        h.hover_at(h.state().screen(P2(2000.0, 9000.0)));
        h.run();
        assert!(over > sketched(h), "{label}: a preview over the wall");
        click(h, P2(2000.0, 1500.0));
        key(h, Key::Escape);
        let tag = made(h, "tag", &before);
        in_view(h, tag, view, ceiling, &format!("{label}: tag"));
        let m = &h.state().session.model;
        let Some(Element::Tag(t)) = m.elements.get(tag) else { panic!("{label}: {tag} is no tag") };
        let head = m.tag_head(t).map(|(_, head)| head).unwrap_or_else(|| panic!("{label}: the tag points nowhere"));
        assert!(head.dist(P2(2000.0, 1500.0)) < 50.0, "{label}: the tag's head {head:?} is where the click was");
    }
}

#[test]
fn every_annotation_tool_makes_its_annotation_in_the_view_it_is_used_in() {
    let mut h = app(ROOM);
    let level = h.state().session.model.levels()[0].0;
    let copy = h.state_mut().run("duplicate_view", json!({"view": level})).and_then(|r| r["id"].as_u64()).unwrap_or_default();
    let (across, south) = (ids(&h, "section")[0], ids(&h, "elevation")[0]);
    let views = [
        (Sheet::Plan(level), level, false, true, "Level 1"),
        (Sheet::Plan(copy), copy, false, true, "Level 1 Copy 1"),
        (Sheet::Ceiling(level), level, true, true, "Level 1 ceiling plan"),
        (Sheet::Ceiling(copy), copy, true, true, "Level 1 Copy 1 ceiling plan"),
        (Sheet::Section(across), across, false, false, "section"),
        (Sheet::Section(south), south, false, false, "elevation"),
    ];
    for (sheet, view, ceiling, plan, label) in views {
        h.state_mut().open_sheet(sheet);
        h.run();
        annotate(&mut h, view, ceiling, plan, label);
    }
}

#[test]
fn a_click_on_a_wall_a_shallow_section_cuts_tags_it_where_the_click_is() {
    let mut h = app(r#"wall {"points": [[2000, -1000], [2000, 6000]], "height": 3000}
section {"name": "Cut", "start": [0, 0], "end": [4000, 0], "depth": 50}
crop {"view": "Cut", "region": [[0, 0], [4000, 1200]]}"#);
    let cut = ids(&h, "section")[0];
    h.state_mut().open_sheet(Sheet::Section(cut));
    h.run();
    let before = ids(&h, "tag");
    tool(&mut h, Tool::Tag);
    click(&mut h, P2(2000.0, 900.0));
    let tag = made(&h, "tag", &before);
    let m = &h.state().session.model;
    let Some(Element::Tag(t)) = m.elements.get(tag) else { panic!("{tag} is no tag: {}", h.state().status.text) };
    let head = m.tag_head(t).map(|(_, head)| head).unwrap_or_else(|| panic!("the tag points nowhere"));
    assert!(head.dist(P2(2000.0, 900.0)) < 50.0, "the tag's head {head:?} is where the click was");
}

#[test]
fn a_detail_line_a_note_and_a_tag_in_a_callout_of_a_plan_are_the_callouts() {
    let mut h = app(ROOM);
    let level = h.state().session.model.levels()[0].0;
    h.state_mut().run("detail_view", json!({"parent": level, "region": [[1000, 2000], [3000, 4000]]}));
    let callout = *ids(&h, "detail").first().unwrap_or_else(|| panic!("a callout: {}", h.state().status.text));
    h.state_mut().open_sheet(Sheet::Plan(callout));
    h.run();
    let before = ids(&h, "line");
    tool(&mut h, Tool::DetailLine(Vec::new()));
    click(&mut h, P2(1200.0, 2200.0));
    click(&mut h, P2(2800.0, 2200.0));
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    in_view(&h, made(&h, "line", &before), callout, false, "callout: detail line");
    let before = ids(&h, "text");
    tool(&mut h, Tool::Text);
    click(&mut h, P2(1500.0, 3700.0));
    h.event(Event::Text("N".into()));
    h.run();
    key(&mut h, Key::Enter);
    key(&mut h, Key::Escape);
    in_view(&h, made(&h, "text", &before), callout, false, "callout: text");
    let before = ids(&h, "tag");
    tool(&mut h, Tool::Tag);
    click(&mut h, P2(2000.0, 3000.0));
    key(&mut h, Key::Escape);
    in_view(&h, made(&h, "tag", &before), callout, false, "callout: tag");
}

#[test]
fn the_type_elevation_button_places_one_doors_elevation_in_a_drafting_view() {
    let mut h = app("");
    let view = h.state_mut().run("drafting_view", json!({"name": "Scheme", "scale": 1})).and_then(|r| r["id"].as_u64()).unwrap_or_default();
    h.state_mut().open_sheet(Sheet::Drafting(view));
    h.run();
    press(&mut h, "Annotate");
    press_in_panel(&mut h, "Text", "Type Elevation");
    assert_eq!(h.state().tool, Tool::GraphicLegend);
    h.state_mut().place_graphic_legend_in_view(view, P2(100.0, 200.0));
    h.run();
    let legend = h
        .state()
        .session
        .model
        .elements
        .values()
        .find_map(|e| match e {
            Element::GraphicLegend(g) => Some(g),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no graphic legend placed: {}", h.state().status.text));
    assert_eq!(legend.category, "door");
    assert_eq!((legend.at.0, legend.at.1), (100.0, 200.0));
    assert!(matches!(h.state().session.model.elements.get(h.state().selection[0]), Some(Element::GraphicLegend(_))));
    assert_eq!(h.state().tool, Tool::Modify);
    assert!(h.state().table_edit.is_none(), "it is an elevation scheme, not a table");
}

#[test]
fn type_elevation_is_grey_outside_a_drafting_view_and_says_how_to_make_one() {
    let mut h = app(ROOM);
    press(&mut h, "Annotate");
    if h.query_by_label("Type Elevation").is_none() {
        press(&mut h, "Text ▾");
    }
    let button = h.get_by_label("Type Elevation");
    assert!(button.accesskit_node().is_disabled(), "a plan can't take one");
    let at = button.rect().center();
    h.hover_at(at);
    h.run_steps(8);
    assert!(h.query_by_label_contains("View > Create > Drafting View").is_some(), "its tip says how to make a drafting view");
    // Left on while another view opens, a click there says the same, never that it works in a plan.
    let across = ids(&h, "section")[0];
    for sheet in [Sheet::View3D, Sheet::Section(across)] {
        h.state_mut().open_sheet(sheet);
        h.run();
        tool(&mut h, Tool::GraphicLegend);
        let at = h.ctx.content_rect().center();
        h.hover_at(at);
        h.run();
        for pressed in [true, false] {
            h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        }
        h.run();
        let status = &h.state().status;
        assert!(status.error && status.text.contains("in a drafting view"), "{sheet:?}: {}", status.text);
    }
}

#[test]
fn a_section_dimensions_wall_faces_and_a_point_snaps_to_a_corner_of_what_is_under_the_cursor() {
    let mut h = app(ROOM);
    let across = ids(&h, "section")[0];
    h.state_mut().open_sheet(Sheet::Section(across));
    h.run();
    // The south wall's faces, square to the section: 100 mm either side of 2000 along.
    tool(&mut h, Tool::Dimension(DimMode::Aligned, Vec::new()));
    click(&mut h, P2(1900.0, 1500.0));
    click(&mut h, P2(2100.0, 1500.0));
    click(&mut h, P2(2000.0, 3500.0));
    let ds = ids(&h, "dimension");
    assert_eq!(ds.len(), 1, "{}", h.state().status.text);
    let thickness = h.state().session.model.wall(ids(&h, "wall")[0]).map(|w| h.state().session.model.thickness(w)).unwrap_or_default();
    assert_eq!(field(&h, ds[0], "values"), json!([thickness]));
    // A detail line from inside the south wall, near its outer face at its base, lands on that corner.
    key(&mut h, Key::Escape);
    tool(&mut h, Tool::DetailLine(Vec::new()));
    click(&mut h, P2(1903.0, 4.0));
    click(&mut h, P2(1000.0, -1000.0));
    key(&mut h, Key::Escape);
    let line = ids(&h, "line")[0];
    let start = match h.state().session.model.elements.get(line) {
        Some(Element::DetailLine(l)) => l.curve.start(),
        _ => P2(f64::NAN, f64::NAN),
    };
    assert!(start.dist(P2(1900.0, 0.0)) < 0.01, "on the wall's outer face at its base: {start:?}");
}

/// The table editor's own Apply, drawn after Properties' button of the same name.
fn apply_table(h: &mut Harness<BimApp>) {
    h.get_all_by_label("Apply").last().unwrap().click();
    h.run();
    assert!(h.state().table_edit.is_none(), "applied: {}", h.state().status.text);
}

#[test]
fn a_piece_of_wall_is_ticked_in_a_graphic_schedules_editor() {
    let mut h = app("");
    let id = h.state_mut().run("graphic_schedule", json!({"category": "door"})).and_then(|r| r["id"].as_u64()).unwrap_or_default();
    let around = |h: &Harness<BimApp>| match h.state().session.model.elements.get(id) {
        Some(Element::Schedule(sc)) => sc.graphic.as_ref().map(|g| g.wall_around),
        _ => None,
    };
    h.state_mut().open_table_editor(id);
    h.run();
    let off = |h: &Harness<BimApp>| h.get_all_by_label("Wall on each side:").all(|n| n.accesskit_node().is_disabled());
    assert!(off(&h), "greyed out until it is ticked");
    press(&mut h, "Show a piece of wall");
    assert!(!off(&h));
    apply_table(&mut h);
    assert_eq!(around(&h), Some(300.0), "{}", h.state().status.text);
    // Unticked again, there is none.
    h.state_mut().open_table_editor(id);
    h.run();
    press(&mut h, "Show a piece of wall");
    apply_table(&mut h);
    assert_eq!(around(&h), Some(0.0), "{}", h.state().status.text);
}

/// Pictures of the editor with its piece of wall, in light and dark: `BIMCRAFT_SHOTS=dir`, `--ignored`.
#[test]
#[ignore = "writes pictures"]
fn piece_of_wall_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    for (look, theme) in [("light", egui::Theme::Light), ("dark", egui::Theme::Dark)] {
        let mut h = app(r#"units {"length": "ft-in"}"#);
        h.ctx.set_theme(theme);
        let id = h.state_mut().run("graphic_schedule", json!({"category": "window"})).and_then(|r| r["id"].as_u64()).unwrap_or_default();
        h.state_mut().open_table_editor(id);
        h.run();
        press(&mut h, "Show a piece of wall");
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("editor-{look}.png"))).unwrap();
        apply_table(&mut h);
        // On a sheet, plain and then selected, when the wall and the opening must still read apart.
        let sheet = h.state_mut().run("sheet", json!({})).and_then(|r| r["id"].as_u64()).unwrap_or_default();
        let placed = h.state_mut().run("place", json!({"sheet": sheet, "view": id, "at": [150, 60]})).and_then(|r| r["id"].as_u64());
        h.state_mut().open_sheet(Sheet::Paper(sheet));
        h.run();
        for (what, pick) in [("sheet", Vec::new()), ("selected", placed.into_iter().collect())] {
            h.state_mut().selection = pick;
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{what}-{look}.png"))).unwrap();
        }
    }
}
