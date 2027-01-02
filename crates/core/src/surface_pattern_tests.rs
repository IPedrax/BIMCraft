//! Surface patterns in sections and elevations: walls and roofs show their materials' patterns as lines of the drawing over
//! the picture, in the plane of each face, hidden behind whatever is nearer.

use serde_json::json;

use crate::component_paint_tests::run;
use crate::engine::Session;
use crate::geom::P2;
use crate::ids::Id;
use crate::render::{self, Drawing, Part, Prim, View};

/// A project whose `Brick` has a surface of lines, 100 mm apart, level and upright, and `Plaster` none; wall type `Clad` is
/// 100 of Brick outside 100 of Plaster.
fn clad() -> Session {
    let mut s = Session::new();
    let lines = json!([{"angle": 0, "spacing": 100}, {"angle": 90, "spacing": 200}]);
    run(&mut s, "fill_pattern", json!({"name": "Courses", "target": "model", "lines": lines}));
    run(&mut s, "material", json!({"name": "Brick", "color": [180, 90, 70], "surface": "Courses"}));
    run(&mut s, "material", json!({"name": "Plaster", "color": [230, 230, 230]}));
    let layers = json!([{"function": "finish", "material": "Brick", "thickness": 100}, {"function": "structure", "material": "Plaster", "thickness": 100}]);
    run(&mut s, "type", json!({"category": "wall", "name": "Clad", "layers": layers}));
    s
}

fn wall(s: &mut Session, from: [f64; 2], to: [f64; 2]) -> Id {
    let made = run(s, "wall", json!({"points": [from, to], "type": "Clad", "height": 3000}));
    s.model.elements.iter().rev().find(|(_, e)| e.category() == "wall").map(|(id, _)| *id).unwrap_or_else(|| panic!("{made}"))
}

/// A section looking north from y = -3000, its line from x = 0: a drawing point is the model's (x, z).
fn from_south(s: &mut Session) -> Id {
    run(s, "section", json!({"start": [0, -3000], "end": [9000, -3000]}))["id"].as_u64().unwrap()
}

const VIEW: View = View { angle: 0.0, scale: 0.1, cx: 4500.0, cy: 2000.0, width: 1000, height: 700 };

fn drawn(s: &Session, section: Id) -> Drawing {
    render::section_picture_and_over(&s.model, section, VIEW, VIEW, &[]).1
}

/// The pattern lines of element `id`, as model points of the drawing.
fn lines(d: &Drawing, id: Id) -> Vec<[P2; 2]> {
    let of = |((p, part), owner): ((&Prim, &Part), &Option<Id>)| match p {
        Prim::Line { pts, .. } if *part == Part::Pattern && *owner == Some(id) => {
            assert_eq!(pts.len(), 2, "a straight line is one stroke");
            Some([d.view.mm(pts[0]), d.view.mm(pts[1])])
        }
        _ => None,
    };
    d.prims.iter().zip(&d.parts).zip(&d.owners).filter_map(of).collect()
}

fn level(l: &&[P2; 2]) -> bool {
    (l[0].1 - l[1].1).abs() < 0.5
}

fn ends(l: &[P2; 2]) -> (f64, f64) {
    (l[0].0.min(l[1].0), l[0].0.max(l[1].0))
}

#[test]
fn a_wall_shows_its_outer_layers_pattern_in_an_elevation_and_none_from_its_plain_side() {
    let mut s = clad();
    // Its exterior is to the left of start to end: south.
    let id = wall(&mut s, [7000.0, 0.0], [1000.0, 0.0]);
    let south = from_south(&mut s);
    let north = run(&mut s, "section", json!({"start": [9000, 3000], "end": [0, 3000]}))["id"].as_u64().unwrap();
    let d = drawn(&s, south);
    let all = lines(&d, id);
    let courses: Vec<_> = all.iter().filter(level).collect();
    assert!((29..=31).contains(&courses.len()), "{}", courses.len());
    for l in &courses {
        assert!((l[0].1 / 100.0 - (l[0].1 / 100.0).round()).abs() < 0.01, "a course's height: {l:?}");
        let (a, b) = ends(l);
        assert!((a - 1000.0).abs() < 1.0 && (b - 7000.0).abs() < 1.0, "from end to end of the wall, exactly: {l:?}");
    }
    let joints = all.iter().filter(|l| !level(l)).count();
    assert!((29..=31).contains(&joints), "{joints}");
    assert!(lines(&drawn(&s, north), id).is_empty(), "its plaster side has no pattern");
}

#[test]
fn an_elevation_drawn_in_parts_shows_its_patterns_across_every_seam() {
    let mut s = clad();
    let id = wall(&mut s, [61_000.0, 0.0], [1000.0, 0.0]);
    let south = run(&mut s, "section", json!({"start": [0, -3000], "end": [62_000, -3000]}))["id"].as_u64().unwrap();
    // 6,200 pixels: past the largest picture, so in two parts.
    let view = View { cx: 31_000.0, width: 6200, ..VIEW };
    assert!(view.width > crate::view3d::MAX_SIDE);
    let img = render::section_picture(&s.model, south, view, &[]).expect("its picture");
    let d = render::section_over(&s.model, south, view, &img);
    let faces = img.surfaces().expect("patterned faces");
    assert_eq!(faces.list.iter().map(|f| f.owner).collect::<Vec<_>>(), [id], "one face, held once");
    // Halfway up the wall, all along it: the first part, the seam and the second.
    let y = 0.5 + (view.cy - 1500.0) * view.scale / f64::from(view.height);
    let bare: Vec<u32> = (110..6090).filter(|x| img.surface_at((f64::from(*x) + 0.5) / 6200.0, y) != Some(0)).collect();
    assert!(bare.is_empty(), "{} columns show no pattern: {:?} to {:?}", bare.len(), bare.first(), bare.last());
    let courses: Vec<_> = lines(&d, id).into_iter().filter(|l| level(&l)).collect();
    assert!((29..=31).contains(&courses.len()), "{}", courses.len());
    for l in &courses {
        let (a, b) = ends(l);
        assert!((a - 1000.0).abs() < 1.0 && (b - 61_000.0).abs() < 1.0, "one line from end to end of the wall: {l:?}");
    }
}

