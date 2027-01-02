//! Tags in sections and elevations (issue 894): drawn in their view alone, at their element as the view sees it, going with it.
use crate::engine::Session;
use crate::model::{Element, Id, Tag};
use crate::render::{self, Prim};
use serde_json::{Value, json};

fn run(s: &mut Session, command: &str, params: Value) -> Value {
    s.execute(command, &params).unwrap_or_else(|e| panic!("{command}: {e}"))
}

fn element(s: &mut Session, id: u64) -> Value {
    let all = run(s, "elements", json!({}));
    all["elements"].as_array().unwrap().iter().find(|e| e["id"] == id).cloned().unwrap()
}

/// A box of walls 8 x 6 m, a window W1 in its south wall 3 m from its west end and a door D1 in its north wall, an elevation
/// of the south side seeing 5 m past its line (the south wall, not the north), and a section across the box looking west.
/// The window's, the door's and the elevation's and section's ids.
fn house(s: &mut Session) -> (u64, u64, u64, u64) {
    let walls = run(s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}))["ids"].clone();
    let (south, north) = (walls[0].as_u64().unwrap(), walls[2].as_u64().unwrap());
    let window = run(s, "window", json!({"wall": south, "offset": 3000, "mark": "W1"}))["id"].as_u64().unwrap();
    let door = run(s, "door", json!({"wall": north, "offset": 4000, "mark": "D1"}))["id"].as_u64().unwrap();
    let elevation =
        run(s, "elevation", json!({"name": "South", "start": [0, -3000], "end": [8000, -3000], "depth": 5000}))["id"].as_u64().unwrap();
    let section = run(s, "section", json!({"name": "Across", "start": [5000, 8000], "end": [5000, -2000]}))["id"].as_u64().unwrap();
    (window, door, elevation, section)
}

/// A pixel box: its lowest x and y, and its highest.
type PixelBox = ([f32; 2], [f32; 2]);

/// The pixel box of what `id` draws in section or elevation `view`, if anything, and the view it is drawn through.
fn drawn_in(s: &Session, view: u64, id: u64) -> (Option<PixelBox>, render::View) {
    let pixels = render::section_fit(&s.model, view, 1200, 800);
    let d = render::section(&s.model, view, pixels);
    (owned_box(&d, id), pixels)
}

fn owned_box(d: &render::Drawing, id: u64) -> Option<PixelBox> {
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for (p, o) in d.prims.iter().zip(&d.owners) {
        if *o != Some(id as Id) {
            continue;
        }
        let pts: Vec<(f32, f32)> = match p {
            Prim::Fill { rings, .. } => rings.iter().flatten().copied().collect(),
            Prim::Line { pts, .. } => pts.clone(),
            _ => Vec::new(),
        };
        for (x, y) in pts {
            lo = [lo[0].min(x), lo[1].min(y)];
            hi = [hi[0].max(x), hi[1].max(y)];
        }
    }
    (lo[0] <= hi[0]).then_some((lo, hi))
}

#[test]
fn a_window_tagged_in_an_elevation_is_drawn_there_on_the_window_and_goes_with_it() {
    let mut s = Session::new();
    let (window, _, south, _) = house(&mut s);
    let t = run(&mut s, "tag", json!({"ids": [window], "view": south}))["ids"][0].as_u64().unwrap();
    // On the window, half way up it: along the elevation's line from its start, and up.
    let z = s.model.tag_point(window).unwrap()[2];
    assert!(z > 500.0 && z < 2500.0, "half way up the window: {z}");
    let at = element(&mut s, t)["at"].clone();
    assert_eq!(at, json!([3000.0, z]), "{at}");
    assert_eq!(element(&mut s, t)["text"], "W1");
    // Its box is drawn in the elevation, round the window's middle.
    let (Some(([x0, y0], [x1, y1])), pixels) = drawn_in(&s, south, t) else { panic!("the tag isn't drawn in the elevation") };
    let (px, py) = pixels.px(crate::geom::P2(3000.0, z));
    assert!(x0 < px && px < x1 && y0 < py && py < y1, "the tag's box {x0},{y0} - {x1},{y1} holds the window's middle {px},{py}");
    // What a sheet draws of the elevation has it too.
    let d = render::section_at(&s.model, south, pixels, 1.0);
    assert!(owned_box(&d, t).is_some(), "a sheet's elevation draws the tag");
    // The window moved a metre along its wall, its tag goes with it; moved itself, its offset is its own.
    run(&mut s, "modify", json!({"id": window, "offset": 4000}));
    assert_eq!(element(&mut s, t)["at"], json!([4000.0, z]));
    run(&mut s, "move", json!({"ids": [t], "by": [0, 500]}));
    assert_eq!(element(&mut s, t)["at"], json!([4000.0, z + 500.0]));
    // Undone, it is back on the window; deleting the window takes it, as deleting the view would.
    run(&mut s, "undo", json!({}));
    assert_eq!(element(&mut s, t)["at"], json!([4000.0, z]));
    run(&mut s, "delete", json!({"ids": [window]}));
    assert!(s.model.elements.get(t).is_none());
}

