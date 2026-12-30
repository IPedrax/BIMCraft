//! The tools that pick by a view's camera (`orbit/by_camera.rs`) in an elevation and in a section: Roof: Fascia, Gutter and
//! Downspout, the tools of Modify | Wall Sweeps and | Fascias, and Modify on a part. Their own files try them in the 3D view.
use super::*;
use bimcraft_core::model::Roof;

/// A house 8 x 6 m under a hipped roof with a 500 overhang, its eaves clear of Level 2's line, seen from the south, with a band to run along its walls.
pub(super) const HOUSE: &str = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true, "height": 3000}
family {"name": "Band", "category": "profile", "types": {"Small": {}}, "profile": [{"start": [0, 0], "end": [100, 0]}, {"start": [100, 0], "end": [100, 200]}, {"start": [100, 200], "end": [0, 200]}, {"start": [0, 200], "end": [0, 0]}]}
roof {"boundary": [[-500, -500], [8500, -500], [8500, 6500], [-500, 6500]], "slope": 30, "offset": 1000}
elevation {"at": [4000, -4000], "facing": "south"}"#;

/// [`HOUSE`], and the same house with its roof drawn the other way round.
fn both_ways() -> [String; 2] {
    let round = "[[-500, -500], [-500, 6500], [8500, 6500], [8500, -500]]";
    [HOUSE.to_string(), HOUSE.replace("[[-500, -500], [8500, -500], [8500, 6500], [-500, 6500]]", round)]
}

/// Where the edges `edges` of the roof stand: how far north each end is.
fn norths(r: &Roof, edges: &[usize]) -> Vec<(f64, f64)> {
    edges.iter().map(|k| r.edges().nth(*k).unwrap()).map(|(a, b)| (a.1, b.1)).collect()
}

/// The view of `script`'s elevation, open.
pub(super) fn elevation(script: &str) -> (Harness<'static, BimApp>, Id) {
    let mut h = wide(script);
    let view = ids(&h, "elevation")[0];
    open(&mut h, view);
    (h, view)
}

pub(super) fn open(h: &mut Harness<BimApp>, view: Id) {
    h.state_mut().open_sheet(Sheet::Section(view));
    h.run();
}

/// Where the model's point `q` is on screen in section or elevation `view`.
pub(super) fn px(h: &Harness<BimApp>, view: Id, q: [f64; 3]) -> Pos2 {
    let shown = h.state().canvas.view(view).unwrap();
    let (cam, _) = bimcraft_core::render::section_camera(&h.state().session.model, view, shown).unwrap();
    let (x, y, _) = cam.project(q);
    h.state().canvas.rect.min + egui::vec2(x as f32, y as f32)
}

pub(super) fn hover(h: &mut Harness<BimApp>, view: Id, q: [f64; 3]) -> Pos2 {
    let at = px(h, view, q);
    for _ in 0..3 {
        h.hover_at(at);
        h.run();
    }
    at
}

pub(super) fn click_on(h: &mut Harness<BimApp>, view: Id, q: [f64; 3]) {
    let at = hover(h, view, q);
    click_at(h, at);
}

/// The roof, and the height of its eaves.
fn the_roof(h: &Harness<BimApp>) -> (Id, Roof, f64) {
    let id = ids(h, "roof")[0];
    let m = &h.state().session.model;
    let Some(Element::Roof(r)) = m.elements.get(id) else { panic!("no roof") };
    (id, r.clone(), m.roof_eave_height(r))
}

pub(super) fn tool(h: &mut Harness<BimApp>, tool: Tool) {
    h.state_mut().set_tool(tool);
    h.run();
}

#[test]
fn fascia_lights_the_eave_that_faces_an_elevation_and_a_click_hangs_it_there() {
    for script in both_ways() {
        fascia_hangs_on_the_near_eave(&script);
    }
}

