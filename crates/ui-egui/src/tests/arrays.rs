//! Modify > Array (AR), driven as a user drives it: a dialog asks how (a tile for each layout and each method, drawn),
//! then the clicks its layout takes, and the array is made; one of its groups selected shows the count on the plan, which a
//! click types anew, and a grip that drags the spacing. Properties has its count, its spacing and Dissolve.

use super::*;
use crate::array::Step;
use bimcraft_core::array as core_array;

const COLUMN: &str = r#"column {"at": [0, 0]}"#;

/// Where the groups of the array group `g` is in stand, in order.
fn items(h: &Harness<BimApp>, g: Id) -> Vec<P2> {
    let m = &h.state().session.model;
    let a = core_array::of_group(m, g).and_then(|id| core_array::get(m, id)).unwrap_or_else(|| panic!("{g} is in no array"));
    a.members
        .iter()
        .filter_map(|guid| m.elements.id(*guid))
        .map(|id| bimcraft_core::groups::instance(m.elements.get(id).unwrap()).unwrap().placement.at)
        .collect()
}

fn near(a: &[P2], b: &[P2]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(p, q)| p.dist(*q) < 1.0)
}

/// The column selected, and Array's dialog asked for.
fn arraying(h: &mut Harness<BimApp>) {
    click(h, P2(0.0, 0.0));
    assert_eq!(h.state().selection.len(), 1);
    shortcut(h, "AR");
    assert_eq!(h.state().tool, Tool::Array(Step::Choose), "AR is Array's shortcut, and its dialog asks how first");
}

#[test]
fn a_linear_array_by_increment_puts_the_second_item_at_the_click_and_shows_its_count_to_type() {
    let mut h = wide(COLUMN);
    arraying(&mut h);
    for tile in ["Linear", "Radial", "Matrix", "Along Path", "Elevate", "Increment", "Distribute", "Distribute −1", "Spread"] {
        assert!(h.query_by_label(tile).is_some(), "{tile} has its tile");
    }
    type_into(&mut h, "Number:", "4");
    press(&mut h, "OK");
    assert_eq!(h.state().tool, Tool::Array(Step::First));
    click(&mut h, P2(0.0, 0.0));
    assert_eq!(h.state().tool, Tool::Array(Step::Second(P2(0.0, 0.0))));
    // The items follow the cursor before the click.
    h.hover_at(h.state().screen(P2(400.0, 0.0)));
    h.run();
    click(&mut h, P2(600.0, 0.0));
    assert_eq!(h.state().tool, Tool::Modify);
    let &[g] = h.state().selection.as_slice() else { panic!("one group selected: {:?}", h.state().selection) };
    let row = |n: usize| (0..n).map(|i| P2(600.0 * i as f64, 0.0)).collect::<Vec<_>>();
    assert!(near(&items(&h, g), &row(4)), "{:?}", items(&h, g));
    assert_eq!(h.state().session.history().last(), Some(&"Array"), "one step to undo");
    // Its count on the plan: a click types a new one, at the same spacing.
    retype(&mut h, "Array count 4", "6");
    assert!(near(&items(&h, g), &row(6)), "{:?}", items(&h, g));
}

fn retype(h: &mut Harness<BimApp>, label: &str, now: &str) {
    h.get_by_label(label).click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text(now.into()));
    h.run();
    key(h, Key::Enter);
}

#[test]
fn the_grip_drags_the_spacing_and_distribute_measures_to_the_last() {
    let mut h = wide(COLUMN);
    arraying(&mut h);
    pick(&mut h, Role::RadioButton, "Distribute");
    type_into(&mut h, "Number:", "3");
    press(&mut h, "OK");
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(4000.0, 0.0));
    let g = h.state().selection[0];
    assert!(near(&items(&h, g), &[P2(0.0, 0.0), P2(2000.0, 0.0), P2(4000.0, 0.0)]), "{:?}", items(&h, g));
    // The grip is at the last item; dragged, the last goes where it stops and the rest spread between.
    drag(&mut h, P2(4000.0, 0.0), P2(6000.0, 0.0));
    assert!(near(&items(&h, g), &[P2(0.0, 0.0), P2(3000.0, 0.0), P2(6000.0, 0.0)]), "{:?}", items(&h, g));
    assert_eq!(h.state().session.history().last(), Some(&"Edit Array"));
}

