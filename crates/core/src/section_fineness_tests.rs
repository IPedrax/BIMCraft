//! Sections and elevations use the same scale-dependent family geometry as plans. Check that the cut,
//! raster and picking agree, and that default-scale views retain their original pixels and lines.

use serde_json::{Value, json};

use crate::component_geometry::{builds, fine_builds, without_fineness};
use crate::engine::Session;
use crate::family::Fineness;
use crate::geom::P2;
use crate::ids::Id;
use crate::render::{self, Prim, View};

/// The family's Center (Front/Back) plane: a sketch on it is in x and z, and goes from its `from` to its `to` down y.
pub(super) const FRONT: &str = "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2";
/// The cylinders' radius: 32 chords a turn stray 3.85 mm from it.
const R: f64 = 800.0;

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

fn id(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_else(|| panic!("no id: {v}"))
}

/// Generic family `name` of `forms`, one type `T` and an instance parameter `K` that changes nothing but its key.
pub(super) fn family(s: &mut Session, name: &str, forms: Vec<Value>) {
    run(
        s,
        "family",
        json!({"name": name, "category": "generic", "options": {"cut_in_views": true}, "parameters": [{"name": "K", "value": 0, "instance": true}],
               "types": {"T": {}}, "forms": forms}),
    );
}

/// A component of family `name` at `at`, its `K` `k`.
pub(super) fn place(s: &mut Session, name: &str, at: [f64; 2], k: f64) -> Id {
    id(&run(s, "component", json!({"family": name, "type": "T", "at": at, "params": {"K": k}})))
}

/// A cylinder of radius [`R`] lying along y from 0 to 2000, its axis at x = 0 and z = 1000: its round ends face south and
/// north.
fn lying() -> Value {
    json!({"sketch": [{"centre": [0, 1000], "radius": R}], "host": {"plane": FRONT}, "from": -2000, "to": 0})
}

/// A cylinder of radius [`R`] standing from 0 to 2000 round x = 0, y = 1000.
fn standing() -> Value {
    json!({"sketch": [{"centre": [0, 1000], "radius": R}], "from": 0, "to": 2000})
}

/// A section from `start` to `end` (looking left of its way: north for a line running east), as deep as `depth`.
fn section(s: &mut Session, start: [f64; 2], end: [f64; 2], depth: f64) -> Id {
    id(&run(s, "section", json!({"start": start, "end": end, "depth": depth})))
}

/// Every edge drawing `d` (through `view`) draws of `owner` with both its ends on the screen, in the drawing's mm: a fill's
/// rings, closed, and lines.
fn edges(d: &render::Drawing, view: &View, owner: Id) -> Vec<[P2; 2]> {
    let on = |(x, y): (f32, f32)| (0.0..=view.width as f32).contains(&x) && (0.0..=view.height as f32).contains(&y);
    let mut out = Vec::new();
    for (p, o) in d.prims.iter().zip(&d.owners) {
        if *o != Some(owner) {
            continue;
        }
        let rings: Vec<(Vec<(f32, f32)>, bool)> = match p {
            Prim::Fill { rings, .. } => rings.iter().map(|r| (r.clone(), true)).collect(),
            Prim::Line { pts, .. } => vec![(pts.clone(), false)],
            _ => continue,
        };
        for (ring, closed) in rings {
            let n = ring.len();
            let last = if closed { n } else { n.saturating_sub(1) };
            for k in 0..last {
                let (a, b) = (ring[k], ring[(k + 1) % n]);
                if on(a) && on(b) && a != b {
                    out.push([view.mm(a), view.mm(b)]);
                }
            }
        }
    }
    out
}