fn fascia_hangs_on_the_near_eave(script: &str) {
    let (mut h, view) = elevation(script);
    tool(&mut h, Tool::Fascia);
    assert!(!h.state().status.error, "{}", h.state().status.text);
    let (_, _, z) = the_roof(&h);
    let at = hover(&mut h, view, [4000.0, -500.0, z]);
    let (line, on, removing) = h.state().fascia_lit().expect("the eave lit");
    assert!(!removing && on == bimcraft_core::fascia::FasciaAt::Bottom);
    assert_eq!((line[0][1], line[1][1]), (-500.0, -500.0), "the near eave, not the far one on the same line");
    click_at(&mut h, at);
    let (_, r, _) = the_roof(&h);
    assert_eq!(r.fascias.len(), 1, "{}", h.state().status.text);
    assert_eq!(norths(&r, &r.fascias[0].edges), [(-500.0, -500.0)]);
    assert_eq!((h.state().tool.clone(), h.state().sheet), (Tool::Fascia, Sheet::Section(view)), "the tool goes on, in this view");
    // The same eave again: off.
    click_on(&mut h, view, [2000.0, -500.0, z]);
    assert!(the_roof(&h).1.fascias.is_empty(), "{}", h.state().status.text);
}

#[test]
fn gutter_hangs_in_an_elevation_and_an_eave_seen_end_on_says_where_to_click_it() {
    // Gables north and south: the eaves east and west are points in this view.
    let (mut h, view) = elevation(&HOUSE.replace("\"slope\": 30", "\"slope\": 30, \"gables\": [0, 2]"));
    tool(&mut h, Tool::Gutter);
    let (_, _, z) = the_roof(&h);
    let at = hover(&mut h, view, [-500.0, 3000.0, z]);
    assert!(h.state().gutter_lit().is_none());
    click_at(&mut h, at);
    assert!(h.state().status.error && h.state().status.text.contains("doesn't face this view"), "{}", h.state().status.text);
    assert_eq!(h.state().tool, Tool::Gutter, "told, not ended");
    assert!(the_roof(&h).1.gutters.is_empty());
    // On a hipped roof the south eave takes one.
    for script in both_ways() {
        let (mut h, view) = elevation(&script);
        tool(&mut h, Tool::Gutter);
        click_on(&mut h, view, [4000.0, -500.0, z]);
        let (_, r, _) = the_roof(&h);
        assert_eq!(r.gutters.len(), 1, "{}", h.state().status.text);
        assert_eq!(norths(&r, &r.gutters[0].edges), [(-500.0, -500.0)]);
    }
}

#[test]
fn downspout_runs_down_from_the_gutter_that_faces_an_elevation() {
    for script in both_ways() {
        downspout_runs_down_from_the_near_gutter(&script);
    }
}

fn downspout_runs_down_from_the_near_gutter(script: &str) {
    let (mut h, view) = elevation(script);
    let (roof, ..) = the_roof(&h);
    h.state_mut().run("gutter", json!({"roof": roof, "type": "Half Round 5 in"})).unwrap();
    tool(&mut h, Tool::Downspout);
    let line = bimcraft_core::downspout::preview(&h.state().session.model, roof, P2(3000.0, -500.0), "Round 3 in").unwrap();
    let at = hover(&mut h, view, line[0]);
    let lit = h.state().downspout_lit().expect("its line lit").to_vec();
    assert!((lit[0][0] - 3000.0).abs() < 60.0 && lit[0][1] < 0.0, "on the south gutter: {:?}", lit[0]);
    click_at(&mut h, at);
    assert_eq!(ids(&h, "downspout").len(), 1, "{}", h.state().status.text);
}

#[test]
fn a_fascia_is_picked_in_an_elevation_and_add_remove_segments_works_there() {
    let (mut h, view) = elevation(HOUSE);
    let (roof, _, z) = the_roof(&h);
    h.state_mut().run("fascia", json!({"roof": roof, "edges": [1]})).unwrap();
    let east = h.state_mut().run("elevation", json!({"at": [12000, 3000], "facing": "east"})).unwrap()["id"].as_u64().unwrap();
    open(&mut h, east);
    let q = [8500.0, 3000.0, z - 40.0];
    click_on(&mut h, east, q);
    assert_eq!((h.state().selection.clone(), h.state().fascia_selected()), (vec![roof], Some((roof, 0))), "the fascia, not only the roof");
    assert!(h.query_by_label("Add/Remove Segments").is_some());
    // The south eave joins it, picked in the elevation it faces.
    tool(&mut h, Tool::FasciaSegments { roof, fascia: 0 });
    open(&mut h, view);
    assert_eq!(h.state().tool, Tool::FasciaSegments { roof, fascia: 0 }, "kept from view to view");
    click_on(&mut h, view, [4000.0, -500.0, z]);
    let mut edges = the_roof(&h).1.fascias[0].edges.clone();
    edges.sort_unstable();
    assert_eq!(edges, [0, 1], "{}", h.state().status.text);
}

