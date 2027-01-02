//! Surface patterns in sections and elevations: the fill patterns of the materials that the faces past the cut show, the flat ones and
//! the sides of upright curved walls, laid on the side rolled out and bent back round it ([`Round`]).
//!
//! A section's picture is pixels, but its patterns are lines of its drawing, in their own pens, so they stay sharp on paper.
//! Whoever draws the picture, the processor or the card, leaves with it the patterned faces it shows ([`Surfaces`]). The
//! drawing over it lays each pattern in its face's own plane, cuts it to the face exactly, then keeps the stretches whose pixels
//! show that face, so whatever is nearer hides it.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use super::*;
use crate::fills::FillPattern;
use crate::fills::round::Round;
use crate::fills::side::{self, Side};
use crate::view3d::{P3, PatternedFace, Surfaces, add, cross, dot, mul, sub};

/// How square to the view a face must be to show its pattern, as the cosine of the angle between: past about 80° its lines run
/// together.
const FACING: f64 = 0.17;

/// How near one another, in pixels, the lines round a curved wall come before they are left out, so its edge doesn't go black.
const CROWDED: f64 = 1.5;

/// The place of the material of a face that has none.
const NO_MATERIAL: u32 = u32::MAX;

/// Marks the side of a curved wall among the planes of a scene, which number its flat faces.
const ROUND: u32 = 1 << 31;

/// The most lines all the faces of a view draw between them.
const MAX_LINES: usize = 50_000;

/// How long a stretch whose pixels show another face of the same element may be, in pixels, and still be drawn through: a
/// face's edge is a pixel's rounding off its pixels.
const BRIDGE: usize = 2;

/// A pattern of lines a surface draws, what it is called, and whether it is a ready-made one.
#[derive(Clone, Copy)]
pub(super) struct Named<'a> {
    pub name: &'a str,
    pub p: &'a FillPattern,
    made: bool,
}

impl Named<'_> {
    /// How near one another, in pixels, its lines come before they are left out: a ready-made one's as near as a plan's.
    pub fn least(&self) -> f64 {
        if self.made { GAP / 2.0 } else { 1.0 }
    }
}

/// The lines of fill pattern `fill` of the project, or of ready-made `pattern` where a surface names none: none where neither is of lines.
pub(super) fn of_lines<'a>(m: &'a Model, fill: Option<&str>, pattern: Pattern) -> Option<Named<'a>> {
    match fill.and_then(|n| m.fill_patterns.get_key_value(n)) {
        Some((name, p)) => (!p.is_solid()).then_some(Named { name, p, made: false }),
        None => crate::fills::ready_made(pattern).map(|p| Named { name: pattern.name(), p, made: true }),
    }
}

/// The pattern of lines in front on material `x`'s surface.
pub(super) fn front<'a>(m: &'a Model, x: &Material) -> Option<Named<'a>> {
    of_lines(m, x.surface_pattern.as_deref(), x.surface)
}

/// The pattern of lines of a surface's background `b`.
pub(super) fn behind<'a>(m: &'a Model, b: &crate::model::PatternLayer) -> Option<Named<'a>> {
    of_lines(m, b.fill.as_deref(), b.pattern)
}

/// Whether material `x` draws a pattern of lines on its surface, in front or behind.
pub(super) fn patterned(m: &Model, x: &Material) -> bool {
    x.surface_image.is_none() && (front(m, x).is_some() || x.surface_background.as_ref().is_some_and(|b| behind(m, b).is_some()))
}

/// The material element `e`'s face `face` shows: what it is painted, else its outermost layer there. None for a face that shows
/// no pattern: an end, a slab's edge, an opening's side; one inside where the face has no material, which a view may yet give a
/// pattern.
pub(crate) fn material_of<'a>(m: &'a Model, id: Id, e: &'a Element, face: &str, phase: Option<&str>) -> Option<Option<Cow<'a, str>>> {
    let layers = match e {
        Element::Wall(w) if matches!(face, "exterior" | "interior") => {
            // A curtain wall's parts and an imported shape are in materials of their own.
            if crate::curtain::pattern(m, w).is_some() || crate::imported::live(m, id).is_some() {
                Cow::Borrowed(&[][..])
            } else {
                m.wall_layers_at(w, phase)
            }
        }
        Element::Floor(f) if matches!(face, "top" | "bottom") => m.floor_layers_at(f, phase),
        Element::Roof(r) if matches!(face, "top" | "bottom") => Cow::Borrowed(m.type_layers("roof", &r.type_name)),
        Element::Ceiling(c) if matches!(face, "top" | "bottom") => m.ceiling_layers_at(c, phase),
        _ => return None,
    };
    let paint = e.params().and_then(|p| p.get(crate::paint::KEY)).and_then(|p| p.get(face)).and_then(serde_json::Value::as_str);
    let mut thick = layers.iter().filter(|l| l.thickness > 1e-9);
    let outer = if matches!(face, "exterior" | "top") { thick.next() } else { thick.next_back() };
    Some(paint.map(Cow::Borrowed).or_else(|| outer.map(|l| Cow::Owned(l.material.clone()))))
}