#[test]
fn a_radial_array_turns_round_the_centre_by_the_angle_typed() {
    let mut h = wide(COLUMN);
    arraying(&mut h);
    pick(&mut h, Role::RadioButton, "Radial");
    pick(&mut h, Role::RadioButton, "Distribute");
    type_into(&mut h, "Number:", "4");
    type_into(&mut h, "Angle in all:", "360");
    press(&mut h, "OK");
    click(&mut h, P2(0.0, -800.0));
    let g = h.state().selection[0];
    // Counter-clockwise, as angles go: from north of the centre to west of it first.
    let want = [P2(0.0, 0.0), P2(-800.0, -800.0), P2(0.0, -1600.0), P2(800.0, -800.0)];
    assert!(near(&items(&h, g), &want), "{:?}", items(&h, g));
}

#[test]
fn elevate_stacks_groups_each_the_rise_higher_and_array_asks_for_a_selection_first() {
    let mut h = wide(COLUMN);
    shortcut(&mut h, "AR");
    assert!(h.state().status.error && h.state().status.text.contains("select what to array"), "{:?}", h.state().status);
    assert_eq!(h.state().tool, Tool::Modify);
    arraying(&mut h);
    pick(&mut h, Role::RadioButton, "Elevate");
    type_into(&mut h, "Number:", "3");
    press(&mut h, "OK");
    assert!(h.query_by_label("Type the rise: how much higher each copy is.").is_some(), "a rise is asked for in the dialog");
    type_into(&mut h, "Rise:", "500");
    press(&mut h, "OK");
    let g = h.state().selection[0];
    assert_eq!(rises(&h, g), [0.0, 500.0, 1000.0], "each group its rise higher than the one under it");
    assert!(near(&items(&h, g), &[P2(0.0, 0.0); 3]), "straight up: {:?}", items(&h, g));
}

/// How far up from its level each group of the array group `g` is in stands, in order.
fn rises(h: &Harness<BimApp>, g: Id) -> Vec<f64> {
    let m = &h.state().session.model;
    let a = core_array::of_group(m, g).and_then(|id| core_array::get(m, id)).unwrap();
    a.members
        .iter()
        .filter_map(|guid| m.elements.id(*guid))
        .map(|id| (bimcraft_core::groups::instance(m.elements.get(id).unwrap()).unwrap().placement.rise).round())
        .collect()
}

/// Array asked for with `count`, Increment, the column selected (it is the selection however the view shows it).
fn array_of(h: &mut Harness<BimApp>, count: &str) {
    for _ in 0..3 {
        h.run();
    }
    h.state_mut().selection = ids(h, "column");
    shortcut(h, "AR");
    assert_eq!(h.state().tool, Tool::Array(Step::Choose), "{:?}", h.state().status);
    type_into(h, "Number:", count);
    press(h, "OK");
}

#[test]
fn in_a_section_an_array_goes_up_the_drawing_plane_its_items_outlined_before_the_click() {
    let mut h = app_at(&format!("{COLUMN}\nsection {{\"start\": [-1000, -2000], \"end\": [9000, -2000]}}"), 0.05);
    browse(&mut h, "Section 1");
    array_of(&mut h, "3");
    let board = h.state().array_board().expect("a section's drawing plane");
    assert!(!board.plan && !board.detail);
    let start = board.project([0.0, 0.0, 0.0]);
    click(&mut h, start);
    assert_eq!(h.state().tool, Tool::Array(Step::Second(start)), "{:?}", h.state().status);
    let up = start + P2(0.0, 1000.0);
    h.hover_at(h.state().screen(up));
    h.run();
    let pv = h.state().array_preview(up, None).expect("a preview");
    let edges = h.state().array_edges(&pv);
    assert!(!edges.is_empty(), "its items' outlines");
    assert!(edges.iter().flatten().any(|q| q[2] > 1900.0), "the top item's a metre and more up: {:?}", &edges[..4]);
    click(&mut h, up);
    assert_eq!(h.state().tool, Tool::Modify, "{:?}", h.state().status);
    let g = h.state().selection[0];
    assert_eq!(rises(&h, g), [0.0, 1000.0, 2000.0]);
    assert!(near(&items(&h, g), &[P2(0.0, 0.0); 3]), "up, not across: {:?}", items(&h, g));
}

