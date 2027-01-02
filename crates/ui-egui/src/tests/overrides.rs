//! Graphic overrides copied from an element and pasted on others, from Override on the right-click menu.

use super::*;

const COPY: &str = "Copy Graphic Overrides";
const PASTE: &str = "Paste Graphic Overrides";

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
    }
}