#[test]
fn a_tag_in_an_elevation_is_drawn_there_alone_and_a_plans_not_there() {
    let mut s = Session::new();
    let (window, _, south, across) = house(&mut s);
    let in_elevation = run(&mut s, "tag", json!({"ids": [window], "view": south}))["ids"][0].as_u64().unwrap();
    let in_plan = run(&mut s, "tag", json!({"ids": [window]}))["ids"][0].as_u64().unwrap();
    let level = s.model.levels()[0].0;
    let plan = render::draw(&s.model, level, render::plan_fit(&s.model, level, 1200, 900, false));
    assert!(owned_box(&plan, in_elevation).is_none(), "the elevation's tag isn't in the plan");
    assert!(owned_box(&plan, in_plan).is_some(), "the plan's tag is");
    assert!(drawn_in(&s, south, in_plan).0.is_none(), "the plan's tag isn't in the elevation");
    // Nor in another vertical view that sees the window: the section across the box.
    assert!(drawn_in(&s, across, in_elevation).0.is_none(), "the elevation's tag isn't in the section");
    // Vertical there too: tall, not wide.
    run(&mut s, "modify", json!({"id": in_elevation, "orientation": "vertical"}));
    let ([x0, y0], [x1, y1]) = drawn_in(&s, south, in_elevation).0.unwrap();
    assert!(y1 - y0 > (x1 - x0) * 1.5, "vertical in the elevation: {x0},{y0} - {x1},{y1}");
}

#[test]
fn tag_all_in_an_elevation_tags_what_it_sees_and_what_it_doesnt_see_is_refused() {
    let mut s = Session::new();
    let (window, door, south, across) = house(&mut s);
    // The door is in the north wall, past the elevation's far clip: Tag All takes the window alone.
    let all = run(&mut s, "tag", json!({"view": south}))["ids"].clone();
    assert_eq!(all.as_array().map(Vec::len), Some(1), "{all}");
    let made = all[0].as_u64().unwrap();
    assert!(matches!(s.model.elements.get(made), Some(Element::Tag(Tag { host, .. })) if *host == s.model.guid(window)));
    assert!(s.execute("tag", &json!({"view": south})).unwrap_err().contains("nothing to tag"));
    let e = s.execute("tag", &json!({"ids": [door], "view": south})).unwrap_err();
    assert!(e.contains("doesn't see") && e.contains(&door.to_string()), "{e}");
    // The section across the box sees the walls it looks at, by category; the view by name works as by id.
    let walls = run(&mut s, "tag", json!({"view": "Across", "category": "wall"}))["ids"].clone();
    assert!(!walls.as_array().unwrap().is_empty(), "{walls}");
    assert!(
        walls.as_array().unwrap().iter().all(|t| {
            matches!(s.model.elements.get(t.as_u64().unwrap()), Some(Element::Tag(t)) if t.view == Some(s.model.guid(across)))
        })
    );
    // A plan or nothing is no `view`; it isn't given with a `level`, nor with `ceiling`.
    let level = s.model.levels()[0].0;
    let before = s.model.elements.clone();
    for (bad, says) in [
        (json!({"ids": [window], "view": level}), "section"),
        (json!({"ids": [window], "view": 999}), "999"),
        (json!({"ids": [window], "view": "No such view"}), "No such view"),
        (json!({"ids": [window], "view": south, "level": level}), "not both"),
        (json!({"ids": [window], "view": south, "ceiling": true}), "ceiling"),
        (json!({"ids": [window], "view": [1, 2]}), "view"),
    ] {
        let e = s.execute("tag", &bad).unwrap_err();
        assert!(e.contains(says), "{bad}: {e}");
        assert_eq!(s.model.elements, before, "{bad} changed the model");
    }
}

