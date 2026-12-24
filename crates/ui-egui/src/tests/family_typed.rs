//! Lengths typed while a form is sketched in the Family Editor: a line's length and angle, a rectangle's width and height,
//! and the length of a line already drawn.
use super::family_views::{click_family, editor, hover_family, open, view};
use super::*;
use bimcraft_core::family::views::Which;

const FOOT: f64 = 304.8;

/// An empty family of a feet project with Extrusion begun in plan and `tool` picked.
fn drawing(tool: &str) -> Harness<'static, BimApp> {
    let script = "units {\"length\": \"ft-in\"}\nfamily {\"name\": \"Box\", \"types\": {\"A\": {}}, \"forms\": [{\"profile\": [[3000, 3000], [3100, 3000], [3100, 3050], [3000, 3050]], \"from\": 0, \"to\": 60}]}";
    let (mut h, _) = open(script, "Box");
    h.set_size(vec2(1700., 1000.));
    view(&mut h, Some(Which::Plan));
    press(&mut h, "Extrusion");
    press(&mut h, tool);
    h.run();
    h
}

fn keys(h: &mut Harness<BimApp>, text: &str) {
    for c in text.chars() {
        h.event(egui::Event::Text(c.to_string()));
    }
    h.run();
}

fn ends(h: &Harness<BimApp>) -> Vec<(P2, P2)> {
    editor(h).sketch.as_ref().unwrap().sketch.lines.iter().map(|l| (l.start(), l.end())).collect()
}

fn near(a: P2, b: P2) -> bool {
    a.dist(b) < 1e-3
}

#[test]
fn a_line_takes_a_typed_length_and_angle() {
    let mut h = drawing("Line");
    click_family(&mut h, [0.0, 0.0, 0.0]);
    let start = editor(&h).sketch.as_ref().unwrap().points[0];
    hover_family(&mut h, [900.0, 0.0, 0.0]);
    keys(&mut h, "2' 3-1/2\"");
    h.key_press(Key::Enter);
    h.run();
    let lines = ends(&h);
    assert_eq!(lines.len(), 1, "Enter places the point");
    assert!((lines[0].0.dist(lines[0].1) - 27.5 * 25.4).abs() < 1e-3, "{lines:?}");
    assert!(near(lines[0].0, start));
    // The chain goes on: a foot at 90°, the angle after Tab.
    keys(&mut h, "1'");
    h.key_press(Key::Tab);
    h.run();
    keys(&mut h, "90");
    h.key_press(Key::Enter);
    h.run();
    let lines = ends(&h);
    assert!(near(lines[1].1, lines[0].1 + P2(0.0, FOOT)), "{lines:?}");
    // What doesn't read is said, and nothing is drawn; Escape clears it and keeps the chain.
    keys(&mut h, "1''2");
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().status.error && h.state().status.text.contains("is not a length"), "{}", h.state().status.text);
    assert_eq!(ends(&h).len(), 2);
    h.key_press(Key::Escape);
    h.run();
    assert!(!editor(&h).sketch.as_ref().unwrap().points.is_empty(), "the first Escape gives up only the number");
    // A length typed and the point clicked: the pointer gives the direction.
    keys(&mut h, "1'");
    let from = ends(&h)[1].1;
    click_family(&mut h, [from.0 - 800.0, from.1, 0.0]);
    let last = ends(&h)[2];
    assert!((last.0.dist(last.1) - FOOT).abs() < 1e-3, "{last:?}");
}

#[test]
fn a_rectangle_takes_a_typed_width_and_height() {
    let mut h = drawing("Rectangle");
    click_family(&mut h, [0.0, 0.0, 0.0]);
    hover_family(&mut h, [900.0, 500.0, 0.0]);
    keys(&mut h, "3/4\"");
    assert_eq!(editor(&h).sketch.as_ref().unwrap().typing.texts[0], "3/4\"");
    h.key_press(Key::Tab);
    h.run();
    keys(&mut h, "5-1/2\"");
    h.key_press(Key::Enter);
    h.run();
    let lines = ends(&h);
    assert_eq!(lines.len(), 4);
    let mut sizes: Vec<i64> = lines.iter().map(|(a, b)| (a.dist(*b) * 100.0).round() as i64).collect();
    sizes.sort_unstable();
    assert_eq!(sizes, [1905, 1905, 13970, 13970]);
}

/// Tab, then a space inside the second number: neither goes to a button of the window, the first of which is Home.
#[test]
fn tab_and_a_space_stay_with_the_numbers() {
    let mut h = drawing("Rectangle");
    click_family(&mut h, [0.0, 0.0, 0.0]);
    hover_family(&mut h, [900.0, 500.0, 0.0]);
    keys(&mut h, "3' 6-1/2\"");
    h.key_press(Key::Tab);
    h.run();
    assert!(h.ctx.memory(|m| m.focused().is_none()), "no button has the keyboard");
    keys(&mut h, "2'");
    h.key_press(Key::Space);
    h.event(egui::Event::Text(" ".into()));
    h.run();
    assert!(!h.state().home.shown, "the space is the number's");
    keys(&mut h, "6\"");
    h.key_press(Key::Enter);
    h.run();
    let mut sizes: Vec<i64> = ends(&h).iter().map(|(a, b)| (a.dist(*b) * 10.0).round() as i64).collect();
    sizes.sort_unstable();
    assert_eq!(sizes, [7620, 7620, 10795, 10795]);
}

