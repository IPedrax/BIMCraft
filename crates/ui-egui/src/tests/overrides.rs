//! Graphic overrides copied from an element and pasted on others, from Override on the right-click menu.

use super::*;

const COPY: &str = "Copy Graphic Overrides";
const PASTE: &str = "Paste Graphic Overrides";
use crate::overrides::{COPY_VIEW, PASTE_VIEW};

/// The Override list of the right-click menu, over an empty spot of the plan.
fn open_override(h: &mut Harness<BimApp>) {
    let at = h.state().screen(P2(4000.0, 3000.0));
    right_click_at(h, at);
    choose_item(h, "Override");
}

fn off(h: &Harness<BimApp>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

fn colour(h: &Harness<BimApp>, id: Id) -> Option<[u8; 3]> {
    let app = h.state();
    app.graphics_now().elements.get(&app.session.model.guid(id)).and_then(|o| o.projection.color)
}

#[test]
fn an_elements_overrides_are_copied_and_pasted_on_others() {
    let mut h = app(BOX);
    let walls = ids(&h, "wall");
    let red = json!({(walls[0].to_string()): {"projection": {"color": [255, 0, 0]}}});
    h.state_mut().run("graphics", json!({"view": 100000, "elements": red})).unwrap();
    h.state_mut().selection = vec![walls[0]];
    h.run();
    open_override(&mut h);
    assert!(off(&h, PASTE), "nothing copied yet");
    press(&mut h, COPY);
    h.state_mut().selection = vec![walls[1], walls[2]];
    h.run();
    open_override(&mut h);
    assert!(off(&h, COPY), "two elements are selected");
    press(&mut h, PASTE);
    assert_eq!((colour(&h, walls[1]), colour(&h, walls[2]), colour(&h, walls[3])), (Some([255, 0, 0]), Some([255, 0, 0]), None));
    assert!(!h.state().status.error, "{}", h.state().status.text);
}

#[test]
fn they_are_pasted_in_another_view() {
    let mut h = app(BOX);
    let wall = ids(&h, "wall")[0];
    let red = json!({(wall.to_string()): {"projection": {"color": [255, 0, 0]}}});
    h.state_mut().run("graphics", json!({"view": 100000, "elements": red})).unwrap();
    h.state_mut().selection = vec![wall];
    h.state_mut().act(crate::context::Action::CopyOverrides);
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    assert_eq!(colour(&h, wall), None);
    h.state_mut().selection = vec![wall];
    h.state_mut().act(crate::context::Action::PasteOverrides);
    h.run();
    assert_eq!(colour(&h, wall), Some([255, 0, 0]));
}

#[test]
fn a_views_overrides_are_pasted_on_the_views_picked_in_the_browser() {
    let mut h = app(BOX);
    h.state_mut().session.execute("level", &json!({"elevation": 3000, "name": "Upper"})).unwrap();
    let wall = ids(&h, "wall")[0];
    let red = json!({(wall.to_string()): {"projection": {"color": [255, 0, 0]}}});
    h.state_mut().run("graphics", json!({"view": 100000, "elements": red})).unwrap();
    h.run_steps(15);
    let menu = |h: &mut Harness<BimApp>, row: &str| {
        planviews::in_browser(h, row).scroll_to_me();
        h.run();
        let at = planviews::in_browser(h, row).rect().center();
        right_click_at(h, at);
    };
    menu(&mut h, "Upper");
    assert!(h.query_by_label(COPY_VIEW).is_none(), "a view that overrides nothing");
    h.key_press(Key::Escape);
    h.run();
    menu(&mut h, "Level 1");
    assert!(h.query_by_label(PASTE_VIEW).is_none(), "nothing copied yet");
    press(&mut h, COPY_VIEW);
    menu(&mut h, "Upper");
    press(&mut h, PASTE_VIEW);
    let app = h.state();
    let upper = app.session.model.levels().into_iter().find(|(_, l)| l.name == "Upper").unwrap().0;
    let there = app.graphics_for(upper).elements.get(&app.session.model.guid(wall)).and_then(|o| o.projection.color);
    assert_eq!(there, Some([255, 0, 0]), "{}", app.status.text);
}

#[test]
fn a_views_overrides_go_to_the_3d_view_from_the_canvas_menu() {
    let mut h = app(BOX);
    let wall = ids(&h, "wall")[0];
    let red = json!({(wall.to_string()): {"projection": {"color": [255, 0, 0]}}});
    h.state_mut().run("graphics", json!({"view": 100000, "elements": red})).unwrap();
    h.run();
    let at = h.state().screen(P2(4000.0, 3000.0));
    right_click_at(&mut h, at);
    assert!(off(&h, PASTE_VIEW), "nothing copied yet");
    press(&mut h, COPY_VIEW);
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    h.state_mut().act(crate::context::Action::PasteViewOverrides);
    h.run();
    assert_eq!(colour(&h, wall), Some([255, 0, 0]), "{}", h.state().status.text);
}

/// The boxes and menus of these tools, for a person to look at: `BIMCRAFT_SHOTS=dir`.
#[test]
fn view_tools_pictures() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (dark, look) in [(false, "light"), (true, "dark")] {
        let mut h = app(BOX);
        if dark {
            h.ctx.set_theme(egui::Theme::Dark);
        }
        h.run();
        let shot = |h: &mut Harness<BimApp>, what: &str| {
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{what}-{look}.png"))).unwrap();
        };
        h.state_mut().ask_duplicate(Some(100000));
        h.run();
        shot(&mut h, "duplicate");
        press(&mut h, "Cancel");
        h.state_mut().selection = vec![ids(&h, "wall")[0]];
        h.run();
        open_override(&mut h);
        shot(&mut h, "override");
        h.key_press(Key::Escape);
        h.run();
        h.event(Event::Copy);
        h.run();
        let text = h.state().copied.clone().unwrap();
        h.event(Event::Paste(text));
        h.hover_at(h.state().screen(P2(4000.0, 3000.0)));
        h.run();
        shot(&mut h, "paste");
        h.key_press(Key::Escape);
        h.run();
        let walls = ids(&h, "wall");
        let refs = json!([{"id": walls[1]}, {"id": walls[3]}]);
        let dims: Vec<Id> = [-1000.0, -2000.0]
            .map(|y| h.state_mut().run("dimension", json!({"refs": refs, "at": [4000, y]})).unwrap()["id"].as_u64().unwrap())
            .to_vec();
        h.state_mut().selection = dims;
        h.state_mut().raise_context();
        h.run();
        shot(&mut h, "merge");
        h.state_mut().selection = vec![walls[0]];
        h.state_mut().favorite_parameters = [("wall".to_string(), ["Base Offset", "Comments"].map(String::from).into())].into();
        h.set_size(vec2(1280.0, 1400.0));
        h.run();
        shot(&mut h, "favorites");
        press(&mut h, "Favorite Parameters");
        shot(&mut h, "favorites-picking");
        press(&mut h, "Favorite Parameters");
        h.set_size(vec2(1280.0, 800.0));
        h.state_mut().settings_page = Some(crate::settings::Page::Function);
        h.run();
        shot(&mut h, "function");
        press(&mut h, "Close");
        press(&mut h, "Manage");
        h.state_mut().selection_history = true;
        h.run();
        shot(&mut h, "history");
        press(&mut h, "Close");
    }
}