/// The chords a whole turn of a circle of radius [`R`] round `centre` takes, as `edges` draw it: the least angle between
/// two of their corners on it.
fn chords_per_turn(edges: &[[P2; 2]], centre: P2) -> usize {
    let mut angles: Vec<f64> =
        edges.iter().flatten().filter(|p| (p.dist(centre) - R).abs() < 0.01).map(|p| (p.1 - centre.1).atan2(p.0 - centre.0)).collect();
    angles.sort_by(f64::total_cmp);
    angles.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let least = angles.windows(2).map(|w| w[1] - w[0]).fold(f64::INFINITY, f64::min);
    assert!(least.is_finite(), "no two corners on the circle among {} edges", edges.len());
    (std::f64::consts::TAU / least).round() as usize
}

/// A cylinder lying across a section's line, cut by it zoomed in to 4 px a mm on its right: the cut's corners within half a
/// pixel of the circle, and each chord between them too. The default's 32 chords a turn stray some 15 px.
#[test]
fn a_sections_chords_lie_within_half_a_pixel_zoomed_in() {
    let mut s = Session::new();
    family(&mut s, "Lying", vec![lying()]);
    let c = place(&mut s, "Lying", [0.0, 0.0], 0.0);
    // Across its middle, looking north: its cut is the circle, round 3000 along the line and 1000 up.
    let sec = section(&mut s, [-3000.0, 1000.0], [3000.0, 1000.0], 3000.0);
    let scale = 4.0;
    let view = View { angle: 0.0, scale, cx: 3000.0 + R - 50.0, cy: 1000.0, width: 800, height: 1600 };
    let cut = edges(&render::section(&s.model, sec, view), &view, c);
    let (centre, half) = (P2(3000.0, 1000.0), 0.5 / scale);
    let on_it: Vec<&[P2; 2]> = cut.iter().filter(|[a, b]| (a.dist(centre) - R).abs() < 20.0 && (b.dist(centre) - R).abs() < 20.0).collect();
    assert!(on_it.len() >= 2, "the cut's edges round the circle on the screen: {cut:?}");
    let (mut off, mut sagitta) = (0f64, 0f64);
    for [a, b] in on_it {
        let mid = P2((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        off = off.max((a.dist(centre) - R).abs()).max((b.dist(centre) - R).abs());
        sagitta = sagitta.max(R - mid.dist(centre));
    }
    assert!(off <= half + 1e-3, "a point of the cut {:.2} px off the circle", off * scale);
    assert!(sagitta <= half + 1e-3, "a chord {:.2} px inside the circle", sagitta * scale);
}

/// The same cylinder's round end in an elevation, zoomed in to 4 px a mm on its right: the picture shows it out to the
/// circle, on every row the middle of the last pixel it covers within a pixel and a half of it (half a pixel of chord, a
/// pixel of raster). The default's chords leave some 15 px.
#[test]
fn an_elevations_picture_draws_a_round_face_within_half_a_pixel_zoomed_in() {
    let mut s = Session::new();
    family(&mut s, "Lying", vec![lying()]);
    let c = place(&mut s, "Lying", [0.0, 0.0], 0.0);
    // Looking north at its south end, from y = -1000; its line from x = -1000.
    let sec = section(&mut s, [-1000.0, -1000.0], [3000.0, -1000.0], 5000.0);
    let scale = 4.0;
    let (w, h) = (400u32, 1600u32);
    let view = View { angle: 0.0, scale, cx: 1000.0 + R - 30.0, cy: 1000.0, width: w, height: h };
    let img = render::section_picture(&s.model, sec, view, &[]).unwrap_or_else(|| panic!("a picture"));
    let column = |x: f64| f64::from(w) / 2.0 + (x + 1000.0 - view.cx) * scale;
    let mut rows = 0;
    let mut worst: f64 = 0.0;
    for y in 0..h {
        let z = view.cy - (f64::from(y) + 0.5 - f64::from(h) / 2.0) / scale;
        let dz = z - 1000.0;
        let edge = column((R * R - dz * dz).max(0.0).sqrt());
        if dz.abs() >= R - 1.0 || !(2.0..f64::from(w) - 2.0).contains(&edge) {
            continue;
        }
        // The rightmost pixel the cylinder shows on this row.
        let Some(last) = (0..w).rev().find(|x| img.pick(f64::from(*x) + 0.5, f64::from(y) + 0.5) == Some(c)) else {
            panic!("row {y} shows nothing of it")
        };
        // Its chords lie inside the circle: no pixel's middle outside it.
        assert!(f64::from(last) + 0.5 <= edge + 0.01, "row {y}: a pixel past the circle");
        worst = worst.max(edge - (f64::from(last) + 0.5));
        rows += 1;
    }
    assert!(rows > 100, "{rows} rows across its edge");
    assert!(worst <= 1.5 + 1e-6, "its edge {worst:.2} px from the circle");
}

/// A plan and a section at the same scale ask the same fineness: the standing cylinder's circle in plan and the lying one's
/// in the section's cut from its mesh take as many chords a turn (cut from its recipe, it takes more), and a section of the
/// standing one after the plan builds nothing finer, the plan's build being kept for it.
#[test]
fn a_plan_and_a_section_at_the_same_scale_chord_alike_and_share_their_builds() {
    let mut s = Session::new();
    family(&mut s, "Standing", vec![standing()]);
    family(&mut s, "Lying", vec![lying()]);
    let up = place(&mut s, "Standing", [0.0, 0.0], 0.0);
    let down = place(&mut s, "Lying", [20_000.0, 0.0], 0.0);
    let scale = 2.0;
    // The plan at its circle's right, at 2 px a mm.
    let plan = View { angle: 0.0, scale, cx: R - 50.0, cy: 1000.0, width: 600, height: 1600 };
    let in_plan = chords_per_turn(&edges(&render::draw(&s.model, 100000, plan), &plan, up), P2(0.0, 1000.0));
    // The section across the lying one, at its circle's right, at the same scale.
    let across = section(&mut s, [17_000.0, 1000.0], [23_000.0, 1000.0], 3000.0);
    let view = View { angle: 0.0, scale, cx: 3000.0 + R - 50.0, cy: 1000.0, width: 600, height: 1600 };
    // Cut from its mesh, as a piece with no exact solid is: the same fineness as the plan's.
    let section_chords = || chords_per_turn(&edges(&render::section(&s.model, across, view), &view, down), P2(3000.0, 1000.0));
    let in_section = crate::component_geometry::meshed(section_chords);
    assert!(in_plan > 32, "finer than the default in plan: {in_plan}");
    assert_eq!(in_section, in_plan, "chords a turn in the section and in the plan");
    // Cut from its recipe, its circle drawn within a quarter pixel: finer still.
    assert!(section_chords() > in_plan, "{} chords a turn from the recipe", section_chords());
    // A section looking north at the standing one, at the same scale over the same part of it: nothing finer built again.
    let north = section(&mut s, [-3000.0, -1000.0], [3000.0, -1000.0], 5000.0);
    let view = View { angle: 0.0, scale, cx: 3000.0 + R - 50.0, cy: 1000.0, width: 600, height: 1600 };
    // The builds kept are the process's, and another test's may push this one out between the two drawings: one time in a few that
    // none is made again shows it is shared.
    let shared = (0..8).any(|_| {
        render::draw(&s.model, 100000, plan);
        let before = fine_builds();
        render::section_picture_and_over(&s.model, north, view, view, &[]);
        fine_builds() == before
    });
    assert!(shared, "the plan's finer build, kept, drawn in the section");
}

/// A family of no curve a fitted view shows past half a pixel: a box with a round hole through its front and a short post on
/// it, 60 and 100 mm round.
fn small_curves(s: &mut Session) -> Id {
    let rect = |x0: f64, y0: f64, x1: f64, y1: f64| {
        json!([{"start": [x0, y0], "end": [x1, y0]}, {"start": [x1, y0], "end": [x1, y1]},
               {"start": [x1, y1], "end": [x0, y1]}, {"start": [x0, y1], "end": [x0, y0]}])
    };
    family(
        s,
        "Small",
        vec![
            json!({"sketch": rect(0.0, 0.0, 1000.0, 500.0), "from": 0, "to": 300}),
            json!({"sketch": [{"centre": [500, 150], "radius": 60}], "host": {"plane": FRONT}, "from": -100, "to": 600, "void": true}),
            json!({"sketch": [{"centre": [500, 250], "radius": 100}], "from": 300, "to": 900}),
        ],
    );
    place(s, "Small", [0.0, 0.0], 0.0)
}

/// A section at the default tolerance should neither rebuild the curves nor change the rendered results.
#[test]
fn at_a_scale_that_asks_for_the_default_a_section_is_as_it_was() {
    let mut s = Session::new();
    family(&mut s, "Lying", vec![lying()]);
    place(&mut s, "Lying", [0.0, 0.0], 0.0);
    small_curves(&mut s);
    let sec = section(&mut s, [-3000.0, 250.0], [3000.0, 250.0], 3000.0);
    let fit = render::section_fit(&s.model, sec, 1000, 800);
    let far = View { scale: 0.0019, ..fit };
    assert_eq!(Fineness::for_view(far.scale), Fineness::DEFAULT);
    let small = {
        let mut s = Session::new();
        small_curves(&mut s);
        let sec = section(&mut s, [-500.0, 250.0], [1500.0, 250.0], 3000.0);
        let fit = render::section_fit(&s.model, sec, 1000, 800);
        assert!(Fineness::for_view(fit.scale) != Fineness::DEFAULT, "fitted, a fineness: {fit:?}");
        (s, sec, fit)
    };
    for (s, sec, view) in [(&s, sec, far), (&small.0, small.1, small.2)] {
        let before = fine_builds();
        let (picture, drawing) = render::section_picture_and_over(&s.model, sec, view, view, &[]);
        assert_eq!(fine_builds() - before, 0, "nothing finer at {} px/mm", view.scale);
        let (was, drawn) = without_fineness(|| render::section_picture_and_over(&s.model, sec, view, view, &[]));
        let (picture, was) = (picture.unwrap_or_else(|| panic!("a picture")), was.unwrap_or_else(|| panic!("a picture")));
        assert!(picture.rgba == was.rgba, "its pixels at {} px/mm", view.scale);
        for y in 0..picture.height {
            for x in 0..picture.width {
                let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                assert_eq!((picture.pick(x, y), picture.face(x, y)), (was.pick(x, y), was.face(x, y)));
            }
        }
        assert_eq!(render::svg(&drawing), render::svg(&drawn), "its drawing at {} px/mm", view.scale);
    }
}

/// A section drawn again builds nothing: its default builds and its finer ones are kept across drawings, as a plan's are. A
/// pan, or a zoom within a power of two, builds nothing either; a zoom past one builds the one component on the screen whose
/// curves change, not the box beside it nor the cylinder off the screen.
#[test]
fn a_section_drawn_again_panned_or_zoomed_a_little_builds_nothing() {
    render::without_twins(|| {
        let mut s = Session::new();
        family(&mut s, "Lying", vec![lying()]);
        place(&mut s, "Lying", [0.0, 0.0], 0.0);
        place(&mut s, "Lying", [30_000.0, 0.0], 1.0);
        // A box of no curves beside it, on the screen.
        family(&mut s, "Plain", vec![json!({"profile": [[0, 0], [1000, 0], [1000, 500], [0, 500]], "to": 600})]);
        place(&mut s, "Plain", [R + 50.0, 800.0], 0.0);
        let sec = section(&mut s, [-3000.0, 1000.0], [40_000.0, 1000.0], 3000.0);
        let built = |v: View| {
            let before = builds();
            render::section_picture_and_over(&s.model, sec, v, v, &[]);
            builds() - before
        };
        let view = |scale: f64, cx: f64| View { angle: 0.0, scale, cx, cy: 1000.0, width: 600, height: 1600 };
        let cx = 3000.0 + R;
        assert!(built(view(2.0, cx)) > 0, "the first drawing builds");
        assert_eq!(built(view(2.0, cx)), 0, "drawn again");
        assert_eq!(built(view(2.0, cx - 40.0)), 0, "panned a little");
        assert_eq!(built(view(1.6, cx)), 0, "zoomed out within the power of two");
        let (all, fine) = (builds(), fine_builds());
        built(view(3.0, cx));
        assert_eq!((builds() - all, fine_builds() - fine), (1, 1), "zoomed in past it: the cylinder on the screen, finer");
    });
}

/// At high display density, the picture, cut and ray pick share the drawing's tolerance.
#[test]
fn a_high_density_section_picks_the_same_finer_curve_it_draws() {
    let mut s = Session::new();
    family(&mut s, "Lying", vec![lying()]);
    let c = place(&mut s, "Lying", [0.0, 0.0], 0.0);
    let sec = section(&mut s, [-3000.0, 1000.0], [3000.0, 1000.0], 3000.0);
    let angle = std::f64::consts::PI / 32.0;
    let centre = P2(3000.0, 1000.0);
    let direction = P2(angle.cos(), angle.sin());
    let edge = centre + direction * R;
    let view = View { angle: 0.0, scale: 2.0, cx: edge.0, cy: edge.1, width: 400, height: 400 };
    let pixels = View { scale: 4.0, width: 800, height: 800, ..view };
    let work = render::SectionWork::new_deferred(&s.model);
    assert_eq!(render::section_needs_fine_cancellable(&s.model, &work, sec, view, &|| false), Some(true));
    assert_eq!(render::section_needs_fine_cancellable(&s.model, &work, sec, View { scale: 0.01, ..view }, &|| false), Some(false));
    let (picture, drawing) = render::section_picture_and_over_with(&s.model, &work, sec, view, pixels, &[]);
    let interior = centre + direction * (R - 1.5);
    let (x, y) = pixels.px(interior);
    let at = (f64::from(x), f64::from(y));
    assert_eq!(picture.unwrap().pick(at.0, at.1), Some(c));
    assert_eq!(drawing.pick(view.px(interior), 1.0), Some(c));
    assert!(render::section_pick_all_of(&s.model, &work, sec, view, pixels, at).iter().any(|pick| pick.id == c));
    without_fineness(|| {
        let coarse = render::section_picture_of_cancellable(&s.model, &work, sec, view, pixels, &[], &|| false).unwrap();
        assert_ne!(coarse.pick(at.0, at.1), Some(c));
        assert!(render::section_pick_all_of(&s.model, &work, sec, view, pixels, at).iter().all(|pick| pick.id != c));
    });
}

/// A section's view of a scale that is no number, or none, draws as the default does and builds nothing finer; one nearer
/// than anything draws within the finest fineness, and neither panics.
#[test]
fn a_section_at_a_hostile_scale_draws_at_the_default_or_the_finest() {
    let mut s = Session::new();
    family(&mut s, "Lying", vec![lying()]);
    place(&mut s, "Lying", [0.0, 0.0], 0.0);
    let sec = section(&mut s, [-3000.0, 1000.0], [3000.0, 1000.0], 3000.0);
    for scale in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e-300, f64::MIN_POSITIVE, 1e300, f64::MAX] {
        let view = View { angle: 0.0, scale, cx: 3000.0 + R, cy: 1000.0, width: 200, height: 200 };
        let before = fine_builds();
        render::section_picture_and_over(&s.model, sec, view, view, &[]);
        render::section(&s.model, sec, view);
        if Fineness::for_view(scale) == Fineness::DEFAULT {
            assert_eq!(fine_builds() - before, 0, "nothing finer at {scale} px/mm");
        }
    }
}

/// The radius of [`ring`]'s outer arc: 30° through 1000 mm.
fn ring_radius() -> f64 {
    500.0 / 15f64.to_radians().sin()
}

/// How far east [`ring`] reaches, at 600 up: its outer arc at its widest, turned to the east.
pub(super) fn apex() -> f64 {
    2800.0 + ring_radius() * (1.0 - 15f64.to_radians().cos())
}

/// A ring curved two ways: a profile 200 mm wide from 100 to 1100 up, its outer side an arc of
/// 30° bulging east to [`apex`] (three chords at the default, its widest midway along the middle one), turned about the
/// family's z from -16.875° to 16.875° (three chords, east midway along the middle one). Its default build stops 21 mm short
/// of its apex: 7 of the arc's chords and 14 of the turn's.
pub(super) fn ring() -> Value {
    json!({"sketch": [
        {"start": [2800, 100], "end": [2800, 1100], "turn": 30},
        {"start": [2800, 1100], "end": [2600, 1100]},
        {"start": [2600, 1100], "end": [2600, 100]},
        {"start": [2600, 100], "end": [2800, 100]},
        {"start": [0, 0], "end": [0, 100], "axis": true}],
        "host": {"plane": FRONT}, "from": -16.875, "to": 16.875})
}

/// The box of component `id`'s default build, placed: what a section's work holds of it.
pub(super) fn default_box(s: &Session, id: Id) -> [[f64; 3]; 2] {
    let Some(crate::model::Element::Component(c)) = s.model.elements.get(id) else { panic!("{id} is no component") };
    let points = crate::component_geometry::Components::new(&s.model).extremes(c);
    points.iter().fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |[lo, hi], p| {
        [std::array::from_fn(|i| lo[i].min(p[i])), std::array::from_fn(|i| hi[i].max(p[i]))]
    })
}