#[test]
fn a_gutter_is_picked_in_an_elevation_and_tab_goes_on_to_its_roof() {
    let (mut h, view) = elevation(HOUSE);
    let (roof, _, z) = the_roof(&h);
    h.state_mut().run("gutter", json!({"roof": roof, "edges": [0], "type": "Half Round 5 in"})).unwrap();
    h.run();
    let at = hover(&mut h, view, [4000.0, -600.0, z - 30.0]);
    assert_eq!(h.state().gutter_hovered(), Some((roof, 0)));
    click_at(&mut h, at);
    assert_eq!((h.state().selection.clone(), h.state().gutter_selected()), (vec![roof], Some((roof, 0))));
    h.key_press(egui::Key::Escape);
    h.run();
    hover(&mut h, view, [4100.0, -600.0, z - 30.0]);
    h.key_press(egui::Key::Tab);
    h.run();
    assert_eq!(h.state().gutter_hovered(), None, "the roof's turn");
}

/// [`HOUSE`]'s south wall with the band at 1 m on its outside, seen in the elevation, the band picked by a click.
pub(super) fn banded() -> (Harness<'static, BimApp>, Id, Vec<Id>) {
    let (mut h, view) = elevation(HOUSE);
    let walls = ids(&h, "wall");
    let face = |h: &mut Harness<BimApp>, face: &str| {
        h.state_mut().run("wall_sweep", json!({"walls": [walls[0]], "profile": "Band", "type": "Small", "height": 1000, "face": face}))
    };
    face(&mut h, "exterior").unwrap();
    // The outside is the south: else the other face is.
    let ends = bimcraft_core::walls::sweep_ends::ends(&h.state().session.model, walls[0]);
    if ends[0].across.1 > 0.0 {
        h.state_mut().run("undo", json!({})).unwrap();
        face(&mut h, "interior").unwrap();
    }
    h.run();
    click_on(&mut h, view, [4000.0, -200.0, 1100.0]);
    assert_eq!((h.state().selection.clone(), h.state().sweep_selected()), (vec![walls[0]], Some((walls[0], 0))), "the band");
    (h, view, walls)
}

#[test]
fn a_sweep_is_picked_in_an_elevation_and_modify_returns_turns_its_end_there() {
    let (mut h, view, walls) = banded();
    assert_eq!(h.state().context().as_deref(), Some("Modify | Wall Sweeps"));
    press(&mut h, "Modify Returns");
    assert_eq!(h.state().tool, Tool::SweepReturns { wall: walls[0], sweep: 0 });
    hover(&mut h, view, [200.0, -200.0, 1100.0]);
    assert!(h.state().sweep_end_hot().is_some(), "an end under the cutter");
    let before = h.state().session.model.wall(walls[0]).unwrap().sweeps[0].clone();
    click_on(&mut h, view, [200.0, -200.0, 1100.0]);
    assert_ne!(h.state().session.model.wall(walls[0]).unwrap().sweeps[0], before, "{}", h.state().status.text);
}

