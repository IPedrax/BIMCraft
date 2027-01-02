//! Structure > Truss: two clicks in a plan place a truss on its walls, under the roof over them, with the truss itself drawn
//! before the second; Properties and Type Properties show and change it.
use super::*;

const HOUSE: &str = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true, "height": 2700}
roof {"boundary": [[-500, -500], [8500, -500], [8500, 6500], [-500, 6500]], "slope": 30, "gables": [1, 3], "level": "Level 1", "offset": 2700}"#;

fn truss(h: &Harness<BimApp>, id: Id) -> bimcraft_core::truss::Truss {
    let Some(Element::Truss(t)) = h.state().session.model.elements.get(id) else { panic!("no truss {id}") };
    t.clone()
}

fn with_tool(script: &str) -> Harness<'static, BimApp> {
    let mut h = app(script);
    press(&mut h, "Structure");
    h.get_by_label("Truss").scroll_to_me();
    h.run();
    press(&mut h, "Truss");
    assert_eq!(h.state().tool, Tool::Truss(None), "{}", h.state().status.text);
    h
}

/// [`with_tool`], laying one truss at a time.
fn with_one(script: &str) -> Harness<'static, BimApp> {
    let mut h = with_tool(script);
    lay_out(&mut h, "One Truss");
    h
}

#[test]
fn two_clicks_on_the_walls_place_a_truss_that_takes_its_shape_from_the_roof() {
    let mut h = with_one(HOUSE);
    let wall = h.state().session.model.wall(ids(&h, "wall")[0]).unwrap().clone();
    let half = h.state().session.model.types.wall[&wall.type_name].thickness / 2.0;
    click(&mut h, P2(4000.0, 0.0));
    assert!(matches!(h.state().tool, Tool::Truss(Some(_))));
    // Before the second click the truss is the one it will be: from outside face to outside face, under the roof.
    let m = Arc::clone(&h.state().session.model);
    let level = h.state().plan_level().unwrap();
    let Some(Element::Truss(shown)) = h.state().truss_sketch(&m, level, P2(4000.0, 0.0), P2(4000.0, 6000.0)) else { panic!("a preview") };
    let v = bimcraft_core::render::View { angle: 0.0, scale: 0.1, cx: 4000.0, cy: 3000.0, width: 1200, height: 900 };
    let sketch = bimcraft_core::render::sketch(&m, v, m.next_id, &Element::Truss(shown.clone()));
    assert_eq!(sketch.prims.len(), 3, "it, and a tick at each bearing");
    click(&mut h, P2(4000.0, 6000.0));
    let made = ids(&h, "truss");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    let t = truss(&h, made[0]);
    assert_eq!((t.start, t.end, t.offset, t.attach_top), (shown.start, shown.end, shown.offset, shown.attach_top));
    assert!((t.span() - 6000.0 - 2.0 * half).abs() < 0.1, "{} over walls {half} either side", t.span());
    assert_eq!(t.offset, 2700.0, "it bears on the walls' tops");
    assert_eq!(t.attach_top, h.state().session.model.elements.guid(ids(&h, "roof")[0]));
    // The tool goes on, and Esc steps back a click at a time.
    assert_eq!(h.state().tool, Tool::Truss(None));
    click(&mut h, P2(6000.0, 0.0));
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Truss(None));
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
}

#[test]
fn plies_are_the_options_bars_and_a_truss_with_no_roof_says_it_is_a_plain_gable() {
    let mut h = with_tool(r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true, "height": 2700}"#);
    type_into(&mut h, "Plies:", "many");
    click(&mut h, P2(4000.0, 0.0));
    click(&mut h, P2(4000.0, 6000.0));
    assert!(h.state().status.error && h.state().status.text.contains("Plies"), "{}", h.state().status.text);
    assert!(ids(&h, "truss").is_empty());
    type_into(&mut h, "Plies:", "3");
    click(&mut h, P2(4000.0, 6000.0));
    let made = ids(&h, "truss");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    assert_eq!((truss(&h, made[0]).plies, truss(&h, made[0]).attach_top), (3, None));
    assert!(h.state().status.text.contains("No roof covers"), "{}", h.state().status.text);
}