#[test]
fn what_is_nearer_hides_a_walls_pattern_and_an_opening_leaves_it_out() {
    let mut s = clad();
    let id = wall(&mut s, [7000.0, 0.0], [1000.0, 0.0]);
    run(&mut s, "window", json!({"host": id, "at": [3000, 0], "width": 1000, "height": 1000, "sill": 1000}));
    run(&mut s, "wall", json!({"points": [[5000, -1000], [6000, -1000]], "height": 1500}));
    let south = from_south(&mut s);
    let d = drawn(&s, south);
    let near = |z: f64| {
        let mut out: Vec<(f64, f64)> = lines(&d, id).iter().filter(level).filter(|l| (l[0].1 - z).abs() < 1.0).map(ends).collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    };
    let whole = near(2800.0);
    assert!(whole.len() == 1 && (whole[0].1 - 7000.0).abs() < 1.0, "over both: {whole:?}");
    let low = near(500.0);
    assert!(low.len() == 2 && (low[0].1 - 5000.0).abs() < 25.0 && (low[1].0 - 6000.0).abs() < 25.0, "behind the low wall: {low:?}");
    let sill = near(1600.0);
    assert!(sill.len() == 2 && sill[0].1 < 2600.0 && sill[1].0 > 3400.0, "either side of the window: {sill:?}");
}

#[test]
fn paint_wins_over_the_layer() {
    let mut s = clad();
    let id = wall(&mut s, [7000.0, 0.0], [1000.0, 0.0]);
    let south = from_south(&mut s);
    run(&mut s, "paint", json!({"id": id, "face": "exterior", "material": "Plaster"}));
    assert!(lines(&drawn(&s, south), id).is_empty());
    let first = id;
    let id = wall(&mut s, [1000.0, 500.0], [7000.0, 500.0]);
    run(&mut s, "delete", json!({"ids": [first]}));
    assert!(lines(&drawn(&s, south), id).is_empty(), "its plaster faces south");
    run(&mut s, "paint", json!({"id": id, "face": "interior", "material": "Brick"}));
    assert!(!lines(&drawn(&s, south), id).is_empty());
}

#[test]
fn a_turned_walls_pattern_is_foreshortened_and_its_courses_stay_level_with_its_neighbours() {
    let mut s = clad();
    let straight = wall(&mut s, [3000.0, 0.0], [1000.0, 0.0]);
    let turned = wall(&mut s, [7000.0, 4000.0], [3000.0, 0.0]);
    let south = from_south(&mut s);
    let d = drawn(&s, south);
    let heights = |id: Id| {
        let mut z: Vec<i64> = lines(&d, id).iter().filter(level).map(|l| l[0].1.round() as i64).collect();
        z.dedup();
        z
    };
    assert_eq!(heights(straight), heights(turned));
    let mut x: Vec<f64> = lines(&d, turned).iter().filter(|l| !level(l)).map(|l| l[0].0).collect();
    x.sort_by(f64::total_cmp);
    for w in x.windows(2) {
        assert!((w[1] - w[0] - 200.0 * 45.0_f64.to_radians().cos()).abs() < 0.5, "{w:?}");
    }
    assert!(x.len() > 20, "{}", x.len());
}

#[test]
fn two_walls_in_line_share_their_joints() {
    let mut s = clad();
    let a = wall(&mut s, [3050.0, 0.0], [1000.0, 0.0]);
    let b = wall(&mut s, [7000.0, 0.0], [3050.0, 0.0]);
    let south = from_south(&mut s);
    let d = drawn(&s, south);
    for id in [a, b] {
        let joints: Vec<f64> = lines(&d, id).iter().filter(|l| !level(l)).map(|l| l[0].0).collect();
        assert!(joints.len() > 8, "{joints:?}");
        assert!(joints.iter().all(|x| (x / 200.0 - (x / 200.0).round()).abs() < 0.01), "{joints:?}");
    }
}

#[test]
fn a_roof_shows_level_courses_as_far_apart_as_its_slope_makes_them_and_a_slabs_edge_none() {
    let mut s = clad();
    let layer = json!([{"function": "finish", "material": "Brick", "thickness": 200}]);
    run(&mut s, "type", json!({"category": "roof", "name": "Shingled", "layers": layer}));
    run(&mut s, "type", json!({"category": "floor", "name": "Tiled", "layers": layer}));
    let boundary = json!([[1000, 0], [7000, 0], [7000, 4000], [1000, 4000]]);
    let roof = run(&mut s, "roof", json!({"boundary": boundary, "type": "Shingled", "slope": 30, "overhang": 0}))["id"].as_u64().unwrap();
    let floor = run(&mut s, "floor", json!({"boundary": boundary, "type": "Tiled"}))["id"].as_u64().unwrap();
    let south = from_south(&mut s);
    let d = drawn(&s, south);
    let mut z: Vec<f64> = lines(&d, roof).iter().filter(level).map(|l| l[0].1).collect();
    z.sort_by(f64::total_cmp);
    z.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    assert!(z.len() > 10, "{z:?}");
    for w in z.windows(2) {
        assert!((w[1] - w[0] - 50.0).abs() < 0.5, "100 up a slope of 30 degrees is 50 in height: {w:?}");
    }
    let eave = s
        .model
        .elements
        .get(roof)
        .and_then(|e| if let crate::model::Element::Roof(r) = e { Some(s.model.roof_eave_height(r)) } else { None });
    // The first course lies at the eave's top edge, the lowest of the face, and the next 50 over it.
    let from = z[0] - eave.unwrap();
    assert!((0.0..=300.0).contains(&from), "from the eave: {from}");
    assert!(lines(&d, floor).is_empty(), "a slab's edge isn't its top");
}

