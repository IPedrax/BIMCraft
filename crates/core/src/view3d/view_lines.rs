//! A 3D view's edges as lines, sharp however far a sheet is zoomed into: hidden line and wireframe, whose pictures are lines on
//! paper. Wireframe's are the model's edges themselves, projected. Hidden line's are traced: the picture's pixels say which edges
//! show ([`super::projected_edges`]) and the surfaces where each lies ([`super::projected_lines`]), as a section's on a sheet are.
//! What is no line (shadows, a scan's points) stays a picture under them. Shaded is all picture.

use super::projected_edges::{self, Sample, TraceError};
use super::projected_lines::{self, Ends, Line};
use super::{
    Boxed, Camera, Caps, DATUM, Image, MAX_SIDE, MAX_SILHOUETTE, OUTLINE_GAP, P3, ProjectedKey, Scene, add, box_marks, box_style, dot,
    head_unit, level_marks, levels_in, mul, projected_stroke, wire_line,
};
use crate::geom::P2;
use crate::graphics::{Look, VisualStyle};
use crate::model::Id;
use crate::render::Rgb;

/// The shortest edge of a wireframe drawn, px of the picture: 0.05 mm of paper, under the ends of the lines it runs between.
const LEAST: f64 = 0.25;
/// How much nearer than a cap, in pixels' worth, what stands in front of it is: a face the box cuts meets its cap at its outline.
const OFF_CAP: f64 = 3.0;
/// How much finer than its picture a hidden line view is traced: to 0.1 mm of paper on a sheet, less than a line is wide, so what
/// is still lost between two edges is under their lines.
const FINER: f64 = 2.0;
/// The most pixels it is traced in, all its parts together: a view of the largest sheets is traced as finely as they allow.
const MOST_PIXELS: f64 = 64e6;

/// The longest gap, px of the picture, in an edge the pixels lose and find again that is drawn over: 0.2 mm of paper, about as wide
/// as the line.
const GAP: f64 = 1.0;

/// How thick a line of a 3D view is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Weight {
    /// Its category's projection pen.
    Pen,
    /// So many of the picture's pixels: what is no element's edge (a silhouette, a level, a cap's pattern).
    Pixels(f32),
}

/// A line of a 3D view, in its picture's pixels.
#[derive(Clone, Debug)]
pub(crate) struct ViewLine {
    pub(crate) points: Vec<P2>,
    pub(crate) closed: bool,
    pub(crate) owner: Id,
    pub(crate) sub: Option<&'static str>,
    pub(crate) color: Rgb,
    pub(crate) weight: Weight,
}

/// A line drawn over the surfaces where nothing nearer hides it: its ends in the model, the box it is kept to, if any, and the line
/// it is, without its points.
type Over = ([P3; 2], Option<(P3, P3)>, ViewLine);

/// Whether what `look` draws is lines on paper.
pub(crate) fn lined(look: &Look) -> bool {
    look.style() != VisualStyle::Shaded
}

impl Scene {
    /// What the picture `cam` takes of what `look` shows is made of, with the caps of its section box: what is no line, if
    /// anything, and its lines. An error where there are more than `most`. Only for a `look` that is [`lined`].
    pub(crate) fn view_lines(
        &self,
        cam: &Camera,
        look: &Look,
        caps: &Caps,
        most: usize,
    ) -> Result<(Option<Image>, Vec<ViewLine>), TraceError> {
        if look.style() == VisualStyle::Wireframe {
            Ok((None, self.wires(cam, look, most)?))
        } else {
            self.hidden_lines(cam, look, caps, most)
        }
    }