#[test]
fn a_trusses_properties_and_type_properties_change_it() {
    let mut h = app(&format!("{HOUSE}\ntruss {{\"start\": [4000, 0], \"end\": [4000, 6000], \"on_walls\": true, \"level\": \"Level 1\"}}"));
    let id = ids(&h, "truss")[0];
    h.state_mut().selection = vec![id];
    h.run();
    for shown in ["Span", "Truss Height", "Heel at Start", "Overhang at End"] {
        assert!(h.query_all_by_label(shown).next().is_some(), "Properties shows its {shown}");
    }
    assert_eq!(text_field(&h, "Plies").value().as_deref(), Some("1"));
    type_into(&mut h, "Plies", "2");
    key(&mut h, Key::Enter);
    assert_eq!(truss(&h, id).plies, 2, "{}", h.state().status.text);
    // Its tails are typed, blank for the roof's edge; its height too, once it is under no roof.
    assert_eq!(text_field(&h, "Overhang at End").value().unwrap_or_default(), "", "none was typed");
    type_into(&mut h, "Overhang at End", "250");
    key(&mut h, Key::Enter);
    assert_eq!((truss(&h, id).overhang_start, truss(&h, id).overhang_end), (None, Some(250.0)), "{}", h.state().status.text);
    type_into(&mut h, "Overhang at End", "");
    key(&mut h, Key::Backspace);
    key(&mut h, Key::Enter);
    assert_eq!(truss(&h, id).overhang_end, None, "{}", h.state().status.text);
    h.state_mut().run("modify", json!({"id": id, "attach_top": null}));
    h.run();
    type_into(&mut h, "Truss Height", "1900");
    key(&mut h, Key::Enter);
    assert_eq!(truss(&h, id).height, 1900.0, "{}", h.state().status.text);
    let name = truss(&h, id).type_name;
    let before = h.state().session.model.types.truss[&name].clone();
    press(&mut h, "Edit Type");
    h.get_by_role_and_label(Role::ComboBox, "Truss Family").click();
    h.run();
    press(&mut h, "Howe Truss");
    type_into(&mut h, "Longest Panel", "1200");
    press(&mut h, "OK");
    let now = &h.state().session.model.types.truss[&name];
    assert_eq!((now.family.as_str(), now.panel), ("Howe Truss", 1200.0), "{}", h.state().status.text);
    assert_eq!((&now.top_chord, &now.web), (&before.top_chord, &before.web), "what wasn't typed stays");
    // A family whose webs are drawn once has no panels, and Edit Family opens it with what was typed kept.
    press(&mut h, "Edit Type");
    h.get_by_role_and_label(Role::ComboBox, "Truss Family").click();
    h.run();
    press(&mut h, "Fink Truss");
    assert!(h.query_by_label("Longest Panel").is_none());
    press(&mut h, "Edit Family");
    h.run();
    assert_eq!(h.state().session.model.types.truss[&name].family, "Fink Truss", "{}", h.state().status.text);
    assert_eq!(super::family_views::editor(&h).title(), "Fink Truss", "{}", h.state().status.text);
}

/// Chooses `lay` in the Options Bar of the Truss tool.
fn lay_out(h: &mut Harness<BimApp>, lay: &str) {
    h.get_by_role_and_label(Role::ComboBox, "Lay Out:").click();
    h.run();
    press(h, lay);
}