#[test]
fn a_views_override_replaces_the_pattern_and_the_cut_is_drawn_over_it() {
    let mut s = clad();
    let id = wall(&mut s, [7000.0, 0.0], [1000.0, 0.0]);
    wall(&mut s, [4000.0, 0.0], [4000.0, -4000.0]);
    let south = from_south(&mut s);
    let d = drawn(&s, south);
    let last = d.parts.iter().rposition(|p| *p == Part::Pattern);
    let first = d.parts.iter().position(|p| *p == Part::Cut);
    let ours = d.owners.iter().zip(&d.parts).rposition(|(o, p)| *o == Some(id) && *p == Part::Pattern);
    assert!(last.is_some() && ours.is_some() && first.is_some(), "a pattern and a cut");
    assert!(ours < first, "the pattern lies under the cut: {ours:?} {first:?}");
    run(&mut s, "fill_pattern", json!({"name": "Wide", "target": "model", "lines": [{"angle": 0, "spacing": 500}]}));
    let front = json!({"pattern": "Wide", "color": [255, 0, 0]});
    run(&mut s, "graphics", json!({"view": south, "elements": {id.to_string(): {"projection": {"foreground": front}}}}));
    let d = drawn(&s, south);
    let red = |(p, o): (&Prim, &Option<Id>)| matches!(p, Prim::Line { color: render::Rgb(255, 0, 0), .. } if *o == Some(id));
    let n = d.prims.iter().zip(&d.owners).filter(|x| red(*x)).count();
    assert!((5..=14).contains(&n), "{n}");
    assert_eq!(lines(&d, id).len(), n, "in place of the material's");
    let none = json!({"pattern": null, "color": [0, 0, 0]});
    run(&mut s, "graphics", json!({"view": south, "elements": {id.to_string(): {"projection": {"foreground": none}}}}));
    assert!(lines(&drawn(&s, south), id).is_empty(), "hidden in this view");
}

#[test]
fn pattern_lines_take_halftone_pick_as_their_element_and_go_when_too_fine() {
    let mut s = clad();
    let id = wall(&mut s, [7000.0, 0.0], [1000.0, 0.0]);
    let south = from_south(&mut s);
    let colours = |d: &Drawing| -> Vec<render::Rgb> {
        let of = |((p, part), o): ((&Prim, &Part), &Option<Id>)| match p {
            Prim::Line { color, .. } if *part == Part::Pattern && *o == Some(id) => Some(*color),
            _ => None,
        };
        d.prims.iter().zip(&d.parts).zip(&d.owners).filter_map(of).collect()
    };
    let d = drawn(&s, south);
    let plain = colours(&d);
    // On a course, away from the wall's edges.
    let (x, y) = d.view.px(P2(3050.0, 1500.0));
    assert_eq!(d.pick((x, y), 2.0), Some(id));
    run(&mut s, "graphics", json!({"view": south, "elements": {id.to_string(): {"halftone": true}}}));
    let faded = colours(&drawn(&s, south));
    assert!(faded.len() == plain.len() && faded[0] != plain[0], "{:?} {:?}", faded[0], plain[0]);
    // Lines 100 apart, at a hundredth of a pixel a millimetre, are a pixel apart; at less, none.
    let far = View { scale: 0.005, ..VIEW };
    let d = render::section_picture_and_over(&s.model, south, far, far, &[]).1;
    assert!(lines(&d, id).is_empty());
}

/// A view's override gives a pattern to a face whose material has none, or that has no material, and to nothing else of it.
#[test]
fn a_views_override_reaches_a_plain_wall_and_one_of_no_material() {
    let mut s = clad();
    let plain = wall(&mut s, [1000.0, 0.0], [4000.0, 0.0]);
    run(&mut s, "wall", json!({"points": [[7000, 0], [4500, 0]], "height": 3000}));
    let bare = *s.model.elements.iter().rev().find(|(_, e)| e.category() == "wall").unwrap().0;
    let south = from_south(&mut s);
    let d = drawn(&s, south);
    assert!(lines(&d, plain).is_empty() && lines(&d, bare).is_empty());
    let front = json!({"pattern": "Courses", "color": [255, 0, 0]});
    run(&mut s, "graphics", json!({"view": south, "categories": {"wall": {"projection": {"foreground": front}}}}));
    let d = drawn(&s, south);
    assert!(lines(&d, plain).len() > 20 && lines(&d, bare).len() > 20, "{} {}", lines(&d, plain).len(), lines(&d, bare).len());
}