    /// Every edge of what `look` shows, once where they lie one over the other, and the components' model lines.
    fn wires(&self, cam: &Camera, look: &Look, most: usize) -> Result<Vec<ViewLine>, TraceError> {
        let size = (cam.width as usize, cam.height as usize);
        let mut lines = Vec::new();
        let mut wire = |ends: [P3; 2], of: ProjectedKey, color: Rgb| {
            if let Some((p, q)) = wire_line(cam, look.section_box(), ends, size).filter(|(p, q)| p.dist(*q) >= LEAST) {
                lines.push((Line { points: vec![p, q], key: (of, color), closed: false }, None));
            }
            // Joined, they may be a few times fewer.
            if lines.len() > most.saturating_mul(8) { Err(TraceError) } else { Ok(()) }
        };
        for &(i, ends) in self.edges() {
            if let Some(t) = self.tris.get(i).filter(|t| t.seen_in(look)) {
                wire(ends, t.projected_key(), t.edge(look, true))?;
            }
        }
        for st in self.strokes.iter().filter(|st| look.shows(st.owner) && look.forms_show(st.vis, false)) {
            if let Some(color) = look.line_edge(st.owner, st.sub, st.color) {
                wire(st.ends, (st.owner, st.sub), color)?;
            }
        }
        let line = |l: Line<(ProjectedKey, Rgb)>| {
            let ((owner, sub), color) = l.key;
            ViewLine { points: l.points, closed: l.closed, owner, sub, color, weight: Weight::Pen }
        };
        let lines: Vec<ViewLine> = projected_lines::joined(lines, 0.0).into_iter().map(line).collect();
        if lines.len() > most { Err(TraceError) } else { Ok(lines) }
    }

    fn hidden_lines(&self, cam: &Camera, look: &Look, caps: &Caps, most: usize) -> Result<(Option<Image>, Vec<ViewLine>), TraceError> {
        // The caps hide what is behind them, and draw their own outlines and patterns.
        let caps_alone = Caps { tris: caps.tris.clone(), lines: Vec::new() };
        let picture = |cam: &Camera| {
            let mut image = self.picture_lined((cam, None), &[], look, &|| false, &[], false);
            let first_cap = image.owners.len();
            image.capped(cam, &caps_alone, &[], look);
            (image, first_cap)
        };
        let over = self.lines_over(cam, look, caps);
        let (finer, parts) = parts(cam);
        let (mut lines, mut tones) = (Vec::new(), false);
        for (part, from) in &parts {
            let (image, first_cap) = picture(part);
            let place = |p: P2| P2((p.0 + from.0) / finer, (p.1 + from.1) / finer);
            self.trace_part((part, cam, finer), (&image, first_cap), look, |l| {
                lines.push(ViewLine { points: l.points.into_iter().map(place).collect(), ..l });
            })?;
            // The rest are lines as they are, where nothing nearer hides them.
            for (ends, kept, l) in &over {
                let Some(ends) = projected_stroke(part, *kept, None, *ends) else { continue };
                for run in Scene::runs(ends, part, &image) {
                    let points = run.map(|(x, y)| place(P2(f64::from(x), f64::from(y)))).to_vec();
                    lines.push(ViewLine { points, ..l.clone() });
                }
                if lines.len() > most {
                    return Err(TraceError);
                }
            }
            // Paper alone is not worth a picture: the sheet's is under it.
            tones |= image.rgba.as_chunks::<4>().0.iter().any(|p| *p != [255; 4]);
        }
        if lines.len() > most {
            return Err(TraceError);
        }
        Ok((tones.then(|| picture(cam).0), lines))
    }

    /// The edges that show in `image`, the part of `whole`'s picture `cam` takes, whose caps' slots start at `first_cap`: each to
    /// `out`, in the part's pixels. The part's last row and column are its neighbour's first.
    fn trace_part(
        &self,
        (cam, whole, finer): (&Camera, &Camera, f64),
        (image, first_cap): (&Image, usize),
        look: &Look,
        mut out: impl FnMut(ViewLine),
    ) -> Result<(), TraceError> {
        let silhouette = look.display().silhouette.min(MAX_SILHOUETTE);
        let paths = projected_edges::trace_by(
            (image.width, image.height),
            |k| match (image.hit.get(k).copied(), image.depth.get(k).copied()) {
                (Some(t), Some(depth)) if t != u32::MAX => {
                    let depth = f64::from(depth);
                    match self.planes.get(t as usize) {
                        Some(plane) => Sample::Surface { plane: *plane, triangle: t, depth },
                        None if t as usize >= first_cap => Sample::Outlined { depth: depth + cam.slack(OFF_CAP, depth) },
                        None => Sample::Scan,
                    }
                }
                _ => Sample::Empty,
            },
            |t, (depth, behind)| {
                let outline = silhouette > 0 && behind.is_none_or(|b| depth - b > whole.slack(OUTLINE_GAP, depth));
                self.tris.get(t as usize).map(|t| (t.projected_key(), t.edge(look, true), outline))
            },
        )?;
        for l in projected_lines::placed(self, (cam, Ends::Box(look.section_box())), (0, 0), paths, GAP * finer) {
            let Some(((owner, sub), color, outline)) = l.key else { continue };
            let weight = if outline { Weight::Pixels(silhouette as f32) } else { Weight::Pen };
            out(ViewLine { points: l.points, closed: l.closed, owner, sub, color, weight });
        }
        Ok(())
    }