#[test]
fn along_the_walls_two_clicks_lay_a_row_shown_before_the_second() {
    let mut h = with_tool(HOUSE);
    assert_eq!(h.state().truss_lay, crate::truss_ui::Lay::Walls, "a whole roof of them is what it starts with");
    assert_eq!(h.get_by_label("Spacing:").value().as_deref(), Some("600"), "the usual spacing is in the box");
    type_into(&mut h, "Spacing:", "50");
    click(&mut h, P2(4000.0, 0.0));
    click(&mut h, P2(4000.0, 6000.0));
    assert!(h.state().status.error && h.state().status.text.contains("Spacing"), "{}", h.state().status.text);
    type_into(&mut h, "Spacing:", "500");
    let m = Arc::clone(&h.state().session.model);
    let level = h.state().plan_level().unwrap();
    let Some(Element::Truss(shown)) = h.state().truss_sketch(&m, level, P2(4000.0, 0.0), P2(4000.0, 6000.0)) else { panic!("a preview") };
    click(&mut h, P2(4000.0, 6000.0));
    let made = ids(&h, "truss");
    assert_eq!(made.len(), 1, "one element: {}", h.state().status.text);
    let t = truss(&h, made[0]);
    assert_eq!((t.start, t.end, t.run, t.spacing), (shown.start, shown.end, shown.run, Some(500.0)));
    assert!(h.state().status.text.contains("trusses laid"), "{}", h.state().status.text);
    // Its Properties say how many, how far apart and how far; the spacing is typed.
    key(&mut h, Key::Escape);
    h.state_mut().selection = made.clone();
    h.run();
    for shown in ["Truss Row (1)", "Number of Trusses", "Run Length"] {
        assert!(h.query_all_by_label(shown).next().is_some(), "Properties shows its {shown}");
    }
    type_into(&mut h, "Spacing", "1000");
    key(&mut h, Key::Enter);
    assert_eq!(truss(&h, made[0]).spacing, Some(1000.0), "{}", h.state().status.text);
}

#[test]
fn at_a_spacing_a_third_click_says_how_far_and_the_menu_splits_one_off() {
    let mut h = with_tool(HOUSE);
    lay_out(&mut h, "At a Spacing");
    click(&mut h, P2(6000.0, 0.0));
    click(&mut h, P2(6000.0, 6000.0));
    assert!(matches!(h.state().tool, Tool::TrussRun(_)), "{:?}", h.state().tool);
    assert!(ids(&h, "truss").is_empty());
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Truss(None), "Esc starts it over");
    click(&mut h, P2(6000.0, 0.0));
    click(&mut h, P2(6000.0, 6000.0));
    click(&mut h, P2(3000.0, 3000.0));
    let made = ids(&h, "truss");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    let t = truss(&h, made[0]);
    assert!((t.run.unwrap() - 3000.0).abs() < 60.0 && t.spacing == Some(600.0), "{t:?}");
    assert_eq!(h.state().tool, Tool::Truss(None), "the tool stays");
    key(&mut h, Key::Escape);
    // Right-clicked on its second truss, that one is split off and selected.
    h.state_mut().selection = made.clone();
    h.run();
    let at = h.state().screen(P2(5400.0, 1500.0));
    right_click_at(&mut h, at);
    h.run();
    press(&mut h, "Split Off This Truss");
    let all = ids(&h, "truss");
    assert_eq!(all.len(), 3, "{}", h.state().status.text);
    let one = h.state().selection.clone();
    assert_eq!(one.len(), 1);
    assert!(truss(&h, one[0]).run.is_none() && (truss(&h, one[0]).start.0 - 5400.0).abs() < 1.0, "{:?}", truss(&h, one[0]));
}