/// However thin what is nearer is, a course stops at it: here two posts a pixel or two wide.
#[test]
fn a_thin_post_in_front_cuts_the_courses() {
    let mut s = clad();
    let id = wall(&mut s, [7000.0, 0.0], [1000.0, 0.0]);
    for x in [3000.0, 5000.0] {
        run(&mut s, "wall", json!({"points": [[x, -1000], [x, -1015]], "height": 3000}));
    }
    let south = from_south(&mut s);
    // 200 of wall thickness is two pixels at this scale.
    let view = View { scale: 0.01, width: 200, height: 100, ..VIEW };
    run(&mut s, "fill_pattern", json!({"name": "Courses", "target": "model", "lines": [{"angle": 0, "spacing": 1000}]}));
    let d = render::section_picture_and_over(&s.model, south, view, view, &[]).1;
    let courses: Vec<_> = lines(&d, id).into_iter().filter(|l| (l[0].1 - 2000.0).abs() < 1.0).map(|l| ends(&l)).collect();
    assert_eq!(courses.len(), 3, "{courses:?}");
}

/// The pattern is lines of the drawing: the picture under it is as it was.
#[test]
fn a_pattern_leaves_the_picture_untouched() {
    let mut s = clad();
    wall(&mut s, [7000.0, 0.0], [1000.0, 0.0]);
    let south = from_south(&mut s);
    let with = render::section_picture(&s.model, south, VIEW, &[]).unwrap();
    run(&mut s, "material", json!({"name": "Brick", "surface": null}));
    let without = render::section_picture(&s.model, south, VIEW, &[]).unwrap();
    assert!(with.rgba == without.rgba);
}

/// Past what a view holds, a pattern is on none of its walls, never on the first of them alone, and one note says so; another
/// pattern beside it still draws.
#[test]
fn a_pattern_past_a_views_budget_is_left_out_of_every_wall() {
    let mut s = clad();
    // 3000 lines a wall of 3000, 20 walls: over 50,000 between them, and each under it.
    run(&mut s, "fill_pattern", json!({"name": "Fine", "target": "model", "lines": [{"angle": 0, "spacing": 1}]}));
    run(&mut s, "material", json!({"name": "Fine", "surface": "Fine"}));
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Fine", "layers": [{"function": "finish", "material": "Fine", "thickness": 100}]}),
    );
    for k in 0..20 {
        let x = 150.0 * f64::from(k);
        run(&mut s, "wall", json!({"points": [[x + 100.0, 0], [x, 0]], "type": "Fine", "height": 3000}));
    }
    let fine: Vec<Id> = s.model.elements.iter().filter(|(_, e)| e.category() == "wall").map(|(id, _)| *id).collect();
    let clad = wall(&mut s, [4000.0, 0.0], [3500.0, 0.0]);
    let south = from_south(&mut s);
    let shown = |s: &Session, scale: f64, width: u32| {
        let view = View { angle: 0.0, scale, cx: 2000.0, cy: 1500.0, width, height: 3400 };
        render::section_picture_and_over(&s.model, south, view, view, &[]).1
    };
    let d = shown(&s, 1.1, 4600);
    assert!(fine.iter().all(|id| lines(&d, *id).is_empty()));
    assert!(!lines(&d, clad).is_empty(), "the coarser pattern still shows");
    let notes: Vec<_> = d.notes.iter().filter(|n| n.contains("too fine")).collect();
    assert!(notes.len() == 1 && notes[0].contains("Fine") && notes[0].contains("20 elements"), "{notes:?}");
    // Nearer, fewer of them are in the view, and those are whole.
    let d = shown(&s, 1.1, 1000);
    assert!(fine.iter().any(|id| lines(&d, *id).len() > 2900), "{:?}", d.notes);
}

/// Which pattern is left out when two are too many together is the one with more lines, whichever was drawn first.
#[test]
fn the_pattern_left_out_does_not_depend_on_the_order_drawn() {
    for coarse_first in [false, true] {
        let mut s = clad();
        for (name, spacing) in [("Fine", 1.0), ("Coarse", 1.2)] {
            run(&mut s, "fill_pattern", json!({"name": name, "target": "model", "lines": [{"angle": 0, "spacing": spacing}]}));
            run(&mut s, "material", json!({"name": name, "surface": name}));
            run(
                &mut s,
                "type",
                json!({"category": "wall", "name": name, "layers": [{"function": "finish", "material": name, "thickness": 100}]}),
            );
        }
        // 3000 lines a fine wall, 48,000 on 16; 2500 on the coarse one: each fits, and both together don't.
        let mut types = vec!["Fine"; 16];
        types.insert(if coarse_first { 0 } else { 16 }, "Coarse");
        for (k, name) in types.iter().enumerate() {
            let x = 150.0 * k as f64;
            run(&mut s, "wall", json!({"points": [[x + 100.0, 0], [x, 0]], "type": name, "height": 3000}));
        }
        let walls: Vec<Id> = s.model.elements.iter().filter(|(_, e)| e.category() == "wall").map(|(id, _)| *id).collect();
        let south = from_south(&mut s);
        let view = View { angle: 0.0, scale: 1.1, cx: 1500.0, cy: 1500.0, width: 3400, height: 3400 };
        let d = render::section_picture_and_over(&s.model, south, view, view, &[]).1;
        let hatched = walls.iter().filter(|id| !lines(&d, **id).is_empty()).count();
        assert_eq!(hatched, 1, "coarse first: {coarse_first}, {:?}", d.notes);
        let notes: Vec<_> = d.notes.iter().filter(|n| n.contains("too fine")).collect();
        assert!(notes.len() == 1 && notes[0].contains("pattern Fine ") && notes[0].contains("all 16 elements"), "{notes:?}");
    }
}

