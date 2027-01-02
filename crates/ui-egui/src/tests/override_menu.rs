//! Override on the right-click menu: Override Instance Layers and Override Graphics.

use super::*;

const LAYERS: &str = "Override Instance Layers";
const SLAB: &str = r#"floor {"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]]}
ceiling {"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]]}
structural_column {"at": [6000, 4000]}"#;

fn disabled(h: &Harness<BimApp>, label: &str) -> bool {
    h.get_all_by(|n| n.label().is_some_and(|x| x.starts_with(label))).last().unwrap().accesskit_node().is_disabled()
}

#[test]
fn override_on_a_wall_opens_its_layers_or_its_graphics() {
    let mut h = app(BOX);
    // Not the palette's any more, and not in need of it.
    click(&mut h, P2(4000.0, 0.0));
    assert!(h.query_by_label_contains("Instance Composition").is_none());
    press(&mut h, "Close Properties");
    let at = h.state().screen(P2(4000.0, 3000.0));
    right_click_at(&mut h, at);
    choose_item(&mut h, "Override");
    choose_item(&mut h, LAYERS);
    assert!(h.query_by_label("Instance Wall Layers").is_some(), "open with Properties closed");
    press(&mut h, "Cancel");
    assert!(h.query_by_label("Instance Wall Layers").is_none());
    right_click_at(&mut h, at);
    choose_item(&mut h, "Override");
    choose_item(&mut h, "Override Graphics");
    assert!(h.state().vg_dialog.is_some());
}

#[test]
fn every_layered_kind_opens_its_own_dialog() {
    let mut h = app(&format!("{BOX}\n{SLAB}"));
    for (kind, title) in
        [("floor", "Instance Floor Layers"), ("ceiling", "Instance Ceiling Layers"), ("structuralcolumn", "Instance Column Layers")]
    {
        h.state_mut().selection = vec![ids(&h, kind)[0]];
        h.state_mut().act(crate::context::Action::OverrideLayers);
        h.run();
        assert!(h.query_by_label(title).is_some(), "{title}");
        press(&mut h, "Cancel");
        assert!(h.query_by_label(title).is_none(), "{title}");
    }
}

#[test]
fn instance_layers_are_greyed_out_where_they_cannot_be_given() {
    let mut h = app(&format!("{BOX}\nroom {{\"point\": [4000, 3000]}}"));
    let (walls, room) = (ids(&h, "wall"), ids(&h, "room")[0]);
    for (selection, off) in [(vec![walls[0]], false), (walls[..2].to_vec(), true), (vec![room], true)] {
        h.state_mut().selection = selection.clone();
        h.run();
        let at = h.state().screen(P2(4000.0, 4500.0));
        right_click_at(&mut h, at);
        choose_item(&mut h, "Override");
        assert_eq!(disabled(&h, LAYERS), off, "{selection:?}");
        key(&mut h, Key::Escape);
        key(&mut h, Key::Escape);
    }
}