#[test]
fn a_tag_whose_element_leaves_the_view_is_kept_but_not_drawn_until_it_comes_back() {
    let mut s = Session::new();
    let (window, _, south, _) = house(&mut s);
    let t = run(&mut s, "tag", json!({"ids": [window], "view": south}))["ids"][0].as_u64().unwrap();
    // The south wall moved 3 m north, past the elevation's far clip (5 m past its line): the window goes with it, out of sight.
    let wall =
        s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(w) if w.start.1 == 0.0 && w.end.1 == 0.0).then_some(*id));
    let wall = wall.expect("the south wall");
    run(&mut s, "move", json!({"ids": [wall], "by": [0, 3000]}));
    assert!(!s.model.tag_seen_in(south, window));
    assert!(matches!(s.model.elements.get(t), Some(Element::Tag(_))), "the tag is kept");
    assert!(drawn_in(&s, south, t).0.is_none(), "but not drawn while the view doesn't see its window");
    // Back in range, it is drawn again on the window.
    run(&mut s, "move", json!({"ids": [wall], "by": [0, -3000]}));
    assert!(drawn_in(&s, south, t).0.is_some(), "drawn again once the window is back");
}

#[test]
fn a_tag_in_a_callout_of_an_elevation_points_through_its_parent_and_keeps_to_its_region() {
    let mut s = Session::new();
    let (window, _, _, _) = house(&mut s);
    // Another window, 6.5 m along the south wall: outside a callout of the elevation from 2 m to 4.5 m along it.
    let south_wall =
        s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(w) if w.start.1 == 0.0 && w.end.1 == 0.0).then_some(*id));
    let far = run(&mut s, "window", json!({"wall": south_wall.unwrap(), "offset": 6500, "mark": "W2"}))["id"].as_u64().unwrap();
    let callout =
        run(&mut s, "detail_view", json!({"parent": "South", "region": [[2000, 0], [4500, 3000]], "name": "Sill"}))["id"].as_u64().unwrap();
    let t = run(&mut s, "tag", json!({"ids": [window], "view": callout}))["ids"][0].as_u64().unwrap();
    // In the parent's coordinates, as the callout's notes are: where the elevation has it.
    let z = s.model.tag_point(window).unwrap()[2];
    assert_eq!(element(&mut s, t)["at"], json!([3000.0, z]));
    assert!(drawn_in(&s, callout, t).0.is_some(), "drawn in the callout");
    let parent = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Elevation(_)).then_some(*id)).unwrap();
    assert!(drawn_in(&s, parent, t).0.is_none(), "the callout's tag isn't the elevation's");
    // What lies outside the callout's region is refused there, and Tag All there takes only what is inside it.
    let e = s.execute("tag", &json!({"ids": [far], "view": callout})).unwrap_err();
    assert!(e.contains("doesn't see"), "{e}");
    assert!(s.execute("tag", &json!({"view": callout})).unwrap_err().contains("nothing to tag"));
}

