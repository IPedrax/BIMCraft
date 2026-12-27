//! Join Geometry, Switch Join Order and Unjoin Geometry on project plans.

use super::*;
use crate::JoinMode;

/// A wall along x at y 2000 and a floor through its foot (from 100 to 300 up), whose south edge runs along y 0; a second
/// wall at y 9000, clear of both; a column, which doesn't join.
const CROSSING: &str = r#"wall {"points": [[0, 2000], [6000, 2000]], "height": 3000}
floor {"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "offset": 300}
wall {"points": [[0, 9000], [6000, 9000]], "height": 3000}
column {"at": [9000, 2000]}"#;

/// On the wall, on the floor's south edge, on the far wall and on the column.
const WALL: P2 = P2(1000.0, 2000.0);
const FLOOR: P2 = P2(3000.0, 0.0);
const FAR: P2 = P2(3000.0, 9000.0);
const COLUMN: P2 = P2(9000.0, 2000.0);

/// The joins there are, as (the one that cuts, the one it cuts).
fn joins(h: &Harness<BimApp>) -> Vec<(Id, Id)> {
    let m = &h.state().session.model;
    m.elements.iter().flat_map(|(id, e)| e.joined_by().iter().filter_map(|g| m.elements.id(*g)).map(|by| (by, *id))).collect()
}

fn wall_and_floor(h: &Harness<BimApp>) -> (Id, Id) {
    (ids(h, "wall")[0], ids(h, "floor")[0])
}

#[test]
fn join_takes_one_then_the_other_and_switch_and_unjoin_change_it() {
    let mut h = app(CROSSING);
    let (w, f) = wall_and_floor(&h);
    topmost(&mut h, "Modify");
    press_in_panel(&mut h, "Geometry", "Join");
    press(&mut h, "Join Geometry");
    assert!(h.state().prompt().contains("first"), "{}", h.state().prompt());
    // A column doesn't join: a click on it picks nothing.
    click(&mut h, COLUMN);
    assert!(matches!(h.state().tool, Tool::JoinGeometry { first: None, .. }));
    click(&mut h, WALL);
    assert_eq!(h.state().tool, Tool::JoinGeometry { mode: JoinMode::Join, first: Some(w) });
    assert!(h.state().prompt().contains("cuts"), "{}", h.state().prompt());
    h.hover_at(h.state().screen(FLOOR));
    save_cut_join_screenshot(&mut h, "join-wall-floor-pick");
    // The one picked isn't the second too.
    click(&mut h, WALL);
    assert_eq!(joins(&h), []);
    click(&mut h, FLOOR);
    assert_eq!(joins(&h), [(w, f)], "{:?}", h.state().status);
    // The plan reports the join in its status bar.
    let said = |h: &Harness<BimApp>| (h.state().status.text.clone(), h.state().status.error);
    assert_eq!(said(&h), (format!("Joined: Wall {w} cuts Floor {f}."), false));
    // The tool goes on, for the next pair.
    assert_eq!(h.state().tool, Tool::JoinGeometry { mode: JoinMode::Join, first: None });
    // Switch Join Order, the pair picked either way round: the cutter first, then the one it cuts first.
    press_in_panel(&mut h, "Geometry", "Join");
    press(&mut h, "Switch Join Order");
    click(&mut h, WALL);
    click(&mut h, FLOOR);
    assert_eq!(joins(&h), [(f, w)], "{:?}", h.state().status);
    assert_eq!(said(&h), (format!("Switched: Floor {f} now cuts Wall {w}."), false));
    click(&mut h, WALL);
    click(&mut h, FLOOR);
    assert_eq!(joins(&h), [(w, f)], "{:?}", h.state().status);
    assert_eq!(said(&h), (format!("Switched: Wall {w} now cuts Floor {f}."), false));
    // Unjoin Geometry, the one that is cut picked first.
    press_in_panel(&mut h, "Geometry", "Join");
    press(&mut h, "Unjoin Geometry");
    click(&mut h, FLOOR);
    click(&mut h, WALL);
    assert_eq!(joins(&h), [], "{:?}", h.state().status);
    assert_eq!(said(&h), (format!("Unjoined: Floor {f} and Wall {w}."), false));
    // One undo step each.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(joins(&h), [(w, f)]);
    // And Unjoin the other way round, the cutter first.
    click(&mut h, WALL);
    click(&mut h, FLOOR);
    assert_eq!(joins(&h), [], "{:?}", h.state().status);
}

/// A room's four walls and its floor drawn on their centre lines, through their feet: at every edge of the floor a wall is
/// drawn too.
const ROOM: &str = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true, "height": 3000}
floor {"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "offset": 300}"#;

#[test]
fn a_floor_on_its_walls_centre_lines_is_picked_after_its_wall_and_tab_picks_it_first() {
    let mut h = app(ROOM);
    let f = ids(&h, "floor")[0];
    let m = h.state().session.model.clone();
    // The south wall, whichever way it was drawn.
    let south = ids(&h, "wall").into_iter().find(|id| m.wall(*id).is_some_and(|w| w.start.1 == 0.0 && w.end.1 == 0.0)).unwrap();
    let edge = P2(4000.0, 0.0);
    shortcut(&mut h, "JO");
    // The wall is what the plan draws nearest; the second pick, at the same place, takes the other kind there: the floor.
    click(&mut h, edge);
    assert_eq!(h.state().tool, Tool::JoinGeometry { mode: JoinMode::Join, first: Some(south) });
    assert!(h.state().prompt().contains("Tab"), "{}", h.state().prompt());
    click(&mut h, edge);
    assert_eq!(joins(&h), [(south, f)], "{:?}", h.state().status);
    // Unjoined again; then the floor first: Tab steps on from the wall to it.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(joins(&h), []);
    h.hover_at(h.state().screen(edge));
    h.run();
    key(&mut h, Key::Tab);
    click(&mut h, edge);
    assert_eq!(h.state().tool, Tool::JoinGeometry { mode: JoinMode::Join, first: Some(f) });
    click(&mut h, edge);
    assert_eq!(joins(&h), [(f, south)], "{:?}", h.state().status);
    // At a corner two walls and the floor are under the cursor: with a wall first, the floor, and Tab steps to the other wall.
    let corner = P2(0.0, 0.0);
    click(&mut h, P2(0.0, 3000.0));
    let west = match h.state().tool {
        Tool::JoinGeometry { first: Some(w), .. } => w,
        ref tool => panic!("{tool:?}"),
    };
    assert!(west != south && west != f);
    h.hover_at(h.state().screen(corner));
    h.run();
    key(&mut h, Key::Tab);
    click(&mut h, corner);
    assert!(joins(&h).contains(&(west, south)), "{:?} {:?}", joins(&h), h.state().status);
}

#[test]
fn the_prompt_names_what_the_plan_shows_and_a_first_pick_is_this_plans() {
    let mut h = app(CROSSING);
    shortcut(&mut h, "JO");
    assert_eq!(h.state().prompt(), "Pick the first to join: a wall, a floor or a roof. Tab steps through what is under the cursor.");
    click(&mut h, WALL);
    assert!(matches!(h.state().tool, Tool::JoinGeometry { first: Some(_), .. }));
    // Another plan: the pick was the first one's, and is let go of.
    let level = match h.state().sheet {
        Sheet::Plan(level) => level,
        sheet => panic!("{sheet:?}"),
    };
    h.state_mut().open_sheet(Sheet::Ceiling(level));
    h.run();
    assert_eq!(h.state().tool, Tool::JoinGeometry { mode: JoinMode::Join, first: None });
    // A ceiling plan shows walls and ceilings, not floors.
    assert_eq!(h.state().prompt(), "Pick the first to join: a wall or a ceiling. Tab steps through what is under the cursor.");
}

#[test]
fn a_first_pick_that_is_gone_is_let_go_of_for_join_and_for_cut() {
    for letters in ["JO", "GU"] {
        let mut h = app(CROSSING);
        let w = ids(&h, "wall")[0];
        shortcut(&mut h, letters);
        click(&mut h, WALL);
        assert!(
            matches!(h.state().tool, Tool::JoinGeometry { first: Some(_), .. } | Tool::CutGeometry { target: Some(_), .. }),
            "{letters}: {:?}",
            h.state().tool
        );
        // The wall goes, as an undo of its making takes it.
        h.state_mut().session.execute("delete", &json!({"ids": [w]})).unwrap();
        h.run();
        assert!(
            matches!(h.state().tool, Tool::JoinGeometry { first: None, .. } | Tool::CutGeometry { target: None, .. }),
            "{letters}: {:?}",
            h.state().tool
        );
        // The next click is a first pick again, not a second with nothing before it.
        click(&mut h, FAR);
        assert!(!h.state().status.error, "{letters}: {:?}", h.state().status);
    }
}

#[test]
fn a_join_onto_one_cut_by_as_many_as_may_be_is_refused_in_the_windows_words() {
    // A hundred walls far off, each named in the floor's `joined_by`: the most one may have.
    let most = bimcraft_core::model::MAX_JOINS;
    let far: String = (0..most).map(|i| format!("\nwall {{\"points\": [[0, {y}], [1000, {y}]]}}", y = 20000 + 500 * i)).collect();
    let mut h = app(&format!("{CROSSING}{far}"));
    let (_, f) = wall_and_floor(&h);
    let m = h.state_mut().session.model_mut();
    let cutters: Vec<Guid> = m.elements.iter().filter(|(_, e)| e.category() == "wall").skip(2).map(|(id, _)| m.guid(*id)).collect();
    assert_eq!(cutters.len(), most);
    *m.elements.get_mut(f).and_then(Element::joined_by_mut).unwrap() = cutters;
    h.run();
    shortcut(&mut h, "JO");
    click(&mut h, WALL);
    click(&mut h, FLOOR);
    assert_eq!(joins(&h).len(), most);
    let status = &h.state().status;
    assert!(status.error, "{status:?}");
    assert_eq!(status.text, "The one to cut is joined to 100 that cut it already, the most there may be. Unjoin one of them first.");
}

#[test]
fn jo_starts_join_geometry_and_esc_lets_go_of_the_first_then_the_tool() {
    let mut h = app(CROSSING);
    let before = h.state().session.model.elements.clone();
    shortcut(&mut h, "JO");
    assert_eq!(h.state().tool, Tool::JoinGeometry { mode: JoinMode::Join, first: None });
    click(&mut h, WALL);
    assert!(matches!(h.state().tool, Tool::JoinGeometry { first: Some(_), .. }));
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::JoinGeometry { mode: JoinMode::Join, first: None });
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
    assert_eq!(h.state().session.model.elements, before, "Esc twice edits nothing");
}