/// The middle of the last pixel on `row` of `img` that shows `owner`, as x in the model: `x_of` a column's middle.
fn last_shown(img: &crate::view3d::Image, owner: Id, row: u32, x_of: impl Fn(f64) -> f64) -> Option<f64> {
    (0..img.width).rev().find(|x| img.pick(f64::from(*x) + 0.5, f64::from(row) + 0.5) == Some(owner)).map(|x| x_of(f64::from(x) + 0.5))
}

/// A section's picture culls a component by its default build's box and draws its finer build,
/// which reaches past that box. [`ring`] stands behind a wall that hides every tile its default box covers, in an elevation
/// zoomed in to 2 px a mm; built finer, its curve reaches 16 mm past the wall's end, and shows there out to its apex, within
/// half a pixel of chord each way and one of raster. As the whole scene's picture shows it (its twin).
#[test]
fn a_finer_curve_past_its_default_box_shows_beside_what_hides_the_box() {
    let mut s = Session::new();
    family(&mut s, "Ring", vec![ring()]);
    let c = place(&mut s, "Ring", [0.0, 0.0], 0.0);
    let [lo, hi] = default_box(&s, c);
    assert!(hi[0] < 2845.0 && apex() - hi[0] > 20.0 && lo[1] > -900.0 && lo[2] >= 100.0 - 1e-6, "its default box: {lo:?} {hi:?}");
    // A wall before it from 2000 to 2850 east, 1500 high: past the last 8-pixel tile the box covers.
    run(&mut s, "wall", json!({"points": [[2000, -1300], [2850, -1300]], "height": 1500}));
    // Looking north at both, from y = -2000, its line from x = -1000.
    let sec = section(&mut s, [-1000.0, -2000.0], [5000.0, -2000.0], 6000.0);
    let (scale, w, h) = (2.0, 400u32, 1600u32);
    let view = View { angle: 0.0, scale, cx: 1000.0 + 2850.0, cy: 600.0, width: w, height: h };
    let x_of = |column: f64| view.cx - 1000.0 + (column - f64::from(w) / 2.0) / scale;
    // The row through 600 up, where it is widest.
    let row = h / 2;
    let culled_or_not = render::without_twins(|| render::section_picture(&s.model, sec, view, &[]));
    let img = culled_or_not.unwrap_or_else(|| panic!("a picture"));
    let Some(last) = last_shown(&img, c, row, x_of) else { panic!("nothing of the ring on its widest row: culled behind the wall") };
    assert!(last > 2852.0, "the ring's curve past the wall's end: its last pixel at {last:.2}");
    assert!(last <= apex() + 0.01 && apex() - last <= 2.0 / scale, "its last pixel at {last:.2}, its apex at {:.2}", apex());
    // Held to its twin, the whole scene's picture.
    render::section_picture(&s.model, sec, view, &[]).unwrap_or_else(|| panic!("a picture"));
}