#[test]
fn a_tag_sketched_before_the_click_is_drawn_where_the_one_placed_will_be() {
    let mut s = Session::new();
    let (window, door, south, _) = house(&mut s);
    let callout =
        run(&mut s, "detail_view", json!({"parent": "South", "region": [[2000, 0], [4500, 3000]], "name": "Sill"}))["id"].as_u64().unwrap();
    for view in [south, callout] {
        let pixels = render::section_fit(&s.model, view, 1200, 800);
        let sketched = |s: &Session, host: u64| {
            let t = Tag {
                host: s.model.elements.guid(host).unwrap(),
                view: s.model.elements.guid(view),
                ceiling: false,
                offset: Some(crate::geom::P2(300.0, 700.0)),
                leader: Some(true),
                leader_bend: None,
                leader_end: None,
                leader_side: None,
                prefix: String::new(),
                suffix: String::new(),
                above: String::new(),
                below: String::new(),
                found: false,
                by_view: false,
                note: None,
                part: None,
                label: None,
                orientation: Default::default(),
                // As `tag` gives it: its kind's default, if the project has one.
                type_name: s.model.default_tag_type(host).cloned(),
                member: None,
                span: None,
                attach: crate::model::Attach::Middle,
            };
            render::section_tag_sketch(&s.model, view, pixels, &t).map(|d| owned_box(&d, s.model.next_id).unwrap())
        };
        let before = sketched(&s, window).unwrap();
        assert!(sketched(&s, door).is_none(), "what the view doesn't see isn't sketched");
        let t =
            run(&mut s, "tag", json!({"ids": [window], "view": view, "offset": [300, 700], "leader": true}))["ids"][0].as_u64().unwrap();
        let placed = owned_box(&render::section(&s.model, view, pixels), t).unwrap();
        for (a, b) in [before.0, before.1].concat().iter().zip([placed.0, placed.1].concat()) {
            assert!((a - b).abs() < 0.5, "sketched {before:?}, placed {placed:?}");
        }
    }
}

/// The marks of the doors and windows with a tag in `view`, in order.
fn tagged_in(s: &Session, view: u64) -> Vec<String> {
    let mut marks: Vec<String> = (s.model.elements.values())
        .filter_map(|e| match e {
            Element::Tag(t) if t.view == Some(s.model.guid(view)) => match s.model.elements.get(t.host) {
                Some(Element::Door(o) | Element::Window(o)) => Some(o.mark.clone()),
                other => panic!("a tag of {other:?}"),
            },
            _ => None,
        })
        .collect();
    marks.sort();
    marks
}

/// A box of walls with windows on three sides, an elevation of its south side seeing all of it and a section across the middle
/// looking north.
fn windows_all_round(s: &mut Session) -> (Value, u64, u64) {
    let walls = run(s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}))["ids"].clone();
    for (wall, offset, mark) in [(0, 2000, "S1"), (0, 6000, "S2"), (1, 4500, "E1"), (2, 4000, "N1")] {
        run(s, "window", json!({"wall": walls[wall], "offset": offset, "mark": mark}));
    }
    let south = run(s, "elevation", json!({"name": "South", "start": [-500, -3000], "end": [8500, -3000]}))["id"].as_u64().unwrap();
    let mid = run(s, "section", json!({"name": "Mid", "start": [-500, 3000], "end": [8500, 3000]}))["id"].as_u64().unwrap();
    (walls, south, mid)
}

#[test]
fn tag_all_in_a_vertical_view_skips_what_is_hidden_or_edge_on_and_ids_still_tag_it() {
    let mut s = Session::new();
    let (_, south, mid) = windows_all_round(&mut s);
    // From outside, the south wall hides the north one's window, and the east wall's is edge-on.
    run(&mut s, "tag", json!({"view": south}));
    assert_eq!(tagged_in(&s, south), ["S1", "S2"]);
    let e = s.execute("tag", &json!({"view": south})).unwrap_err();
    assert!(e.contains("nothing to tag") && e.contains("`ids`"), "{e}");
    // From the middle, looking north, the north wall's is in the open.
    run(&mut s, "tag", json!({"view": mid}));
    assert_eq!(tagged_in(&s, mid), ["N1"]);
    // One picked is tagged, hidden or not.
    let hidden = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Window(o) if o.mark == "N1").then_some(*id)).unwrap();
    run(&mut s, "tag", json!({"view": south, "ids": [hidden]}));
    assert_eq!(tagged_in(&s, south), ["N1", "S1", "S2"]);
}