#[test]
fn a_join_the_core_refuses_says_why_in_the_windows_words() {
    // Two that don't meet.
    let mut h = app(CROSSING);
    shortcut(&mut h, "JO");
    click(&mut h, WALL);
    click(&mut h, FAR);
    assert_eq!(joins(&h), []);
    let status = &h.state().status;
    assert!(status.error, "{status:?}");
    assert_eq!(status.text, "These two don't meet. Move one so they overlap or share a face, then join them.");
    // Joined already: Switch Join Order is what changes it.
    click(&mut h, WALL);
    click(&mut h, FLOOR);
    assert_eq!(joins(&h).len(), 1, "{:?}", h.state().status);
    click(&mut h, FLOOR);
    click(&mut h, WALL);
    assert_eq!(joins(&h).len(), 1);
    assert_eq!(h.state().status.text, "These two are joined already. Switch Join Order changes which cuts which.");
    // Unjoin and Switch on two that aren't joined.
    for item in ["Unjoin Geometry", "Switch Join Order"] {
        topmost(&mut h, "Modify");
        press_in_panel(&mut h, "Geometry", "Join");
        press(&mut h, item);
        click(&mut h, WALL);
        click(&mut h, FAR);
        assert_eq!(joins(&h).len(), 1);
        assert_eq!(h.state().status.text, "These two aren't joined.", "{item}");
    }
}

