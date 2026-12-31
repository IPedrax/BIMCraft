//! Flip arrows: those of the one door, window or component selected, clicked on the plan; and the Family Editor's Flip Arrow
//! tool, which places them.
use super::family_drag_move::{drag, ed, family, pick, plan_of, press_and_move};
use super::family_handle_params::screen as family_screen;
use super::*;
use crate::editor::select_box::Picked;
use bimcraft_core::family::{Category, Expr};
use bimcraft_core::flips::FlipWay;
use bimcraft_core::model::Flips;

const LEFT_RIGHT: &str = "Flip left/right (hand)";
const IN_OUT: &str = "Flip inside/outside (facing)";
/// A component family 1200 wide whose arrows are off its front and its right.
const CABINET: &str = r#"family {"name":"Sink Base","category":"casework","types":{"A":{}},"forms":[{"profile":[[-600,-300],[600,-300],[600,300],[-600,300]],"from":0,"to":900}],"symbols":[{"flip":{"way":"hand","at":[0,-700]}},{"flip":{"way":"facing","at":[1000,0]}}]}
component {"family":"Sink Base","at":[4000,3000]}"#;

fn flips(h: &Harness<BimApp>, id: Id) -> (bool, bool) {
    match &h.state().session.model.elements[&id] {
        Element::Door(o) | Element::Window(o) => (o.flip_hand, o.flip_facing),
        _ => panic!("no opening"),
    }
}

/// The arrow named `label`, clicked with the mouse where it is drawn.
fn click_arrow(h: &mut Harness<BimApp>, label: &str) -> Pos2 {
    let at = h.get_by_label(label).rect().center();
    click_at(h, at);
    at
}

#[test]
fn a_window_s_arrows_show_while_it_alone_is_selected_and_each_click_is_one_undo() {
    let mut h = app(&format!("{BOX}\nwindow {{\"at\":[4000,0],\"family\":\"Sliding Window\"}}"));
    let window = ids(&h, "window")[0];
    assert!(h.query_by_label(LEFT_RIGHT).is_none(), "nothing is selected");
    click(&mut h, P2(4000.0, 0.0));
    let steps = h.state().session.history().len();
    let at = click_arrow(&mut h, LEFT_RIGHT);
    assert_eq!(flips(&h, window), (true, false));
    assert_eq!((h.state().session.history().len(), h.state().selection.as_slice()), (steps + 1, &[window][..]));
    // On the line it turns about, it stays under the pointer: a second click undoes the first.
    click_at(&mut h, at);
    assert_eq!(flips(&h, window), (false, false));
    click_arrow(&mut h, IN_OUT);
    assert_eq!(flips(&h, window), (false, true));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(flips(&h, window), (false, false));
    // Pinned, or with a wall selected beside it, it has none.
    h.state_mut().run("pin", json!({"ids": [window]}));
    h.run();
    assert!(h.query_by_label(LEFT_RIGHT).is_none());
    h.state_mut().run("unpin", json!({"ids": [window]}));
    h.run();
    assert!(h.query_by_label(LEFT_RIGHT).is_some());
    click_with(&mut h, P2(2000.0, 0.0), Modifiers::COMMAND);
    assert!(h.query_by_label(LEFT_RIGHT).is_none());
}

