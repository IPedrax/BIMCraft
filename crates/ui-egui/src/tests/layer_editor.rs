//! A layered type's Layers in Type Properties: which side is which, each layer dragged by its handle, one put in
//! between two others, the core marked, the total, and the layers drawn to scale beside the table.

use super::*;
use egui_kittest::kittest::{By, NodeT};

/// The starter's exterior wall: brick 100, insulation 50, a block core 140, plaster 10.
const WALL: &str = r#"wall {"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm"}"#;

fn open() -> Harness<'static, BimApp> {
    let mut h = app(WALL);
    click(&mut h, P2(4000.0, 0.0));
    press(&mut h, "Edit Type");
    h
}

/// The layers of the wall's type, as (material, thickness).
fn layers(h: &Harness<BimApp>) -> Vec<(String, f64)> {
    h.state().session.model.types.wall["Exterior - 300mm"].layers.iter().map(|l| (l.material.clone(), l.thickness)).collect()
}

/// The id of the `n`th node of `role` called `label` in Type Properties: the window behind it has buttons of the same names.
macro_rules! nth {
    ($h:expr, $role:expr, $label:expr, $n:expr) => {{
        let dialog = $h.ctx.memory(|m| m.area_rect(egui::Id::unique("type-properties"))).expect("Type Properties is open");
        $h.query_all(By::new().role($role).label($label))
            .filter(|n| dialog.contains(n.rect().center()))
            .nth($n)
            .map(|n| n.accesskit_node().id())
            .unwrap_or_else(|| panic!("no {} {}", $label, $n))
    }};
}

fn press_nth(h: &mut Harness<BimApp>, label: &'static str, n: usize) {
    let id = nth!(h, Role::Button, label, n);
    h.get_by(|n| n.id() == id).click();
    h.run();
}

#[test]
fn a_walls_layers_say_which_side_is_the_exterior_and_which_the_interior() {
    let h = open();
    let exterior = h.get_by_label("Exterior Side").rect();
    let interior = h.get_by_label("Interior Side").rect();
    let rows: Vec<_> = h.query_all(By::new().role(Role::ComboBox).label("Function")).map(|n| n.rect()).collect();
    assert_eq!(rows.len(), 4);
    assert!(exterior.bottom() <= rows[0].top() && rows[3].bottom() <= interior.top(), "{exterior:?} {rows:?} {interior:?}");
    assert!(h.query_by_label("Top Side").is_none());
}

#[test]
fn a_floors_layers_say_top_and_bottom() {
    let mut h = app(BOX);
    tool(&mut h, "Floor");
    press(&mut h, "Walls' Outline");
    press(&mut h, "DRAW");
    press(&mut h, "Finish Edit Mode");
    press(&mut h, "Edit Type");
    let top = h.get_by_label("Top Side").rect();
    let bottom = h.get_by_label("Bottom Side").rect();
    assert!(top.bottom() < bottom.top());
    assert!(h.query_by_label("Exterior Side").is_none());
    assert!(h.query_by_role_and_label(Role::Image, "Layers, drawn to scale").is_some());
}

#[test]
fn a_layer_goes_by_its_cross_and_has_no_arrows() {
    let mut h = open();
    for gone in ["Out", "In", "Up", "Down"] {
        assert_eq!(h.query_all(By::new().role(Role::Button).label(gone)).filter(|n| n.rect().width() < 40.0).count(), 0, "{gone}");
    }
    press_nth(&mut h, "Delete", 0);
    press(&mut h, "OK");
    let now = layers(&h);
    assert_eq!(now.iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["Insulation", "Concrete block", "Plaster"]);
}

#[test]
fn a_row_without_arrows_gives_their_room_to_the_material() {
    let h = open();
    let rect = |role, label: &'static str| {
        let id = nth!(h, role, label, 0);
        h.get_by(|n| n.id() == id).rect()
    };
    let (function, material) = (rect(Role::ComboBox, "Function"), rect(Role::ComboBox, "Material"));
    assert!(material.width() >= function.width() + 20.0 && material.width() >= 170.0, "{material:?} {function:?}");
}

#[test]
fn framing_has_a_worded_button_beside_a_shorter_picker() {
    let h = open();
    let id = nth!(h, Role::Button, "Edit Framing Type", 0);
    let edit = h.get_by(|n| n.id() == id).rect();
    assert!(edit.width() > 100.0, "a worded button, not a square: {edit:?}");
}

#[test]
fn a_layer_is_put_in_between_two_others() {
    let mut h = open();
    // A place before each layer and one after the last.
    assert_eq!(h.query_all(By::new().role(Role::Button).label("Insert Layer Here")).count(), 5);
    press_nth(&mut h, "Insert Layer Here", 2);
    press(&mut h, "OK");
    let now = layers(&h);
    assert_eq!(now.len(), 5);
    assert_eq!((now[1].0.as_str(), now[2].0.as_str(), now[3].0.as_str()), ("Insulation", "", "Concrete block"));
}