/// A line picked says its length on the Options Bar; typed, a rectangle's side takes it and it stays a rectangle.
#[test]
fn a_picked_line_shows_its_length_and_takes_another() {
    let mut h = drawing("Rectangle");
    click_family(&mut h, [0.0, 0.0, 0.0]);
    hover_family(&mut h, [900.0, 500.0, 0.0]);
    keys(&mut h, "2'");
    h.key_press(Key::Tab);
    h.run();
    keys(&mut h, "1'");
    h.key_press(Key::Enter);
    h.run();
    h.state_mut().active_family_mut().unwrap().sketch.as_mut().unwrap().set_tool(None, false);
    h.run();
    let lines = ends(&h);
    let long = lines.iter().position(|(a, b)| (a.dist(*b) - 2.0 * FOOT).abs() < 1e-3).unwrap();
    let middle = (lines[long].0 + lines[long].1) * 0.5;
    click_family(&mut h, [middle.0, middle.1, 0.0]);
    h.run();
    let field = h.get_by_role_and_label(Role::SpinButton, "Length");
    assert_eq!(field.value().as_deref(), Some("2'-0\""));
    field.click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    keys(&mut h, "2' 6\"");
    h.key_press(Key::Enter);
    h.run();
    let mut sizes: Vec<i64> = ends(&h).iter().map(|(a, b)| (a.dist(*b) * 10.0).round() as i64).collect();
    sizes.sort_unstable();
    assert_eq!(sizes, [3048, 3048, 7620, 7620]);
    let joined = ends(&h).iter().all(|(a, _)| ends(&h).iter().any(|(_, b)| near(*a, *b)));
    assert!(joined, "still closed: {:?}", ends(&h));
}

/// How far a new extrusion goes is in the project's units, on its Properties as on the Options Bar, and a formula stays one.
#[test]
fn a_new_extrusions_ends_are_in_feet_and_inches() {
    let mut h = drawing("Line");
    let to = |h: &Harness<BimApp>| editor(h).sketch.as_ref().unwrap().to.clone();
    assert_eq!(h.get_by_role_and_label(Role::TextInput, "Extrusion End").value().as_deref(), Some("1'-0\""));
    let mut give = |text: &str| {
        h.get_by_role_and_label(Role::TextInput, "Extrusion End").focus();
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.get_by_role_and_label(Role::TextInput, "Extrusion End").type_text(text);
        h.run();
        h.key_press(Key::Enter);
        h.run();
        to(&h)
    };
    assert_eq!(give("2' 6\"").parse::<f64>().unwrap(), 762.0);
    assert_eq!(give("Width / 2"), "Width / 2");
    assert_eq!(give("Width / 2 - 1/2\""), "Width / 2 - 1/2\"");
    // A bare length is in feet here too, and says so.
    assert_eq!(give("Width - 1"), "Width - 1'");
}

/// What it looks like, in a feet project: `BIMCRAFT_SHOTS=<folder>` writes a line being typed and a line picked, in the five
/// looks.
#[test]
#[ignore = "writes pictures: BIMCRAFT_SHOTS=folder"]
fn typed_length_shots() {
    use crate::style::Profile::{BimCraft, Rev};
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let script = "units {\"length\": \"ft-in\"}\nfamily {\"name\": \"Shelf\", \"types\": {\"A\": {}}, \"forms\": [{\"profile\": [[3000, 3000], [3100, 3000], [3100, 3050], [3000, 3050]], \"from\": 0, \"to\": 60}]}";
    for (look, profile, dark, light_canvas) in [
        ("rev-light", Rev, false, false),
        ("rev-dark", Rev, true, false),
        ("rev-dark-light-canvas", Rev, true, true),
        ("bimcraft-light", BimCraft, false, false),
        ("bimcraft-dark", BimCraft, true, false),
    ] {
        let mut h = super::software::drawn(script, profile, dark, light_canvas);
        let save = |h: &mut Harness<BimApp>, what: &str| {
            h.run_steps(5);
            let _ = h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{what}-{look}.png")));
        };
        h.state_mut().edit_family("Shelf");
        h.run();
        let ed = h.state_mut().active_family_mut().unwrap();
        ed.views.show(Some(Which::Plan));
        h.run();
        press(&mut h, "Extrusion");
        press(&mut h, "Rectangle");
        click_family(&mut h, [0.0, 0.0, 0.0]);
        hover_family(&mut h, [1500.0, 900.0, 0.0]);
        keys(&mut h, "3' 6-1/2\"");
        save(&mut h, "typing");
        h.key_press(Key::Tab);
        h.run();
        keys(&mut h, "2'");
        h.key_press(Key::Enter);
        h.run();
        h.state_mut().active_family_mut().unwrap().sketch.as_mut().unwrap().set_tool(None, false);
        h.run();
        let (a, b) = ends(&h)[0];
        click_family(&mut h, [(a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5, 0.0]);
        save(&mut h, "picked");
    }
}