#[test]
fn a_drag_begun_on_an_arrow_moves_and_boxes_nothing() {
    let mut h = app(&format!("{BOX}\ndoor {{\"at\":[4000,0]}}"));
    let door = ids(&h, "door")[0];
    click(&mut h, P2(4000.0, 0.0));
    let before = h.state().session.model.clone();
    let at = h.get_by_label(IN_OUT).rect().center();
    h.hover_at(at);
    h.run();
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run();
    for x in [20.0, 60.0, 90.0] {
        h.event(Event::PointerMoved(at + vec2(x, 0.0)));
        h.run();
    }
    h.event(Event::PointerButton { pos: at + vec2(90.0, 0.0), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run();
    assert!(std::sync::Arc::ptr_eq(&before, &h.state().session.model), "the door is where it was, as it was");
    assert_eq!(h.state().selection, [door]);
}

#[test]
fn a_cabinet_turns_over_by_its_arrows_and_space_still_turns_it_round() {
    let mut h = app(&format!("{BOX}\n{CABINET}"));
    let id = ids(&h, "component")[0];
    click(&mut h, P2(4300.0, 2700.0));
    click_arrow(&mut h, "Flip left/right, about its insertion point");
    assert_eq!((field(&h, id, "mirrored"), field(&h, id, "angle")), (json!(true), json!(180.0)));
    click_arrow(&mut h, "Flip front/back, about its insertion point");
    assert_eq!((field(&h, id, "mirrored"), field(&h, id, "angle")), (Value::Null, json!(180.0)));
    key(&mut h, Key::Space);
    assert_eq!((field(&h, id, "mirrored"), field(&h, id, "angle")), (Value::Null, json!(-90.0)));
}

#[test]
fn space_while_placing_a_window_steps_its_face_then_its_hand() {
    let mut h = app(&format!("{BOX}\nwindow {{\"at\":[2000,0],\"family\":\"Sliding Window\"}}"));
    let first = ids(&h, "window")[0];
    h.state_mut().opening_families.insert("window", "Sliding Window".into());
    let ty = field(&h, first, "type").as_str().unwrap().to_string();
    h.state_mut().types.insert("window", ty);
    tool(&mut h, "Window");
    assert!(h.state().prompt().contains("left/right"), "{}", h.state().prompt());
    key(&mut h, Key::Space);
    key(&mut h, Key::Space);
    click(&mut h, P2(6000.0, 60.0));
    let second = ids(&h, "window")[1];
    assert_eq!(flips(&h, second), (true, false));
    // The next one starts as placed.
    click(&mut h, P2(4000.0, 60.0));
    let third = ids(&h, "window")[2];
    assert_eq!(flips(&h, third), (false, false));
}

/// The family document's Annotate tab (the Tools palette has the project's below it), and its Flip Arrow list open.
fn flip_arrow_menu(h: &mut Harness<BimApp>) {
    h.get_all_by_label("Annotate").next().expect("the family's tab").click();
    h.run();
    press(h, "Flip Arrow");
}

#[test]
fn the_flip_arrow_tool_places_one_of_each_on_its_line_and_the_last_taken_out_leaves_a_window_with_none() {
    let mut h = plan_of(
        r#"family {"name":"Movers","category":"window","parameters":[{"name":"Width","value":1200},{"name":"Height","value":1200}],"types":{"A":{}},"forms":[{"profile":[[-600,-50],[600,-50],[600,50],[-600,50]],"from":0,"to":1200}]}"#,
    );
    assert_eq!(family(&h).flips(), Flips { hand: true, facing: true });
    flip_arrow_menu(&mut h);
    press(&mut h, "Left/Right");
    // Near the line it turns the family about, it is placed on it.
    let at = family_screen(&h, [0.0, -400.0, 0.0]) + vec2(3.0, 0.0);
    click_at(&mut h, at);
    let f = family(&h);
    let arrow = f.symbols.last().and_then(|y| y.flip.clone()).expect("an arrow");
    assert_eq!((arrow.way, arrow.at[0].clone()), (FlipWay::Hand, Expr::Number(0.0)));
    assert!(matches!(arrow.at[1], Expr::Number(y) if (y + 400.0).abs() < 60.0), "{:?}", arrow.at);
    // It turned both ways with none, and goes by its arrows now: the other way's came with it.
    assert_eq!(f.flips(), Flips { hand: true, facing: true });
    assert!(h.query_all_by_label("Symbol Flips 2").count() > 0, "selected, its rows in Properties");
    pick(&mut h, &[]);
    assert!(h.get_by_label("Flip Arrows").accesskit_node().is_disabled(), "its arrows say it");
    // A second of a way isn't offered.
    flip_arrow_menu(&mut h);
    assert!(h.get_by_label("Left/Right").accesskit_node().is_disabled());
    key(&mut h, Key::Escape);
    pick(&mut h, &[Picked::Symbol(0)]);
    key(&mut h, Key::Delete);
    assert_eq!(family(&h).flips(), Flips { hand: true, facing: false }, "only the arrow it has left");
    pick(&mut h, &[Picked::Symbol(0)]);
    key(&mut h, Key::Delete);
    let f = family(&h);
    assert_eq!((f.symbols.len(), f.flip_arrows, f.flips()), (0, false, Flips::default()));
    ed(&mut h).place_flip(FlipWay::Facing, P2(100.0, 0.0));
    let f = family(&h);
    assert!(f.flip_arrows, "an arrow placed, it has them again");
    assert_eq!(f.flips(), Flips { hand: false, facing: true }, "it turned neither way, so no other comes with it");
    assert_eq!(f.check(&|_| true), Ok(()));
}

#[test]
fn new_family_starts_with_the_arrows_of_its_kind() {
    for (category, hand, facing) in [
        (Category::Door, true, true),
        (Category::Window, true, true),
        (Category::Casework, true, false),
        (Category::Plumbing, true, false),
        (Category::Furniture, true, false),
        (Category::Generic, false, false),
    ] {
        let f = crate::editor::FamilyEditor::blank(category).draft_family().unwrap();
        assert_eq!(f.flips(), Flips { hand, facing }, "{category:?}");
        assert_eq!(f.check(&|_| true), Ok(()), "{category:?}");
    }
}

#[test]
fn the_family_editors_plan_shows_the_arrows_of_a_window_its_cut_passes_over() {
    // A new window is as high as the plan's cut, so the picture has only its wall: the arrows are drawn all the same.
    let mut h = super::software::drawn("", crate::style::Profile::Rev, false, false);
    h.state_mut().new_family(Category::Window);
    h.run();
    ed(&mut h).views.show(Some(bimcraft_core::family::views::Which::Plan));
    h.run();
    let c = family_screen(&h, [0.0, -250.0, 0.0]);
    let image = h.render().unwrap();
    let scale = image.width() as f32 / h.ctx.content_rect().width();
    let blue = image
        .enumerate_pixels()
        .any(|(x, y, p)| pos2(x as f32 / scale, y as f32 / scale).distance(c) < 12.0 && i16::from(p.0[2]) - i16::from(p.0[0]) > 80);
    assert!(blue, "the arrow at {c:?}");
}

#[test]
fn a_placed_arrow_drags_along_its_line_keeping_its_formula_and_isnt_copied() {
    let mut h = plan_of(
        r#"family {"name":"Movers","category":"window","parameters":[{"name":"Width","value":1200},{"name":"Height","value":1500}],"types":{"A":{}},"forms":[{"profile":[[-600,-50],[600,-50],[600,50],[-600,50]],"from":0,"to":1500}],"symbols":[{"flip":{"way":"hand","at":[0,"-Wall Thickness / 2 - 150"]}},{"flip":{"way":"facing","at":["Width / 4",0]}},{"dot":{"centre":[0,600],"radius":20}}]}"#,
    );
    let at = |h: &Harness<BimApp>, i: usize| family(h).symbols[i].flip.clone().unwrap().at;
    // A click selects it, over the plane it stands on, and a drag moves it.
    let on = family_screen(&h, [0.0, -250.0, 0.0]);
    click_at(&mut h, on);
    assert_eq!(ed(&mut h).selection.items(), [Picked::Symbol(0)]);
    drag(&mut h, [0.0, -250.0, 0.0], [20.0, -300.0, 0.0], Modifiers::NONE);
    let [x, y] = at(&h, 0);
    assert_ne!(y, Expr::Formula("-Wall Thickness / 2 - 150".into()), "{}", h.state().status.text);
    assert_eq!(x, Expr::Number(0.0), "kept on the line it turns the family about");
    let Expr::Formula(y) = y else { panic!("it still goes with its wall: {y:?}") };
    let by: f64 = y.strip_prefix("-Wall Thickness / 2 - ").and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("{y}"));
    assert!((by - 450.0).abs() < 30.0, "{y}");
    // Dragged with Ctrl beside a dot, the dot alone is copied; by itself, nothing.
    pick(&mut h, &[Picked::Symbol(0), Picked::Symbol(2)]);
    let to = press_and_move(&mut h, [0.0, -100.0 - by, 0.0], [300.0, 0.0, 0.0], Modifiers::CTRL);
    super::family_drag_copy::release_with(&mut h, to, Modifiers::CTRL);
    let f = family(&h);
    assert_eq!((f.symbols.len(), f.symbols.iter().filter(|y| y.flip.is_some()).count()), (4, 2), "{:?}", f.symbols);
    assert_eq!(f.check(&|_| true), Ok(()));
}

#[test]
fn an_element_too_small_on_the_screen_for_its_arrows_has_none() {
    let mut h = app(&format!("{BOX}\n{CABINET}"));
    let id = ids(&h, "component")[0];
    click(&mut h, P2(4300.0, 2700.0));
    assert!(h.query_by_label("Flip left/right, about its insertion point").is_some());
    let level = h.state().session.model.levels()[0].0;
    h.state_mut().canvas.set_view(level, 4000.0, 3000.0, 0.02);
    h.run();
    assert_eq!(h.state().selection.as_slice(), [id]);
    assert!(h.query_by_label("Flip left/right, about its insertion point").is_none());
}

#[test]
fn properties_offers_no_flip_a_window_s_family_has_no_arrow_for() {
    let mut h = app(&format!("{BOX}\nwindow {{\"at\":[2000,0],\"family\":\"Fixed Window\"}}"));
    click(&mut h, P2(2000.0, 0.0));
    assert!(h.get_by_label("Flip Hand").accesskit_node().is_disabled());
    assert!(!h.get_by_label("Flip Facing").accesskit_node().is_disabled());
    // A flip made before the arrow went can be taken off.
    let id = ids(&h, "window")[0];
    h.state_mut().run("modify", json!({"id": id, "flip_hand": true}));
    h.run();
    assert!(!h.get_by_label("Flip Hand").accesskit_node().is_disabled());
}