/// The same at a crop's edge: [`ring`]'s default box stops 7 mm short of where a cropped elevation begins, its curve reaches
/// 14 mm into it. Zoomed in to 2 px a mm, it is built finer and shows in the crop out to its apex.
#[test]
fn a_finer_curve_reaching_into_a_crop_from_past_its_edge_shows_in_it() {
    let mut s = Session::new();
    family(&mut s, "Ring", vec![ring()]);
    let c = place(&mut s, "Ring", [0.0, 0.0], 0.0);
    let start = 2852.0;
    assert!(default_box(&s, c)[1][0] < start - 5.0, "its default box ends before the crop");
    let sec = section(&mut s, [start, -2000.0], [6000.0, -2000.0], 6000.0);
    run(&mut s, "crop", json!({"view": sec, "region": [[0, 0], [6000.0 - start, 1500]]}));
    let (scale, w, h) = (2.0, 400u32, 1600u32);
    let view = View { angle: 0.0, scale, cx: 20.0, cy: 600.0, width: w, height: h };
    let x_of = |column: f64| start + view.cx + (column - f64::from(w) / 2.0) / scale;
    for twins in [false, true] {
        let draw = || render::section_picture(&s.model, sec, view, &[]);
        let img = if twins { draw() } else { render::without_twins(draw) }.unwrap_or_else(|| panic!("a picture"));
        let Some(last) = last_shown(&img, c, h / 2, x_of) else { panic!("nothing of the ring in the crop on its widest row") };
        assert!(last <= apex() + 0.01 && apex() - last <= 2.0 / scale, "its last pixel at {last:.2}, its apex at {:.2}", apex());
    }
}