#[test]
fn in_the_3d_view_an_array_lies_on_the_work_plane_level_or_tilted() {
    let mut h = app(COLUMN);
    press(&mut h, "Default 3D View");
    array_of(&mut h, "3");
    // On the level: across it, as in a plan.
    let click3 = |h: &mut Harness<BimApp>, q: [f64; 3]| {
        let at = h.state().screen3(q);
        for _ in 0..3 {
            h.hover_at(at);
            h.run();
        }
        click_at(h, at);
    };
    // Away from the column, whose corners a point snaps to.
    click3(&mut h, [0.0, -600.0, 0.0]);
    assert!(matches!(h.state().tool, Tool::Array(Step::Second(_))), "{:?} {:?}", h.state().tool, h.state().status);
    let to = h.state().screen3([1500.0, -600.0, 0.0]);
    h.hover_at(to);
    h.run();
    let board = h.state().array_board().unwrap();
    let pv = h.state().array_preview(board.project([1500.0, -600.0, 0.0]), None).expect("a preview");
    assert!(h.state().array_edges(&pv).iter().flatten().any(|q| q[0] > 2900.0), "the last item's outline");
    click3(&mut h, [1500.0, -600.0, 0.0]);
    assert_eq!(h.state().tool, Tool::Modify, "{:?}", h.state().status);
    let g = h.state().selection[0];
    let along: Vec<f64> = items(&h, g).iter().map(|q| (q.0 / 10.0).round() * 10.0).collect();
    assert_eq!(along, [0.0, 1500.0, 3000.0], "{:?}", items(&h, g));
    // On a plane tilted half way up: along it is north and up alike.
    let mut h = app(&format!("{COLUMN}\nwork_plane {{\"surface\": {{\"point\": [0, 0, 0], \"normal\": [0, -0.70710678, 0.70710678]}}}}"));
    press(&mut h, "Default 3D View");
    array_of(&mut h, "3");
    let board = h.state().array_board().unwrap();
    assert!((board.up[1] - board.up[2]).abs() < 1e-6 && board.up[2] > 0.5, "the plane's up runs north and up: {:?}", board.up);
    let base = board.project([1500.0, 0.0, 0.0]);
    click3(&mut h, board.point(base));
    click3(&mut h, board.point(base + P2(0.0, 1414.21)));
    assert_eq!(h.state().tool, Tool::Modify, "{:?}", h.state().status);
    let g = h.state().selection[0];
    let north: Vec<f64> = items(&h, g).iter().map(|q| (q.1 / 10.0).round() * 10.0).collect();
    let up: Vec<f64> = rises(&h, g).iter().map(|z| (z / 10.0).round() * 10.0).collect();
    assert_eq!((north, up), (vec![0.0, 1000.0, 2000.0], vec![0.0, 1000.0, 2000.0]));
}

