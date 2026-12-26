//! What a wall shows where its doors and windows stand in other phases than the view's: whole before they are made and after
//! they are gone, in plans, sections and 3D.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::graphics::Look;
use crate::graphics::testing::{PAPER, house, owned, pixel, plan, run};
use crate::view3d::Scene;

const NEW: &str = "New Construction";

fn id(v: Value) -> u64 {
    v["id"].as_u64().unwrap()
}

/// A door at x 2000 in the house's south wall, made in phase `made` (none: it follows its wall).
fn door(s: &mut Session, made: Option<&str>) -> u64 {
    s.phase = made.map(str::to_string);
    let d = id(run(s, "door", json!({"at": [2000, 0]})));
    s.phase = None;
    d
}

/// Level 1's plan at `phase` through `filter`.
fn shows(s: &mut Session, phase: &str, filter: Option<&str>) -> crate::render::Drawing {
    run(s, "graphics", json!({"view": 100000, "phase": phase, "phase_filter": filter}));
    plan(s, 100000)
}

/// Whether the plan at `phase` through `filter` leaves the door's opening in the south wall clear.
fn open(s: &mut Session, phase: &str, filter: Option<&str>) -> bool {
    pixel(&shows(s, phase, filter), P2(2000.0, 0.0)) == PAPER
}

#[test]
fn a_new_door_in_an_existing_wall_is_no_opening_before_it_is_made() {
    let mut s = Session::new();
    house(&mut s);
    door(&mut s, Some(NEW));
    assert!(!open(&mut s, "Existing", None), "the existing wall is whole: the door isn't made yet");
    assert!(open(&mut s, NEW, None));
    assert!(open(&mut s, NEW, Some("Show Previous + New")));
    assert!(!open(&mut s, NEW, Some("Show Previous + Demolished")), "a demolition plan doesn't show what is new, nor its hole");
}

#[test]
fn a_demolished_door_is_open_where_it_comes_down_and_filled_after() {
    let mut s = Session::new();
    house(&mut s);
    let d = door(&mut s, None);
    run(&mut s, "modify", json!({"id": d, "params": {"Phase Demolished": NEW}}));
    assert!(open(&mut s, "Existing", None), "it stands in Existing");
    assert!(open(&mut s, NEW, Some("Show Previous + Demolished")), "its demolition is drawn, in an open wall");
    assert!(open(&mut s, NEW, Some("Show All")));
    assert!(!open(&mut s, NEW, Some("Show Previous + New")), "the infill: the wall is whole");
    assert!(!open(&mut s, NEW, Some("Show Complete")));
    // The infill is new where the door comes down: drawn by its category, its existing wall in halftone.
    let d = shows(&mut s, NEW, Some("Show Previous + New"));
    let (infill, wall) = (pixel(&d, P2(2000.0, 0.0)), pixel(&d, P2(4000.0, 0.0)));
    assert!(infill.0 < wall.0, "infill {infill:?}, wall {wall:?}");
    run(&mut s, "phase", json!({"name": "Fit-out"}));
    assert!(!open(&mut s, "Fit-out", None), "and stays whole after");
    let d = shows(&mut s, "Fit-out", Some("Show Previous + New"));
    assert_eq!(pixel(&d, P2(2000.0, 0.0)), pixel(&d, P2(4000.0, 0.0)), "after, it is the wall");
}

#[test]
fn a_door_hidden_by_the_view_still_leaves_its_opening() {
    let mut s = Session::new();
    house(&mut s);
    door(&mut s, Some(NEW));
    run(&mut s, "graphics", json!({"view": 100000, "hide": ["doors"]}));
    assert!(open(&mut s, NEW, None));
}

