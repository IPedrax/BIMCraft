//! The controls at the ends of a selected level's line (`levelheads.rs`): the tick boxes, the jog's button and its points,
//! the right-click items and the rows in Properties.

use super::*;
use bimcraft_core::level_heads::{self, End, Jog};

/// A box of walls with a level a floor up and one 200 mm over it, their heads on each other, in a section.
fn house() -> (Harness<'static, BimApp>, Id, Id) {
    let mut h = app(&format!(
        "{BOX}\nmodify {{\"ids\": [\"Level 2\"], \"name\": \"Plate\", \"elevation\": 3000}}\nlevel {{\"elevation\": 3200, \"name\": \"Upper Floor\"}}\nsection {{\"start\": [-500, 3000], \"end\": [8500, 3000]}}"
    )
    .replace("[\"Level 2\"]", &format!("[{}]", second_level())));
    let upper = find(&h, |e| matches!(e, Element::Level(l) if l.name == "Upper Floor"));
    let view = find(&h, |e| matches!(e, Element::Section(_)));
    browse(&mut h, "Section 1");
    (h, view, upper)
}

/// The id a new project gives its second level.
fn second_level() -> Id {
    Session::new().model.levels()[1].0
}

fn select(h: &mut Harness<BimApp>, levels: &[Id]) {
    h.state_mut().selection = levels.to_vec();
    h.run();
}

fn shows(h: &Harness<BimApp>, view: Id, level: Id) -> [bool; 2] {
    End::ALL.map(|end| level_heads::shows(&h.state().session.model, view, level, end))
}

fn jog(h: &Harness<BimApp>, view: Id, level: Id, end: End) -> Option<Jog> {
    level_heads::ends_of(&h.state().session.model, view, level).end(end).jog
}

fn at(h: &Harness<BimApp>, label: &str) -> Pos2 {
    h.get_by_label(label).rect().center()
}

fn click_px(h: &mut Harness<BimApp>, at: Pos2) {
    h.hover_at(at);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run();
}

