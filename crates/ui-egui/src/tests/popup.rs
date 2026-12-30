//! Dialog title bars move the whole window; their close buttons discard drafts and their footers stay in reach.
use super::*;

fn area<State>(h: &Harness<State>, id: &str) -> egui::Rect {
    h.ctx.memory(|m| m.area_rect(egui::Id::unique(id))).expect("open dialog")
}

/// Visible rectangles that reach a dialog's outer corners. The frame stroke can leave a one-point inset.
pub(super) fn corner_rects(shapes: &[egui::epaint::ClippedShape], bounds: egui::Rect) -> Vec<&egui::epaint::RectShape> {
    fn append<'a>(shape: &'a egui::Shape, bounds: egui::Rect, found: &mut Vec<&'a egui::epaint::RectShape>) {
        match shape {
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    append(shape, bounds, found);
                }
            }
            egui::Shape::Rect(rect)
                if (rect.fill != egui::Color32::TRANSPARENT || !rect.stroke.is_empty())
                    && (rect.rect.left() - bounds.left()).abs() < 2.0
                    && (rect.rect.right() - bounds.right()).abs() < 2.0
                    && ((rect.rect.top() - bounds.top()).abs() < 2.0 || (rect.rect.bottom() - bounds.bottom()).abs() < 2.0) =>
            {
                found.push(rect);
            }
            _ => {}
        }
    }

    let mut found = Vec::new();
    for shape in shapes {
        append(&shape.shape, bounds, &mut found);
    }
    found
}

#[test]
fn embedded_type_properties_keeps_its_rounded_corners() {
    let mut h = app_tall(BOX);
    h.state_mut().selection = vec![ids(&h, "wall")[0]];
    h.state_mut().edit_type();
    h.run();
    let bounds = area(&h, "type-properties");
    let chrome = corner_rects(&h.output().shapes, bounds);
    assert_eq!(chrome.len(), 1, "{chrome:?}");
    let frame = chrome[0];
    assert_eq!(frame.corner_radius, egui::CornerRadius::same(crate::style::WINDOW_RADIUS));
    assert_eq!(frame.fill, crate::style::pal().surface);
    assert!(!frame.stroke.is_empty());
}

fn action(h: &Harness<BimApp>, id: &str, label: &str) -> egui::Rect {
    let r = area(h, id);
    h.get_all_by_role_and_label(Role::Button, label)
        .map(|n| n.rect())
        .find(|button| r.contains_rect(*button) && button.center().x > r.center().x)
        .unwrap_or_else(|| panic!("{label} is not in the dialog {r:?}"))
}

fn close(h: &mut Harness<BimApp>, id: &str) {
    let r = area(h, id);
    // By its name too: a ribbon tab behind the dialog, or a field under the title, may reach into the corner.
    let button = h
        .get_all_by_role_and_label(Role::Button, "Close dialog")
        .find(|n| r.contains_rect(n.rect()) && n.rect().center().x > r.right() - 70.0 && n.rect().center().y < r.top() + 70.0)
        .expect("corner close button");
    button.click();
    h.run();
}

#[test]
fn popup_title_bar_moves_vg_and_its_actions_stay_at_the_bottom_on_every_tab() {
    let mut h = app(BOX);
    shortcut(&mut h, "VG");
    let before = area(&h, "visibility-graphics");
    let title = h.get_by_label("Visibility/Graphics Overrides for Floor Plan: Level 1").rect().center();
    let delta = vec2(65.0, 40.0);
    drag_screen(&mut h, title, title + delta, PointerButton::Primary);
    let moved = area(&h, "visibility-graphics");
    assert!((moved.min - before.min - delta).length() < 2.0, "{before:?} -> {moved:?}");
    for tab in ["Model Categories", "Annotation Categories", "Imported Categories", "Filters", "Design Options"] {
        press(&mut h, tab);
        let r = area(&h, "visibility-graphics");
        for label in ["OK", "Cancel", "Apply"] {
            let button = action(&h, "visibility-graphics", label);
            assert!(r.contains_rect(button));
            assert!(r.bottom() - button.bottom() < 25.0, "{tab}: {label}: {button:?} in {r:?}");
        }
    }
    close(&mut h, "visibility-graphics");
    assert!(h.state().vg_dialog.is_none());
}