/// The cut: [`ring`]'s default box stops 10 mm short of a section's line, its curve crosses it by 11. Zoomed in to 2 px a mm,
/// the line cuts it from either side: looking west, its box past the line, and looking east, its box before the line, where
/// the section cuts away what it would show. Its poché lies within the ring's true section there, and spans most of it.
#[test]
fn a_line_a_finer_curve_crosses_short_of_its_default_box_cuts_it() {
    let mut s = Session::new();
    family(&mut s, "Ring", vec![ring()]);
    let c = place(&mut s, "Ring", [0.0, 0.0], 0.0);
    let x = 2855.0;
    assert!(default_box(&s, c)[1][0] < x - 10.0, "its default box ends before the line");
    // Its true section by the line: along it as far as the apex, turned, reaches the line; up as far as the arc does.
    let along = (apex() * apex() - x * x).sqrt();
    let up = (ring_radius().powi(2) - (x - (apex() - ring_radius())).powi(2)).sqrt();
    for (way, start, end) in [("west", [x, -3000.0], [x, 3000.0]), ("east", [x, 3000.0], [x, -3000.0])] {
        let sec = section(&mut s, start, end, 6000.0);
        // y = 0 is 3000 along either line.
        let view = View { angle: 0.0, scale: 2.0, cx: 3000.0, cy: 600.0, width: 1200, height: 1000 };
        for twins in [false, true] {
            let d =
                if twins { render::section(&s.model, sec, view) } else { render::without_twins(|| render::section(&s.model, sec, view)) };
            let poche: Vec<P2> = d
                .prims
                .iter()
                .zip(&d.owners)
                .filter(|(_, o)| **o == Some(c))
                .flat_map(|(p, _)| match p {
                    Prim::Fill { rings, .. } => rings.iter().flatten().map(|q| view.mm(*q)).collect(),
                    _ => Vec::new(),
                })
                .collect();
            assert!(!poche.is_empty(), "looking {way}: no poché of the ring");
            let (lo, hi) = poche.iter().fold((P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN)), |(lo, hi), p| {
                (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1)))
            });
            assert!(lo.0 >= 3000.0 - along - 0.01 && hi.0 <= 3000.0 + along + 0.01, "looking {way}: along {lo:?} {hi:?}, ±{along:.1}");
            assert!(lo.1 >= 600.0 - up - 0.01 && hi.1 <= 600.0 + up + 0.01, "looking {way}: up {lo:?} {hi:?}, ±{up:.1}");
            assert!(hi.0 - lo.0 > along && hi.1 - lo.1 > up, "looking {way}: most of the section: {lo:?} {hi:?}");
        }
    }
}