#[test]
fn a_picked_sweeps_end_is_dragged_along_its_wall_in_an_elevation() {
    let (mut h, view, walls) = banded();
    let ends = bimcraft_core::walls::sweep_ends::ends(&h.state().session.model, walls[0]);
    let west = ends.iter().min_by(|a, b| a.at[0].total_cmp(&b.at[0])).unwrap().at;
    let (from, to) = (px(&h, view, west), px(&h, view, [west[0] + 600.0, west[1], west[2]]));
    let undo = h.state().session.history().len();
    drag_screen(&mut h, from, to, PointerButton::Primary);
    assert_eq!(h.state().session.history().len(), undo + 1, "one command, when the drag ends: {}", h.state().status.text);
    let s = h.state().session.model.wall(walls[0]).unwrap().sweeps[0].clone();
    assert!((s.start_offset + s.end_offset - 600.0).abs() < 40.0, "cut back about 600: {} {}", s.start_offset, s.end_offset);
    assert_eq!(h.state().sweep_selected(), Some((walls[0], 0)), "still selected, no box drawn");
    // Seen from behind, or end on, there is no grip: the drag draws a box and moves nothing.
    let make = |h: &mut Harness<BimApp>, p: Value| h.state_mut().run("elevation", p).unwrap()["id"].as_u64().unwrap();
    for at in [json!({"at": [4000, 10000], "facing": "north"}), json!({"at": [12000, 3000], "facing": "east"})] {
        let other = make(&mut h, at);
        open(&mut h, other);
        h.state_mut().select_sweep(walls[0], 0);
        h.run();
        let undo = h.state().session.history().len();
        for end in bimcraft_core::walls::sweep_ends::ends(&h.state().session.model, walls[0]) {
            let from = px(&h, other, end.at);
            drag_screen(&mut h, from, from + egui::vec2(-40.0, 3.0), PointerButton::Primary);
            h.state_mut().select_sweep(walls[0], 0);
            h.run();
        }
        assert_eq!(h.state().session.history().len(), undo);
    }
}

#[test]
fn a_3d_view_beside_an_elevation_leaves_a_sweeps_end_drag_alone() {
    for first_3d in [false, true] {
        let (mut h, view, walls) = banded();
        h.state_mut().open_sheet(Sheet::View3D);
        h.run();
        open(&mut h, view);
        let elevation = Sheet::Section(view);
        h.state_mut().views = if first_3d { vec![Sheet::View3D, elevation] } else { vec![elevation, Sheet::View3D] };
        h.state_mut().tile_views();
        for _ in 0..4 {
            h.run();
        }
        h.state_mut().select_sweep(walls[0], 0);
        h.run();
        assert_eq!(h.state().sheet, elevation);
        let ends = bimcraft_core::walls::sweep_ends::ends(&h.state().session.model, walls[0]);
        let west = ends.iter().min_by(|a, b| a.at[0].total_cmp(&b.at[0])).unwrap().at;
        let (from, to) = (hover(&mut h, view, west), px(&h, view, [west[0] + 600.0, west[1], west[2]]));
        assert!(h.state().sweep_grip_state().0, "the grip lights, the 3D view first: {first_3d}");
        let button = |h: &mut Harness<BimApp>, pos: Pos2, pressed: bool| {
            h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            h.run();
        };
        button(&mut h, from, true);
        for t in [0.5, 1.0, 1.0] {
            h.hover_at(from + (to - from) * t);
            h.run();
        }
        let held = h.state().sweep_grip_state().1;
        assert!(held.is_some_and(|d| (d - 600.0).abs() < 60.0), "held where the elevation says: {held:?}, the 3D view first: {first_3d}");
        button(&mut h, to, false);
        let s = h.state().session.model.wall(walls[0]).unwrap().sweeps[0].clone();
        assert!((s.start_offset + s.end_offset - 600.0).abs() < 60.0, "cut back about 600: {} {}", s.start_offset, s.end_offset);
    }
}

#[test]
fn add_remove_walls_runs_a_sweep_onto_the_wall_an_elevation_shows() {
    let (mut h, _, walls) = banded();
    let east = h.state_mut().run("elevation", json!({"at": [12000, 3000], "facing": "east"})).unwrap()["id"].as_u64().unwrap();
    press(&mut h, "Add/Remove Walls");
    open(&mut h, east);
    assert_eq!(h.state().tool, Tool::SweepWalls { wall: walls[0], sweep: 0 });
    let q = [8100.0, 3000.0, 2000.0];
    hover(&mut h, east, q);
    assert_eq!(h.state().sweep_walls_lit(), Some((walls[1], false)), "lit before the click");
    click_on(&mut h, east, q);
    let height = |h: &Harness<BimApp>| h.state().session.model.wall(walls[1]).unwrap().sweeps.iter().map(|s| s.height).collect::<Vec<_>>();
    assert_eq!(height(&h), [1000.0], "at the first one's height: {}", h.state().status.text);
    hover(&mut h, east, q);
    assert_eq!(h.state().sweep_walls_lit(), Some((walls[1], true)), "lit as what comes off");
    click_on(&mut h, east, q);
    assert!(height(&h).is_empty(), "off again");
}