#[test]
fn popup_corner_close_discards_type_and_nested_vg_drafts() {
    let mut h = app_tall(BOX);
    let model = h.state().session.model.to_json().unwrap();
    let wall = ids(&h, "wall")[0];
    h.state_mut().selection = vec![wall];
    h.state_mut().edit_type();
    h.run();
    type_role(&mut h, Role::TextInput, "Width", "321");
    close(&mut h, "type-properties");
    assert!(h.state().type_dialog.is_none());
    assert_eq!(h.state().session.model.to_json().unwrap(), model);
    shortcut(&mut h, "VG");
    pick(&mut h, Role::CheckBox, "Doors");
    pick(&mut h, Role::Button, "Floors: Transparency");
    close(&mut h, "vg-cell");
    assert!(h.state().vg_dialog.is_some());
    assert!(h.query_by_label("Surface Transparency").is_none());
    close(&mut h, "visibility-graphics");
    assert!(h.state().vg_dialog.is_none());
    assert_eq!(h.state().session.model.to_json().unwrap(), model);
}

#[test]
fn popup_actions_and_close_stay_visible_in_a_short_window_even_with_a_type_error() {
    let mut h = app(BOX);
    h.set_size(vec2(1000.0, 400.0));
    shortcut(&mut h, "VG");
    let screen = h.ctx.content_rect();
    for label in ["OK", "Cancel", "Apply"] {
        assert!(screen.contains_rect(action(&h, "visibility-graphics", label)));
    }
    assert!(screen.contains_rect(area(&h, "visibility-graphics")));
    close(&mut h, "visibility-graphics");
    let wall = ids(&h, "wall")[0];
    h.state_mut().selection = vec![wall];
    h.state_mut().edit_type();
    h.run();
    type_role(&mut h, Role::TextInput, "Width", "invalid");
    let apply = action(&h, "type-properties", "Apply").center();
    click_at(&mut h, apply);
    assert!(h.state().type_dialog.is_some());
    for label in ["OK", "Cancel", "Apply"] {
        assert!(screen.contains_rect(action(&h, "type-properties", label)));
    }
    assert!(screen.contains_rect(area(&h, "type-properties")));
    close(&mut h, "type-properties");
    assert!(h.state().type_dialog.is_none());
}

#[test]
fn a_click_beside_an_open_dialog_leaves_it_open_and_only_its_buttons_and_corner_close_it() {
    let mut h = app(BOX);
    shortcut(&mut h, "VG");
    let r = area(&h, "visibility-graphics");
    // Beside the dialog, on the dimmed window behind it, left of it and right of it.
    for pos in [pos2(r.left() - 20.0, r.center().y), pos2(r.right() + 20.0, r.center().y)] {
        click_at(&mut h, pos);
        assert!(h.state().vg_dialog.is_some(), "a click at {pos:?} closed it");
    }
    press(&mut h, "Cancel");
    assert!(h.state().vg_dialog.is_none());
}

/// The family `Box` open as a document, `w` by `h`.
fn family_box(w: f32, height: f32) -> Harness<'static, BimApp> {
    let mut h = app(
        r#"family {"name": "Box", "category": "furniture", "parameters": [{"name": "Width", "value": 1000}], "types": {"A": {}}, "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", 1000], [0, 1000]], "to": 500}]}"#,
    );
    h.set_size(vec2(w, height));
    h.state_mut().edit_family("Box");
    h.run();
    h
}

/// The open dialog `id`'s height over `frames` frames, each frame's.
fn heights(h: &mut Harness<BimApp>, id: egui::Id, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|_| {
            h.step();
            h.ctx.memory(|m| m.area_rect(id)).expect("open dialog").height()
        })
        .collect()
}

fn family_dialog(h: &mut Harness<BimApp>, which: crate::editor::DocDialog) -> egui::Id {
    h.state_mut().active_family_mut().unwrap().dialog = Some(which);
    egui::Id::unique(("family-dialog", which as u8))
}

/// The widget named `label` furthest right: the dialog's, over the Properties palette's on the left.
fn right(h: &Harness<BimApp>, label: &str) -> egui::Rect {
    h.get_all_by_label(label).map(|n| n.rect()).max_by(|a, b| a.center().x.total_cmp(&b.center().x)).unwrap()
}

