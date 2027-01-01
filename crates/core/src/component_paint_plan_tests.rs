//! A painted face's surface pattern in plan: a top painted in the project, as a whole component or by its family,
//! shows its material's surface pattern at Fine detail, as a floor's top does, hidden where a higher piece stands over it;
//! a side shows none, and a section's cut stays the form's material's.

use serde_json::{Value, json};

use crate::component_paint_tests::{BOX, OTHER, boxed, gstr, paint, project, rect, run};
use crate::engine::Session;
use crate::ids::Id;

/// A project as [`project`]'s, its family `Box` also with a post 200 square from 0 to 600 at (400..600, 150..350), standing
/// over the box's top; and a material `Tile` whose surface is a model pattern of lines running east, 100 apart.
fn tiled() -> (Session, Id) {
    let (mut s, id) = project();
    run(&mut s, "fill_pattern", json!({"name": "Tiles", "target": "model", "lines": [{"angle": 0, "spacing": 100}]}));
    run(&mut s, "material", json!({"name": "Tile", "color": [200, 200, 200], "surface": "Tiles"}));
    let post = json!({"guid": gstr(OTHER + 1), "sketch": rect(41, 400.0, 150.0, 600.0, 350.0), "from": 0, "to": 600});
    run(&mut s, "family", json!({"name": "Box", "forms": [boxed(), post]}));
    (s, id)
}

/// The pattern lines component `id` draws in the plan of level 100000 at `detail`, as model points.
fn pattern_lines(s: &mut Session, id: Id, detail: &str) -> Vec<[crate::geom::P2; 2]> {
    run(s, "detail", json!({"view": 100000, "detail": detail}));
    let view = crate::render::View { angle: 0.0, scale: 0.4, cx: 500.0, cy: 250.0, width: 800, height: 600 };
    let d = crate::render::draw(&s.model, 100000, view);
    d.prims
        .iter()
        .zip(&d.parts)
        .zip(&d.owners)
        .filter(|((_, part), owner)| **part == crate::render::Part::Pattern && **owner == Some(id))
        .filter_map(|((p, _), _)| match p {
            crate::render::Prim::Line { pts, .. } if pts.len() == 2 => Some([view.mm(pts[0]), view.mm(pts[1])]),
            _ => None,
        })
        .map(|[a, b]| [crate::geom::P2(a.0, a.1), crate::geom::P2(b.0, b.1)])
        .collect()
}

#[test]
fn a_painted_top_shows_its_materials_surface_pattern_in_plan_at_fine_hidden_under_a_higher_piece() {
    let (mut s, id) = tiled();
    assert!(pattern_lines(&mut s, id, "fine").is_empty(), "unpainted, no pattern, as before");
    paint(&mut s, id, json!("end"), json!("Tile"));
    let lines = pattern_lines(&mut s, id, "fine");
    assert!(lines.len() >= 4, "the top's tiles: {lines:?}");
    for [a, b] in &lines {
        // Running east, on the box's top, on the lattice from the model's origin.
        assert!((a.1 - b.1).abs() < 0.5 && a.1 > -1.0 && a.1 < 501.0, "{a:?} {b:?}");
        assert!((a.1 / 100.0 - (a.1 / 100.0).round()).abs() < 0.02, "on the lattice: {a:?}");
        assert!(a.0.min(b.0) > -1.0 && a.0.max(b.0) < 1001.0, "within the box: {a:?} {b:?}");
        // Not over the post, which stands higher: a line at y 200 or 300 stops at x 400 and starts again at 600.
        let (lo, hi) = (a.0.min(b.0), a.0.max(b.0));
        if a.1 > 151.0 && a.1 < 349.0 {
            assert!(hi < 401.0 || lo > 599.0, "under the post: {a:?} {b:?}");
        }
    }
    assert!(lines.iter().any(|[a, b]| (a.1 - 200.0).abs() < 0.5 && a.0.max(b.0) > 650.0), "past the post");
    // Coarse and medium draw none, as a floor's.
    assert!(pattern_lines(&mut s, id, "medium").is_empty());
    assert!(pattern_lines(&mut s, id, "coarse").is_empty());
    // The whole component's paint and the family's show it too.
    paint(&mut s, id, json!("end"), Value::Null);
    assert!(pattern_lines(&mut s, id, "fine").is_empty());
    run(&mut s, "paint", json!({"id": id, "face": "all", "material": "Tile"}));
    assert!(!pattern_lines(&mut s, id, "fine").is_empty(), "`all`");
    run(&mut s, "paint", json!({"id": id, "face": "all", "material": null}));
    run(&mut s, "family", json!({"name": "Box", "paint": {"form": gstr(BOX), "face": "end", "material": "Tile"}}));
    assert!(!pattern_lines(&mut s, id, "fine").is_empty(), "the family's paint");
    // The project's paint of the face over the family's: Red has no surface pattern, so none.
    paint(&mut s, id, json!("end"), json!("Red"));
    assert!(pattern_lines(&mut s, id, "fine").is_empty(), "the project's face paint wins");
}