#[test]
fn add_remove_walls_leaves_a_side_of_a_wall_a_section_doesnt_show() {
    let (mut h, _, walls) = banded();
    let inside = h.state_mut().run("section", json!({"start": [-2000, 3000], "end": [10000, 3000]})).unwrap()["id"].as_u64().unwrap();
    press(&mut h, "Add/Remove Walls");
    open(&mut h, inside);
    // The north wall from inside: the sweep goes round the outside.
    let q = [4000.0, 5900.0, 1500.0];
    let undo = h.state().session.history().len();
    click_on(&mut h, inside, q);
    assert_eq!(h.state().sweep_walls_lit(), None);
    assert!(h.state().status.error && h.state().status.text.contains("other side of this wall"), "{}", h.state().status.text);
    assert_eq!(h.state().session.history().len(), undo);
    // One it has there isn't taken off either, unseen.
    let face = face_of(&h, walls[0]);
    let band = json!({"walls": [walls[2]], "profile": "Band", "type": "Small", "height": 1000, "face": face});
    h.state_mut().run("wall_sweep", band).unwrap();
    h.run();
    click_on(&mut h, inside, q);
    assert_eq!(h.state().session.model.wall(walls[2]).unwrap().sweeps.len(), 1);
}

/// The name of the face the first sweep of `wall` is on.
fn face_of(h: &Harness<BimApp>, wall: Id) -> &'static str {
    match h.state().session.model.wall(wall).unwrap().sweeps[0].face {
        bimcraft_core::walls::sweeps::SweepFace::Exterior => "exterior",
        bimcraft_core::walls::sweeps::SweepFace::Interior => "interior",
    }
}

#[test]
fn esc_gives_up_the_drag_of_a_sweeps_end_and_keeps_it_picked() {
    let (mut h, view, walls) = banded();
    let west = |h: &Harness<BimApp>| {
        let ends = bimcraft_core::walls::sweep_ends::ends(&h.state().session.model, walls[0]);
        ends.iter().min_by(|a, b| a.at[0].total_cmp(&b.at[0])).unwrap().at
    };
    for in_3d in [false, true] {
        if in_3d {
            h.state_mut().open_sheet(Sheet::View3D);
            h.run();
            h.state_mut().select_sweep(walls[0], 0);
            h.run();
        }
        let at = west(&h);
        let on = |h: &Harness<BimApp>, q: [f64; 3]| if in_3d { h.state().screen3(q) } else { px(h, view, q) };
        let (from, to) = (on(&h, at), on(&h, [at[0] + 600.0, at[1], at[2]]));
        let undo = h.state().session.history().len();
        let press = |h: &mut Harness<BimApp>, pos: Pos2, pressed: bool| {
            h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            h.run();
        };
        h.hover_at(from);
        h.run();
        press(&mut h, from, true);
        for t in [0.5, 1.0] {
            h.hover_at(from + (to - from) * t);
            h.run();
        }
        assert!(h.state().sweep_grip_state().1.is_some(), "held, in 3D: {in_3d}");
        h.key_press(Key::Escape);
        h.run();
        assert_eq!(h.state().sweep_grip_state().1, None);
        press(&mut h, to, false);
        assert_eq!(h.state().session.history().len(), undo, "nothing done, in 3D: {in_3d}");
        assert_eq!(h.state().sweep_selected(), Some((walls[0], 0)), "still picked, in 3D: {in_3d}");
    }
}

#[test]
fn a_tool_that_picks_by_the_camera_is_kept_from_the_3d_view_to_an_elevation() {
    let (mut h, view) = elevation(HOUSE);
    for kept in [Tool::Fascia, Tool::Gutter, Tool::Downspout, Tool::WallSweep, Tool::WallReveal] {
        press(&mut h, "Default 3D View");
        tool(&mut h, kept.clone());
        open(&mut h, view);
        assert_eq!(h.state().tool, kept);
    }
}