/// Whether the dialog's height settles at once (from the frame after its sizing pass) and stays.
fn settles(h: &mut Harness<BimApp>, id: egui::Id) -> f32 {
    let seen = heights(h, id, 6);
    assert!(seen[1..].windows(2).all(|w| (w[0] - w[1]).abs() < 0.5), "it keeps its size: {seen:?}");
    seen[5]
}

#[test]
fn family_dialogs_are_as_tall_as_what_they_hold_and_stay_so() {
    use crate::editor::DocDialog;
    // Each dialog's last widget before its buttons.
    for (which, last) in [(DocDialog::Category, "Default Elevation"), (DocDialog::Types, "Descending")] {
        let mut h = family_box(1600.0, 1000.0);
        let id = family_dialog(&mut h, which);
        let height = settles(&mut h, id);
        let r = h.ctx.memory(|m| m.area_rect(id)).unwrap();
        let (end, ok) = (right(&h, last), right(&h, "OK"));
        assert!(ok.top() - end.bottom() < 40.0, "{which:?}: no blank band over the buttons: {end:?} then {ok:?}");
        assert!(r.bottom() - ok.bottom() < 25.0, "{which:?}: the buttons at its bottom: {ok:?} in {r:?}");
        assert!(height < 1000.0 - 100.0, "{which:?}: well short of the window: {height}");
    }
}

#[test]
fn a_dialog_shrinks_again_when_what_it_holds_does() {
    let mut h = family_box(1600.0, 1000.0);
    let id = family_dialog(&mut h, crate::editor::DocDialog::Category);
    let base = settles(&mut h, id);
    // Room Calculation Point's three rows come and go.
    let tick = |h: &mut Harness<BimApp>| {
        let at = right(h, "Room Calculation Point").center();
        h.get_all_by_label("Room Calculation Point").find(|n| n.rect().center() == at).unwrap().click();
        h.run();
    };
    tick(&mut h);
    let taller = settles(&mut h, id);
    assert!(taller > base + 50.0, "{base} -> {taller}");
    tick(&mut h);
    assert!((settles(&mut h, id) - base).abs() < 1.0, "back to its height");
    // A filter narrowing the category list to one.
    let at = right(&h, "Filter").center();
    h.get_all_by_label("Filter").find(|n| n.rect().center() == at).unwrap().focus();
    h.run();
    h.get_all_by_label("Filter").find(|n| n.rect().center() == at).unwrap().type_text("door");
    h.run();
    let narrowed = settles(&mut h, id);
    assert!(narrowed < base - 60.0, "{base} -> {narrowed}");
}

#[test]
fn a_long_dialog_is_capped_at_the_window_and_scrolls_with_its_buttons_in_reach() {
    let mut h = family_box(1400.0, 480.0);
    let id = family_dialog(&mut h, crate::editor::DocDialog::Category);
    let height = settles(&mut h, id);
    let r = h.ctx.memory(|m| m.area_rect(id)).unwrap();
    assert!(height <= 480.0 - 8.0 && r.top() >= 4.0 && r.bottom() <= 476.0, "within the window, a margin round it: {r:?}");
    let ok = right(&h, "OK");
    assert!(r.contains_rect(ok) && ok.bottom() <= 480.0, "its buttons in reach: {ok:?} in {r:?}");
    assert!(right(&h, "Default Elevation").top() > ok.top(), "the rest of the form is below, scrolled to");
}

#[test]
fn every_dialog_keeps_its_size_from_frame_to_frame_with_its_buttons_at_the_bottom() {
    use crate::editor::DocDialog;
    let check = |h: &mut Harness<BimApp>, id: egui::Id, name: &str| {
        settles(h, id);
        let r = h.ctx.memory(|m| m.area_rect(id)).unwrap();
        let bottom =
            h.get_all_by_role(Role::Button).map(|n| n.rect()).filter(|b| r.contains_rect(*b)).map(|b| b.bottom()).fold(0.0, f32::max);
        assert!(r.bottom() - bottom < 25.0, "{name}: buttons at the bottom of {r:?}, lowest at {bottom}");
    };
    let mut h = app(BOX);
    shortcut(&mut h, "VG");
    check(&mut h, egui::Id::unique("visibility-graphics"), "Visibility/Graphics");
    let mut h = app(BOX);
    let wall = ids(&h, "wall")[0];
    h.state_mut().selection = vec![wall];
    h.state_mut().edit_type();
    h.run();
    check(&mut h, egui::Id::unique("type-properties"), "Type Properties");
    for which in [DocDialog::Category, DocDialog::Types] {
        let mut h = family_box(1600.0, 1000.0);
        let id = family_dialog(&mut h, which);
        check(&mut h, id, &format!("{which:?}"));
    }
}