fn drag_px(h: &mut Harness<BimApp>, from: Pos2, by: egui::Vec2) {
    h.hover_at(from);
    h.run();
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run();
    for k in [0.3, 0.6, 1.0] {
        h.hover_at(from + by * k);
        h.run();
    }
    h.event(Event::PointerButton { pos: from + by, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run();
}

#[test]
fn a_tick_box_at_each_end_shows_or_hides_that_head_in_this_view() {
    let (mut h, view, upper) = house();
    assert!(h.query_by_label("Head at the left of Upper Floor").is_none(), "nothing selected, nothing over the view");
    let line = h.state().screen(P2(4000.0, 3200.0));
    click_px(&mut h, line);
    assert_eq!(h.state().selection, [upper], "one click on its line selects it");
    assert_eq!(shows(&h, view, upper), [false, true]);
    let left = at(&h, "Head at the left of Upper Floor");
    click_px(&mut h, left);
    assert_eq!(shows(&h, view, upper), [true, true]);
    assert_eq!(h.state().selection, [upper], "the box took the click, not the view under it");
    let right = at(&h, "Head at the right of Upper Floor");
    click_px(&mut h, right);
    assert_eq!(shows(&h, view, upper), [true, false]);
    // The box stays at the bare end, and turns it on again.
    let right = at(&h, "Head at the right of Upper Floor");
    click_px(&mut h, right);
    assert_eq!(shows(&h, view, upper), [true, true]);
    press_key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(shows(&h, view, upper), [true, false], "each click is one step to undo");
}

fn press_key(h: &mut Harness<BimApp>, key: Key, modifiers: Modifiers) {
    h.key_press_modifiers(modifiers, key);
    h.run();
}

#[test]
fn close_levels_boxes_are_each_clear_of_the_others_and_turn_on_their_own() {
    let (mut h, view, upper) = house();
    let plate = find(&h, |e| matches!(e, Element::Level(l) if l.name == "Plate"));
    h.state_mut().run("level", json!({"elevation": 3050, "name": "Between"}));
    let between = find(&h, |e| matches!(e, Element::Level(l) if l.name == "Between"));
    select(&mut h, &[upper, plate, between]);
    for side in ["Head at the left of", "Head at the right of", "Jog the right end of"] {
        let boxes = ["Upper Floor", "Plate", "Between"].map(|n| h.get_by_label(&format!("{side} {n}")).rect());
        for (i, a) in boxes.iter().enumerate() {
            assert!(boxes[i + 1..].iter().all(|b| !a.shrink(0.5).intersects(b.shrink(0.5))), "{side}: {boxes:?}");
        }
    }
    let left = at(&h, "Head at the left of Between");
    click_px(&mut h, left);
    assert_eq!([upper, plate, between].map(|l| shows(&h, view, l)[0]), [false, false, true]);
}

#[test]
fn the_button_on_the_line_jogs_the_head_and_two_points_move_it() {
    let (mut h, view, upper) = house();
    select(&mut h, &[upper]);
    let button = at(&h, "Jog the right end of Upper Floor");
    assert!(h.query_by_label("Jog the left end of Upper Floor").is_none(), "no head there to jog");
    click_px(&mut h, button);
    let first = jog(&h, view, upper, End::Right).expect("one click jogs it");
    assert!(first.up > 0.0, "up, away from the level under it: {first:?}");
    assert_eq!(h.state().selection, [upper]);
    let mm = {
        let app = h.state();
        let v = app.canvas.current_view(view).unwrap();
        bimcraft_core::render::annotation(&app.session.model, view, v) * bimcraft_core::sheet::DENSITY as f32
    };
    // The knee takes the head up with it.
    let knee = at(&h, "Where the jog of Upper Floor meets its head");
    drag_px(&mut h, knee, vec2(0.0, -6.0 * mm));
    let second = jog(&h, view, upper, End::Right).unwrap();
    assert!((second.up - first.up - 6.0).abs() < 0.3, "{first:?} to {second:?}");
    assert_eq!(second.bend, first.bend);
    // The bend slides along the line.
    let bend = at(&h, "Where the jog of Upper Floor leaves its line");
    drag_px(&mut h, bend, vec2(-8.0 * mm, 30.0));
    let third = jog(&h, view, upper, End::Right).unwrap();
    assert!((third.bend - second.bend - 8.0).abs() < 0.3, "{second:?} to {third:?}");
    assert_eq!((third.up, third.knee), (second.up, second.knee));
    assert_eq!(field(&h, upper, "elevation"), json!(3200.0), "the level never moves");
    assert_eq!(h.state().selection, [upper], "no selection box, no click under it");
    // Back level with the line, it is gone, and its button is back.
    let knee = at(&h, "Where the jog of Upper Floor meets its head");
    drag_px(&mut h, knee, vec2(0.0, third.up as f32 * mm));
    assert_eq!(jog(&h, view, upper, End::Right), None);
    assert!(h.query_by_label("Jog the right end of Upper Floor").is_some());
}

#[test]
fn a_jogged_ends_extent_grip_is_at_its_head() {
    let (mut h, view, upper) = house();
    h.state_mut().run("modify", json!({"id": upper, "extent": [[0, 0], [8000, 6000]]}));
    h.state_mut().run("level_head", json!({"view": view, "levels": [upper], "end": "right", "jog": {"bend": 12, "knee": 5, "up": 8}}));
    select(&mut h, &[upper]);
    let ends = h.state().cut_levels(upper).unwrap();
    let v = h.state().canvas.current_view(view).unwrap();
    let (_, lift) = h.state().level_lifts(view, upper, ends, &v);
    assert!(lift < -5.0, "{lift}");
    let end = h.state().screen(P2(ends.1, 3200.0)) + vec2(0.0, lift);
    drag_px(&mut h, end, vec2(-40.0, 0.0));
    let east = field(&h, upper, "extent")[1][0].as_f64().unwrap();
    assert!(east < 7900.0, "{east}");
}

#[test]
fn the_right_click_menu_sets_the_heads_of_every_level_selected() {
    let (mut h, view, upper) = house();
    let plate = find(&h, |e| matches!(e, Element::Level(l) if l.name == "Plate"));
    select(&mut h, &[upper, plate]);
    let choose = |h: &mut Harness<BimApp>, items: &[&str]| {
        let line = h.state().screen(P2(4000.0, 3200.0));
        right_click_at(h, line);
        for item in items {
            h.get_all_by_label(item).last().unwrap().click_accesskit();
            h.run();
        }
        press_key(h, Key::F20, Modifiers::NONE);
    };
    choose(&mut h, &["Show Level Head", "Left"]);
    assert_eq!([shows(&h, view, upper), shows(&h, view, plate)], [[true, false]; 2]);
    // The two move apart, each half the way, the upper one up.
    choose(&mut h, &["Add Jog"]);
    let jogs = [upper, plate].map(|l| jog(&h, view, l, End::Left));
    assert!(matches!(jogs, [Some(up), Some(down)] if up.up > 0.0 && down.up < 0.0), "{jogs:?}");
    choose(&mut h, &["Remove Jog"]);
    assert_eq!([upper, plate].map(|l| jog(&h, view, l, End::Left)), [None, None]);
    choose(&mut h, &["Show Level Head", "As Type"]);
    assert_eq!([shows(&h, view, upper), shows(&h, view, plate)], [[false, true]; 2]);
    // A plan draws no level heads, so its menu has none of this.
    h.state_mut().open_sheet(crate::Sheet::Plan(plate));
    h.run();
    assert!(h.state().level_heads_in_hand().is_none());
}

#[test]
fn properties_has_a_tick_box_for_each_head_of_a_level_in_a_section() {
    let (mut h, view, upper) = house();
    select(&mut h, &[upper]);
    h.get_by_role_and_label(Role::CheckBox, "Left Head").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Left Head");
    h.run();
    assert_eq!(shows(&h, view, upper), [true, true]);
}

#[test]
fn a_level_types_heads_are_picked_in_its_type_properties() {
    let (mut h, view, upper) = house();
    let plate = find(&h, |e| matches!(e, Element::Level(l) if l.name == "Plate"));
    select(&mut h, &[upper]);
    press(&mut h, "Edit Type");
    choose(&mut h, "Heads", "Both");
    press(&mut h, "OK");
    assert_eq!([shows(&h, view, upper), shows(&h, view, plate)], [[true, true]; 2], "every level of the type");
    // And back to the default, which a file leaves out.
    press(&mut h, "Edit Type");
    choose(&mut h, "Heads", "Right");
    press(&mut h, "OK");
    assert_eq!(shows(&h, view, upper), [false, true]);
}

/// Pictures of the controls for people, to the folder `BIMCRAFT_SHOTS`: `cargo test level_head_shots -- --ignored`.
#[test]
#[ignore = "writes pictures, on a graphics adapter"]
fn level_head_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let save = |h: &mut Harness<BimApp>, name: &str| {
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}.png"))).unwrap();
    };
    for (dark, look) in [(false, "light"), (true, "dark")] {
        for profile in [crate::style::Profile::Rev, crate::style::Profile::BimCraft] {
            let layout = if profile == crate::style::Profile::Rev { "ribbon" } else { "palette" };
            let script = format!(
                "{BOX}\nmodify {{\"ids\": [{}], \"name\": \"Plate\", \"elevation\": 3000}}\nlevel {{\"elevation\": 3200, \"name\": \"Upper Floor\"}}\ndoor {{\"at\": [2000, 0]}}\nwindow {{\"at\": [5500, 0]}}\nsection {{\"start\": [-500, 3000], \"end\": [8500, 3000]}}",
                second_level()
            );
            let mut h = harness(&script, 0.25, profile);
            h.ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
            let upper = find(&h, |e| matches!(e, Element::Level(l) if l.name == "Upper Floor"));
            let view = find(&h, |e| matches!(e, Element::Section(_)));
            h.state_mut().open_sheet(crate::Sheet::Section(view));
            save(&mut h, &format!("{look}-{layout}-1-before"));
            select(&mut h, &[upper]);
            save(&mut h, &format!("{look}-{layout}-2-selected"));
            h.state_mut().run("level", json!({"elevation": 3080, "name": "Between"}));
            let close: Vec<Id> = h.state().session.model.levels().iter().map(|(id, _)| *id).skip(1).collect();
            select(&mut h, &close);
            let left = at(&h, "Head at the left of Between");
            h.hover_at(left);
            save(&mut h, &format!("{look}-{layout}-6-close"));
            h.state_mut().run("undo", json!({}));
            select(&mut h, &[upper]);
            let button = at(&h, "Jog the right end of Upper Floor");
            click_px(&mut h, button);
            save(&mut h, &format!("{look}-{layout}-3-jogged"));
            let left = at(&h, "Head at the left of Upper Floor");
            click_px(&mut h, left);
            h.state_mut().fit();
            save(&mut h, &format!("{look}-{layout}-4-both"));
            select(&mut h, &[]);
            save(&mut h, &format!("{look}-{layout}-5-after"));
        }
    }
}