#[test]
fn from_inside_a_section_the_eaves_behind_and_turned_away_are_not_offered() {
    let (mut h, _) = elevation(HOUSE);
    let cut = h.state_mut().run("section", json!({"start": [-2000, 3000], "end": [10000, 3000]})).unwrap()["id"].as_u64().unwrap();
    open(&mut h, cut);
    tool(&mut h, Tool::Fascia);
    let (_, _, z) = the_roof(&h);
    let at = hover(&mut h, cut, [4000.0, 6500.0, z]);
    assert!(h.state().fascia_lit().is_none());
    click_at(&mut h, at);
    assert!(h.state().status.text.contains("doesn't face this view"), "{}", h.state().status.text);
    assert!(the_roof(&h).1.fascias.is_empty());
}

#[test]
fn a_roof_hidden_in_the_3d_view_is_not_offered_through_what_it_hid() {
    let (mut h, _) = elevation(HOUSE);
    press(&mut h, "Default 3D View");
    tool(&mut h, Tool::Fascia);
    let (roof, _, z) = the_roof(&h);
    let over = |h: &mut Harness<BimApp>| {
        let at = h.state().screen3([4000.0, -500.0, z]);
        for _ in 0..3 {
            h.hover_at(at);
            h.run();
        }
        h.state().fascia_lit().is_some()
    };
    assert!(over(&mut h));
    h.state_mut().run("graphics", json!({"view": "{3D}", "hide_elements": [roof]})).unwrap();
    assert!(!over(&mut h));
}

/// Screenshots of these tools in an elevation and a section for a look (not a check), in Rev and BIMCraft, light and dark and
/// Dark UI with a Light Canvas: `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui by_camera_shots -- --ignored`.
#[test]
#[ignore]
fn by_camera_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let script = HOUSE.replace("\"offset\": 1000", "\"offset\": 300");
    let looks = [
        ("rev-light", Profile::Rev, false, false),
        ("rev-dark", Profile::Rev, true, false),
        ("bimcraft-dark", Profile::BimCraft, true, false),
        ("bimcraft-dark-light-canvas", Profile::BimCraft, true, true),
        ("bimcraft-light", Profile::BimCraft, false, false),
    ];
    for (name, profile, dark, light_canvas) in looks {
        let mut h = super::software::drawn(&script, profile, dark, light_canvas);
        let shot = |h: &mut Harness<BimApp>, what: &str| {
            let _ = h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{what}-{name}.png")));
        };
        let view = ids(&h, "elevation")[0];
        open(&mut h, view);
        tool(&mut h, Tool::Fascia);
        let (roof, _, z) = the_roof(&h);
        hover(&mut h, view, [4000.0, -500.0, z]);
        shot(&mut h, "fascia-lit");
        click_on(&mut h, view, [4000.0, -500.0, z]);
        tool(&mut h, Tool::Gutter);
        hover(&mut h, view, [4000.0, -500.0, z]);
        shot(&mut h, "gutter-lit");
        click_on(&mut h, view, [4000.0, -500.0, z]);
        tool(&mut h, Tool::Downspout);
        let at = bimcraft_core::downspout::preview(&h.state().session.model, roof, P2(7600.0, -500.0), "Round 3 in").unwrap()[0];
        hover(&mut h, view, at);
        shot(&mut h, "downspout-lit");
        tool(&mut h, Tool::Modify);
        hover(&mut h, view, [4000.0, -600.0, z - 30.0]);
        shot(&mut h, "gutter-hovered");
        click_on(&mut h, view, [4000.0, -600.0, z - 30.0]);
        shot(&mut h, "gutter-picked");
        tool(&mut h, Tool::Door);
        shot(&mut h, "door-elsewhere");
        // A sweep picked, its end dragged.
        let south = ids(&h, "wall")[0];
        let band = json!({"walls": [south], "profile": "Band", "type": "Small", "height": 1000, "face": "interior"});
        h.state_mut().run("wall_sweep", band).unwrap();
        tool(&mut h, Tool::Modify);
        h.state_mut().select_sweep(south, 0);
        h.run();
        let end = bimcraft_core::walls::sweep_ends::ends(&h.state().session.model, south)[0].at;
        let (from, to) = (px(&h, view, end), px(&h, view, [end[0] + 1200.0, end[1], end[2]]));
        h.hover_at(from);
        h.run();
        h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        for at in [from.lerp(to, 0.5), to] {
            h.hover_at(at);
            h.run();
        }
        shot(&mut h, "sweep-end-dragged");
    }
}
