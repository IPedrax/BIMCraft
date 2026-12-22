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

#[test]
fn zz_dump_head_height() {
    let Ok(folder) = std::env::var("ZZ_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, dark) in [("light", false), ("dark", true)] {
        let mut h = app(r#"units {"length": "ft-in"}
wall {"points": [[0,0],[7315.2,0],[7315.2,4876.8],[0,4876.8]], "closed": true, "height": 2743.2}
type {"category": "window", "name": "3' x 5'", "width": 914.4, "height": 1524, "sill": 609.6}
window {"wall": 100002, "offset": 1828.8, "type": "3' x 5'", "mark": "A", "sill": 914.4}
window {"wall": 100002, "offset": 5486.4, "type": "3' x 5'", "mark": "B", "sill": 914.4}
door {"wall": 100003, "offset": 2438.4, "mark": "1"}"#);
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.set_size(vec2(1280.0, 800.0));
        h.run();
        let w = ids(&h, "window")[0];
        h.state_mut().selection = vec![w];
        h.run();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("props-{name}.png"))).unwrap();
        let wall = ids(&h, "wall")[0];
        h.state_mut().selection = vec![wall];
        h.run();
        press(&mut h, "Edit Type");
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("type-{name}.png"))).unwrap();
    }
}
