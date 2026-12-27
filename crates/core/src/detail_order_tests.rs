//! Draw order among a view's detail elements (`arrange`, `draw_order.rs`): tested through the pixels of the plan.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::render::{self, View};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn refused(s: &mut Session, id: &str, p: Value) -> String {
    match s.execute(id, &p) {
        Ok(v) => panic!("{id} {p} should be refused, got {v}"),
        Err(e) => e.to_string(),
    }
}

fn id(v: &Value) -> u64 {
    v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
}

fn square(x: f64, y: f64, side: f64) -> Value {
    json!([[[x, y], [x + side, y]], [[x + side, y], [x + side, y + side]], [[x + side, y + side], [x, y + side]], [[x, y + side], [x, y]]])
}

/// A 2x6 block in section, 38 by 140 mm, its origin at its bottom left corner.
fn blocking() -> Value {
    json!({"name": "Blocking", "category": "annotation", "options": {"scale_with_view": false},
        "parameters": [{"name": "Width", "kind": "length", "value": 38.1},
                       {"name": "Depth", "kind": "length", "value": 139.7}],
        "types": {"2x6": {}},
        "symbols": [{"line": [[0, 0], ["Width", 0], ["Width", "Depth"], [0, "Depth"], [0, 0]]}]})
}

/// Level 1's plan a px a mm round (1000, 1000), at pixel (400, 400), y down.
const VIEW: View = View { angle: 0.0, scale: 1.0, cx: 1000.0, cy: 1000.0, width: 800, height: 800 };

fn pixels(s: &Session) -> Vec<u8> {
    let d = render::draw(&s.model, 100000, VIEW);
    render::raster(&d, 800, 800, 1.0, (0.0, 0.0), None).unwrap_or_else(|e| panic!("{e}"))
}

/// The pixel at plan point (x, y), as RGB.
fn at(px: &[u8], x: f64, y: f64) -> [u8; 3] {
    let (i, j) = ((x - 1000.0 + 400.0).round() as usize, (400.0 - (y - 1000.0)).round() as usize);
    let k = (j * 800 + i) * 4;
    [px[k], px[k + 1], px[k + 2]]
}

fn dark(c: [u8; 3]) -> bool {
    c.iter().all(|v| *v < 128)
}

fn white(c: [u8; 3]) -> bool {
    c.iter().all(|v| *v > 240)
}

/// A detail item at (1000, 1000), and a masking region over it placed after it.
fn masked() -> (Session, u64, u64) {
    let mut s = Session::new();
    run(&mut s, "family", blocking());
    let item = id(&run(&mut s, "detail_component", json!({"family": "Blocking", "view": "Level 1", "at": [1000, 1000]})));
    let mask = id(&run(&mut s, "filled_region", json!({"sketch": square(900.0, 900.0, 300.0), "type": "Masking", "view": 100000})));
    (s, item, mask)
}

#[test]
fn a_masking_region_brought_to_front_hides_the_detail_item_under_it_and_sent_back_shows_it() {
    let (mut s, item, mask) = masked();
    // Never arranged, a view draws its regions under its other detail elements, whatever was placed first.
    let edge = (1000.0, 1070.0);
    assert!(dark(at(&pixels(&s), edge.0, edge.1)), "the block's left edge shows over the region");
    let out = run(&mut s, "arrange", json!({"ids": [mask], "to": "front"}));
    assert_eq!(out["ids"], json!([mask]));
    assert!(white(at(&pixels(&s), edge.0, edge.1)), "the masking region, in front, hides the block");
    run(&mut s, "arrange", json!({"ids": [mask], "to": "back"}));
    assert!(dark(at(&pixels(&s), edge.0, edge.1)), "sent back, it hides it no more");
    run(&mut s, "arrange", json!({"ids": [item], "to": "back"}));
    assert!(white(at(&pixels(&s), edge.0, edge.1)), "the block sent behind the region");
    // Undo puts the order back.
    run(&mut s, "undo", json!({}));
    assert!(dark(at(&pixels(&s), edge.0, edge.1)));
}

#[test]
fn forward_and_backward_move_one_step() {
    let mut s = Session::new();
    run(&mut s, "filled_region_type", json!({"name": "Red", "foreground": "Solid fill", "foreground_color": [255, 0, 0]}));
    let black = id(&run(&mut s, "filled_region", json!({"sketch": square(900.0, 900.0, 200.0), "view": 100000})));
    let red = id(&run(&mut s, "filled_region", json!({"sketch": square(1000.0, 1000.0, 200.0), "type": "Red", "view": 100000})));
    let line = id(&run(&mut s, "detail_line", json!({"start": [2000, 2000], "end": [2100, 2000], "view": 100000})));
    let mid = |s: &Session| at(&pixels(s), 1050.0, 1050.0);
    assert_eq!(mid(&s), [255, 0, 0], "the later region over the earlier");
    // The black one forward: past the red one, the next up; the line, far off, is still above both.
    let out = run(&mut s, "arrange", json!({"ids": [black], "to": "forward"}));
    assert!(dark(mid(&s)), "black over red");
    let order = |s: &Session, i: u64| crate::draw_order::order(s.model.elements.get(i as crate::model::Id).unwrap());
    assert!(order(&s, black) > order(&s, red) && order(&s, line) > order(&s, black), "{out}");
    assert!([black, red, line].iter().all(|i| order(&s, *i) < 0), "the stack below 0, so what comes next is on top");
    run(&mut s, "arrange", json!({"ids": [black], "to": "backward"}));
    assert_eq!(mid(&s), [255, 0, 0], "a step back");
    // A region placed now comes in on top.
    run(&mut s, "filled_region", json!({"sketch": square(1040.0, 1040.0, 20.0), "view": 100000}));
    assert!(dark(mid(&s)));
}