#[test]
fn a_click_on_the_edge_of_a_rows_box_or_between_two_rows_buttons_puts_no_layer_in() {
    let mut h = open();
    let rect = |h: &Harness<BimApp>, role, label: &'static str, n| {
        let id = nth!(h, role, label, n);
        h.get_by(|n| n.id() == id).rect()
    };
    // The top edge of a Thickness box, and the gap between one row's Down and the next row's Up.
    let thick = rect(&h, Role::TextInput, "Thickness", 1);
    click_at(&mut h, egui::pos2(thick.center().x, thick.top() + 0.5));
    let (above, below) = (rect(&h, Role::Button, "Delete", 1), rect(&h, Role::Button, "Delete", 2));
    click_at(&mut h, egui::pos2(above.center().x, (above.bottom() + below.top()) / 2.0));
    press(&mut h, "OK");
    assert_eq!(layers(&h).len(), 4, "only the plus takes the click");
}

#[test]
fn a_new_layer_is_half_an_inch_where_the_project_counts_in_inches() {
    let mut h = app(&format!("units {{\"length\": \"ft-in\"}}\n{WALL}"));
    click(&mut h, P2(4000.0, 0.0));
    press(&mut h, "Edit Type");
    press(&mut h, "Insert Layer");
    press(&mut h, "OK");
    let now = layers(&h);
    assert_eq!(now.len(), 5);
    assert!((now[0].1 - 12.7).abs() < 1e-9, "half an inch, which is what it shows: {}", now[0].1);
}

#[test]
fn the_total_and_the_core_stand_beside_the_heading() {
    let h = open();
    let heading = h.get_by_label("Insert Layer").rect();
    for label in ["Total 300 mm", "Core 140 mm"] {
        let r = h.get_by_label(label).rect();
        assert!(heading.y_range().contains(r.center().y), "{label} is on the heading's line");
    }
}

#[test]
fn the_drawing_starts_beside_width_and_the_rows_of_its_group_stand_right_of_it() {
    let h = open();
    let drawing = h.get_by_role_and_label(Role::Image, "Layers, drawn to scale").rect();
    let id = nth!(h, Role::Label, "Width", 0);
    let width = h.get_by(|n| n.id() == id).rect();
    assert!(drawing.top() <= width.top() + 1.0, "the drawing starts at the group's first row: {drawing:?} {width:?}");
    assert!(width.left() >= drawing.right(), "Width stands right of the drawing: {drawing:?} {width:?}");
    let last = nth!(h, Role::Button, "Delete", 3);
    assert!(drawing.bottom() >= h.get_by(|n| n.id() == last).rect().bottom(), "and runs down past the last layer");
}

#[test]
fn the_whole_drawing_stays_in_sight_where_the_rows_run_past_the_dialog() {
    // Seven layers in the usual window: more rows than the dialog shows at once.
    let mut h = open();
    for _ in 0..3 {
        press(&mut h, "Insert Layer");
    }
    let dialog = h.ctx.memory(|m| m.area_rect(egui::Id::unique("type-properties"))).expect("Type Properties is open");
    let drawing = h.get_by_role_and_label(Role::Image, "Layers, drawn to scale").rect();
    let ok = h.get_by_label("OK").rect();
    assert!(dialog.contains_rect(drawing), "inside the dialog: {drawing:?} in {dialog:?}");
    assert!(drawing.bottom() <= ok.top(), "and over its buttons, the interior's end with it: {drawing:?} {ok:?}");
    assert!(drawing.height() > 150.0, "still a drawing to read: {drawing:?}");
}

#[test]
fn a_layer_is_dragged_by_its_handle_to_where_it_is_dropped() {
    let mut h = open();
    let handle = |h: &Harness<BimApp>, n| {
        let id = nth!(h, Role::Button, "Drag to Reorder", n);
        h.get_by(|n| n.id() == id).rect().center()
    };
    // The brick, dropped under the block core's middle: it stands between the core and the plaster.
    let (from, core, plaster) = (handle(&h, 0), handle(&h, 2), handle(&h, 3));
    drag_screen(&mut h, from, core + (plaster - core) * 0.4, PointerButton::Primary);
    press(&mut h, "OK");
    let now = layers(&h);
    assert_eq!(now.iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["Insulation", "Concrete block", "Brick", "Plaster"]);
}

#[test]
fn the_layers_say_their_total_and_their_core_and_follow_what_is_typed() {
    let mut h = open();
    assert!(h.query_by_label("Total 300 mm").is_some() && h.query_by_label("Core 140 mm").is_some());
    let thick = nth!(h, Role::TextInput, "Thickness", 0);
    h.get_by(|n| n.id() == thick).focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by(|n| n.id() == thick).type_text("90");
    h.run();
    assert!(h.query_by_label("Total 290 mm").is_some(), "the total follows the typing, before Apply");
}

#[test]
fn feet_and_inches_show_the_total_in_millimetres_too() {
    let mut h = app(&format!("units {{\"length\": \"ft-in\"}}\n{WALL}"));
    click(&mut h, P2(4000.0, 0.0));
    press(&mut h, "Edit Type");
    assert!(h.query_by_label("300 mm").is_some(), "the millimetres beside the total");
}