#[test]
fn a_door_made_where_one_comes_down_replaces_it() {
    let mut s = Session::new();
    house(&mut s);
    let old = door(&mut s, None);
    let e = s.execute("door", &json!({"at": [2000, 0]})).unwrap_err();
    assert!(e.contains("overlap"), "two doors standing at once: {e}");
    run(&mut s, "modify", json!({"id": old, "params": {"Phase Demolished": NEW}}));
    s.phase = Some("Existing".into());
    let e = s.execute("door", &json!({"at": [2000, 0]})).unwrap_err();
    assert!(e.contains("overlap"), "both stand in Existing: {e}");
    s.phase = None;
    let new = door(&mut s, Some(NEW));
    assert_ne!(old, new);
    // Both are drawn where they stand together, the old one as demolished, and neither fills the other's opening.
    for filter in ["Show All", "Show Previous + Demolished", "Show Previous + New", "Show Complete"] {
        assert!(open(&mut s, NEW, Some(filter)), "{filter}");
    }
    let d = shows(&mut s, NEW, Some("Show All"));
    assert!(!owned(&d, old).is_empty() && !owned(&d, new).is_empty());
    // Nor in 3D: each keeps its hole, and neither's infill fills the other's.
    let Some(crate::model::Element::Door(o)) = s.model.elements.get(new) else { panic!("{new} is a door") };
    let wall = s.model.elements.id(o.host);
    for (phase, filter) in [("Existing", None), (NEW, Some("Show Previous + New")), (NEW, Some("Show Previous + Demolished"))] {
        assert!(!filled_in_3d(&mut s, wall.unwrap(), (phase, filter)), "{phase} {filter:?}");
    }
    // The replacement can't be taken down before the one it replaces is.
    let e = s.execute("modify", &json!({"id": old, "params": {"Phase Demolished": null}})).unwrap_err();
    assert!(e.contains("overlap"), "{e}");
}

/// Whether the 3D view at `phase` through `filter` shows anything of wall `wall` across the door's opening.
fn filled_in_3d(s: &mut Session, wall: u64, (phase, filter): (&str, Option<&str>)) -> bool {
    run(s, "graphics", json!({"view": "{3D}", "phase": phase, "phase_filter": filter}));
    let look = Look::of_3d(&s.model);
    let scene = Scene::new(&s.model);
    // A line straight through the wall in the middle of the opening: whether it meets a face of the wall's.
    scene.facets(&look).any(|f| {
        let ring: Vec<P2> = f.corners.iter().map(|q| P2(q[0], q[2])).collect();
        f.owner == wall && f.corners.iter().all(|q| q[1].abs() < 300.0) && crate::geom::contains(&ring, P2(2003.0, 1007.0))
    })
}

#[test]
fn three_d_fills_an_opening_where_the_door_isnt_there() {
    let mut s = Session::new();
    let walls = house(&mut s);
    let d = door(&mut s, None);
    run(&mut s, "modify", json!({"id": d, "params": {"Phase Demolished": NEW}}));
    assert!(!filled_in_3d(&mut s, walls[0], ("Existing", None)));
    assert!(!filled_in_3d(&mut s, walls[0], (NEW, Some("Show Previous + Demolished"))));
    assert!(filled_in_3d(&mut s, walls[0], (NEW, Some("Show Previous + New"))));
    assert!(!filled_in_3d(&mut s, walls[0], (NEW, None)), "with no filter, what comes down is drawn: open");
}

/// A door replaced in New Construction, the new one, of the same size, taken down in Fit-out: once both are gone the
/// wall is whole again, in plan and in 3D, and where either stands it is open.
#[test]
fn a_door_replaced_and_then_taken_down_leaves_its_wall_whole() {
    let mut s = Session::new();
    let walls = house(&mut s);
    run(&mut s, "phase", json!({"name": "Fit-out"}));
    run(&mut s, "phase", json!({"name": "Later"}));
    let old = door(&mut s, None);
    run(&mut s, "modify", json!({"id": old, "params": {"Phase Demolished": NEW}}));
    let new = door(&mut s, Some(NEW));
    run(&mut s, "modify", json!({"id": new, "params": {"Phase Demolished": "Fit-out"}}));
    for (phase, filter, whole) in [
        ("Existing", None, false),
        (NEW, Some("Show All"), false),
        (NEW, Some("Show Previous + New"), false),
        ("Fit-out", Some("Show All"), false),
        ("Fit-out", Some("Show Previous + New"), true),
        ("Later", None, true),
    ] {
        assert_eq!(!open(&mut s, phase, filter), whole, "plan, {phase} {filter:?}");
        assert_eq!(filled_in_3d(&mut s, walls[0], (phase, filter)), whole, "3D, {phase} {filter:?}");
    }
}