#[test]
fn a_door_arrays_along_its_wall_and_items_past_the_end_of_a_path_are_left_out_saying_so() {
    let mut h = wide(
        r#"@w = wall {"points": [[0, 0], [10000, 0]], "height": 3000}
door {"wall": "@w.ids.0", "offset": 1000}"#,
    );
    h.state_mut().selection = ids(&h, "door");
    shortcut(&mut h, "AR");
    type_into(&mut h, "Number:", "3");
    press(&mut h, "OK");
    click(&mut h, P2(1000.0, 0.0));
    // Clicked off the wall, it's the distance along it that counts.
    click(&mut h, P2(2500.0, 400.0));
    assert_eq!(h.state().tool, Tool::Modify, "{:?}", h.state().status);
    let m = &h.state().session.model;
    let mut offsets: Vec<f64> = ids(&h, "door")
        .iter()
        .filter_map(|d| match m.elements.get(*d) {
            Some(Element::Door(o)) => Some(o.offset.round()),
            _ => None,
        })
        .collect();
    offsets.sort_by(f64::total_cmp);
    let want = [1000.0, 2500.0, 4000.0];
    assert!(offsets.len() == 3 && offsets.iter().zip(want).all(|(o, w)| (o - w).abs() <= 10.0), "{offsets:?}");
    assert!(core_array::of_group(m, ids(&h, "door")[0]).is_some(), "kept as an array");
    // Along a path 1200 mm long, 4 items 800 apart: 2 fit, and only those are made.
    let mut h = wide(&format!("{COLUMN}\nwall {{\"points\": [[1200, 1000], [0, 1000]]}}"));
    arraying(&mut h);
    pick(&mut h, Role::RadioButton, "Along Path");
    type_into(&mut h, "Number:", "4");
    press(&mut h, "OK");
    click(&mut h, P2(600.0, 1000.0));
    assert!(matches!(h.state().tool, Tool::Array(Step::Along(_))), "{:?}", h.state().status);
    let pv = h.state().array_preview(P2(800.0, 1000.0), None).expect("a preview of those that fit");
    assert_eq!((pv.layout.items(), pv.asked), (2, Some(4)));
    assert!(pv.words().contains("2 of 4"), "{}", pv.words());
    click(&mut h, P2(800.0, 1000.0));
    assert_eq!(h.state().tool, Tool::Modify, "{:?}", h.state().status);
    assert!(h.state().status.text.contains("2 of the 4"), "{:?}", h.state().status);
    assert_eq!(items(&h, h.state().selection[0]).len(), 2);
}

#[test]
fn properties_shows_the_array_and_dissolve_lets_its_groups_go() {
    let mut h = wide(COLUMN);
    arraying(&mut h);
    press(&mut h, "OK");
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(1000.0, 0.0));
    let g = h.state().selection[0];
    assert!(h.query_by_label("Dissolve Array").is_some(), "Properties has the array's own group");
    press(&mut h, "Dissolve Array");
    let m = &h.state().session.model;
    assert!(core_array::of_group(m, g).is_none());
    assert_eq!(m.elements.iter().filter(|(_, e)| matches!(e, Element::ModelGroup(_))).count(), 3, "its groups stay");
}

#[test]
fn a_path_array_follows_the_wall_clicked_from_its_end_nearer_the_selection() {
    let mut h = wide(&format!("{COLUMN}\nwall {{\"points\": [[1200, 1000], [0, 1000]]}}"));
    arraying(&mut h);
    pick(&mut h, Role::RadioButton, "Along Path");
    pick(&mut h, Role::RadioButton, "Distribute");
    type_into(&mut h, "Number:", "3");
    press(&mut h, "OK");
    assert_eq!(h.state().tool, Tool::Array(Step::Path));
    click(&mut h, P2(600.0, 1000.0));
    assert_eq!(h.state().tool, Tool::Modify, "{:?}", h.state().status);
    let g = h.state().selection[0];
    assert!(near(&items(&h, g), &[P2(0.0, 0.0), P2(600.0, 0.0), P2(1200.0, 0.0)]), "{:?}", items(&h, g));
}

/// What Array looks like, for a person to look at: `BIMCRAFT_ARRAY_DUMP=<folder>` writes its dialog, the items before the last
/// click and an array's count and grip on the plan, in Rev's ribbon, in each look.
#[test]
fn array_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_ARRAY_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let save = |h: &mut Harness<BimApp>, name: &str| {
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}.png"))).unwrap();
    };
    for look in ["Light", "Dark", "Dark UI, Light Canvas"] {
        let mut h = wide(&format!("{COLUMN}\nwall {{\"points\": [[-2000, 2500], [6000, 2500]]}}"));
        press(&mut h, "View");
        press(&mut h, "Dark Mode");
        pick(&mut h, Role::RadioButton, look);
        key(&mut h, Key::Escape);
        let tag = look.replace([',', ' '], "").to_lowercase();
        arraying(&mut h);
        pick(&mut h, Role::RadioButton, "Distribute");
        type_into(&mut h, "Number:", "5");
        save(&mut h, &format!("array-dialog-{tag}"));
        pick(&mut h, Role::RadioButton, "Radial");
        save(&mut h, &format!("array-dialog-radial-{tag}"));
        pick(&mut h, Role::RadioButton, "Linear");
        press(&mut h, "OK");
        click(&mut h, P2(0.0, 0.0));
        h.hover_at(h.state().screen(P2(4000.0, 0.0)));
        save(&mut h, &format!("array-preview-{tag}"));
        click(&mut h, P2(4000.0, 0.0));
        save(&mut h, &format!("array-made-{tag}"));
    }
}