#[test]
fn framed_is_offered_on_a_structure_layer_alone() {
    let h = open();
    assert_eq!(h.query_all(By::new().role(Role::CheckBox).label("Framed")).count(), 1);
}

#[test]
fn the_layers_are_drawn_to_scale_beside_their_table_and_the_dialog_is_wider_for_it() {
    let h = open();
    let drawing = h.get_by_role_and_label(Role::Image, "Layers, drawn to scale").rect();
    let first = h.query_all(By::new().role(Role::ComboBox).label("Function")).next().unwrap().rect();
    assert!(drawing.right() <= first.left() && drawing.width() >= 80.0, "{drawing:?} {first:?}");
    let dialog = h.ctx.memory(|m| m.area_rect(egui::Id::unique("type-properties"))).unwrap();
    assert!(dialog.width() >= crate::typeprops::WIDTH + crate::typeprops::SECTION, "{dialog:?}");
}

#[test]
fn the_drawing_gives_each_layer_its_share_and_brackets_the_core() {
    use crate::layer_section::{Function, stack};
    let s = stack(&[(Function::Finish, 100.0), (Function::Thermal, 50.0), (Function::Structure, 140.0), (Function::Finish, 10.0)], 300.0);
    let heights: Vec<f32> = s.bands.iter().map(|b| b.1 - b.0).collect();
    assert_eq!(heights, [100.0, 50.0, 140.0, 10.0]);
    assert_eq!((s.bands[0].0, s.bands[3].1), (0.0, 300.0));
    assert_eq!(s.core, Some((150.0, 290.0)));
    assert_eq!((s.total, s.core_thickness), (300.0, Some(140.0)));
    // Two structure layers with another between: the core runs from the first to the last.
    let s = stack(&[(Function::Structure, 90.0), (Function::Thermal, 20.0), (Function::Structure, 90.0)], 100.0);
    assert_eq!(s.core, Some((0.0, 100.0)));
    // No structure, no core; nothing typed yet, nothing drawn, and nothing divided by zero.
    assert_eq!(stack(&[(Function::Finish, 10.0)], 50.0).core, None);
    let empty = stack(&[(Function::Finish, 0.0), (Function::Finish, f64::NAN)], 50.0);
    assert!(empty.bands.iter().all(|b| b.0.is_finite() && b.1.is_finite()) && empty.total == 0.0);
    // A layer too thin to see at this size still gets a line of its own.
    let thin = stack(&[(Function::Structure, 1000.0), (Function::Membrane, 0.5)], 100.0);
    assert!(thin.bands[1].1 - thin.bands[1].0 >= 1.5 && (thin.bands[1].1 - 100.0).abs() < 0.01);
}

/// A wood-framed house wall in feet and inches, in a project that goes by priorities.
const STUD: &str = r#"units {"length": "ft-in"}
material_priorities {"on": true}
type {"category": "wall", "name": "Exterior 2x6", "layers": [{"function": "finish", "material": "Siding", "thickness": 19.05}, {"function": "membrane", "material": "Membrane", "thickness": 1}, {"function": "substrate", "material": "OSB", "thickness": 11.1125}, {"function": "structure", "material": "Wood", "thickness": 139.7}, {"function": "finish", "material": "Gypsum board", "thickness": 12.7}]}
wall {"points": [[0, 0], [8000, 0]], "type": "Exterior 2x6"}"#;

/// Pictures for a look (not a check): `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui layer_editor_shots -- --ignored`.
#[test]
#[ignore]
fn layer_editor_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let profiles = [(crate::style::Profile::Rev, "rev"), (crate::style::Profile::BimCraft, "bimcraft")];
    for ((profile, layout), (look, dark)) in profiles.into_iter().flat_map(|p| [("light", false), ("dark", true)].map(|l| (p, l))) {
        let save = |h: &mut Harness<BimApp>, name: &str| {
            for _ in 0..4 {
                h.run();
            }
            let _ = h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}-{layout}-{look}.png")));
        };
        for (script, name) in [(WALL, "wall"), (STUD, "stud-wall")] {
            let mut h = software::drawn(script, profile, dark, false);
            let wall = ids(&h, "wall")[0];
            h.state_mut().select_and_edit_type(wall);
            save(&mut h, name);
            // The pointer on the core's row: its layer lit in the drawing.
            let row = h.query_all(By::new().role(Role::TextInput).label("Thickness")).nth(2).unwrap().rect();
            h.hover_at(row.right_center() + egui::vec2(12.0, 0.0));
            save(&mut h, &format!("{name}-row-lit"));
            // The pointer between two rows: where a layer would go in.
            let above = h.query_all(By::new().role(Role::Button).label("Insert Layer Here")).nth(1).unwrap().rect();
            h.hover_at(above.center());
            save(&mut h, &format!("{name}-insert"));
        }
        let mut h =
            software::drawn(&format!("{BOX}\nfloor {{\"boundary\": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]}}"), profile, dark, false);
        let floor = ids(&h, "floor")[0];
        h.state_mut().select_and_edit_type(floor);
        save(&mut h, "floor");
    }
}