/// Two new doors one after the other at one spot, of the same size: in Existing, before either, the wall is whole.
#[test]
fn two_doors_one_after_the_other_leave_the_existing_wall_whole() {
    let mut s = Session::new();
    let walls = house(&mut s);
    run(&mut s, "phase", json!({"name": "Fit-out"}));
    let first = door(&mut s, Some(NEW));
    run(&mut s, "modify", json!({"id": first, "params": {"Phase Demolished": "Fit-out"}}));
    door(&mut s, Some("Fit-out"));
    assert!(!open(&mut s, "Existing", None));
    assert!(filled_in_3d(&mut s, walls[0], ("Existing", None)));
    for phase in [NEW, "Fit-out"] {
        assert!(open(&mut s, phase, None), "{phase}");
        assert!(!filled_in_3d(&mut s, walls[0], (phase, None)), "{phase}");
    }
}

/// Three doors one after another at one spot: A from Existing, taken down in New Construction; B made there, taken down
/// in Fit-out; C made in Fit-out. One stands in every phase, so no view fills the spot, in 3D or in plan.
#[test]
fn three_doors_one_after_another_never_fill_the_one_that_stands() {
    let mut s = Session::new();
    let walls = house(&mut s);
    run(&mut s, "phase", json!({"name": "Fit-out"}));
    run(&mut s, "phase", json!({"name": "Later"}));
    let a = door(&mut s, None);
    run(&mut s, "modify", json!({"id": a, "params": {"Phase Demolished": NEW}}));
    let b = door(&mut s, Some(NEW));
    run(&mut s, "modify", json!({"id": b, "params": {"Phase Demolished": "Fit-out"}}));
    door(&mut s, Some("Fit-out"));
    for phase in ["Existing", NEW, "Fit-out", "Later"] {
        for filter in [None, Some("Show All")] {
            assert!(!filled_in_3d(&mut s, walls[0], (phase, filter)), "3D, {phase} {filter:?}");
            assert!(open(&mut s, phase, filter), "plan, {phase} {filter:?}");
        }
    }
}

#[test]
fn a_section_cuts_the_wall_whole_where_the_door_isnt_there() {
    let mut s = Session::new();
    house(&mut s);
    door(&mut s, Some(NEW));
    // Across the south wall through the door's middle: 1500 along it is the wall's centre line, where the door's leaf is
    // drawn, so a point within the wall's thickness beside it.
    let section = id(run(&mut s, "section", json!({"start": [2000, -1500], "end": [2000, 1500]})));
    let mut at = |phase: &str| {
        run(&mut s, "graphics", json!({"view": section, "phase": phase}));
        let view = crate::render::section_fit(&s.model, section, 800, 600);
        let d = crate::render::section(&s.model, section, view);
        pixel(&d, P2(1450.0, 1000.0))
    };
    let (before, after) = (at("Existing"), at(NEW));
    assert_ne!(before, after, "cut whole in Existing, open once the door is made");
    assert_eq!(at("Existing"), before);
}

#[test]
fn a_project_with_no_phases_draws_its_openings_as_before() {
    let mut s = Session::new();
    let walls = house(&mut s);
    door(&mut s, None);
    assert!(open(&mut s, NEW, None));
    assert!(!filled_in_3d(&mut s, walls[0], (NEW, None)));
}