/// `text` typed on the keyboard with the view in hand (no field focused), then Enter: as a wall's length is typed.
fn typed_enter(h: &mut Harness<BimApp>, text: &str) {
    h.event(Event::Text(text.into()));
    h.run();
    key(h, Key::Enter);
}

#[test]
fn the_spacing_in_properties_keeps_what_is_typed_until_enter() {
    let mut h = wide(COLUMN);
    arraying(&mut h);
    type_into(&mut h, "Number:", "3");
    press(&mut h, "OK");
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(1000.0, 0.0));
    let g = h.state().selection[0];
    // Typed a digit at a time, each frame drawn between: what is typed stays in the field.
    h.get_by_label("Spacing").focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    for c in ["7", "5", "0"] {
        h.event(Event::Text(c.into()));
        h.run();
        h.run();
    }
    assert!(near(&items(&h, g), &[P2(0.0, 0.0), P2(1000.0, 0.0), P2(2000.0, 0.0)]), "nothing changes before Enter");
    key(&mut h, Key::Enter);
    assert!(near(&items(&h, g), &[P2(0.0, 0.0), P2(750.0, 0.0), P2(1500.0, 0.0)]), "{:?}", items(&h, g));
    assert_eq!(h.state().session.history().last(), Some(&"Edit Array"));
}

#[test]
fn a_spacing_typed_while_pulling_puts_the_items_that_far_apart_toward_the_cursor() {
    // In a plan: 600 typed with the cursor out east and a little north, Enter.
    let mut h = wide(COLUMN);
    arraying(&mut h);
    type_into(&mut h, "Number:", "3");
    press(&mut h, "OK");
    click(&mut h, P2(0.0, 0.0));
    h.hover_at(h.state().screen(P2(2000.0, 0.0)));
    h.run();
    h.event(Event::Text("600".into()));
    h.run();
    let pv = h.state().array_preview(h.state().array_aimed(P2(2000.0, 0.0)), None).expect("a preview");
    assert!(pv.words().contains("3 items"), "{}", pv.words());
    key(&mut h, Key::Enter);
    assert_eq!(h.state().tool, Tool::Modify, "{:?}", h.state().status);
    let g = h.state().selection[0];
    assert!(near(&items(&h, g), &[P2(0.0, 0.0), P2(600.0, 0.0), P2(1200.0, 0.0)]), "{:?}", items(&h, g));
    // In a section: up the drawing plane.
    let mut h = app_at(&format!("{COLUMN}\nsection {{\"start\": [-1000, -2000], \"end\": [9000, -2000]}}"), 0.05);
    browse(&mut h, "Section 1");
    array_of(&mut h, "3");
    let board = h.state().array_board().unwrap();
    let start = board.project([0.0, 0.0, 0.0]);
    click(&mut h, start);
    h.hover_at(h.state().screen(start + P2(0.0, 2500.0)));
    h.run();
    typed_enter(&mut h, "800");
    assert_eq!(h.state().tool, Tool::Modify, "{:?}", h.state().status);
    assert_eq!(rises(&h, h.state().selection[0]), [0.0, 800.0, 1600.0]);
    // In the 3D view: along the work plane.
    let mut h = app(COLUMN);
    press(&mut h, "Default 3D View");
    array_of(&mut h, "3");
    let board = h.state().array_board().unwrap();
    let at = h.state().screen3([0.0, 0.0, 0.0]);
    for _ in 0..3 {
        h.hover_at(at);
        h.run();
    }
    click_at(&mut h, at);
    let Tool::Array(Step::Second(first)) = h.state().tool else { panic!("{:?} {:?}", h.state().tool, h.state().status) };
    for _ in 0..3 {
        h.hover_at(h.state().screen3(board.point(first + P2(1500.0, 0.0))));
        h.run();
    }
    h.event(Event::Text("700".into()));
    h.run();
    key(&mut h, Key::Enter);
    assert_eq!(h.state().tool, Tool::Modify, "{:?}", h.state().status);
    let g = h.state().selection[0];
    let along: Vec<f64> = items(&h, g).iter().map(|q| (q.0 - items(&h, g)[0].0).round()).collect();
    assert_eq!(along, [0.0, 700.0, 1400.0], "{:?}", items(&h, g));
}

