//! Tags' Orientation (issue 873): the Tag tool's Options Bar and Space, and Space on selected tags, as Revit's.

use super::*;
use bimcraft_core::model::TagOrientation;

const WALL: &str = r#"
wall {"points": [[0,0],[8000,0]]}
door {"at": [2000, 0], "mark": "D1"}
door {"at": [6000, 0], "mark": "D2"}
"#;

fn orientation(h: &Harness<BimApp>, id: Id) -> TagOrientation {
    match h.state().session.model.elements.get(id) {
        Some(Element::Tag(t)) => t.orientation,
        other => panic!("{id} is no tag: {other:?}"),
    }
}

#[test]
fn the_tag_tools_orientation_and_space_choose_how_its_tags_lie() {
    let mut h = app(WALL);
    let (d1, d2) =
        (find(&h, |e| matches!(e, Element::Door(o) if o.mark == "D1")), find(&h, |e| matches!(e, Element::Door(o) if o.mark == "D2")));
    h.state_mut().set_tool(Tool::Tag);
    h.run();
    // Its Options Bar offers the three; Model picked there, the click's tag lies along the wall.
    h.get_by_label("Orientation:").click();
    h.run();
    h.get_by_label("Model").click();
    h.run();
    click(&mut h, P2(2000.0, 0.0));
    let first = find(&h, |e| matches!(e, Element::Tag(t) if t.host == gid(&h, d1)));
    assert_eq!(orientation(&h, first), TagOrientation::Model);
    // Space in the tool switches to Vertical for the next.
    key(&mut h, Key::Space);
    click(&mut h, P2(6000.0, 0.0));
    let second = find(&h, |e| matches!(e, Element::Tag(t) if t.host == gid(&h, d2)));
    assert_eq!(orientation(&h, second), TagOrientation::Vertical);
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    // Space on tags alone switches Horizontal and Vertical, in one undo step; with a door among them it is the door's.
    h.state_mut().selection = vec![first, second];
    h.run();
    key(&mut h, Key::Space);
    assert_eq!((orientation(&h, first), orientation(&h, second)), (TagOrientation::Vertical, TagOrientation::Vertical));
    key(&mut h, Key::Space);
    assert_eq!((orientation(&h, first), orientation(&h, second)), (TagOrientation::Horizontal, TagOrientation::Horizontal));
    h.state_mut().run("undo", json!({}));
    h.run();
    assert_eq!(orientation(&h, first), TagOrientation::Vertical);
    h.state_mut().selection = vec![first, d1];
    h.run();
    key(&mut h, Key::Space);
    assert_eq!(orientation(&h, first), TagOrientation::Vertical);
}