#[test]
fn arrange_takes_one_views_detail_elements_only() {
    let (mut s, item, mask) = masked();
    let wall = id(&run(&mut s, "wall", json!({"points": [[0, 0], [3000, 0]]})));
    let e = refused(&mut s, "arrange", json!({"ids": [mask, wall], "to": "front"}));
    assert!(e.contains("draw order is for detail"), "{e}");
    let text = id(&run(&mut s, "text", json!({"text": "Note", "at": [0, 500], "view": 100000})));
    let e = refused(&mut s, "arrange", json!({"ids": [text], "to": "front"}));
    assert!(e.contains("draw order is for detail"), "{e}");
    let section = id(&run(&mut s, "section", json!({"start": [-1000, 500], "end": [4000, 500]})));
    let other = id(&run(&mut s, "detail_line", json!({"start": [0, 0], "end": [100, 0], "view": section})));
    let e = refused(&mut s, "arrange", json!({"ids": [item, other], "to": "back"}));
    assert!(e.contains("another view"), "{e}");
    let e = refused(&mut s, "arrange", json!({"ids": [item], "to": "top"}));
    assert!(e.contains("front, back, forward or backward"), "{e}");
    // A Generic Annotation that scales with the view draws over the stack and has no order.
    let mut f = blocking();
    f["name"] = json!("Mark");
    f.as_object_mut().map(|o| o.remove("options"));
    run(&mut s, "family", f);
    let mark = id(&run(&mut s, "annotation", json!({"family": "Mark", "view": "Level 1", "at": [0, 0]})));
    let e = refused(&mut s, "arrange", json!({"ids": [mark], "to": "back"}));
    assert!(e.contains("draw order is for detail"), "{e}");
}

#[test]
fn an_order_is_saved_read_and_copied_with_its_element() {
    let (mut s, item, mask) = masked();
    run(&mut s, "arrange", json!({"ids": [mask], "to": "front"}));
    let saved = s.model.to_json().unwrap_or_default();
    let read = crate::model::Model::read(&saved).unwrap_or_else(|e| panic!("{e}")).0;
    assert_eq!(read.elements.get(mask as crate::model::Id), s.model.elements.get(mask as crate::model::Id), "read back");
    // A file without an order holds no `order` key.
    let (plain, _, _) = masked();
    assert!(!plain.model.to_json().unwrap_or_default().contains("\"order\""), "left out at 0");
    let _ = item;
}

#[test]
fn a_detail_group_has_one_place_in_the_order_and_its_members_none_of_their_own() {
    let (mut s, item, mask) = masked();
    let group = id(&run(&mut s, "create_group", json!({"ids": [mask], "name": "Mask"})));
    let edge = (1000.0, 1070.0);
    assert!(dark(at(&pixels(&s), edge.0, edge.1)), "never arranged, the grouped region draws under the block");
    // The member is arranged with its group, never alone.
    let member = crate::groups::members(&s.model, group as crate::model::Id)[0];
    let e = refused(&mut s, "arrange", json!({"ids": [member], "to": "front"}));
    assert!(e.contains("member of group") && e.contains("arrange the group"), "{e}");
    run(&mut s, "arrange", json!({"ids": [group], "to": "front"}));
    assert!(white(at(&pixels(&s), edge.0, edge.1)), "the group, in front, draws its mask over the block");
    run(&mut s, "arrange", json!({"ids": [item], "to": "front"}));
    assert!(dark(at(&pixels(&s), edge.0, edge.1)), "and the block brought over the group shows again");
}

#[test]
fn a_copy_or_a_paste_comes_in_on_top() {
    let (mut s, _, mask) = masked();
    run(&mut s, "arrange", json!({"ids": [mask], "to": "back"}));
    let copied = run(&mut s, "copy", json!({"ids": [mask], "by": [2000, 0]}));
    let copy = copied["ids"][0].as_u64().unwrap_or_else(|| panic!("{copied}"));
    let order = |s: &Session, i: u64| crate::draw_order::order(s.model.elements.get(i as crate::model::Id).unwrap());
    assert!(order(&s, mask) < 0);
    assert_eq!(order(&s, copy), 0, "the copy is on top, as a new one");
    let clip = run(&mut s, "copy_to_clipboard", json!({"ids": [mask]}));
    let pasted = run(&mut s, "paste", json!({"clipboard": clip["clipboard"].clone(), "by": [0, 2000], "view": 100000}));
    let paste = pasted["ids"][0].as_u64().unwrap_or_else(|| panic!("{pasted}"));
    assert_eq!(order(&s, paste), 0, "and the paste");
}