/// The gap between a dialog's right edge and its close button, whatever its content's width.
fn corner_gap<State>(h: &Harness<State>, id: &str) -> f32 {
    let r = area(h, id);
    let label = crate::lang::t("Close dialog");
    let button = h.get_all_by_role_and_label(Role::Button, label).find(|n| r.contains_rect(n.rect())).expect("close button");
    r.right() - button.rect().right()
}

#[test]
fn the_close_button_stays_in_the_corner_of_a_dialog_its_content_widens() {
    let gap_of = |content_width| {
        let id = "wide-content";
        let mut h = Harness::builder().with_size([1100.0, 800.0]).with_step_dt(0.25).build_ui(move |ui| {
            crate::popup::Modal::new(egui::Id::unique(id), "Wide Content").width(300.0).show(ui.ctx(), |ui| {
                ui.set_min_width(content_width);
                ui.label("Content");
            });
        });
        h.run();
        (corner_gap(&h, id), area(&h, id).width())
    };
    let (narrow_gap, narrow) = gap_of(300.0);
    let (wide_gap, wide) = gap_of(500.0);
    assert!(wide > narrow + 10.0, "the content widened the dialog: {wide}, {narrow}");
    assert!((narrow_gap - wide_gap).abs() < 1.0, "the close button kept its gap: {narrow_gap}, {wide_gap}");
}

#[test]
fn type_properties_has_the_same_width_for_walls_and_floors() {
    let gap_of = |script: &str| {
        let mut h = app(script);
        let floor = ids(&h, "floor");
        h.state_mut().selection = if floor.is_empty() { vec![ids(&h, "wall")[0]] } else { vec![floor[0]] };
        h.state_mut().edit_type();
        h.run();
        (corner_gap(&h, "type-properties"), area(&h, "type-properties").width())
    };
    let (wall_gap, wall_width) = gap_of(BOX);
    let (floor_gap, floor_width) = gap_of(&format!("{BOX}\nfloor {{\"points\": [[0,0],[8000,0],[8000,6000],[0,6000]]}}"));
    assert!((wall_width - floor_width).abs() < 1.0, "wall width {wall_width}, floor width {floor_width}");
    assert!((wall_gap - floor_gap).abs() < 1.0, "wall gap {wall_gap}, floor gap {floor_gap}");
}

/// Compact is the square layout: a dialog drawn in the window is square there, as the cards round it are.
#[test]
fn a_dialog_is_square_in_the_compact_layout() {
    let mut h = app_tall(BOX);
    h.state_mut().compact = true;
    h.state_mut().selection = vec![ids(&h, "wall")[0]];
    h.state_mut().edit_type();
    h.run();
    let bounds = area(&h, "type-properties");
    let chrome = corner_rects(&h.output().shapes, bounds);
    assert_eq!(chrome.len(), 1, "{chrome:?}");
    assert_eq!(chrome[0].corner_radius, egui::CornerRadius::ZERO);
}

/// A dialog in a window of its own on the desktop asks the system for round corners in the Floating layout and for none in
/// Compact: the system rounds it where it can (Windows 11), and nothing is painted that needs a see-through window.
#[test]
fn a_window_of_the_app_s_own_asks_for_round_corners_only_in_the_floating_layout() {
    let mut h = app_tall(BOX);
    h.run();
    let _ = crate::own_window::borderless(egui::ViewportBuilder::default());
    assert!(egui_winit::rounds_borderless());
    h.state_mut().compact = true;
    h.run();
    let _ = crate::own_window::borderless(egui::ViewportBuilder::default());
    assert!(!egui_winit::rounds_borderless());
}