    /// What `cam` sees drawn over the surfaces, each by its ends in the model, the box it is kept to and, without its points, the
    /// line it is: the caps' outlines and patterns, the components' model lines, the levels and the scope boxes.
    fn lines_over(&self, cam: &Camera, look: &Look, caps: &Caps) -> Vec<Over> {
        let line = |(owner, sub), color, weight| ViewLine { points: Vec::new(), closed: false, owner, sub, color, weight };
        let kept = look.section_box().map(|b| Boxed::new(cam, b)).map(|b| (b.lo, b.hi));
        let mut over: Vec<_> =
            caps.lines.iter().map(|(ends, c, owner)| (*ends, None, line((*owner, None), *c, Weight::Pixels(1.0)))).collect();
        for st in self.strokes.iter().filter(|st| look.shows(st.owner) && look.forms_show(st.vis, false)) {
            if let Some(color) = look.line_edge(st.owner, st.sub, st.color) {
                over.push((st.ends, kept, line((st.owner, st.sub), color, Weight::Pen)));
            }
        }
        let levels = kept.map_or_else(|| self.levels.clone(), |b| levels_in(&self.levels, b));
        let marks = level_marks(&levels, cam, head_unit(&self.levels), &|id| look.shows(id).then(|| (look.edge(id, DATUM), false)));
        let boxes = box_marks(&self.boxes, cam, kept, &|id| look.shows(id).then(|| box_style(look, id)));
        for mark in marks.into_iter().chain(boxes) {
            let of = line((mark.id, None), mark.color, Weight::Pixels(1.0));
            over.extend(
                mark.lines.iter().map(|(ends, wide)| (*ends, None, ViewLine { weight: Weight::Pixels(f32::from(*wide)), ..of.clone() })),
            );
        }
        over
    }
}