#[test]
fn tag_all_skips_a_window_behind_a_wall_and_takes_one_a_column_covers_a_little_of() {
    let mut s = Session::new();
    let (_, south, _) = windows_all_round(&mut s);
    // A garden wall in front of S1; a thin post in front of the middle of S2.
    let screen = run(&mut s, "wall", json!({"points": [[1000, -1500], [3000, -1500]]}))["ids"][0].clone();
    run(&mut s, "column", json!({"at": [6000, -1500]}));
    run(&mut s, "tag", json!({"view": south}));
    assert_eq!(tagged_in(&s, south), ["S2"]);
    // The garden wall gone, S1 is there to tag.
    run(&mut s, "delete", json!({"ids": [screen]}));
    run(&mut s, "tag", json!({"view": south}));
    assert_eq!(tagged_in(&s, south), ["S1", "S2"]);
}

#[test]
fn tag_all_by_category_skips_what_a_wall_hides() {
    let mut s = Session::new();
    let (_, south, mid) = windows_all_round(&mut s);
    // A column inside the box, north of the section's line.
    run(&mut s, "column", json!({"at": [4000, 4500]}));
    let e = s.execute("tag", &json!({"view": south, "category": "column"})).unwrap_err();
    assert!(e.contains("nothing to tag"), "{e}");
    assert_eq!(run(&mut s, "tag", json!({"view": mid, "category": "column"}))["ids"].as_array().map(Vec::len), Some(1));
}

/// Where new tag of element `id` with no offset points in `view`: along its line, and up.
fn pointed(s: &mut Session, view: u64, id: u64) -> (u64, [f64; 2]) {
    let t = run(s, "tag", json!({"view": view, "ids": [id], "offset": [0, 0]}))["ids"][0].as_u64().unwrap();
    let at = element(s, t)["at"].clone();
    (t, [at[0].as_f64().unwrap(), at[1].as_f64().unwrap()])
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1.0 && (a[1] - b[1]).abs() < 1.0
}

/// Issue 1414: a wall could be tagged in a section only where the section had the middle of the whole wall.
#[test]
fn a_wall_is_tagged_where_a_section_cuts_it_with_its_middle_out_of_the_view() {
    let mut s = Session::new();
    let wall = run(&mut s, "wall", json!({"points": [[2000, -1000], [2000, 6000]], "height": 3000}))["ids"][0].as_u64().unwrap();
    // One that passes beside the view, through the box round it, and one that ends short of its line.
    let beside = run(&mut s, "wall", json!({"points": [[3000, -3000], [9000, 3000]]}))["ids"][0].as_u64().unwrap();
    let short = run(&mut s, "wall", json!({"points": [[1000, -3000], [1000, -500]]}))["ids"][0].as_u64().unwrap();
    for (depth, top, up) in [(50, 2500, 1500.0), (2600, 2500, 1500.0), (2600, 1200, 600.0), (50, 1200, 600.0)] {
        let view = run(&mut s, "section", json!({"start": [0, 0], "end": [4000, 0], "depth": depth}))["id"].as_u64().unwrap();
        run(&mut s, "crop", json!({"view": view, "region": [[0, 0], [4000, top]]}));
        let (tag, at) = pointed(&mut s, view, wall);
        assert!(near(at, [2000.0, up]), "depth {depth}, crop {top}: {at:?}");
        assert!(drawn_in(&s, view, tag).0.is_some(), "depth {depth}, crop {top}: drawn");
        for out in [beside, short] {
            let e = s.execute("tag", &json!({"view": view, "ids": [out]})).unwrap_err();
            assert!(e.contains("doesn't see"), "{e}");
        }
        // Tag All takes it too, and no other.
        run(&mut s, "delete", json!({"ids": [tag]}));
        let all = run(&mut s, "tag", json!({"view": view, "category": "wall"}))["ids"].clone();
        assert_eq!(all.as_array().map(Vec::len), Some(1), "depth {depth}, crop {top}: {all}");
        let Some(Element::Tag(t)) = s.model.elements.get(all[0].as_u64().unwrap()) else { panic!("{all}") };
        assert_eq!(t.host, s.model.guid(wall));
    }
}