/// In a picture, level lines lie on whole pixels, each as dark as the next, however they fall between them.
#[test]
fn a_pictures_courses_are_all_as_dark() {
    let mut s = clad();
    wall(&mut s, [7000.0, 0.0], [1000.0, 0.0]);
    let south = from_south(&mut s);
    // 12.5 pixels apart.
    run(&mut s, "fill_pattern", json!({"name": "Courses", "target": "model", "lines": [{"angle": 0, "spacing": 125}]}));
    let over = drawn(&s, south);
    let rgba = render::raster(&over, VIEW.width, VIEW.height, 1.0, (0.0, 0.0), None).unwrap();
    let dark: Vec<u8> = (0..VIEW.height as usize).map(|y| rgba[4 * (y * VIEW.width as usize + 450)]).filter(|c| *c < 250).collect();
    let courses: Vec<u8> = dark.iter().copied().filter(|c| *c > 60).collect();
    assert!(courses.len() >= 20 && courses.iter().all(|c| *c == courses[0]), "{dark:?}");
}

/// The card's scene names the same faces, by plane, so its picture shows the same patterns.
#[test]
fn a_card_can_draw_a_patterned_elevation() {
    let mut s = clad();
    wall(&mut s, [7000.0, 0.0], [1000.0, 0.0]);
    let south = from_south(&mut s);
    let work = render::SectionWork::new(&s.model);
    assert!(render::section_card_cancellable(&s.model, &work, south, &|| false).is_some());
}

/// The desktop repaints one overlay for each selection: its pattern lines are kept while the picture's faces are, and another
/// picture's are its own.
#[test]
fn an_overlay_draws_its_kept_pattern_lines_as_it_first_did_and_another_pictures_afresh() {
    let mut s = clad();
    let id = wall(&mut s, [7000.0, 0.0], [1000.0, 0.0]);
    let south = from_south(&mut s);
    let north = run(&mut s, "section", json!({"start": [9000, 3000], "end": [0, 3000]}))["id"].as_u64().unwrap();
    let work = render::SectionWork::new(&s.model);
    let picture = |of: Id| render::section_picture_with(&s.model, &work, of, VIEW, &[]).unwrap();
    let overlay = render::SectionOverlay::new(&s.model, &work, south, VIEW);
    let mut shown = picture(south);
    let first = lines(&overlay.draw(&s.model, Some(&shown)), id);
    assert_eq!(first, lines(&drawn(&s, south), id));
    assert!(!first.is_empty());
    shown.retint_section(&[(id, render::Rgb(0, 90, 200))]);
    assert_eq!(first, lines(&overlay.draw(&s.model, Some(&shown)), id), "a selection moves none");
    assert!(lines(&overlay.draw(&s.model, Some(&picture(north))), id).is_empty(), "the plain side shows none");
    assert_eq!(first, lines(&overlay.draw(&s.model, Some(&shown)), id), "nor does a picture between");
}

/// How long the patterns of the project at `BIMCRAFT_TIMING` take in its first elevation, or a brick house's: run in release or
/// not, with `--ignored --nocapture`.
#[test]
#[ignore = "times a patterned elevation, by hand"]
fn a_patterned_elevation_timed() {
    use std::time::Instant;
    let mut s = Session::new();
    let path = std::env::var("BIMCRAFT_TIMING").unwrap();
    s.execute("open", &json!({"path": path})).unwrap();
    let m = &s.model;
    let id = m.elements.iter().find(|(_, e)| matches!(e, crate::model::Element::Elevation(_))).map(|(id, _)| *id).unwrap();
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1e3;
    let view = render::section_fit(m, id, 1600, 1000);
    let work = render::SectionWork::new(m);
    for (what, view) in [("fitted", view), ("close", View { scale: view.scale * 4.0, ..view })] {
        let picture = render::section_picture_with(m, &work, id, view, &[]).unwrap();
        let overlay = render::SectionOverlay::new(m, &work, id, view);
        let t = Instant::now();
        let bare = overlay.draw_cancellable(m, None, &|| false).unwrap();
        let plain = ms(t);
        let t = Instant::now();
        let d = overlay.draw_cancellable(m, Some(&picture), &|| false).unwrap();
        let patterned = ms(t);
        let t = Instant::now();
        overlay.draw_cancellable(m, Some(&picture), &|| false).unwrap();
        let again = ms(t);
        let t = Instant::now();
        d.pick((800.0, 700.0), 4.0);
        let first = ms(t);
        let t = Instant::now();
        d.pick((820.0, 700.0), 4.0);
        let lines = d.prims.len() - bare.prims.len();
        println!(
            "{what}: {lines} pattern lines; drawing {plain:.1} ms without, {patterned:.1} with, {again:.1} again; first pick {first:.2}, next {:.3}",
            ms(t)
        );
    }
}

/// A quarter turn of radius 3000 about (4000, 1000), bulging south, its exterior out.
fn bay(s: &mut Session) -> Id {
    let r = 3000.0 * 0.5_f64.sqrt();
    let (west, east) = ([4000.0 - r, 1000.0 - r], [4000.0 + r, 1000.0 - r]);
    let made = run(s, "wall", json!({"points": [east, west], "arc": -90, "type": "Clad", "height": 3000}));
    s.model.elements.iter().rev().find(|(_, e)| e.category() == "wall").map(|(id, _)| *id).unwrap_or_else(|| panic!("{made}"))
}