/// What decides which faces of a scene are patterned.
struct Finder<'a> {
    m: &'a Model,
    look: &'a Look,
    /// Toward the camera.
    back: P3,
    /// Whether each of the library's materials is patterned, in its order, and where each is.
    patterned: Vec<bool>,
    place: HashMap<&'a str, u32>,
    /// The elements whose pattern in projection the view overrides.
    overridden: std::collections::BTreeSet<Id>,
    /// The place of the material each element's face shows, found once.
    found: HashMap<(Id, &'static str), Option<u32>>,
    /// The last of those asked for: an element's triangles follow one another, a face's too.
    last: Option<((Id, &'static str), Option<u32>)>,
}

impl<'a> Finder<'a> {
    /// None where no material or override draws a pattern, as in most models.
    fn new(m: &'a Model, look: &'a Look, back: P3) -> Option<Finder<'a>> {
        let patterned: Vec<bool> = m.materials.values().map(|x| patterned(m, x)).collect();
        let overridden: std::collections::BTreeSet<Id> = look
            .pattern_styles()
            .into_iter()
            .filter(|(_, [projection, _])| projection.foreground.is_some() || projection.background.is_some())
            .map(|(id, _)| id)
            .collect();
        if overridden.is_empty() && !patterned.contains(&true) {
            return None;
        }
        let place = m.materials.keys().enumerate().map(|(i, k)| (k.as_str(), i as u32)).collect();
        Some(Finder { m, look, back, patterned, place, overridden, found: HashMap::new(), last: None })
    }

    /// The material triangle `i` of `scene` shows a pattern of, by its place in the library.
    fn of(&mut self, scene: &Scene, i: u32) -> Option<(Id, u32, u32)> {
        let f = scene.face_of(i)?;
        // What it is made of first: most of a model shows no pattern, and is done with here.
        let material = match f.paint {
            // A wall's sweep, a roof's fascia and a framing member are in materials of their own.
            0 if f.trim => return None,
            0 => self.material((f.owner, f.face))?,
            paint => paint - 1,
        };
        if self.patterned.get(material as usize) != Some(&true) && !self.overridden.contains(&f.owner) {
            return None;
        }
        if f.curved && !(matches!(f.face, "exterior" | "interior") && self.m.wall(f.owner).is_some_and(|w| w.arc != 0.0 && w.slant == 0.0))
        {
            return None;
        }
        let n = cross(sub(f.corners[1], f.corners[0]), sub(f.corners[2], f.corners[0]));
        let len = dot(n, n).sqrt();
        // A curved wall's courses run on to where it turns from the view; what runs together there is left out as its lines are made.
        if !(len > 1e-9 && dot(n, self.back) >= if f.curved { 1e-6 } else { FACING } * len) {
            return None;
        }
        let plane = if f.curved { self.sheet(f.owner, f.corners[0], f.face)? } else { f.plane };
        Some((f.owner, plane, material))
    }

    /// The place of the material a face of an element shows, found once.
    fn material(&mut self, of: (Id, &'static str)) -> Option<u32> {
        if let Some((_, found)) = self.last.filter(|(last, _)| *last == of) {
            return found;
        }
        let (m, look, place) = (self.m, self.look, &self.place);
        let found = *self.found.entry(of).or_insert_with(|| {
            let e = m.elements.get(of.0)?;
            // Where the view hides some of its layers, what shows isn't its outermost.
            if hides_layers_of(m, look, of.0) {
                return None;
            }
            material_of(m, of.0, e, of.1, look.phase()).map(|name| name.and_then(|n| place.get(&*n).copied()).unwrap_or(NO_MATERIAL))
        });
        self.last = Some((of, found));
        found
    }

    /// The number of the curved face through `p` on side `face` of wall `id`, all its facets one. Each layer has such a side, so it is by
    /// how far across the wall that lies, to a tenth of a mm; the shift keeps a round number of them clear of where rounding turns.
    fn sheet(&self, id: Id, p: P3, face: &str) -> Option<u32> {
        let (_, off) = walls::Axis::of(self.m.wall(id)?).project(P2(p[0], p[1]));
        let across = (off * 10.0 + 0.137).round().clamp(-1e8, 1e8) as i32;
        Some(ROUND | (across.cast_unsigned() << 1 & (ROUND - 1)) | u32::from(face == "interior"))
    }
}

/// The patterned faces among triangles `shown` of `scene`, seen from `back`, each with all of its triangles; and which of them
/// each of those triangles is of.
fn faces_of(m: &Model, scene: &Scene, look: &Look, back: P3, shown: impl Iterator<Item = u32>) -> (Vec<PatternedFace>, BTreeMap<u32, u32>) {
    let Some(mut finder) = Finder::new(m, look, back) else { return Default::default() };
    let mut places: BTreeMap<(Id, u32, u32), u32> = BTreeMap::new();
    let (mut list, mut of): (Vec<PatternedFace>, BTreeMap<u32, u32>) = (Vec::new(), BTreeMap::new());
    for t in shown {
        let Some(key) = finder.of(scene, t) else { continue };
        let at = *places.entry(key).or_insert_with(|| {
            list.push(PatternedFace { owner: key.0, material: key.2, tris: Vec::new() });
            (list.len() - 1) as u32
        });
        of.insert(t, at);
    }
    if list.is_empty() {
        return Default::default();
    }
    let owners: std::collections::BTreeSet<Id> = list.iter().map(|s| s.owner).collect();
    for t in 0..scene.triangles() {
        if scene.face_of(t).is_some_and(|f| owners.contains(&f.owner))
            && let Some(at) = finder.of(scene, t).and_then(|k| places.get(&k))
            && let (Some(s), Some(f)) = (list.get_mut(*at as usize), scene.face_of(t))
        {
            s.tris.push(f.corners);
        }
    }
    (list, of)
}

/// Leaves with `img`, drawn of `scene` through `cam`, the patterned faces it shows.
pub(super) fn attach(m: &Model, scene: &Scene, look: &Look, cam: &Camera, img: &mut Image) {
    let shown = img.triangles_shown();
    let (list, of) = faces_of(m, scene, look, cam.axes().0, shown.into_iter());
    if !list.is_empty() {
        img.set_surfaces(Surfaces { list, of: of.into_iter().collect() });
    }
}

/// The patterned faces of a card's `scene`, by element and plane, which is all its picture says of a pixel. None where one of
/// those planes shows two things, a pattern and another or nothing: then the processor draws the picture.
pub(super) fn of_card(m: &Model, scene: &Scene, look: &Look, back: P3) -> Option<view3d::PlaneSurfaces> {
    let (list, of) = faces_of(m, scene, look, back, 0..scene.triangles());
    let mut planes: HashMap<(Id, u32), u32> = HashMap::new();
    for (t, at) in &of {
        let f = scene.face_of(*t)?;
        if *planes.entry((f.owner, f.plane)).or_insert(*at) != *at {
            return None;
        }
    }
    if !planes.is_empty() {
        // What faces away shows nowhere but inside what the line cuts, under its fill: a layer's back lies on the next one's front.
        let faces_us = |c: &[P3; 3]| dot(cross(sub(c[1], c[0]), sub(c[2], c[0])), back) > 0.0;
        for f in (0..scene.triangles()).filter(|t| !of.contains_key(t)).filter_map(|t| scene.face_of(t)) {
            if planes.contains_key(&(f.owner, f.plane)) && faces_us(&f.corners) {
                return None;
            }
        }
    }
    Some((list, planes))
}

/// A face's own axes: across, level, to the right of whoever looks at it; up the face; and where up is measured from.
#[derive(Clone, Copy)]
struct Frame {
    across: P3,
    up: P3,
    normal: P3,
    from: f64,
    /// Where across is measured from.
    side: f64,
    off: f64,
    /// How far its pattern is turned about where it starts, degrees, and how many times as big it is.
    angle: f64,
    scale: f64,
}

/// What a wall or a roof says of the pattern on a face of it: the point in plan and the height it starts at, either or neither, how far
/// it is turned, degrees, and how many times as big it is.
#[derive(Default)]
struct Told {
    at: Option<P2>,
    up: Option<f64>,
    angle: f64,
    scale: crate::fills::Scale,
}

/// What wall `w` says of the pattern on its face of `tris`.
fn told(m: &Model, w: &Wall, tris: &[[P3; 3]]) -> Told {
    let Some(tri) = tris.first().filter(|_| !w.surface_patterns.is_none()) else {
        return Told::default();
    };
    let n = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
    let along = (w.end - w.start).unit();
    // Its exterior is to its left.
    let side = if along.cross(P2(n[0], n[1])) > 0.0 { Side::Exterior } else { Side::Interior };
    let is = w.surface_patterns.of(side);
    Told {
        at: is.start.0.map(|a| w.start + along * a),
        up: is.start.1.map(|up| crate::fills::side::height(m, w, up)),
        angle: is.angle,
        scale: is.scale,
    }
}

/// What a roof of slopes `slopes` says of the pattern on its face of `tris`, one of their tops: where it starts on that slope and up
/// it, told or not, so a plan's lines, laid by the same, are these. Nothing of another face, its underside or a flat top.
fn told_slope(slopes: &[crate::fills::slope::Slope], tris: &[[P3; 3]]) -> Told {
    let tri = tris.first().filter(|t| cross(sub(t[1], t[0]), sub(t[2], t[0]))[2] > 0.0);
    let on = |s: &&crate::fills::slope::Slope| tri.is_some_and(|t| t.iter().all(|p| (s.top.at(P2(p[0], p[1])) - p[2]).abs() < 0.5));
    let Some(slope) = slopes.iter().find(on) else { return Told::default() };
    let [x, y, z] = slope.starts();
    Told { at: Some(P2(x, y)), up: Some(z), angle: slope.is.angle, scale: slope.is.scale }
}

/// The fill pattern of lines wall `id` shows on `side`, the one in front where there are two.
pub(crate) fn surface_pattern(m: &Model, id: Id, side: Side) -> Option<&str> {
    let x = m.materials.get(&*material_of(m, id, m.elements.get(id)?, side.name(), None)??).filter(|x| x.surface_image.is_none())?;
    front(m, x).or_else(|| behind(m, x.surface_background.as_ref()?)).map(|named| named.name)
}

impl Frame {
    /// Where a face's pattern starts, the one place that says it: across, from the project's zero, so walls in line share their
    /// joints; up, from the project's zero too, so courses are level round corners, but for a roof from the face's eave (its
    /// lowest point), so its first course starts there and faces with eaves at one height meet along their hips. A wall may say
    /// either itself, and turn it, `told`.
    fn of(tris: &[[P3; 3]], roof: bool, told: &Told) -> Option<Frame> {
        let tri = tris.first()?;
        let n = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
        let len = dot(n, n).sqrt();
        let level = n[0].hypot(n[1]);
        if !(len > 1e-9 && level > 1e-6 * len) {
            return None;
        }
        let normal = mul(n, 1.0 / len);
        let across = [-n[1] / level, n[0] / level, 0.0];
        let up = cross(normal, across);
        let zero = if roof { tris.iter().flatten().map(|p| p[2]).fold(f64::INFINITY, f64::min) } else { 0.0 };
        let (at, zero) = (told.at.unwrap_or(P2(0.0, 0.0)), told.up.unwrap_or(zero));
        let from = dot(up, tri[0]) - (tri[0][2] - zero) / up[2];
        let f = Frame {
            across,
            up,
            normal,
            from,
            side: across[0] * at.0 + across[1] * at.1,
            off: dot(normal, tri[0]),
            angle: told.angle,
            scale: told.scale.0,
        };
        [f.from, f.side, f.off].iter().all(|v| v.is_finite()).then_some(f)
    }

    fn flat(&self, p: P3) -> P2 {
        P2(dot(self.across, p) - self.side, dot(self.up, p) - self.from)
    }

    fn at(&self, q: P2) -> P3 {
        add(add(mul(self.across, q.0 + self.side), mul(self.up, q.1 + self.from)), mul(self.normal, self.off))
    }
}

/// The part of the face's plane that `cam` shows, as a box of it.
fn window(f: &Frame, cam: &Camera) -> Option<(P2, P2)> {
    let (back, ..) = cam.axes();
    let square = dot(f.normal, back);
    let (w, h) = (f64::from(cam.width), f64::from(cam.height));
    let corners: Vec<P2> = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]
        .into_iter()
        .map(|q| {
            let p = cam.point_at(q, 0.0);
            f.flat(add(p, mul(back, (f.off - dot(f.normal, p)) / square)))
        })
        .collect();
    bounds(&corners).filter(|(lo, hi)| [lo.0, lo.1, hi.0, hi.1].iter().all(|v| v.is_finite()))
}

/// The side of a curved wall with its pattern: where that starts on the side rolled out and how far it is turned, degrees; how long its
/// chords may be, radians, for them to lie within a quarter pixel of the curve; and how square to whoever looks from `back` its lines still
/// stand apart.
#[derive(Clone, Copy)]
struct Bent {
    round: Round,
    lies: P2,
    angle: f64,
    scale: f64,
    step: f64,
    least: f64,
    back: P2,
}

impl Bent {
    /// Of the side of curved wall `w` that `tris` are.
    fn of(m: &Model, w: &Wall, tris: &[[P3; 3]], back: P3) -> Option<Bent> {
        let tri = tris.first()?;
        let n = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
        let (s, _) = walls::Axis::of(w).project(P2(tri[0][0], tri[0][1]));
        // Its exterior is to its left.
        let side = if walls::Axis::of(w).tangent(s).cross(P2(n[0], n[1])) > 0.0 { Side::Exterior } else { Side::Interior };
        let round = Round::of(m, w, side)?;
        let is = w.surface_patterns.of(side);
        Some(Bent {
            round,
            lies: side::lies(m, w, side),
            angle: is.angle,
            scale: is.scale.0,
            step: 0.1,
            least: 0.0,
            back: P2(back[0], back[1]),
        })
    }

    /// The part of the side that `cam` shows, rolled out: that of the triangles in the picture, and the heights that are.
    fn window(&self, tris: &[[P3; 3]], cam: &Camera) -> Option<(P2, P2)> {
        let (w, h) = (f64::from(cam.width), f64::from(cam.height));
        let shown = tris.iter().filter(|t| {
            let px = t.map(|p| cam.project(p));
            let spans = |of: fn(&(f64, f64, f64)) -> f64, most: f64| px.iter().any(|p| of(p) >= 0.0) && px.iter().any(|p| of(p) <= most);
            spans(|p| p.0, w) && spans(|p| p.1, h)
        });
        let (lo, hi) = bounds(&shown.flatten().map(|p| self.round.flat(*p)).collect::<Vec<P2>>())?;
        let [low, high] = [h, 0.0].map(|y| self.round.flat(cam.point_at((0.0, y), 0.0)).1);
        let (lo, hi) = (P2(lo.0, lo.1.max(low)), P2(hi.0, hi.1.min(high)));
        ([lo.0, lo.1, hi.0, hi.1].iter().all(|v| v.is_finite()) && lo.1 < hi.1).then_some((lo, hi))
    }
}

/// A face as its pattern is laid on it.
#[derive(Clone, Copy)]
enum Laid {
    Flat(Frame),
    Round(Bent),
}

impl Laid {
    fn flat(&self, p: P3) -> P2 {
        match self {
            Laid::Flat(frame) => frame.flat(p),
            Laid::Round(bent) => bent.round.flat(p),
        }
    }

    fn at(&self, q: P2) -> P3 {
        match self {
            Laid::Flat(frame) => frame.at(q),
            Laid::Round(bent) => bent.round.at(q),
        }
    }
}

/// Straight strokes that carry on from the one before made one: where a face is of several pieces, its lines come in as many.
fn joined(strokes: Vec<[P2; 2]>) -> Vec<[P2; 2]> {
    let mut out: Vec<[P2; 2]> = Vec::with_capacity(strokes.len());
    for [b0, b1] in strokes {
        if let Some([a0, a1]) = out.last_mut()
            && a1.dist(b0) < 1e-6
            && geom::dist_to_segment(*a1, *a0, b1) < 1e-6
        {
            *a1 = b1;
            continue;
        }
        out.push([b0, b1]);
    }
    out
}

/// What a pixel of a face's line shows: the face, another of its element's, or something else.
#[derive(Clone, Copy, PartialEq)]
enum Seen {
    Face,
    Element,
    Other,
}

/// About a pixel of a line: where it starts and ends, what shows there, and whether it starts after a gap in the line.
struct Step {
    from: (f64, f64),
    to: (f64, f64),
    shows: Seen,
    fresh: bool,
}

/// The stretches of the line through pixels `pts` that `seen` says show, tried a pixel apart. One that shows the rest of its
/// element for no more than [`BRIDGE`] of them goes on through, and so does its last pixel at either end, whatever it shows:
/// the line ends at its face's edge exactly, and the pixel there may be the next thing's. Anything nearer, however thin, cuts it.
fn stretches(pts: &[(f64, f64)], size: (f64, f64), seen: impl Fn(f64, f64) -> Seen) -> Vec<Vec<(f32, f32)>> {
    let mut steps: Vec<Step> = Vec::new();
    for (a, b) in pts.iter().zip(pts.iter().skip(1)) {
        let at = |t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        // The part of it in the picture.
        let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
        for (from, by, most) in [(a.0, b.0 - a.0, size.0), (a.1, b.1 - a.1, size.1)] {
            if by.abs() < 1e-12 {
                if !(0.0..=most).contains(&from) {
                    hi = -1.0;
                }
            } else {
                let (s, t) = (-from / by, (most - from) / by);
                (lo, hi) = (lo.max(s.min(t)), hi.min(s.max(t)));
            }
        }
        // A gap in the line where part of it lies outside.
        let mut fresh = lo > 0.0 || steps.last().is_some_and(|s| s.to != *a);
        if lo.partial_cmp(&hi) != Some(std::cmp::Ordering::Less) {
            continue;
        }
        let len = (b.0 - a.0).hypot(b.1 - a.1) * (hi - lo);
        let n = len.ceil().clamp(1.0, 1e6) as usize;
        for k in 0..n {
            let t = |k: f64| lo + (hi - lo) * k / n as f64;
            let end = if k + 1 == n { t(n as f64) } else { t((k + 1) as f64) };
            let middle = at(t(k as f64 + 0.5));
            let to = if end >= 1.0 { *b } else { at(end) };
            steps.push(Step { from: at(t(k as f64)), to, shows: seen(middle.0, middle.1), fresh: std::mem::take(&mut fresh) });
        }
    }
    if !steps.iter().any(|s| s.shows == Seen::Face) {
        return Vec::new();
    }
    let mut at = 0;
    while at < steps.len() {
        let run = steps[at..].iter().take_while(|s| s.shows != Seen::Face).count();
        let own = steps[at..at + run].iter().all(|s| s.shows == Seen::Element);
        let end = at == 0 || at + run == steps.len();
        if (own && run <= BRIDGE) || (end && run <= 1) {
            steps[at..at + run].iter_mut().for_each(|s| s.shows = Seen::Face);
        }
        at += run.max(1);
    }
    let px = |q: (f64, f64)| (q.0 as f32, q.1 as f32);
    let mut out: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut open = false;
    for Step { from, to, shows, fresh } in steps {
        if shows != Seen::Face {
            open = false;
            continue;
        }
        if !open || fresh {
            out.push(vec![px(from)]);
            open = true;
        }
        let Some(line) = out.last_mut() else { continue };
        // Straight on from the step before: the same stroke, longer.
        if let [.., p, q] = line.as_slice() {
            let (u, v) = ((q.0 - p.0, q.1 - p.1), (px(to).0 - q.0, px(to).1 - q.1));
            if (f64::from(u.0) * f64::from(v.1) - f64::from(u.1) * f64::from(v.0)).abs() < 2e-3 * f64::from(u.0.hypot(u.1))
                && u.0 * v.0 + u.1 * v.1 > 0.0
            {
                line.pop();
            }
        }
        line.push(px(to));
    }
    out
}

/// A level or upright line of a pixel or more, moved to the middle of the row or column of pixels it runs in. None for another.
pub(super) fn on_pixels(pts: &[(f32, f32)]) -> Option<[(f32, f32); 2]> {
    let &[a, b] = pts else { return None };
    let (dx, dy) = ((b.0 - a.0).abs(), (b.1 - a.1).abs());
    if dy < 1e-3 && dx >= 1.0 {
        let y = a.1.floor() + 0.5;
        Some([(a.0, y), (b.0, y)])
    } else if dx < 1e-3 && dy >= 1.0 {
        let x = a.0.floor() + 0.5;
        Some([(x, a.1), (x, b.1)])
    } else {
        None
    }
}

/// The patterns of the faces that `img`, the picture section `id` is drawn over, shows: under what `d` holds, the section's cut
/// and its levels.
pub(super) fn draw(d: &mut Drawing, m: &Model, id: Id, img: &Image) {
    if let Some(under) = lines(d, m, id, img) {
        d.put_under(&under);
    }
}

/// The pattern lines last drawn over a picture, kept for as long as that picture's faces are what is drawn over: a selection
/// repaints the picture and moves none of them.
#[derive(Default)]
pub(super) struct Kept(std::sync::Mutex<Option<(Arc<Surfaces>, Drawing)>>);

impl Kept {
    /// [`draw`], of the model and at the view `d` always has here, its lines made again only for another picture.
    pub(super) fn draw(&self, d: &mut Drawing, m: &Model, id: Id, img: &Image) {
        let Some(of) = img.surfaces() else { return };
        let mut kept = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !kept.as_ref().is_some_and(|(k, _)| Arc::ptr_eq(k, of)) {
            *kept = lines(d, m, id, img).map(|under| (Arc::clone(of), under));
        }
        if let Some((_, under)) = &*kept {
            d.put_under(under);
        }
    }
}

/// What [`draw`] puts under `d`.
fn lines(d: &Drawing, m: &Model, id: Id, img: &Image) -> Option<Drawing> {
    let surfaces = img.surfaces()?;
    let (cam, _) = section_camera(m, id, d.view)?;
    let (back, ..) = cam.axes();
    let size = (f64::from(d.view.width), f64::from(d.view.height));
    let mut under = Drawing::new(d.view);
    (under.k, under.paper, under.detail, under.weights) = (d.k, d.paper, d.detail, d.weights);
    let materials: Vec<&Material> = m.materials.values().collect();
    let mut slopes: BTreeMap<Id, Vec<crate::fills::slope::Slope>> = BTreeMap::new();
    // What each face draws, behind and then in front, and how much each pattern draws over all its faces. The lines are held as
    // they are made until they are more than a view holds; past that they are only counted, and made again for what shows.
    let mut jobs: Vec<Job> = Vec::new();
    let mut tally: BTreeMap<&str, Tally> = BTreeMap::new();
    let (mut held, mut holds) = (0, true);
    for (at, s) in surfaces.list.iter().enumerate() {
        let of = m.elements.get(s.owner);
        let laid = match of {
            Some(Element::Wall(w)) if w.arc != 0.0 => Bent::of(m, w, &s.tris, back).map(Laid::Round),
            Some(Element::Wall(w)) => Frame::of(&s.tris, false, &told(m, w, &s.tris)).map(Laid::Flat),
            Some(Element::Roof(r)) => {
                let slopes = slopes.entry(s.owner).or_insert_with(|| crate::fills::slope::slopes(m, r));
                Frame::of(&s.tris, true, &told_slope(slopes, &s.tris)).map(Laid::Flat)
            }
            _ => Frame::of(&s.tris, false, &Told::default()).map(Laid::Flat),
        };
        let Some(laid) = laid else { continue };
        let window = match &laid {
            Laid::Flat(frame) => window(frame, &cam),
            Laid::Round(bent) => bent.window(&s.tris, &cam),
        };
        let Some(window) = window else { continue };
        let x = materials.get(s.material as usize);
        let style = d.pattern_styles.get(&s.owner).map(|[projection, _]| projection);
        let colour = |c: Option<[u8; 3]>| c.map_or(FAINT, |[r, g, b]| Rgb(r, g, b));
        let named = |n: Option<&str>| of_lines(m, n, Pattern::None);
        // Behind, then in front, each the view's own where it overrides it.
        let layers = [
            match style.and_then(|s| s.background.as_ref()) {
                Some(l) => named(l.pattern.as_deref()).map(|p| (p, colour(Some(l.color)))),
                None => x.and_then(|x| x.surface_background.as_ref()).and_then(|b| Some((behind(m, b)?, colour(b.color)))),
            },
            match style.and_then(|s| s.foreground.as_ref()) {
                Some(l) => named(l.pattern.as_deref()).map(|p| (p, colour(Some(l.color)))),
                None => x.and_then(|x| Some((front(m, x)?, colour(x.surface_color)))),
            },
        ];
        let tris: Vec<[P2; 3]> = s.tris.iter().map(|t| t.map(|p| laid.flat(p))).collect();
        let rings = Arc::new(crate::component_geometry::boundary(&tris));
        let square = match &laid {
            Laid::Flat(frame) => dot(frame.normal, back),
            Laid::Round(_) => 1.0,
        };
        for (named, color) in layers.into_iter().flatten() {
            let Named { name: pattern, p, .. } = named;
            let k = match p.target {
                crate::fills::Target::Drafting => sheet::DENSITY * f64::from(d.paper) / d.view.scale,
                crate::fills::Target::Model => match &laid {
                    Laid::Flat(frame) => frame.scale,
                    Laid::Round(bent) => bent.scale,
                },
            };
            // As close as they show, foreshortened: under a pixel apart they can't be read.
            let apart = p.lines.iter().map(|l| l.spacing).fold(f64::INFINITY, f64::min) * k * d.view.scale;
            if apart * square < 1.0 || apart < named.least() {
                continue;
            }
            let mut laid = laid;
            if let Laid::Round(bent) = &mut laid {
                (bent.step, bent.least) =
                    ((2.0 / (bent.round.radius() * d.view.scale)).sqrt().clamp(0.005, 0.1), (CROWDED / apart).max(0.01));
            }
            let of = tally.entry(pattern).or_default();
            of.on.insert(s.owner);
            if of.over {
                continue;
            }
            let mut job =
                Job { at: at as u32, owner: s.owner, pattern, p, color, k, laid, window, rings: Arc::clone(&rings), strokes: None };
            let Some(strokes) = job.lines() else {
                of.over = true;
                continue;
            };
            of.lines += strokes.len();
            of.over = of.lines > MAX_LINES;
            held += strokes.len();
            if holds && held > MAX_LINES {
                holds = false;
                jobs.iter_mut().for_each(|j| j.strokes = None);
            }
            job.strokes = holds.then_some(strokes);
            jobs.push(job);
        }
    }
    // A pattern goes on all its faces or, where the view has no room for them, on none, so no building is hatched halfway up. The
    // ones with the fewest lines come first, so what shows never depends on the order the faces were drawn in.
    let mut order: Vec<&mut Tally> = tally.values_mut().filter(|of| !of.over).collect();
    order.sort_by_key(|of| of.lines);
    let mut total = 0;
    for of in order {
        total += of.lines;
        of.over = total > MAX_LINES;
    }
    for (pattern, of) in tally.iter().filter(|(_, of)| of.over).take(32) {
        let on = match of.on.len() {
            1 => "the element it is on".to_string(),
            n => format!("all {n} elements it is on"),
        };
        under.notes.push(format!(
            "the surface pattern {pattern} is too fine for this view at this scale, which holds {MAX_LINES} pattern lines, and is left out of {on}: zoom in, or space its lines wider"
        ));
    }
    under.part = Part::Pattern;
    for mut job in jobs.into_iter().filter(|j| !tally.get(j.pattern).is_some_and(|of| of.over)) {
        let Some(strokes) = job.strokes.take().or_else(|| job.lines()) else { continue };
        let on_view = |q: P2| {
            let (x, y, _) = cam.project(job.laid.at(q));
            (x, y)
        };
        under.owner = Some(job.owner);
        let seen = |x: f64, y: f64| {
            let (x, y) = (x / size.0, y / size.1);
            match () {
                _ if img.surface_at(x, y) == Some(job.at) => Seen::Face,
                _ if img.element_at(x, y) == Some(job.owner) => Seen::Element,
                _ => Seen::Other,
            }
        };
        for line in strokes.into_iter().flat_map(|line| stretches(&line.map(on_view), size, seen)) {
            under.stroke(line, Pen::FINE, job.color, None, false);
        }
    }
    Some(under)
}

/// A pattern over a face: the face, its element, and what its lines there are made of.
struct Job<'a> {
    at: u32,
    owner: Id,
    pattern: &'a str,
    p: &'a FillPattern,
    color: Rgb,
    k: f64,
    laid: Laid,
    window: (P2, P2),
    rings: Arc<Vec<Vec<P2>>>,
    strokes: Option<Vec<[P2; 2]>>,
}

impl Job<'_> {
    /// The pattern's lines on the face, in its own plane. None when they are more than a view holds.
    fn lines(&self) -> Option<Vec<[P2; 2]>> {
        let place = match &self.laid {
            Laid::Flat(frame) => (P2(0.0, 0.0), frame.angle),
            Laid::Round(bent) => (bent.lies, bent.angle),
        };
        let lines = crate::fills::strokes_placed(self.p, &self.rings, self.k, self.window, MAX_LINES, place).map(joined)?;
        let Laid::Round(bent) = &self.laid else { return Some(lines) };
        let mut out = Vec::with_capacity(lines.len());
        for line in lines {
            out.extend(bent.round.chords(line, bent.step, bent.least, bent.back));
            if out.len() > MAX_LINES {
                return None;
            }
        }
        Some(out)
    }
}

/// How many lines a pattern draws in a view, on which elements, and whether the view has no room for them.
#[derive(Default)]
struct Tally {
    lines: usize,
    on: std::collections::BTreeSet<Id>,
    over: bool,
}