#[test]
fn a_painted_side_shows_no_pattern_in_plan_and_cut_patterns_stay_the_forms() {
    let (mut s, id) = tiled();
    let section = run(&mut s, "section", json!({"start": [700, -1000], "end": [700, 1500]}))["id"].as_u64().unwrap();
    let cut = |s: &Session| {
        let v = crate::render::View { angle: 0.0, scale: 0.2, cx: 0.0, cy: 0.0, width: 800, height: 600 };
        crate::render::svg(&crate::render::section(&s.model, section, v))
    };
    let before = cut(&s);
    // A side faces no one looking down: no pattern in plan; the section's cut stays the form's material's.
    paint(&mut s, id, json!({"side": gstr(1)}), json!("Tile"));
    paint(&mut s, id, json!({"side": gstr(3)}), json!("Red"));
    assert!(pattern_lines(&mut s, id, "fine").is_empty());
    assert!(cut(&s) == before, "the section's cut is as it was");
}

/// How dark section `id`'s picture is at model point `(x, z)` on the line it looks along from `start_x`: the darkest of the
/// pixels within two of it up and down, as the sum of its channels.
fn darkest(s: &Session, id: Id, x: f64, z: f64) -> u32 {
    let view = crate::render::View { angle: 0.0, scale: 0.5, cx: 1500.0, cy: 150.0, width: 800, height: 400 };
    let img = crate::render::section_picture(&s.model, id, view, &[]).unwrap();
    let (px, py) = (400.0 + (x + 1000.0 - 1500.0) * 0.5, 200.0 - (z - 150.0) * 0.5);
    if let Some(ink) = ink(s, id, view, (px, py)) {
        return ink;
    }
    (-2..=2)
        .map(|k| {
            let c = img.color(px, py + f64::from(k));
            u32::from(c.0) + u32::from(c.1) + u32::from(c.2)
        })
        .min()
        .unwrap_or(0)
}

#[test]
fn a_painted_front_face_shows_its_pattern_in_an_elevation_only_where_nothing_nearer_hides_it() {
    let (mut s, id) = tiled();
    // A box of `Other`'s, 200 high, standing between the elevation and the right part of the box's front (x 600 to 1400).
    run(&mut s, "component", json!({"family": "Other", "type": "X", "at": [600, -900]}));
    // Looking north from y = -1000, its line from x = -1000.
    let section = run(&mut s, "section", json!({"start": [-1000, -1000], "end": [2000, -1000]}))["id"].as_u64().unwrap();
    let paper = darkest(&s, section, 300.0, 100.0);
    assert!(paper > 700, "the front face is paper in hidden line: {paper}");
    // Its front, side 1 (y = 0), painted Tile: its courses, every 100 up, show where nothing is nearer.
    paint(&mut s, id, json!({"side": gstr(1)}), json!("Tile"));
    assert!(darkest(&s, section, 300.0, 100.0) < 600, "a course at 100 on the front's left part");
    assert!(darkest(&s, section, 300.0, 250.0) > 700, "between courses, paper");
    assert!(darkest(&s, section, 800.0, 100.0) > 700, "none on Other's nearer face, which hides the front there");
    // Painted on its back (side 3), which faces away, nothing shows.
    paint(&mut s, id, json!({"side": gstr(1)}), Value::Null);
    paint(&mut s, id, json!({"side": gstr(3)}), json!("Tile"));
    assert!(darkest(&s, section, 300.0, 100.0) > 700, "a face turned away shows no pattern");
}