/// Screenshots of the tool, for a look (not a check): `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui truss_shots -- --ignored`.
#[test]
#[ignore]
fn truss_shots() {
    use crate::style::Profile::{BimCraft, Rev};
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let script = r#"units {"length": "ft-in"}
wall {"points": [[0,0],[12192,0],[12192,8534.4],[0,8534.4]], "closed": true, "height": 2743.2, "level": "Level 1"}
roof {"boundary": [[-609.6,-609.6],[12801.6,-609.6],[12801.6,9144],[-609.6,9144]], "gables": [1, 3], "slope": 33.69, "level": "Level 1", "offset": 2540}
section {"start": [6500, -1500], "end": [6500, 10000], "name": "Across"}"#;
    for (name, profile, dark) in [("rev-light", Rev, false), ("rev-dark", Rev, true), ("bim-light", BimCraft, false)] {
        let mut h = super::software::drawn(script, profile, dark, false);
        let shot = |h: &mut Harness<BimApp>, what: &str| {
            h.run();
            h.render().unwrap().save(format!("{folder}/{what}--{name}.png")).unwrap();
        };
        h.state_mut().set_tool(Tool::Truss(None));
        shot(&mut h, "1-tool");
        click(&mut h, P2(6096.0, 0.0));
        let at = h.state().screen(P2(6096.0, 8534.4));
        h.hover_at(at);
        shot(&mut h, "2-preview");
        click(&mut h, P2(6096.0, 8534.4));
        shot(&mut h, "3-placed");
        key(&mut h, Key::Escape);
        h.state_mut().selection = ids(&h, "truss");
        shot(&mut h, "4-selected");
        press(&mut h, "Edit Type");
        shot(&mut h, "5-type");
        press(&mut h, "Cancel");
        for x in [2000.0, 4000.0, 8000.0, 10000.0] {
            h.state_mut().run("truss", json!({"start": [x, 0], "end": [x, 8534.4], "on_walls": true, "level": "Level 1"}));
        }
        let section = ids(&h, "section")[0];
        h.state_mut().open_sheet(Sheet::Section(section));
        shot(&mut h, "6-section");
        h.state_mut().selection = ids(&h, "wall");
        shot(&mut h, "6-section-walls");
        h.state_mut().selection = ids(&h, "truss");
        shot(&mut h, "6-section-trusses");
        h.state_mut().open_sheet(Sheet::View3D);
        h.state_mut().run("graphics", json!({"view": "{3D}", "hide": ["roof"]}));
        shot(&mut h, "7-3d");
    }
}

/// Screenshots of a row of them, as [`truss_shots`].
#[test]
#[ignore]
fn truss_run_shots() {
    use crate::style::Profile::{BimCraft, Rev};
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let script = |gables: &str| {
        format!(
            r#"units {{"length": "ft-in"}}
wall {{"points": [[0,0],[12192,0],[12192,8534.4],[0,8534.4]], "closed": true, "height": 2743.2, "level": "Level 1"}}
roof {{"boundary": [[-609.6,-609.6],[12801.6,-609.6],[12801.6,9144],[-609.6,9144]], "gables": {gables}, "slope": 33.69, "level": "Level 1", "offset": 2540}}"#
        )
    };
    for (name, profile, dark) in [("rev-light", Rev, false), ("rev-dark", Rev, true), ("bim-light", BimCraft, false)] {
        for (roof, gables) in [("gable", "[1, 3]"), ("hip", "[]")] {
            let mut h = super::software::drawn(&script(gables), profile, dark, false);
            let shot = |h: &mut Harness<BimApp>, what: &str| {
                h.run();
                h.render().unwrap().save(format!("{folder}/{roof}-{what}--{name}.png")).unwrap();
            };
            h.state_mut().set_tool(Tool::Truss(None));
            h.state_mut().truss_lay = crate::truss_ui::Lay::Walls;
            click(&mut h, P2(6096.0, 0.0));
            let at = h.state().screen(P2(6096.0, 8534.4));
            h.hover_at(at);
            shot(&mut h, "1-preview");
            click(&mut h, P2(6096.0, 8534.4));
            key(&mut h, Key::Escape);
            let id = ids(&h, "truss")[0];
            h.state_mut().run("modify", json!({"id": id, "mark": "T1"}));
            let level = h.state().plan_level().unwrap();
            h.state_mut().run("tag", json!({"ids": [id], "level": level, "span": true}));
            shot(&mut h, "2-callout");
            h.state_mut().selection = vec![id];
            h.run();
            let at = h.state().screen(P2(9144.0, 2000.0));
            right_click_at(&mut h, at);
            shot(&mut h, "3-menu");
            key(&mut h, Key::Escape);
            h.state_mut().selection = Vec::new();
            h.state_mut().open_sheet(Sheet::View3D);
            h.state_mut().run("graphics", json!({"view": "{3D}", "hide": ["roof"]}));
            shot(&mut h, "4-3d");
        }
    }
}