#[test]
fn a_join_that_would_close_a_loop_is_refused_naming_the_loop() {
    // A third, a wall across the first and standing in the floor: the wall cuts the floor, the floor cuts the third, and
    // the third cutting the wall would close the loop.
    let mut h = app(&format!("{CROSSING}\nwall {{\"points\": [[3000, 1000], [3000, 3000]], \"height\": 3000}}"));
    let third = P2(3000.0, 1200.0);
    shortcut(&mut h, "JO");
    for (first, second) in [(WALL, FLOOR), (FLOOR, third)] {
        click(&mut h, first);
        click(&mut h, second);
    }
    assert_eq!(joins(&h).len(), 2, "{:?}", h.state().status);
    click(&mut h, third);
    click(&mut h, WALL);
    assert_eq!(joins(&h).len(), 2);
    let status = &h.state().status;
    assert!(status.error, "{status:?}");
    let (w, f) = wall_and_floor(&h);
    let x = ids(&h, "wall")[2];
    assert_eq!(
        status.text,
        format!(
            "That would close a loop of joins, each cutting the next: Wall {w} → Floor {f} → Wall {x} → Wall {w}. Join these two the other way round, or unjoin one of the loop first."
        )
    );
}

/// CROSSING's wall a curtain wall: a type with a pattern, along x at y 2000, and the floor through its foot.
const CURTAIN: &str = r#"type {"category": "wall", "name": "CW", "curtain": {"columns": {"segments": [2000]}, "rows": {"segments": [1000]}}}
wall {"points": [[0, 2000], [6000, 2000]], "height": 3000, "type": "CW"}
floor {"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "offset": 300}"#;

#[test]
fn join_and_cut_say_a_curtain_wall_cant_be_joined_or_cut_and_pick_nothing() {
    let mut h = app(CURTAIN);
    let (w, f) = wall_and_floor(&h);
    // Its own solid is never drawn: a join would notch the floor with a block no one sees.
    h.state_mut().set_tool(Tool::JoinGeometry { mode: JoinMode::Join, first: None });
    h.run();
    click(&mut h, WALL);
    assert_eq!(h.state().tool, Tool::JoinGeometry { mode: JoinMode::Join, first: None }, "the curtain wall isn't the first");
    let said = (h.state().status.text.clone(), h.state().status.error);
    assert_eq!(said, (format!("Wall {w} is a curtain wall: its panels and mullions can't be joined or cut."), true));
    // Nor the second.
    click(&mut h, FLOOR);
    assert_eq!(h.state().tool, Tool::JoinGeometry { mode: JoinMode::Join, first: Some(f) });
    click(&mut h, WALL);
    assert!(h.state().status.error && h.state().status.text.contains("is a curtain wall"), "{:?}", h.state().status);
    assert_eq!(joins(&h), []);
    // Cut Geometry takes no curtain wall either.
    h.state_mut().set_tool(Tool::CutGeometry { uncut: false, target: None });
    h.run();
    click(&mut h, WALL);
    assert_eq!(h.state().tool, Tool::CutGeometry { uncut: false, target: None });
    assert!(h.state().status.error && h.state().status.text.contains("is a curtain wall"), "{:?}", h.state().status);
}

/// CROSSING's wall (200 thick: y 1900 to 2100) with CURTAIN's curtain wall just off its north face, at y 2160, and the floor.
const CURTAIN_OVER: &str = r#"type {"category": "wall", "name": "CW", "curtain": {"columns": {"segments": [2000]}, "rows": {"segments": [1000]}}}
wall {"points": [[0, 2160], [6000, 2160]], "height": 3000, "type": "CW"}
wall {"points": [[0, 2000], [6000, 2000]], "height": 3000}
floor {"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "offset": 300}"#;

#[test]
fn join_and_cut_pick_the_ordinary_wall_under_a_curtain_wall_and_refuse_only_a_curtain_wall_alone() {
    // On the curtain wall's line: it is the nearest there, the ordinary wall's face 60 mm off, within the pick's reach.
    const WALL: P2 = P2(1000.0, 2160.0);
    let mut h = app(CURTAIN_OVER);
    let (cw, plain, f) = (ids(&h, "wall")[0], ids(&h, "wall")[1], ids(&h, "floor")[0]);
    assert!(h.state().session.model.curtain_refusal(cw).is_some() && h.state().session.model.curtain_refusal(plain).is_none());
    // Join Geometry: the ordinary wall under the curtain wall is the first, not a refusal.
    h.state_mut().set_tool(Tool::JoinGeometry { mode: JoinMode::Join, first: None });
    h.run();
    click(&mut h, WALL);
    assert_eq!(h.state().tool, Tool::JoinGeometry { mode: JoinMode::Join, first: Some(plain) }, "{:?}", h.state().status);
    assert!(!h.state().status.error, "{:?}", h.state().status);
    click(&mut h, FLOOR);
    assert_eq!(joins(&h), [(plain, f)], "{:?}", h.state().status);
    // And as the second: the floor first, then the ordinary wall, not the curtain wall over it.
    // (Unjoin takes a curtain wall too, so it is given the ordinary wall where it is alone.)
    h.state_mut().set_tool(Tool::JoinGeometry { mode: JoinMode::Unjoin, first: None });
    h.run();
    click(&mut h, FLOOR);
    click(&mut h, P2(1000.0, 2000.0));
    assert_eq!(joins(&h), [], "{:?}", h.state().status);
    h.state_mut().set_tool(Tool::JoinGeometry { mode: JoinMode::Join, first: None });
    h.run();
    click(&mut h, FLOOR);
    click(&mut h, WALL);
    assert_eq!(joins(&h), [(f, plain)], "{:?}", h.state().status);
    // Cut Geometry: the ordinary wall too.
    h.state_mut().set_tool(Tool::CutGeometry { uncut: false, target: None });
    h.run();
    click(&mut h, WALL);
    assert_eq!(h.state().tool, Tool::CutGeometry { uncut: false, target: Some(plain) }, "{:?}", h.state().status);
    assert!(!h.state().status.error, "{:?}", h.state().status);
}

const CLEANUP: &str = r#"type {"category": "wall", "name": "Brick 200", "layers": [{"material": "Brick", "thickness": 200}]}
type {"category": "wall", "name": "Concrete 200", "layers": [{"material": "Concrete", "thickness": 200}]}
type {"category": "floor", "name": "Concrete 200", "layers": [{"material": "Concrete", "thickness": 200}]}
wall {"points": [[0, 2000], [6000, 2000]], "height": 3000, "type": "Brick 200"}
floor {"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "offset": 300, "type": "Concrete 200"}
section {"start": [3000, -1000], "end": [3000, 5000]}"#;

/// Capture the real desktop when a directory is supplied in BIMCRAFT_CUT_JOIN_SHOTS.
pub(super) fn save_cut_join_screenshot(h: &mut Harness<BimApp>, name: &str) {
    let Some(folder) = std::env::var_os("BIMCRAFT_CUT_JOIN_SHOTS").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    h.run();
    h.run();
    h.render().unwrap().save(folder.join(format!("{name}.png"))).unwrap();
}

/// Does the Fine section draw either wall face where it meets the middle of the floor's thickness?
fn section_seams(h: &Harness<BimApp>, section: Id, owners: [Id; 2]) -> [bool; 2] {
    use bimcraft_core::render::{self, Part, Prim};

    let model = &h.state().session.model;
    let view = render::section_fit(model, section, 1200, 800);
    let drawing = render::section(model, section, view);
    [2900.0, 3100.0].map(|x| {
        drawing.prims.iter().zip(&drawing.owners).zip(&drawing.parts).any(|((prim, owner), part)| {
            if *part == Part::Text || !owner.is_some_and(|id| owners.contains(&id)) {
                return false;
            }
            let Prim::Line { pts, closed, .. } = prim else { return false };
            let pts: Vec<P2> = pts.iter().map(|q| view.mm(*q)).collect();
            let seam = |a: P2, b: P2| (a.0 - x).abs() < 0.5 && (b.0 - x).abs() < 0.5 && a.1.min(b.1) < 200.0 && a.1.max(b.1) > 200.0;
            pts.windows(2).any(|pair| seam(pair[0], pair[1])) || (*closed && pts.last().zip(pts.first()).is_some_and(|(a, b)| seam(*a, *b)))
        })
    })
}

#[test]
fn desktop_join_keeps_visible_section_seams_between_different_materials() {
    let mut h = wide(CLEANUP);
    h.set_size(vec2(1600.0, 1000.0));
    h.run();
    let (wall, floor) = wall_and_floor(&h);
    let section = ids(&h, "section")[0];
    h.state_mut().session.execute("detail", &json!({"view": section, "detail": "fine"})).unwrap();
    assert_eq!(section_seams(&h, section, [wall, floor]), [false, false]);
    shortcut(&mut h, "JO");
    click(&mut h, WALL);
    click(&mut h, FLOOR);
    assert_eq!(joins(&h), [(wall, floor)], "{:?}", h.state().status);
    key(&mut h, Key::Escape);
    browse(&mut h, "Section 1");
    assert_eq!(h.state().sheet, Sheet::Section(section));
    assert_eq!(section_seams(&h, section, [wall, floor]), [true, true]);
    // Keep the hover outline away from the seam in both views.
    h.hover_at(egui::pos2(430., 300.));
    save_cut_join_screenshot(&mut h, "join-section-brick-concrete");
    h.state_mut().run("modify", json!({"id": wall, "type": "Concrete 200"})).unwrap();
    h.run();
    assert_eq!(section_seams(&h, section, [wall, floor]), [false, false]);
    save_cut_join_screenshot(&mut h, "join-section-concrete");
}