/// 0 where a surface pattern's line of the drawing over the picture of `id` passes within two pixels of `(px, py)` up or down.
fn ink(s: &Session, id: Id, view: crate::render::View, (px, py): (f64, f64)) -> Option<u32> {
    let (_, d) = crate::render::section_picture_and_over(&s.model, id, view, view, &[]);
    let near = |q: &[(f32, f32)]| {
        let [a, b] = [q[0], q[1]].map(|q| crate::geom::P2(f64::from(q.0), f64::from(q.1)));
        crate::geom::dist_to_segment(crate::geom::P2(px, py), a, b) <= 2.0
    };
    let of = |(p, part): (&crate::render::Prim, &crate::render::Part)| matches!(p, crate::render::Prim::Line { pts, .. } if *part == crate::render::Part::Pattern && pts.windows(2).any(near));
    d.prims.iter().zip(&d.parts).any(of).then_some(0)
}

/// How dark the picture of section `id` (its line from x = -1000) is at model point `(x, z)`, drawn at `scale` px a mm centred
/// there: the darkest of the pixels within two of it up and down, as the sum of its channels.
fn darkest_at(s: &Session, id: Id, scale: f64, x: f64, z: f64) -> u32 {
    let view = crate::render::View { angle: 0.0, scale, cx: x + 1000.0, cy: z, width: 400, height: 400 };
    let img = crate::render::section_picture(&s.model, id, view, &[]).unwrap();
    if let Some(ink) = ink(s, id, view, (200.0, 200.0)) {
        return ink;
    }
    (-2..=2)
        .map(|k| {
            let c = img.color(200.0, 200.0 + f64::from(k));
            u32::from(c.0) + u32::from(c.1) + u32::from(c.2)
        })
        .min()
        .unwrap_or(0)
}

/// A project with the `Tiles` pattern's material, family `name` of `forms`, a component of it at the origin and a section
/// looking north at it from y = -1000.
fn faced(name: &str, forms: Value) -> (Session, Id, Id) {
    let mut s = Session::new();
    run(&mut s, "fill_pattern", json!({"name": "Tiles", "target": "model", "lines": [{"angle": 0, "spacing": 100}]}));
    run(&mut s, "material", json!({"name": "Tile", "color": [200, 200, 200], "surface": "Tiles"}));
    run(&mut s, "family", json!({"name": name, "category": "generic", "types": {"T": {}}, "forms": forms}));
    let id = run(&mut s, "component", json!({"family": name, "type": "T", "at": [0, 0]}))["id"].as_u64().unwrap();
    let section = run(&mut s, "section", json!({"start": [-1000, -1000], "end": [3000, -1000]}))["id"].as_u64().unwrap();
    (s, id, section)
}

/// The face a picture shows is the triangle's own, not one found again by where its middle is. A part
/// revolve's cap, a disc bounded by a circle, painted: its courses show in an elevation at a zoom finer than the default.
#[test]
fn a_painted_cap_of_a_part_revolve_shows_its_pattern_in_an_elevation_close_up() {
    let ring = json!([{"centre": [400, 300], "radius": 100}, {"start": [0, 0], "end": [0, 100], "axis": true}]);
    let (mut s, id, section) = faced(
        "Ring",
        json!([{"guid": gstr(800), "sketch": ring, "host": {"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2"}, "from": 0, "to": 90}]),
    );
    // The cap the elevation sees, in the family's xz plane at y = 0.
    let face = s.model.component_face(id, [400.0, 0.0, 330.0], [0.0, -1.0, 0.0]).expect("the cap at y = 0").face;
    assert!(darkest_at(&s, section, 4.0, 400.0, 300.0) > 700, "paper before");
    run(&mut s, "paint", json!({"id": id, "form": gstr(800), "face": face, "material": "Tile"}));
    assert!(darkest_at(&s, section, 4.0, 400.0, 300.0) < 600, "its course at 300, close up");
    assert!(darkest_at(&s, section, 4.0, 400.0, 250.0) > 700, "between courses");
    let work = crate::render::SectionWork::new(&s.model);
    // The card draws it too: its picture says which face each pixel shows.
    assert!(crate::render::section_card_cancellable(&s.model, &work, section, &|| false).is_some());
}

/// A painted side with a round void through it: the side's triangles round the hole show its pattern, close up.
#[test]
fn a_painted_side_round_a_round_void_shows_its_pattern_in_an_elevation_close_up() {
    let void = json!({"guid": gstr(820), "sketch": [{"centre": [500, 150], "radius": 60}], "host": {"plane": "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2"},
                      "from": -100, "to": 600, "void": true});
    let (mut s, id, section) = faced("Holed", json!([boxed(), void]));
    paint(&mut s, id, json!({"side": gstr(1)}), json!("Tile"));
    // Beside the hole, on the course at 200, and just over the hole's top on the course at 300 (the box is 300 high: under it).
    assert!(darkest_at(&s, section, 4.0, 580.0, 200.0) < 600, "a course beside the hole");
    assert!(darkest_at(&s, section, 4.0, 500.0, 230.0) > 700, "between courses over the hole");
    assert!(darkest_at(&s, section, 4.0, 200.0, 100.0) < 600, "a course away from it");
}