#[test]
fn in_the_3d_view_array_points_snap_to_the_corners_seen_taken_onto_the_work_plane() {
    let mut h = app(&format!("{COLUMN}\nwall {{\"points\": [[0, 3000], [4000, 3000]], \"width\": 200, \"height\": 3000}}"));
    press(&mut h, "Default 3D View");
    array_of(&mut h, "2");
    // A few pixels off the wall's top corner: the point is the corner's, on the level's plane under it.
    let corner = [4000.0, 2900.0, 3000.0];
    let at = h.state().screen3(corner) + egui::vec2(3.0, 2.0);
    for _ in 0..3 {
        h.hover_at(at);
        h.run();
    }
    click_at(&mut h, at);
    let board = h.state().array_board().unwrap();
    let Tool::Array(Step::Second(first)) = h.state().tool else { panic!("{:?} {:?}", h.state().tool, h.state().status) };
    assert!((board.point(first)[0] - 4000.0).abs() < 1e-6 && (board.point(first)[1] - 2900.0).abs() < 1e-6, "{:?}", board.point(first));
}

#[test]
fn a_matrix_takes_its_rows_from_a_third_click_across_the_first_row() {
    let mut h = wide(COLUMN);
    arraying(&mut h);
    pick(&mut h, Role::RadioButton, "Matrix");
    type_into(&mut h, "Number:", "3");
    type_into(&mut h, "Rows:", "2");
    press(&mut h, "OK");
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(1000.0, 0.0));
    // The first row is shown, not made: the rows are still to be pulled across it.
    assert!(matches!(h.state().tool, Tool::Array(Step::Third(..))), "{:?} {:?}", h.state().tool, h.state().status);
    assert!(h.state().session.history().last() != Some(&"Array"), "nothing made at the second click");
    h.hover_at(h.state().screen(P2(0.0, 800.0)));
    h.run();
    let pv = h.state().array_preview(P2(0.0, 800.0), None).expect("both rows previewed");
    assert_eq!(pv.layout.items(), 6);
    click(&mut h, P2(0.0, 800.0));
    assert_eq!(h.state().tool, Tool::Modify, "{:?}", h.state().status);
    let g = h.state().selection[0];
    let mut got = items(&h, g);
    got.sort_by(|a, b| (a.1, a.0).partial_cmp(&(b.1, b.0)).unwrap());
    let want: Vec<P2> = [0.0, 800.0].iter().flat_map(|y| [0.0, 1000.0, 2000.0].map(|x| P2(x, *y))).collect();
    assert!(near(&got, &want), "{got:?}");
    // Typed too: 1200 across, Enter, then 600 up, Enter.
    let mut h = wide(COLUMN);
    arraying(&mut h);
    pick(&mut h, Role::RadioButton, "Matrix");
    type_into(&mut h, "Number:", "3");
    type_into(&mut h, "Rows:", "2");
    press(&mut h, "OK");
    click(&mut h, P2(0.0, 0.0));
    h.hover_at(h.state().screen(P2(3000.0, 0.0)));
    h.run();
    typed_enter(&mut h, "1200");
    assert!(matches!(h.state().tool, Tool::Array(Step::Third(..))), "{:?} {:?}", h.state().tool, h.state().status);
    h.hover_at(h.state().screen(P2(0.0, 1500.0)));
    h.run();
    typed_enter(&mut h, "600");
    assert_eq!(h.state().tool, Tool::Modify, "{:?}", h.state().status);
    let g = h.state().selection[0];
    let mut got = items(&h, g);
    got.sort_by(|a, b| (a.1, a.0).partial_cmp(&(b.1, b.0)).unwrap());
    let want: Vec<P2> = [0.0, 600.0].iter().flat_map(|y| [0.0, 1200.0, 2400.0].map(|x| P2(x, *y))).collect();
    assert!(near(&got, &want), "{got:?}");
}