#[test]
fn a_curved_walls_courses_are_level_with_its_neighbours_and_its_joints_as_far_apart_round_it() {
    let mut s = clad();
    let id = bay(&mut s);
    let straight = wall(&mut s, [1800.0, 0.0], [200.0, 0.0]);
    let south = from_south(&mut s);
    let d = drawn(&s, south);
    let all = lines(&d, id);
    let courses: Vec<_> = all.iter().filter(level).collect();
    assert!((29..=31).contains(&courses.len()), "{}: one stroke each", courses.len());
    // Its outer face's ends: the radius is its middle's and half its 200 mm.
    let half = 3100.0 * 0.5_f64.sqrt();
    for l in &courses {
        assert!((l[0].1 / 100.0 - (l[0].1 / 100.0).round()).abs() < 0.01, "a course's height: {l:?}");
        let (a, b) = ends(l);
        assert!((a - (4000.0 - half)).abs() < 2.0 && (b - (4000.0 + half)).abs() < 2.0, "from end to end: {l:?}");
    }
    assert!(lines(&d, straight).iter().any(|l| level(&l)), "the wall beside it has the same");
    let mut angles: Vec<f64> = all.iter().filter(|l| !level(l)).map(|l| ((l[0].0 - 4000.0) / 3100.0).asin()).collect();
    angles.sort_by(f64::total_cmp);
    let want = 200.0 / 3100.0;
    assert!((23..=25).contains(&angles.len()), "{} joints", angles.len());
    for w in angles.windows(2) {
        assert!((w[1] - w[0] - want).abs() < 0.002, "{:?} round it, not {want}", w[1] - w[0]);
    }
    assert!(angles.iter().any(|a| a.abs() < 0.001), "one at its middle: {angles:?}");
}

#[test]
fn a_turrets_joints_stop_where_it_turns_away_and_its_inside_counts_its_own() {
    let mut s = clad();
    // A half circle bulging south, seen from outside, and one opening south, seen from inside, painted there.
    let half = |s: &mut Session, from: [f64; 2], to: [f64; 2], arc: f64| {
        run(s, "wall", json!({"points": [from, to], "arc": arc, "type": "Clad", "height": 3000}));
        s.model.elements.iter().rev().find(|(_, e)| e.category() == "wall").map(|(id, _)| *id).unwrap()
    };
    let out = half(&mut s, [4000.0, 0.0], [1000.0, 0.0], -180.0);
    let within = half(&mut s, [8000.0, 0.0], [5000.0, 0.0], 180.0);
    let south = from_south(&mut s);
    let d = drawn(&s, south);
    for (id, middle, radius) in [(out, 2500.0, 1600.0), (within, 6500.0, 1400.0)] {
        let all = lines(&d, id);
        let courses: Vec<_> = all.iter().filter(level).collect();
        assert!((29..=31).contains(&courses.len()), "{}", courses.len());
        assert!(courses.iter().all(|l| ends(l).1 - ends(l).0 > 2.0 * radius - 40.0), "courses run to its edge: {:?}", courses[0]);
        let mut across: Vec<f64> = all.iter().filter(|l| !level(l)).map(|l| (l[0].0 - middle) / radius).collect();
        across.sort_by(f64::total_cmp);
        assert!(across.len() > 12 && across.iter().all(|x| x.abs() < 0.999), "{across:?}");
        for w in across.windows(2) {
            assert!(
                (w[1].asin() - w[0].asin() - 200.0 / radius).abs() < 0.02,
                "{} apart, not {}",
                w[1].asin() - w[0].asin(),
                200.0 / radius
            );
        }
    }
}

/// The angles round the outside of [`bay`] at which its joints stand, from its middle.
fn joints(all: &[[P2; 2]]) -> Vec<f64> {
    let mut out: Vec<f64> = all.iter().filter(|l| !level(l)).map(|l| ((l[0].0 - 4000.0) / 3100.0).asin()).collect();
    out.sort_by(f64::total_cmp);
    out
}