/// Two pieces whose fronts lie on each other, painted apart: the first's a material of a pattern, the second's one of none.
/// The picture's frontmost triangle (the first piece's, drawn first) says which face it is, and so which paint; found again
/// by where its middle is, it could be either.
#[test]
fn of_two_pieces_whose_fronts_coincide_the_frontmost_ones_paint_shows() {
    let a = json!({"guid": gstr(840), "sketch": rect(841, 0.0, 0.0, 1000.0, 500.0), "from": 0, "to": 300});
    let b = json!({"guid": gstr(850), "sketch": rect(851, 0.0, 0.0, 1000.0, 200.0), "from": 0, "to": 300});
    let (mut s, id, section) = faced("Pair", json!([a, b]));
    run(&mut s, "material", json!({"name": "Plain", "color": [90, 90, 200]}));
    run(&mut s, "paint", json!({"id": id, "form": gstr(840), "face": {"side": gstr(841)}, "material": "Tile"}));
    run(&mut s, "paint", json!({"id": id, "form": gstr(850), "face": {"side": gstr(851)}, "material": "Plain"}));
    assert!(darkest_at(&s, section, 0.5, 300.0, 100.0) < 600, "the first piece's front, painted Tile, shows its courses");
}

/// A higher piece with a hole hides only what lies under it, not what the hole shows. A box's top painted,
/// under a frame (outer 200..800 by 100..400, its hole 300..700 by 120..380) up to 600: the courses run through the hole.
#[test]
fn a_higher_piece_with_a_hole_lets_the_painted_top_show_through_it() {
    let (mut s, id) = project();
    run(&mut s, "fill_pattern", json!({"name": "Tiles", "target": "model", "lines": [{"angle": 0, "spacing": 100}]}));
    run(&mut s, "material", json!({"name": "Tile", "color": [200, 200, 200], "surface": "Tiles"}));
    let mut sketch = rect(901, 200.0, 100.0, 800.0, 400.0);
    sketch.extend(rect(911, 300.0, 120.0, 700.0, 380.0));
    let frame = json!({"guid": gstr(900), "sketch": sketch, "from": 0, "to": 600});
    run(&mut s, "family", json!({"name": "Box", "forms": [boxed(), frame]}));
    paint(&mut s, id, json!("end"), json!("Tile"));
    let lines = pattern_lines(&mut s, id, "fine");
    let through = |y: f64| lines.iter().any(|[a, b]| (a.1 - y).abs() < 0.5 && a.0.min(b.0) < 500.0 && a.0.max(b.0) > 500.0);
    assert!(through(200.0) && through(300.0), "the courses at 200 and 300 cross the hole: {lines:?}");
    // Not under the frame's own band, 100..120 and 380..400 across, nor 200..300 along.
    for [a, b] in &lines {
        let (lo, hi) = (a.0.min(b.0), a.0.max(b.0));
        if a.1 > 120.5 && a.1 < 379.5 {
            assert!(!(lo < 250.0 && hi > 250.0) && !(lo < 750.0 && hi > 750.0), "over the frame's sides: {a:?} {b:?}");
        }
    }
}