/// Sections of three phases which leave out the same elements, none, a floor's composition changing in one of them: only the
/// phases it is the same in share their work, and the section of each shows its own.
#[test]
fn views_whose_phases_give_a_floor_other_layers_never_share_work_and_those_of_the_same_layers_do() {
    use crate::render::{SectionWork, section, section_fit, section_picture_and_over_with};
    let mut s = Session::new();
    house(&mut s);
    run(&mut s, "phase", json!({"name": "Fit-out"}));
    run(&mut s, "phase", json!({"name": "Later"}));
    let floor = id(run(&mut s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]})));
    let views = ["Existing", NEW, "Fit-out", "Later"].map(|phase| {
        let v = id(run(&mut s, "section", json!({"start": [-500, 3000], "end": [8500, 3000]})));
        run(&mut s, "graphics", json!({"view": v, "phase": phase}));
        v
    });
    let every = SectionWork::new(&s.model);
    assert!(views.iter().all(|v| every.serves(&s.model, *v)), "with no phase of its own, one work is every view's");
    let layers = json!([{"function": "finish1", "thickness": 100}, {"function": "structure", "thickness": 200}]);
    run(&mut s, "floor_composition", json!({"id": floor, "phase": "Fit-out", "layers": layers, "top_offset": 100}));
    let m = &s.model;
    let looks: Vec<_> = views.iter().map(|v| crate::graphics::Phased::in_view(m, *v)).collect();
    assert!(looks.iter().all(|l| l.omitted.is_empty()), "nothing is left out in any");
    let works = views.map(|v| SectionWork::new_for_view(m, v));
    // Before Fit-out it is its type's, from Fit-out on the composition's.
    let same = |a: usize, b: usize| (a < 2) == (b < 2);
    for (a, work) in works.iter().enumerate() {
        for (b, &v) in views.iter().enumerate() {
            assert_eq!(work.serves(m, v), same(a, b), "the work of view {a} for view {b}");
            // Whatever work it is given, a view draws its own phase's floor.
            let view = section_fit(m, v, 600, 400);
            let (_, over) = section_picture_and_over_with(m, work, v, view, view, &[]);
            assert_eq!(crate::render::png(&over).unwrap(), crate::render::png(&section(m, v, view)).unwrap(), "{a} for {b}");
        }
    }
    let top = |v: u64| {
        let view = section_fit(m, v, 600, 400);
        let d = section(m, v, view);
        [pixel(&d, P2(4500.0, 50.0)), pixel(&d, P2(4500.0, -100.0))]
    };
    assert_eq!(top(views[0])[0], PAPER, "nothing over the slab before");
    assert_ne!(top(views[3])[0], PAPER, "the finish over it from then on");
    assert_ne!(top(views[0])[1], PAPER);
    // An edit brings the work up to date in the phase it was made for (its twin holds it to the whole work).
    let before = std::sync::Arc::clone(&s.model);
    run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 6000]]}));
    let [_, _, _, work] = works;
    assert!(work.update(&before, &s.model).serves(&s.model, views[2]));
}

/// Two elevations of one wall in two phases: the picture and the drawing over it of each are its own, whichever view the work
/// was made for, before and after an edit; and a sheet holding both draws each as it is alone.
#[test]
fn views_of_two_phases_each_draw_their_own_openings_from_shared_work() {
    use crate::render::{SectionWork, section_fit, section_over, section_picture, section_picture_and_over_with};
    let mut s = Session::new();
    house(&mut s);
    door(&mut s, Some(NEW));
    let views = ["Existing", NEW].map(|phase| {
        let v = id(run(&mut s, "section", json!({"start": [-500, -1500], "end": [8500, -1500]})));
        run(&mut s, "graphics", json!({"view": v, "phase": phase}));
        v
    });
    let shown = |m: &crate::model::Model, work: &SectionWork, v: u64| {
        let view = section_fit(m, v, 600, 400);
        let (picture, over) = section_picture_and_over_with(m, work, v, view, view, &[]);
        let fresh = section_picture(m, v, view, &[]).unwrap();
        assert_eq!(picture.unwrap().rgba, fresh.rgba);
        assert_eq!(crate::render::png(&over).unwrap(), crate::render::png(&section_over(m, v, view, &fresh)).unwrap());
        fresh.rgba
    };
    let work = SectionWork::new_for_view(&s.model, views[0]);
    assert!(work.serves(&s.model, views[0]) && !work.serves(&s.model, views[1]));
    assert_ne!(shown(&s.model, &work, views[0]), shown(&s.model, &work, views[1]), "the door is in one of them only");
    // Brought up to date by an edit, it is still the first phase's.
    let before = std::sync::Arc::clone(&s.model);
    run(&mut s, "wall", json!({"points": [[2000, 0], [2000, 3000]]}));
    let work = work.update(&before, &s.model);
    assert!(work.serves(&s.model, views[0]));
    assert_ne!(shown(&s.model, &work, views[0]), shown(&s.model, &work, views[1]));
    // A sheet makes work for each phase.
    let sheet = id(run(&mut s, "sheet", json!({})));
    for (v, x) in views.into_iter().zip([200, 500]) {
        run(&mut s, "place", json!({"sheet": sheet, "view": v, "at": [x, 300], "scale": 100}));
    }
    let images: Vec<Vec<u8>> = crate::sheet::draw(&s.model, sheet)
        .unwrap()
        .prims
        .into_iter()
        .filter_map(|p| match p {
            crate::render::Prim::Image { rgba, .. } => Some(rgba),
            _ => None,
        })
        .collect();
    assert_eq!(images.len(), 2);
    assert_ne!(images[0], images[1]);
}