#[test]
fn a_curved_walls_pattern_is_lined_up_moved_turned_and_locked_in_an_elevation() {
    let mut s = clad();
    let id = bay(&mut s);
    let south = from_south(&mut s);
    let work = render::SectionWork::new(&s.model);
    assert!(render::section_card_cancellable(&s.model, &work, south, &|| false).is_some());
    let on = |z: f64| move |l: &&[P2; 2]| (((l[0].1 - z) / 100.0) - ((l[0].1 - z) / 100.0).round()).abs() < 0.01;
    // A course on a level line, wherever along the view that is.
    run(&mut s, "align_pattern", json!({"view": south, "id": id, "line": [[3000, 200], [5000, 200]], "to": [[9000, 233], [9900, 233]]}));
    let all = lines(&drawn(&s, south), id);
    assert!(all.iter().filter(level).all(|l| on(33.0)(&l)));
    assert!(joints(&all).iter().any(|a| a.abs() < 0.001), "its joints stay");
    // A joint on an upright line off to the side: as far round the wall as that is.
    run(&mut s, "align_pattern", json!({"view": south, "id": id, "line": [[4000, 200], [4000, 300]], "to": [[5700, 0], [5700, 900]]}));
    let all = lines(&drawn(&s, south), id);
    let want = (1700.0_f64 / 3100.0).asin();
    assert!(joints(&all).iter().any(|a| (a - want).abs() < 0.001), "{:?} not at {want}", joints(&all));
    assert!(all.iter().filter(level).all(|l| on(33.0)(&l)), "its courses stay");
    // Neither, or where the wall isn't: said, and nothing done.
    for (to, why) in [(json!([[3000, 0], [4000, 900]]), "level or an upright"), (json!([[9000, 0], [9000, 900]]), "passes beside")] {
        let e = s.execute("align_pattern", &json!({"view": south, "id": id, "line": [[4000, 200], [4000, 300]], "to": to})).unwrap_err();
        assert!(e.contains(why), "{e}");
    }
    // Moved back up and along, as a straight wall's.
    let before = joints(&all);
    run(&mut s, "move_pattern", json!({"view": south, "id": id, "by": [50, 67]}));
    let all = lines(&drawn(&s, south), id);
    assert!(all.iter().filter(level).all(|l| on(0.0)(&l)));
    let a = joints(&all)[5];
    let by = before.iter().map(|b| a - b).min_by(|p, q| p.abs().total_cmp(&q.abs())).unwrap();
    assert!((by - 50.0 / 3100.0).abs() < 0.001, "{by}");
    // Locked to a level it goes with it, and back in one step.
    let sill = s.execute("level", &json!({"name": "Sill", "elevation": 900})).unwrap()["id"].as_u64().unwrap();
    run(&mut s, "align_pattern", json!({"view": south, "id": id, "lock": {"id": sill}, "line": [[3000, 200], [5000, 200]]}));
    run(&mut s, "modify", json!({"id": sill, "elevation": 940}));
    assert!(lines(&drawn(&s, south), id).iter().filter(level).all(|l| on(40.0)(&l)));
    // Turned about its middle, its courses climb round it.
    run(&mut s, "rotate_pattern", json!({"view": south, "id": id, "about": [4000, 1500], "angle": 30}));
    let d = drawn(&s, south);
    let all = lines(&d, id);
    assert!(!all.iter().any(|l| level(&l)) && all.len() > 60, "{}", all.len());
    let slopes = all.iter().filter(|l| ((l[0].0 + l[1].0) / 2.0 - 4000.0).abs() < 150.0).map(|l| {
        let (a, b) = (l[0], l[1]);
        ((b.1 - a.1) / (b.0 - a.0)).atan().to_degrees().rem_euclid(180.0)
    });
    assert!(
        slopes.clone().count() > 5 && slopes.clone().all(|a| (a - 30.0).abs() < 1.0 || (a - 120.0).abs() < 1.0),
        "{:?}",
        slopes.collect::<Vec<_>>()
    );
    // Close to, only what is in the picture is worked out.
    run(&mut s, "modify", json!({"id": id, "surface_patterns": null}));
    let near = View { scale: 2.0, cx: 4000.0, cy: 1500.0, ..VIEW };
    let d = render::section_picture_and_over(&s.model, south, near, near, &[]).1;
    assert!(d.notes.is_empty() && (3..=8).contains(&lines(&d, id).iter().filter(level).count()), "{:?}", d.notes);
}

#[test]
fn a_curved_wall_split_keeps_its_pattern_where_it_was() {
    let mut s = clad();
    let id = bay(&mut s);
    let south = from_south(&mut s);
    run(&mut s, "modify", json!({"id": id, "surface_patterns": {"exterior": {"start": [700, 30]}, "interior": {"start": [700, 30]}}}));
    let was = joints(&lines(&drawn(&s, south), id));
    run(&mut s, "split", json!({"id": id, "at": [4000, -2000]}));
    let d = drawn(&s, south);
    let walls: Vec<Id> = s.model.elements.iter().filter(|(_, e)| e.category() == "wall").map(|(id, _)| *id).collect();
    let now: Vec<f64> = walls.iter().flat_map(|w| joints(&lines(&d, *w))).collect();
    assert!(
        walls.len() == 2 && was.iter().filter(|a| a.abs() > 0.01).all(|a| now.iter().any(|b| (a - b).abs() < 0.002)),
        "{was:?} {now:?}"
    );
}

/// The library's `Brick` as it comes, its surface the ready-made brick, on a wall and, tiled, a roof and a floor.
fn as_it_comes(surface: serde_json::Value) -> Session {
    let mut s = Session::new();
    run(&mut s, "material", json!({"name": "Brick", "surface": surface}));
    for (category, name) in [("wall", "Clad"), ("roof", "Laid"), ("floor", "Paved")] {
        let layers = json!([{"function": "structure", "material": "Brick", "thickness": 200}]);
        run(&mut s, "type", json!({"category": category, "name": name, "layers": layers}));
    }
    s
}

#[test]
fn a_wall_of_the_librarys_brick_shows_its_courses_and_joints_in_a_section() {
    let mut s = as_it_comes(json!("brick"));
    let id = wall(&mut s, [7000.0, 0.0], [1000.0, 0.0]);
    let south = from_south(&mut s);
    let all = lines(&drawn(&s, south), id);
    let mut z: Vec<f64> = all.iter().filter(level).map(|l| l[0].1).collect();
    z.sort_by(f64::total_cmp);
    assert!(z.len() >= 29, "{z:?}");
    assert!(z.windows(2).all(|w| (w[1] - w[0] - 100.0).abs() < 0.5), "courses 100 high: {z:?}");
    // The joints of one course, 250 apart; the next course's stand half way between them.
    let of = |from: f64| {
        let mut x: Vec<f64> = (all.iter().filter(|l| !level(l) && (l[0].1.min(l[1].1) - from).abs() < 1.0)).map(|l| l[0].0).collect();
        x.sort_by(f64::total_cmp);
        x
    };
    let (one, next) = (of(1000.0), of(1100.0));
    assert!(one.len() > 20 && next.len() > 20, "{one:?} {next:?}");
    assert!(one.windows(2).all(|w| (w[1] - w[0] - 250.0).abs() < 0.5), "{one:?}");
    assert!(next.iter().all(|x| one.iter().any(|y| ((x - y).abs() - 125.0).abs() < 0.5)), "{one:?} {next:?}");
    assert_eq!(render::surface_pattern(&s.model, id, crate::fills::side::Side::Exterior), Some("brick"));
}