/// An island in a higher piece's hole hides what lies under it: the frame above, its sketch also with a post (450..550 by
/// 200..300) standing in its hole, the one piece up to 600. The hole is taken from the frame's outer ring only, not from
/// the post's, so a course across the post (at 250, the tiles here 50 apart) stops at it, and courses elsewhere in the hole
/// still show.
#[test]
fn an_island_in_a_higher_pieces_hole_hides_the_painted_top_under_it() {
    let (mut s, id) = project();
    run(&mut s, "fill_pattern", json!({"name": "Tiles", "target": "model", "lines": [{"angle": 0, "spacing": 50}]}));
    run(&mut s, "material", json!({"name": "Tile", "color": [200, 200, 200], "surface": "Tiles"}));
    let mut sketch = rect(901, 200.0, 100.0, 800.0, 400.0);
    sketch.extend(rect(911, 300.0, 120.0, 700.0, 380.0));
    sketch.extend(rect(921, 450.0, 200.0, 550.0, 300.0));
    let frame = json!({"guid": gstr(900), "sketch": sketch, "from": 0, "to": 600});
    run(&mut s, "family", json!({"name": "Box", "forms": [boxed(), frame]}));
    paint(&mut s, id, json!("end"), json!("Tile"));
    let lines = pattern_lines(&mut s, id, "fine");
    // Whether a course at `y` is drawn over `x`.
    let shows = |y: f64, x: f64| lines.iter().any(|[a, b]| (a.1 - y).abs() < 0.5 && a.0.min(b.0) < x && a.0.max(b.0) > x);
    for x in [460.0, 500.0, 540.0] {
        assert!(!shows(250.0, x), "under the post at {x}: {lines:?}");
    }
    // Beside it in the hole, the course at 250 shows on both sides, and the ones at 150 and 350 across the hole.
    for x in [320.0, 420.0, 580.0, 680.0] {
        assert!(shows(250.0, x), "the course at 250 beside the post at {x}: {lines:?}");
    }
    for (y, x) in [(150.0, 320.0), (150.0, 500.0), (150.0, 680.0), (350.0, 320.0), (350.0, 500.0), (350.0, 680.0)] {
        assert!(shows(y, x), "the course at {y} in the hole at {x}: {lines:?}");
    }
}

/// A view that leaves a piece out still lays the pattern from the family's zero, turned with the
/// component. The box turned 30 degrees at (2000, 1000), with a second form the view's Fine detail doesn't draw.
#[test]
fn a_plan_leaving_a_piece_out_lays_the_pattern_from_the_family_turned_with_it() {
    let mut s = Session::new();
    run(&mut s, "fill_pattern", json!({"name": "Tiles", "target": "model", "lines": [{"angle": 0, "spacing": 100}]}));
    run(&mut s, "material", json!({"name": "Tile", "color": [200, 200, 200], "surface": "Tiles"}));
    let hidden = json!({"guid": gstr(930), "sketch": rect(931, 2000.0, 0.0, 2100.0, 100.0), "from": 0, "to": 100,
                        "visibility": {"fine": false}});
    run(&mut s, "family", json!({"name": "Box", "category": "generic", "types": {"A": {}}, "forms": [boxed(), hidden]}));
    let id = run(&mut s, "component", json!({"family": "Box", "type": "A", "at": [2000, 1000], "angle": 30}))["id"].as_u64().unwrap();
    paint(&mut s, id, json!("end"), json!("Tile"));
    run(&mut s, "detail", json!({"view": 100000, "detail": "fine"}));
    let view = crate::render::View { angle: 0.0, scale: 0.4, cx: 2300.0, cy: 1300.0, width: 800, height: 600 };
    let d = crate::render::draw(&s.model, 100000, view);
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let mut seen = 0;
    for ((p, part), owner) in d.prims.iter().zip(&d.parts).zip(&d.owners) {
        let (crate::render::Prim::Line { pts, .. }, crate::render::Part::Pattern, Some(o)) = (p, part, owner) else { continue };
        if *o != id || pts.len() != 2 {
            continue;
        }
        let (a, b) = (view.mm(pts[0]), view.mm(pts[1]));
        let along = ((b.0 - a.0) * cos + (b.1 - a.1) * sin) / (b.0 - a.0).hypot(b.1 - a.1);
        assert!(along.abs() > 0.999, "a course runs along the turned x: {a:?} {b:?}");
        // Across, from the component's place: whole spacings.
        let across = -(a.0 - 2000.0) * sin + (a.1 - 1000.0) * cos;
        assert!((across / 100.0 - (across / 100.0).round()).abs() < 0.05, "on the family's lattice: {across}");
        seen += 1;
    }
    assert!(seen >= 3, "its courses are drawn: {seen}");
}

#[test]
fn a_painted_top_leaves_its_through_hole_open_in_line_and_solid_patterns() {
    painted_opening(false);
}

#[test]
fn a_painted_top_leaves_a_project_opening_clear_in_line_and_solid_patterns() {
    painted_opening(true);
}