#[test]
fn a_tag_points_at_the_middle_of_the_part_a_view_has() {
    let mut s = Session::new();
    // A 12 m wall along an elevation of its first 3 m; a slab, a beam, a column and a pipe riser that run out of a section.
    let wall = run(&mut s, "wall", json!({"points": [[0, 8000], [12000, 8000]], "height": 3000}))["ids"][0].as_u64().unwrap();
    let slab = json!({"boundary": [[-9000, -9000], [3000, -9000], [3000, 6000], [-9000, 6000]], "offset": -300});
    let slab = run(&mut s, "floor", slab)["id"].as_u64().unwrap();
    let beam = run(&mut s, "beam", json!({"points": [[3500, -500], [3500, 7500]]}))["ids"][0].as_u64().unwrap();
    let column = run(&mut s, "column", json!({"at": [500, 100], "height": 9000}))["id"].as_u64().unwrap();
    let elevation = run(&mut s, "elevation", json!({"start": [0, 7000], "end": [3000, 7000]}))["id"].as_u64().unwrap();
    let section = run(&mut s, "section", json!({"start": [0, 0], "end": [4000, 0], "depth": 300}))["id"].as_u64().unwrap();
    run(&mut s, "crop", json!({"view": section, "region": [[0, -1000], [4000, 4000]]}));
    let (_, at) = pointed(&mut s, elevation, wall);
    assert!(near(at, [1500.0, 1500.0]), "the wall: {at:?}");
    let thick = s.model.types.floor.values().map(|t| t.thickness).fold(0.0, f64::max);
    let (_, at) = pointed(&mut s, section, slab);
    assert!((at[0] - 1500.0).abs() < 1.0 && at[1] < -300.0 && at[1] > -300.0 - thick, "the slab: {at:?}");
    let (_, at) = pointed(&mut s, section, beam);
    let middle = s.model.tag_point(beam).unwrap()[2];
    assert!(near(at, [3500.0, middle]), "the beam, at the height it has all along: {at:?}");
    let (tag, at) = pointed(&mut s, section, column);
    assert!(near(at, [500.0, 2000.0]), "the column, half way up what shows: {at:?}");
    // The crop taken higher, the tag stays with what shows; off the column, it waits; off it all, it is at the middle as ever.
    run(&mut s, "crop", json!({"view": section, "region": [[0, 6000], [4000, 8000]]}));
    assert_eq!(element(&mut s, tag)["at"], json!([500.0, 7000.0]));
    run(&mut s, "crop", json!({"view": section, "region": [[0, 9500], [4000, 9900]]}));
    assert!(!s.model.tag_seen_in(section, column));
    run(&mut s, "crop", json!({"view": section, "region": null}));
    assert_eq!(element(&mut s, tag)["at"], json!([500.0, 4500.0]));
}

/// A tag type for windows that says its mark, put where `position` says, 2 mm on paper clear.
fn typed(s: &mut Session, name: &str, position: &str) {
    run(
        s,
        "tag_type",
        json!({"name": name, "of": "window", "parts": [{"parameter": "Mark"}], "shape": "box", "position": position, "gap": 2}),
    );
}