#[test]
fn a_refined_component_reapplies_the_project_cut_after_its_tool_moves() {
    let mut s = Session::new();
    family(&mut s, "Cylinder", vec![standing()]);
    let target = place(&mut s, "Cylinder", [0.0, 0.0], 0.0);
    run(
        &mut s,
        "family",
        json!({"name": "Slot", "category": "generic", "types": {"A": {}},
               "options": {"cut_with_voids_when_loaded": true},
               "forms": [{"profile": [[-90,-1000],[90,-1000],[90,1000],[-90,1000]], "from": -100, "to": 2100, "void": true}]}),
    );
    let cutter = id(&run(&mut s, "component", json!({"family": "Slot", "at": [0.0, 1000.0]})));
    run(&mut s, "cut_geometry", json!({"target": target, "cutter": cutter}));
    let sec = section(&mut s, [-1000.0, -1000.0], [3000.0, -1000.0], 5000.0);
    let view = View { angle: 0.0, scale: 0.6, cx: 1000.0, cy: 1000.0, width: 1100, height: 600 };
    let before = s.model.clone();
    let work = render::SectionWork::new_deferred(&before);
    assert_eq!(render::section_needs_fine_cancellable(&before, &work, sec, view, &|| false), Some(true));
    let seen = |m: &crate::model::Model, work: &render::SectionWork| {
        let image = render::section_picture_with(m, work, sec, view, &[]).unwrap();
        [1000.0, 1250.0].map(|x| {
            let (px, py) = view.px(P2(x, 1000.0));
            let hit = image.pick(px.into(), py.into()) == Some(target);
            assert_eq!(render::section_pick_all(m, work, sec, view, (px.into(), py.into())).iter().any(|h| h.id == target), hit);
            hit
        })
    };
    assert_eq!(seen(&before, &work), [false, true]);
    run(&mut s, "move", json!({"ids": [cutter], "by": [250.0, 0.0]}));
    let after_work = render::SectionWork::new_deferred(&s.model);
    assert_eq!(seen(&s.model, &after_work), [true, false]);
    assert_eq!(seen(&before, &work), [false, true]);
}

#[test]
fn shared_nested_tab_reaches_the_refined_edge_in_a_section() {
    let mut s = Session::new();
    family(&mut s, "Holder", Vec::new());
    run(
        &mut s,
        "family",
        json!({"name": "Holder", "nest": {"name": "Ring", "definition": {
            "category": "generic", "shared": true, "types": {"A": {}}, "forms": [ring()]
        }}}),
    );
    run(&mut s, "family", json!({"name": "Holder", "nested_instance": {"family": "Ring", "type": "A", "at": [0, 0]}}));
    let host = place(&mut s, "Holder", [0.0, 0.0], 0.0);
    let nested = s.model.nested_in(s.model.guid(host))[0].0;
    let section = section(&mut s, [0.0, -2000.0], [4000.0, -2000.0], 5000.0);
    let at = P2(apex() - 1.0, 600.0);
    let view = View { angle: 0.0, scale: 2.0, cx: at.0, cy: at.1, width: 120, height: 120 };
    let pick = || render::nested_at(&render::section_nested(&s.model, section, view, host), view.px(at), 3.0);
    assert!(without_fineness(pick).is_empty());
    assert_eq!(pick(), [nested]);
}