fn painted_opening(project_cut: bool) {
    use crate::geom::{self, P2};
    use crate::render::{Part, Prim, View};

    let (mut s, id) = project();
    let hole = json!({"guid": gstr(960), "sketch": rect(961, 360.0, 110.0, 640.0, 390.0),
                      "from": -10, "to": 310, "void": true});
    if project_cut {
        run(
            &mut s,
            "family",
            json!({"name": "Cutter", "category": "generic", "types": {"A": {}},
            "options": {"cut_with_voids_when_loaded": true}, "forms": [hole]}),
        );
        let tool = run(&mut s, "component", json!({"family": "Cutter", "at": [0, 0]}))["id"].as_u64().unwrap();
        run(&mut s, "cut_geometry", json!({"target": id, "cutter": tool}));
    } else {
        run(&mut s, "family", json!({"name": "Box", "forms": [boxed(), hole]}));
    }
    run(&mut s, "fill_pattern", json!({"name": "Tile lines", "target": "model", "lines": [{"angle": 0, "spacing": 100}]}));
    run(&mut s, "fill_pattern", json!({"name": "Solid tile", "target": "drafting", "lines": []}));
    run(&mut s, "material", json!({"name": "Tile", "color": [200, 200, 200], "surface": "Tile lines"}));
    paint(&mut s, id, json!("end"), json!("Tile"));

    let lines = pattern_lines(&mut s, id, "fine");
    let crosses = |x: f64| lines.iter().any(|[a, b]| (a.1 - 200.0).abs() < 0.1 && x > a.0.min(b.0) && x < a.0.max(b.0));
    assert!(crosses(189.0) && crosses(811.0), "paint remains on both sides: {lines:?}");
    assert!(!crosses(473.0), "the course stops at the opening: {lines:?}");

    let view = View { angle: 0.0, scale: 0.4, cx: 500.0, cy: 250.0, width: 800, height: 600 };
    for surface in ["Solid tile", "solid"] {
        run(&mut s, "material", json!({"name": "Tile", "surface": surface}));
        let d = crate::render::draw(&s.model, 100000, view);
        let filled = |q: P2| {
            let (x, y) = view.px(q);
            let px = P2(f64::from(x), f64::from(y));
            d.prims.iter().zip(&d.parts).zip(&d.owners).any(|((prim, part), owner)| {
                let (Prim::Fill { rings, .. }, Part::Pattern, Some(owner)) = (prim, part, owner) else { return false };
                *owner == id
                    && rings
                        .iter()
                        .map(|r| {
                            let ring: Vec<_> = r.iter().map(|&(x, y)| P2(f64::from(x), f64::from(y))).collect();
                            if geom::contains(&ring, px) { geom::area(&ring).signum() } else { 0.0 }
                        })
                        .sum::<f64>()
                        != 0.0
            })
        };
        assert!(filled(P2(189.0, 183.0)) && filled(P2(811.0, 183.0)), "{surface} fills each side of the opening");
        assert!(!filled(P2(473.0, 183.0)), "{surface} leaves the opening clear");
    }
}

#[test]
fn a_whole_painted_components_project_recesses_respect_their_own_depth() {
    let (mut s, target) = project();
    run(&mut s, "fill_pattern", json!({"name": "Tiles", "target": "model", "lines": [{"angle": 0, "spacing": 100}]}));
    run(&mut s, "material", json!({"name": "Tile", "color": [200, 200, 200], "surface": "Tiles"}));
    run(&mut s, "paint", json!({"id": target, "face": "all", "material": "Tile"}));
    paint(&mut s, target, json!("end"), json!("Red"));
    run(
        &mut s,
        "family",
        json!({"name": "Recesses", "category": "generic", "types": {"A": {}}, "options": {"cut_with_voids_when_loaded": true},
        "forms": [
            {"void": true, "profile": [[100, 100], [350, 100], [350, 400], [100, 400]], "from": 80, "to": 310},
            {"void": true, "profile": [[650, 100], [900, 100], [900, 400], [650, 400]], "from": 220, "to": 310}
        ]}),
    );
    let cutter = run(&mut s, "component", json!({"family": "Recesses", "at": [0, 0]}))["id"].as_u64().unwrap();
    run(&mut s, "cut_geometry", json!({"target": target, "cutter": cutter}));

    let patterns = |s: &mut Session| {
        let lines = pattern_lines(s, target, "fine");
        let shows = |lo: f64, hi: f64| lines.iter().any(|[a, b]| (a.1 - 200.0).abs() < 0.1 && a.0.min(b.0) < hi && a.0.max(b.0) > lo);
        [shows(160.0, 290.0), shows(710.0, 840.0)]
    };
    assert_eq!(patterns(&mut s), [true, true], "both recess floors take the component's paint");
    run(&mut s, "modify", json!({"id": 100000, "view_range": {"bottom": 150, "depth": 150}}));
    assert_eq!(patterns(&mut s), [false, true], "only the recess floor at 220 mm is within view depth");
}