/// How much finer than `cam`'s picture its view is traced, and the parts it is traced in, no larger than the largest picture:
/// each its camera and where its first pixel is in the whole. A view in perspective is one part, as its eye is before its middle.
fn parts(cam: &Camera) -> (f64, Vec<(Camera, P2)>) {
    let (w, h) = (f64::from(cam.width.max(1)), f64::from(cam.height.max(1)));
    let most = f64::from(MAX_SIDE);
    let finer = FINER.min((MOST_PIXELS / (w * h)).sqrt());
    let finer = if cam.lens.is_some() { finer.min(most / w.max(h)) } else { finer };
    let side = |v: f64| ((v * finer).round() as u32).max(1);
    let fine = Camera { scale: cam.scale * finer, width: side(w), height: side(h), ..*cam };
    if fine.width.max(fine.height) <= MAX_SIDE {
        return (finer, vec![(fine, P2(0.0, 0.0))]);
    }
    // Each part goes a pixel into the next, so the edge between two is found, once.
    let step = MAX_SIDE - 1;
    let spans = |side: u32| (0..side.max(2) - 1).step_by(step as usize).map(move |from| (from, (from + MAX_SIDE).min(side)));
    let (_, right, up) = fine.axes();
    let (rr, uu, ru) = (dot(right, right), dot(up, up), dot(right, up));
    let gram = rr * uu - ru * ru;
    let mut parts = Vec::new();
    for (y0, y1) in spans(fine.height) {
        for (x0, x1) in spans(fine.width) {
            // How far its middle is from the whole's, mm: an oblique view's axes are neither square nor as long.
            let x = (f64::from(x0 + x1) - f64::from(fine.width)) / 2.0 / fine.scale;
            let y = (f64::from(fine.height) - f64::from(y0 + y1)) / 2.0 / fine.scale;
            let (a, b) = ((x * uu - y * ru) / gram, (y * rr - x * ru) / gram);
            let target = add(fine.target, add(mul(right, a), mul(up, b)));
            parts.push((Camera { target, width: x1 - x0, height: y1 - y0, ..fine }, P2(f64::from(x0), f64::from(y0))));
        }
    }
    (finer, parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use crate::geom::P2;
    use crate::model::Element;
    use crate::render::{Drawing, Prim};
    use crate::view3d::{CapSource, camera_of};
    use serde_json::{Value, json};

    fn house() -> Session {
        let mut s = Session::new();
        s.script(crate::sample::SAMPLE).unwrap();
        s
    }

    fn run(s: &mut Session, id: &str, params: Value) -> Value {
        s.execute(id, &params).unwrap_or_else(|e| panic!("{id}: {e:?}"))
    }

    /// The default 3D view as a sheet holds it at 1 : `scale`: its camera and what it shows.
    fn seen(s: &Session, scale: f64) -> (Camera, Look, Caps) {
        let look = Look::of_3d(&s.model);
        let view = match s.model.default_3d().and_then(|id| s.model.elements.get(id)) {
            Some(Element::View3D(v)) => v.clone(),
            _ => crate::model::View3D::default_view(),
        };
        let cam = camera_of(&s.model, &view, crate::sheet::DENSITY / scale, 50.0, &look);
        let caps = CapSource::new(&s.model).caps_in(&s.model, s.model.default_3d(), &look);
        (cam, look, caps)
    }

    /// How much of the view's picture its lines miss, and how much of its lines are not in the picture, as shares of the
    /// picture's inked pixels and of the lines' length, more than `reach` px from the other.
    fn apart(s: &Session, scale: f64, reach: i64) -> (f64, f64) {
        let (cam, look, caps) = seen(s, scale);
        let scene = Scene::new(&s.model);
        let mut picture = scene.render_in(&cam, &[], &look);
        picture.capped(&cam, &caps, &[], &look);
        let (_, lines) = scene.view_lines(&cam, &look, &caps, 1_000_000).unwrap();
        let (w, h) = (i64::from(picture.width), i64::from(picture.height));
        let inked =
            |x: i64, y: i64| x >= 0 && y >= 0 && x < w && y < h && picture.rgba[4 * (y * w + x) as usize..][..3].iter().any(|c| *c < 200);
        let mut drawn = vec![false; (w * h) as usize];
        let (mut points, mut astray) = (0, 0);
        for l in &lines {
            let mut pts = l.points.clone();
            pts.extend(l.closed.then(|| pts[0]));
            for p in pts.windows(2) {
                let n = (p[0].dist(p[1]) * 2.0).ceil().max(1.0) as usize;
                for i in 0..=n {
                    let t = i as f64 / n as f64;
                    let (x, y) = ((p[0].0 + (p[1].0 - p[0].0) * t).floor() as i64, (p[0].1 + (p[1].1 - p[0].1) * t).floor() as i64);
                    if x >= 0 && y >= 0 && x < w && y < h {
                        drawn[(y * w + x) as usize] = true;
                    }
                    points += 1;
                    let near = (-reach..=reach).any(|dx| (-reach..=reach).any(|dy| inked(x + dx, y + dy)));
                    astray += usize::from(!near);
                }
            }
        }
        let (mut ink, mut missed) = (0, 0);
        for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).filter(|(x, y)| inked(*x, *y)) {
            ink += 1;
            let line = |x: i64, y: i64| x >= 0 && y >= 0 && x < w && y < h && drawn[(y * w + x) as usize];
            missed += usize::from(!(-reach..=reach).any(|dx| (-reach..=reach).any(|dy| line(x + dx, y + dy))));
        }
        assert!(ink > 1000 && points > 1000, "{ink} px of ink, {points} points of lines");
        (f64::from(missed as u32) / f64::from(ink as u32), f64::from(astray as u32) / f64::from(points as u32))
    }

    fn agree(s: &Session, what: &str) {
        let (missed, astray) = apart(s, 50.0, 2);
        assert!(missed < 0.005, "{what}: {:.2}% of the picture's ink has no line", 100.0 * missed);
        assert!(astray < 0.005, "{what}: {:.2}% of the lines' length is not in the picture", 100.0 * astray);
    }

    #[test]
    fn the_lines_are_the_picture_s_in_every_kind_of_view() {
        let mut s = house();
        for style in ["hidden_line", "wireframe"] {
            run(&mut s, "visual_style", json!({"style": style}));
            agree(&s, style);
            // Low, before the south west corner, with the ground floor running on behind the eye.
            run(&mut s, "camera", json!({"view": "{3D}", "eye": [-3000, -5000, 1700], "target": [6000, 4000, 2500], "lens": 24}));
            agree(&s, &format!("{style} in perspective"));
            run(&mut s, "perspective", json!({"on": false}));
            // A box through the house, whose caps are outlined and patterned, and what it cuts that is not solid ends at it.
            run(&mut s, "section_box", json!({"on": true}));
            let (lo, hi) = Look::of_3d(&s.model).section_box().unwrap();
            let to: P3 = std::array::from_fn(|k| lo[k] + (hi[k] - lo[k]) * [0.6, 0.7, 0.45][k]);
            run(&mut s, "section_box", json!({"min": lo, "max": to}));
            agree(&s, &format!("{style} in a section box"));
            run(&mut s, "section_box", json!({"on": false}));
        }
    }

    #[test]
    fn a_view_wider_than_the_largest_picture_is_traced_in_parts_that_meet() {
        let mut s = Session::new();
        // Its wall runs right across the part's seam, at an angle on the paper.
        s.script(
            r#"wall {"points": [[0, 0], [30000, 0]], "height": 3000}
               visual_style {"style": "hidden_line"}"#,
        )
        .unwrap();
        for kind in [None, Some("military")] {
            if let Some(kind) = kind {
                run(&mut s, "axonometric", json!({"kind": kind}));
            }
            let (cam, look, caps) = seen(&s, 40.0);
            let (finer, split) = parts(&cam);
            assert!(finer == 2.0 && split.len() > 1, "{finer} {}", split.len());
            for (part, from) in &split {
                let p = [12345.0, 0.0, 1234.0];
                let ((x, y, _), (u, v, _)) = (cam.project(p), part.project(p));
                assert!((u + from.0 - 2.0 * x).hypot(v + from.1 - 2.0 * y) < 1e-6, "{u} {v} {from:?} {x} {y}");
            }
            let (_, lines) = Scene::new(&s.model).view_lines(&cam, &look, &caps, 1_000_000).unwrap();
            // The top edge of one face, from corner to corner with no gap.
            let scene = Scene::new(&s.model);
            let face = scene.tris.iter().flat_map(|t| t.p).filter(|p| p[2] > 2999.0).min_by(|a, b| a[1].total_cmp(&b[1])).unwrap();
            let [a, b] = [0.0, 30000.0].map(|x| cam.project([x, face[1], face[2]])).map(|p| P2(p.0, p.1));
            let long = a.dist(b);
            let on = |p: P2| ((b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)).abs() / long;
            let edges = lines.iter().flat_map(|l| l.points.windows(2)).filter(|w| w.iter().all(|p| on(*p) < 0.01));
            let covered: f64 = edges.map(|w| w[0].dist(w[1])).sum();
            assert!((covered - long).abs() < 2.0, "{covered} of {long}");
            agree(&s, "a view in parts");
        }
    }

    #[test]
    fn a_wall_s_corners_are_where_the_camera_sees_them_and_not_at_the_nearest_pixel() {
        let mut s = Session::new();
        s.script(r#"wall {"points": [[1013, 517], [4339, 517]], "height": 1777}"#).unwrap();
        let corners: Vec<P3> = {
            let scene = Scene::new(&s.model);
            scene.tris.iter().flat_map(|t| t.p).collect()
        };
        for (style, lens) in [("hidden_line", false), ("wireframe", false), ("hidden_line", true), ("wireframe", true)] {
            run(&mut s, "visual_style", json!({"style": style}));
            if lens {
                run(&mut s, "camera", json!({"view": "{3D}", "eye": [-1500, -4000, 4300], "target": [2700, 517, 900], "lens": 24}));
            }
            let (cam, look, caps) = seen(&s, 50.0);
            let (tones, lines) = Scene::new(&s.model).view_lines(&cam, &look, &caps, 1_000_000).unwrap();
            assert!(tones.is_none(), "{style}: nothing but lines is no picture");
            let ends: Vec<P2> = lines.iter().filter(|l| l.weight == Weight::Pen).flat_map(|l| l.points.clone()).collect();
            // Of the box's eight corners, hidden line shows all but the one at the back.
            let mut seen: Vec<P2> = Vec::new();
            for c in &corners {
                let (x, y, _) = cam.project(*c);
                if !seen.iter().any(|q| q.dist(P2(x, y)) < 1e-6) {
                    seen.push(P2(x, y));
                }
            }
            assert_eq!(seen.len(), 8);
            let exact = seen.iter().filter(|q| ends.iter().any(|p| p.dist(**q) < 0.01)).count();
            assert_eq!(exact, if style == "wireframe" { 8 } else { 7 }, "{style}, in perspective {lens}: {seen:?} {ends:?}");
        }
    }

    /// The one 3D view on a sheet, drawn as the screen shows it, in the state `setup` leaves the house in.
    fn on_sheet(setup: &str) -> (Session, u64, Drawing) {
        let mut s = house();
        s.script(setup).unwrap();
        // The house has it on a sheet of its own.
        let guid = s.model.guid(s.model.default_3d().unwrap());
        let placed = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Viewport(v) if v.view == guid)).map(|(id, _)| *id);
        run(&mut s, "delete", json!({"ids": [placed.unwrap()]}));
        let sheet = run(&mut s, "sheet", json!({"name": "Views", "title_block": "none"}));
        run(&mut s, "place", json!({"sheet": sheet["number"], "view": "{3D}", "at": [210, 150], "scale": 100}));
        let id = sheet["id"].as_u64().unwrap();
        let d = crate::sheet::draw_on_screen(&s.model, id, &mut Default::default()).unwrap();
        (s, id, d)
    }

    fn pictures(d: &Drawing) -> usize {
        d.prims.iter().filter(|p| matches!(p, Prim::Image { .. })).count()
    }

    #[test]
    fn on_screen_a_sheet_keeps_a_picture_only_of_what_is_no_line_and_a_png_all_of_it() {
        for style in ["hidden_line", "wireframe"] {
            let (s, sheet, d) = on_sheet(&format!(r#"visual_style {{"style": "{style}"}}"#));
            assert_eq!(pictures(&d), 0, "{style}");
            assert_eq!(pictures(&crate::sheet::draw(&s.model, sheet).unwrap()), 1, "{style}: a PNG and a PDF keep the picture");
        }
        assert_eq!(pictures(&on_sheet(r#"visual_style {"style": "shaded"}"#).2), 1, "shaded is colours");
        // Shadows are tones, with the lines over them, and none in them.
        let (.., d) = on_sheet(
            r#"visual_style {"style": "hidden_line"}
               graphic_display_options {"ambient_shadows": true}"#,
        );
        assert_eq!(pictures(&d), 1);
        let at = d.prims.iter().position(|p| matches!(p, Prim::Image { .. })).unwrap();
        let Prim::Image { rgba, .. } = &d.prims[at] else { panic!("a picture") };
        assert!(rgba.chunks(4).any(|c| c[0] < 255), "it has the shadows");
        assert!(rgba.chunks(4).all(|c| c[0] > 60), "and no line");
        assert!(d.prims[at..].iter().filter(|p| matches!(p, Prim::Line { .. })).count() > 50, "the lines are over it");
    }

    #[test]
    fn lines_take_their_category_s_pen_and_the_view_s_overrides_and_a_silhouette_its_own_width() {
        let widths = |d: &Drawing, c: Rgb| -> std::collections::BTreeSet<i64> {
            let of = |p: &Prim| match p {
                Prim::Line { width, color, .. } if *color == c => Some((*width * 1000.0).round() as i64),
                _ => None,
            };
            d.prims.iter().filter_map(of).collect()
        };
        let red = r##"visual_style {"style": "hidden_line"}
            graphics {"view": "{3D}", "categories": {"wall": {"projection": {"weight": 9, "color": "#ff0000"}}}}"##;
        let (s, _, d) = on_sheet(red);
        let pen = s.model.line_weights().at(100.0).mm(crate::pen::Pen(9), false) * crate::sheet::DENSITY;
        let pen = (f64::from(pen as f32) * 1000.0).round() as i64;
        assert_eq!(widths(&d, Rgb(255, 0, 0)).into_iter().collect::<Vec<_>>(), [pen], "the walls' edges");
        let (.., d) = on_sheet(&format!("{red}\ngraphic_display_options {{\"silhouette\": 6}}"));
        assert!(widths(&d, Rgb(255, 0, 0)).contains(&6000), "a silhouette 6 px wide: {:?}", widths(&d, Rgb(255, 0, 0)));
        // Halftone once, not twice.
        let (s, sheet, d) = on_sheet(
            r#"visual_style {"style": "hidden_line"}
               graphics {"view": "{3D}", "categories": {"wall": {"halftone": true}}}"#,
        );
        let half = Look::of_3d(&s.model).fade().apply(crate::view3d::EDGE);
        assert!(!widths(&d, half).is_empty(), "the walls' edges in halftone");
        let vp = crate::sheet::draw(&s.model, sheet).unwrap();
        assert_eq!(pictures(&vp), 1);
    }

    #[test]
    fn a_view_of_too_many_lines_keeps_its_picture_and_the_note_says_so() {
        for style in ["hidden_line", "wireframe"] {
            let (s, sheet, _) = on_sheet(&format!(r#"visual_style {{"style": "{style}"}}"#));
            let mut busy = crate::sheet::Busy::of_most(50);
            let d = crate::sheet::draw_on_screen(&s.model, sheet, &mut busy).unwrap();
            assert_eq!(pictures(&d), 1, "{style}");
            assert!(d.notes.iter().any(|n| n.contains("too many edges")), "{style}: {:?}", d.notes);
            assert_eq!(busy.untold(&s.model), ["{3D}"], "{style}");
        }
    }

    #[test]
    fn a_sheet_s_views_share_one_most_and_the_busiest_is_a_picture_first() {
        let (mut s, sheet, d) = on_sheet(r#"visual_style {"style": "wireframe"}"#);
        run(&mut s, "duplicate_view", json!({"view": "{3D}", "name": "Hidden"}));
        run(&mut s, "visual_style", json!({"view": "Hidden", "style": "hidden_line"}));
        let number = s.model.sheet(sheet).unwrap().number.clone();
        run(&mut s, "place", json!({"sheet": number, "view": "Hidden", "at": [210, 60], "scale": 100}));
        let wires = d.prims.iter().filter(|p| matches!(p, Prim::Line { .. })).count();
        let mut busy = crate::sheet::Busy::of_most(wires);
        let d = crate::sheet::draw_on_screen(&s.model, sheet, &mut busy).unwrap();
        assert_eq!(pictures(&d), 1, "together they are more than the most");
        assert_eq!(busy.untold(&s.model), ["{3D}"], "the wireframe has the more lines");
    }

    #[test]
    fn an_edit_of_the_sheet_draws_no_3d_view_again_and_one_of_the_model_does() {
        for style in ["hidden_line", "shaded"] {
            let (mut s, sheet, _) = on_sheet(&format!(r#"visual_style {{"style": "{style}"}}"#));
            let mut busy = crate::sheet::Busy::default();
            let fresh = |s: &Session| shapes(&crate::sheet::draw_on_screen(&s.model, sheet, &mut Default::default()).unwrap());
            let kept = |s: &Session, busy: &mut crate::sheet::Busy| shapes(&crate::sheet::draw_on_screen(&s.model, sheet, busy).unwrap());
            assert!(kept(&s, &mut busy) == fresh(&s));
            let first = busy.kept_3d();
            assert_eq!(first.len(), 1);
            let vp = s.model.on_sheet(sheet).into_iter().next().unwrap();
            run(&mut s, "modify", json!({"id": vp, "at": [220, 140]}));
            run(&mut s, "text", json!({"view": sheet, "at": [30, 30], "text": "Moved"}));
            assert!(kept(&s, &mut busy) == fresh(&s), "{style}: moved with its viewport");
            assert_eq!(busy.kept_3d(), first, "{style}: not drawn again");
            // The view's own look, a wall, and a colour.
            for (command, params) in [
                ("graphics", json!({"view": "{3D}", "categories": {"door": {"hidden": true}}})),
                ("wall", json!({"points": [[-4000, 0], [-4000, 4000]]})),
                ("undo", json!({})),
            ] {
                let before = busy.kept_3d();
                run(&mut s, command, params);
                assert!(kept(&s, &mut busy) == fresh(&s), "{style}: after {command}");
                assert_ne!(busy.kept_3d(), before, "{style}: drawn again after {command}");
            }
        }
    }

    /// A line's points and width, or a picture's place and the sum of its bytes.
    type Shape = (Vec<(f32, f32)>, f32, usize);

    /// What `d` draws in lines and pictures, to compare.
    fn shapes(d: &Drawing) -> Vec<Shape> {
        let of = |p: &Prim| match p {
            Prim::Line { pts, width, .. } => Some((pts.clone(), *width, 0)),
            Prim::Image { at, rgba, .. } => Some((vec![*at], 0.0, rgba.iter().map(|b| usize::from(*b)).sum())),
            _ => None,
        };
        d.prims.iter().filter_map(of).collect()
    }
}