#[test]
fn a_tag_of_a_type_stands_in_an_elevation_where_its_type_puts_it_clear_of_the_opening() {
    let mut s = Session::new();
    let (window, _, south, _) = house(&mut s);
    let (width, height) = {
        let w = s.model.opening_type(s.model.elements.get(window).unwrap()).unwrap();
        (w.width, w.height)
    };
    let scale = crate::graphics::scale_of(&s.model, south);
    let mut tag = 0;
    for (position, way) in [("above", (0.0, 1.0)), ("below", (0.0, -1.0)), ("left", (-1.0, 0.0)), ("right", (1.0, 0.0))] {
        typed(&mut s, position, position);
        if tag == 0 {
            tag = run(&mut s, "tag", json!({"ids": [window], "view": south, "type": position}))["ids"][0].as_u64().unwrap();
        } else {
            run(&mut s, "modify", json!({"id": tag, "type": position}));
        }
        let Some(Element::Tag(t)) = s.model.elements.get(tag) else { panic!() };
        assert_eq!(t.offset, None, "{position}: it holds no place of its own");
        let (anchor, head) = s.model.tag_head(t).unwrap();
        let by = head - anchor;
        // Past the opening's edge by the gap and half its own box.
        let edge = if way.0 == 0.0 { height / 2.0 } else { width / 2.0 };
        let along = by.0 * way.0 + by.1 * way.1;
        assert!((by.0 * way.1).abs() < 1e-6 && (by.1 * way.0).abs() < 1e-6, "{position}: straight {by:?}");
        assert!(along > edge + 2.0 * scale && along < edge + 12.0 * scale, "{position}: {along} past {edge}");
        // Drawn there: its box's middle is its head's.
        let (drawn, view) = drawn_in(&s, south, tag);
        let ((lo, hi), at) = (drawn.unwrap(), view.px(head));
        assert!(((lo[0] + hi[0]) / 2.0 - at.0).abs() < 1.0 && ((lo[1] + hi[1]) / 2.0 - at.1).abs() < 1.0, "{position}");
    }
    // A taller window pushes it out; the elevation at a coarser scale does too, its gap and box as big on paper as before.
    let far = |s: &Session| {
        let Some(Element::Tag(t)) = s.model.elements.get(tag) else { panic!() };
        s.model.tag_place(t).length()
    };
    let before = far(&s);
    run(&mut s, "scale", json!({"view": south, "scale": scale * 2.0}));
    assert!(far(&s) > before + scale, "{} after {before}", far(&s));
}

#[test]
fn a_tag_in_an_elevation_goes_to_the_window_put_where_its_window_was() {
    let mut s = Session::new();
    let (window, door, south, _) = house(&mut s);
    typed(&mut s, "Mark", "above");
    let tag = run(&mut s, "tag", json!({"ids": [window], "view": south, "type": "Mark"}))["ids"][0].as_u64().unwrap();
    let guid = s.model.guid(tag);
    let wall =
        s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(w) if w.start.1 == 0.0 && w.end.1 == 0.0).then_some(*id));
    run(&mut s, "delete", json!({"ids": [window]}));
    assert!(s.model.elements.id(guid).is_none());
    // One elsewhere in the wall is not there; one at the place is.
    run(&mut s, "window", json!({"wall": wall.unwrap(), "offset": 6500}));
    assert!(s.model.elements.id(guid).is_none());
    let new = run(&mut s, "window", json!({"wall": wall.unwrap(), "offset": 3000}))["id"].as_u64().unwrap();
    let back = s.model.elements.id(guid).expect("its tag is back");
    let Some(Element::Tag(t)) = s.model.elements.get(back) else { panic!() };
    assert_eq!((s.model.elements.id(t.host), t.offset), (Some(new), None));
    assert!(drawn_in(&s, south, back).0.is_some());
    // A leader's end is not dropped on another there: its points are not the plan's.
    assert_eq!(s.model.tag_host_at(t, s.model.anchor(door).unwrap()), None);
}

#[test]
fn moving_a_tagged_wall_in_plan_leaves_its_tags_in_an_elevation_where_they_stand_on_it() {
    let mut s = Session::new();
    let (window, _, south, _) = house(&mut s);
    let tag = run(&mut s, "tag", json!({"ids": [window], "view": south, "offset": [300, 700], "type": null}))["ids"][0].as_u64().unwrap();
    let everything: Vec<Id> = s.model.elements.iter().filter(|(_, e)| !matches!(e, Element::Level(_))).map(|(id, _)| *id).collect();
    run(&mut s, "move", json!({"ids": everything, "by": [1000, 500]}));
    let Some(Element::Tag(t)) = s.model.elements.get(tag) else { panic!() };
    assert_eq!(t.offset, Some(crate::geom::P2(300.0, 700.0)));
}