/// What a section draws of a ready-made pattern is what a plan does: the same lines from the same start.
#[test]
fn a_ready_made_patterns_lines_are_the_ones_a_plan_hatches() {
    use crate::model::Pattern;
    for pattern in Pattern::ALL {
        let Some(made) = crate::fills::ready_made(pattern) else { continue };
        let mut s = as_it_comes(json!(pattern));
        let ring = [[330.0, 270.0], [3170.0, 270.0], [3170.0, 2930.0], [330.0, 2930.0]];
        let id = run(&mut s, "floor", json!({"boundary": ring, "type": "Paved"}))["id"].as_u64().unwrap();
        let view = View { angle: 0.0, scale: 0.2, cx: 1750.0, cy: 1600.0, width: 900, height: 900 };
        let plan = lines(&render::draw(&s.model, s.model.levels()[0].0, view), id);
        let ring: Vec<P2> = ring.iter().map(|q| P2(q[0], q[1])).collect();
        let own = crate::fills::strokes(made, &[ring], 1.0, (P2(0.0, 0.0), P2(4000.0, 4000.0)), 10_000).unwrap();
        let long = |all: &[[P2; 2]]| all.iter().map(|l| l[0].dist(l[1])).sum::<f64>();
        assert!(long(&plan) > 10_000.0, "{pattern:?}");
        assert!((long(&plan) / long(&own) - 1.0).abs() < 0.01, "{pattern:?}: {} in plan, {} here", long(&plan), long(&own));
        for l in &own {
            let middle = (l[0] + l[1]) * 0.5;
            assert!(
                plan.iter().any(|on| crate::geom::dist_to_segment(middle, on[0], on[1]) < 5.0),
                "{pattern:?}: {middle:?} is on no line of the plan's"
            );
        }
    }
}

#[test]
fn a_pattern_that_isnt_lines_shows_in_no_section_and_says_so() {
    let shows = |s: &Session, p: &str| render::pattern_shows_in_section(&s.model, serde_json::from_value(json!(p)).unwrap(), None);
    for (p, drawn_there) in
        [("solid", false), ("concrete", false), ("insulation", false), ("grid", true), ("horizontal", true), ("none", false)]
    {
        let mut s = as_it_comes(json!(p));
        let id = wall(&mut s, [7000.0, 0.0], [1000.0, 0.0]);
        let south = from_south(&mut s);
        assert_eq!(!lines(&drawn(&s, south), id).is_empty(), drawn_there, "{p}");
        assert_eq!(shows(&s, p), drawn_there || p == "none", "{p}");
    }
    let s = Session::new();
    assert!(render::pattern_shows_in_section(&s.model, Default::default(), Some("Tile 300")));
    assert!(!render::pattern_shows_in_section(&s.model, Default::default(), Some(crate::fills::SOLID_FILL)));
}

/// A pitched roof's courses are the same ones in the plan, foreshortened, as in the elevation: ready-made ones too.
#[test]
fn a_roof_of_ready_made_courses_shows_them_in_an_elevation_and_in_a_plan() {
    let mut s = as_it_comes(json!("horizontal"));
    let boundary = json!([[1000, 0], [7000, 0], [7000, 4000], [1000, 4000]]);
    let roof = run(&mut s, "roof", json!({"boundary": boundary, "type": "Laid", "slope": 30, "overhang": 0, "level": 100001}))["id"]
        .as_u64()
        .unwrap();
    let south = from_south(&mut s);
    let view = View { angle: 0.0, scale: 0.1, cx: 4000.0, cy: 2000.0, width: 900, height: 700 };
    let apart = |all: Vec<[P2; 2]>, k: f64| {
        let mut at: Vec<f64> = all.iter().filter(level).map(|l| l[0].1).filter(|y| *y > k).collect();
        at.sort_by(f64::total_cmp);
        at.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        at.windows(2).map(|w| w[1] - w[0]).fold((f64::MAX, 0.0_f64), |(lo, hi), d| (lo.min(d), hi.max(d)))
    };
    let (lo, hi) = apart(lines(&drawn(&s, south), roof), 0.0);
    assert!((lo - 50.0).abs() < 0.5 && (hi - 50.0).abs() < 0.5, "100 up a slope of 30 degrees is 50 in height: {lo} {hi}");
    let plan = lines(&render::draw(&s.model, 100001, view), roof);
    assert!(plan.len() > 20, "{} lines in the plan", plan.len());
}

/// A ready-made pattern goes where a plan leaves it out too, its lines under 3 px apart, and says nothing: nobody can space them wider.
#[test]
fn a_ready_made_pattern_too_fine_to_read_is_left_out_quietly() {
    let mut s = as_it_comes(json!("brick"));
    let id = wall(&mut s, [7000.0, 0.0], [1000.0, 0.0]);
    let south = from_south(&mut s);
    for (scale, some) in [(0.031, true), (0.029, false)] {
        let view = View { scale, ..VIEW };
        let d = render::section_picture_and_over(&s.model, south, view, view, &[]).1;
        assert_eq!(!lines(&d, id).is_empty(), some, "{scale}");
        assert!(d.notes.is_empty(), "{:?}", d.notes);
    }
}
