//! The parts of a placed family a dimension measures to: its reference planes and the flat faces of its own solids, on a
//! component, a door or a window. Each is a line where a view sees it edge on, in a plan, a section and an elevation alike.
//!
//! What a family has is worked out once for each shape (a family, a type and the values it is built with) and kept with the
//! model's copies ([`crate::derived::Derived::family_parts`]), so the pointer moving over a window builds nothing.
//!
//! A plane with a name of its side (Left to Top) is held by that name, so another family that has one takes the dimension
//! over; any other plane, and a face, by its GUIDs ([`FormFace`]). A part is gone when its family no longer has it, not when a
//! view doesn't show it. Not here: nested families' parts, round faces, meshes, symbolic and model lines.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::family::faces::FormFace;
use crate::family::{CENTER_FRONT_BACK, CENTER_LEFT_RIGHT, Family, Val};
use crate::geom::{self, P2};
use crate::ids::{Guid, Key};
use crate::model::{Element, Face, Model, Reference};

type P3 = [f64; 3];
type Line = (P2, P2);

/// How far a face's corners may stand off one plane, mm, and a part's off the line a view sees it as.
const FLAT: f64 = 0.01;
/// How near two lines are one for a dimension, mm.
const SAME: f64 = 0.01;
/// The most flat faces of a shape that are offered: past it, what is modelled is no window but a mesh of one.
const MAX_FACES: usize = 4096;

/// A flat face of a family's own solid: form `form`'s face `side`, or with `cut`, the one that cutter's face `side` made in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SolidFace {
    pub form: Guid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<Guid>,
    #[serde(rename = "face", with = "side_json")]
    pub side: Side,
}

/// A face's own name, of those of [`FormFace`] that a dimension can hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    Start,
    End,
    Line { line: Guid, along: Option<Guid> },
    Top(Guid),
}

impl Side {
    fn of(face: &FormFace) -> Option<Side> {
        match face {
            FormFace::Start => Some(Side::Start),
            FormFace::End => Some(Side::End),
            FormFace::Side { line, along } => Some(Side::Line { line: *line, along: *along }),
            FormFace::TopSide(line) => Some(Side::Top(*line)),
            // A whole form, a side known by its place alone and a cut of a cut have no name that lasts.
            FormFace::All | FormFace::Edge(_) | FormFace::Cut { .. } => None,
        }
    }

    fn face(self) -> FormFace {
        match self {
            Side::Start => FormFace::Start,
            Side::End => FormFace::End,
            Side::Line { line, along } => FormFace::Side { line, along },
            Side::Top(line) => FormFace::TopSide(line),
        }
    }
}

/// A side in JSON is written as [`FormFace`] writes it.
mod side_json {
    use super::{FormFace, Side};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(side: &Side, s: S) -> Result<S::Ok, S::Error> {
        side.face().serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Side, D::Error> {
        let face = FormFace::deserialize(d)?;
        Side::of(&face).ok_or_else(|| serde::de::Error::custom("a dimension measures to a start, an end, a side or a top side of a solid"))
    }
}

/// One part of a shape in its family's own axes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Part {
    pub face: Face,
    /// A plane that is a weak reference: after the others.
    weak: bool,
    /// Its points, all on one plane: a face's corners, a reference plane's as far as the family's solids reach.
    points: Vec<P3>,
    /// A reference plane's as it was drawn, which is how far a plan draws it.
    drawn: Option<[P3; 3]>,
}

/// What a shape has, its planes before its faces.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Parts {
    list: Vec<Part>,
}

impl Parts {
    /// Family `f`'s, built with `values`; none where it doesn't work out.
    fn of(f: &Family, values: &BTreeMap<String, Val>) -> Parts {
        let pieces = f.pieces(values).unwrap_or_default();
        let mut list = planes(f, values, reach(&pieces));
        list.extend(faces(&pieces));
        Parts { list }
    }

    pub(crate) fn bytes(&self) -> usize {
        self.list.iter().map(|p| size_of::<Part>() + p.points.capacity() * size_of::<P3>()).sum()
    }
}

/// The box round `pieces`.
fn reach(pieces: &[crate::family::Piece]) -> Option<[P3; 2]> {
    pieces.iter().flat_map(|p| p.tris.iter().flatten()).filter(|p| p.iter().all(|x| x.is_finite())).fold(None, |b, p| {
        let [lo, hi] = b.unwrap_or([*p, *p]);
        Some([std::array::from_fn(|i| lo[i].min(p[i])), std::array::from_fn(|i| hi[i].max(p[i]))])
    })
}

fn sub(a: P3, b: P3) -> P3 {
    std::array::from_fn(|i| a[i] - b[i])
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(a: P3) -> Option<P3> {
    let l = dot(a, a).sqrt();
    (l > 1e-9 && l.is_finite()).then(|| a.map(|x| x / l))
}

/// The planes of `f` that are references, each named by its side where it has that name.
fn planes(f: &Family, values: &BTreeMap<String, Val>, reach: Option<[P3; 2]>) -> Vec<Part> {
    let Ok(flexed) = f.flexed(values) else { return Vec::new() };
    let corners = reach.map(|b| -> [P3; 8] { std::array::from_fn(|k| std::array::from_fn(|i| b[(k >> i) & 1][i])) });
    let mut out: Vec<Part> = flexed
        .planes
        .iter()
        .filter(|p| !p.level && p.reference != crate::family::Reference::NotAReference)
        .filter_map(|p| {
            let face = match p.guid {
                g if g == CENTER_FRONT_BACK => Face::Centre,
                g if g == CENTER_LEFT_RIGHT => Face::Across,
                _ if p.reference.named() => Face::Named(p.reference),
                g if g.is_nil() => return None,
                g => Face::Plane(g),
            };
            let x = unit(sub(p.end, p.start))?;
            let z = unit(cross(x, p.up))?;
            let y = cross(z, x);
            let up = std::array::from_fn(|i| p.start[i] + y[i] * 100.0);
            let points = match corners {
                Some(c) => {
                    let span = |d: P3| {
                        let on = c.map(|q| dot(sub(q, p.start), d));
                        (on.iter().copied().fold(f64::INFINITY, f64::min), on.iter().copied().fold(f64::NEG_INFINITY, f64::max))
                    };
                    let ((x0, x1), (y0, y1)) = (span(x), span(y));
                    let at = |a: f64, b: f64| -> P3 { std::array::from_fn(|i| p.start[i] + x[i] * a + y[i] * b) };
                    vec![at(x0, y0), at(x1, y0), at(x1, y1), at(x0, y1)]
                }
                None => vec![p.start, p.end, up],
            };
            let weak = p.reference == crate::family::Reference::Weak;
            Some(Part { face, weak, points, drawn: Some([p.start, p.end, up]) })
        })
        .collect();
    // A stable sort: the family's own order stands within the strong ones and within the weak.
    out.sort_by_key(|p| p.weak);
    out
}

/// The flat faces of `pieces`, those of the family's own forms, each named as it is from flex to flex.
fn faces(pieces: &[crate::family::Piece]) -> Vec<Part> {
    let mut by: BTreeMap<SolidFace, Vec<[P3; 3]>> = BTreeMap::new();
    for piece in pieces.iter().filter(|p| p.path.is_empty() && !p.form.is_nil() && p.faces.len() == p.tris.len()) {
        let names: Vec<Option<SolidFace>> = piece
            .keys
            .iter()
            .map(|k| {
                let (cut, side) = match k {
                    FormFace::Cut { by, face } => (Some(*by), Side::of(face)?),
                    k => (None, Side::of(k)?),
                };
                Some(SolidFace { form: piece.form, cut, side })
            })
            .collect();
        for (t, n) in piece.tris.iter().zip(&piece.faces) {
            if let Some(Some(name)) = names.get(*n as usize) {
                by.entry(*name).or_default().push(*t);
            }
        }
    }
    let flat =
        by.into_iter().filter_map(|(name, tris)| Some(Part { face: Face::Solid(name), weak: false, points: flat(&tris)?, drawn: None }));
    flat.take(MAX_FACES).collect()
}

/// The corners of `tris`, each once, where they all lie on one plane; none for a round face or one of no size.
fn flat(tris: &[[P3; 3]]) -> Option<Vec<P3>> {
    let square = |t: &[P3; 3]| cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let size = |t: &[P3; 3]| dot(square(t), square(t));
    let big = tris.iter().max_by(|a, b| size(a).total_cmp(&size(b)))?;
    let n = unit(square(big))?;
    let mut points: Vec<P3> = Vec::new();
    for p in tris.iter().flatten() {
        if !p.iter().all(|x| x.is_finite()) || dot(sub(*p, big[0]), n).abs() > FLAT {
            return None;
        }
        points.push(*p);
    }
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])).then(a[2].total_cmp(&b[2])));
    points.dedup();
    Some(points)
}

/// What a view looks at: the plan's axes, or section line's, along it and up.
struct Seen {
    origin: P3,
    right: P3,
    up: P3,
    plan: bool,
}

impl Seen {
    /// View `view`'s of `m`: a section's or an elevation's; any other, or none, a plan's.
    fn by(m: &Model, view: Option<Guid>) -> Seen {
        match view.and_then(|v| crate::drawing_plane::section_plane(m, v)) {
            Some(s) => {
                let u = (s.end - s.start).unit();
                Seen { origin: [s.start.0, s.start.1, 0.0], right: [u.0, u.1, 0.0], up: [0.0, 0.0, 1.0], plan: false }
            }
            None => Seen { origin: [0.0; 3], right: [1.0, 0.0, 0.0], up: [0.0, 1.0, 0.0], plan: true },
        }
    }

    fn at(&self, p: P3) -> P2 {
        let d = sub(p, self.origin);
        P2(dot(d, self.right), dot(d, self.up))
    }

    /// The line `points` are seen as, where they are seen edge on.
    fn line(&self, points: impl Iterator<Item = P3>) -> Option<Line> {
        let seen: Vec<P2> = points.map(|p| self.at(p)).collect();
        let first = *seen.first()?;
        let far = |from: P2| seen.iter().copied().max_by(|a, b| a.dist(from).total_cmp(&b.dist(from)));
        let a = far(first)?;
        let b = far(a)?;
        // From the first point's side, so a plane runs the way it was drawn.
        let (a, b) = if first.dist(b) <= first.dist(a) { (b, a) } else { (a, b) };
        let length = a.dist(b);
        if !(length.is_finite() && length > 1e-6) {
            return None;
        }
        let u = (b - a).unit();
        seen.iter().all(|p| (*p - a).cross(u).abs() <= FLAT.min(length * 1e-3)).then_some((a, b))
    }
}

/// Where a placed family's own axes go in the model, its flips taken.
struct Placed {
    at: crate::hosting::Placement,
    flip: (f64, f64),
}

impl Placed {
    fn place(&self, p: P3) -> P3 {
        self.at.place([self.flip.0 * p[0], self.flip.1 * p[1], p[2]])
    }
}

impl Model {
    /// The parts of element `id`'s family and where it stands; none for what is of no family, a component placed by adaptive
    /// points, or a family that doesn't work out.
    fn placed_parts(&self, id: Guid) -> Option<(std::sync::Arc<Parts>, Placed)> {
        match self.elements.get(id)? {
            Element::Component(c) => {
                let f = self.families.get(&c.family)?;
                if self.placed_by_points(c) {
                    return None;
                }
                let made = || self.component_values(f, c).map(|v| Parts::of(f, &v)).unwrap_or_default();
                let parts = self.derived.family_parts(&self.families, &self.shape_key(c), made);
                Some((parts, Placed { at: self.component_placement(c), flip: (1.0, if c.mirrored { -1.0 } else { 1.0 }) }))
            }
            Element::Door(o) | Element::Window(o) => {
                let name = o.family.as_ref()?;
                let f = self.families.get(name)?;
                let (at, thickness) = (self.opening_placement(o)?, self.thickness(self.wall(o.host)?));
                let seeds = self.opening_seeds(o);
                let own = serde_json::to_string(&o.params).unwrap_or_default();
                let key = (name.clone(), o.type_name.clone(), false, format!("opening {thickness:?} {seeds:?} {own}"));
                let made = || f.values_seeded(&o.type_name, &o.params, thickness, &seeds).map(|v| Parts::of(f, &v)).unwrap_or_default();
                let parts = self.derived.family_parts(&self.families, &key, made);
                let flip = (if o.flip_hand { -1.0 } else { 1.0 }, if o.flip_facing { -1.0 } else { 1.0 });
                Some((parts, Placed { at, flip }))
            }
            _ => None,
        }
    }

    /// `r` with its plane held the one way a dimension holds it: a plane of a family that has a side's name, by that name. A file of
    /// 47 and a command may hold it by its GUID, and one line under two names would be measured to twice.
    pub(crate) fn spelled(&self, r: Reference) -> Reference {
        let Face::Plane(g) = r.face else { return r };
        let there = match r.link {
            Some(link) => self.link_map(link).ok().map(|(other, _)| other),
            None => Some(self),
        };
        let named = |m: &Model| {
            let (family, _) = m.elements.get(r.id)?.family()?;
            let name = m.families.get(family)?.planes.iter().find(|p| p.guid == g)?.reference;
            (name.named() && m.has_family_part(r.id, Face::Named(name))).then_some(name)
        };
        there.and_then(named).map_or(r, |name| Reference { face: Face::Named(name), ..r })
    }

    /// Dimension `d` with each of its references as `spelled` says it, where that changes one.
    fn respelled(d: &crate::model::Dimension, spelled: impl Fn(Reference) -> Reference) -> Option<crate::model::Dimension> {
        if !d.refs.iter().any(|r| spelled(*r) != *r) {
            return None;
        }
        let mut d = d.clone();
        for r in d.refs.iter_mut().chain(d.gaps.iter_mut().map(|g| &mut g.of)) {
            *r = spelled(*r);
        }
        Some(d)
    }

    /// Every dimension's planes held as [`Model::spelled`] says. `before`, the model a command was given: a plane that lost its
    /// side's name in it, or got one, is still the plane that was measured to.
    pub(crate) fn respell_planes(&mut self, before: Option<&Model>) {
        for (id, d) in self.respellings(before) {
            self.elements.insert(id, Element::Dimension(d));
        }
    }

    /// The dimensions [`Model::respell_planes`] changes, as it leaves them.
    pub(crate) fn respellings(&self, before: Option<&Model>) -> Vec<(crate::model::Id, crate::model::Dimension)> {
        let now = |r: Reference| {
            let (Face::Named(name), None, Some(before)) = (r.face, r.link, before) else { return self.spelled(r) };
            if self.has_family_part(r.id, r.face) {
                return r;
            }
            let was = before.elements.get(r.id).and_then(Element::family).and_then(|(f, _)| before.families.get(f));
            let plane =
                was.and_then(|f| f.planes.iter().find(|p| p.reference == name)).map(|p| Reference { face: Face::Plane(p.guid), ..r });
            // Its family's own plane alone: another family's Left is found by its name.
            plane.map(|p| self.spelled(p)).filter(|p| self.has_family_part(p.id, p.face)).unwrap_or(r)
        };
        self.lookup()
            .dimensions()
            .filter_map(|id| match self.elements.get(id) {
                Some(Element::Dimension(d)) if d.refs.iter().any(|r| matches!(r.face, Face::Plane(_) | Face::Named(_))) => {
                    Some((id, Self::respelled(d, now)?))
                }
                _ => None,
            })
            .collect()
    }

    /// Whether element `id`'s family still has the part `face`, whatever a view sees of it.
    pub(crate) fn has_family_part(&self, id: Guid, face: Face) -> bool {
        self.placed_parts(id).is_some_and(|(parts, _)| parts.list.iter().any(|p| part_is(self, id, p, face)))
    }

    /// The line view `view` (none, a plan) sees part `face` of element `id`'s family as, or why it sees none.
    pub(crate) fn family_part_line(&self, view: Option<Guid>, id: Guid, face: Face) -> Result<Line, String> {
        let what = || format!("{} {}", self.cat(id), self.shown(id));
        let Some((parts, placed)) = self.placed_parts(id) else {
            return Err(format!("{} has no parts of a family to measure to", what()));
        };
        let part = parts.list.iter().find(|p| part_is(self, id, p, face));
        let part = part.ok_or_else(|| {
            format!(
                "{} has no such {} any more: its family doesn't have it, or it isn't a reference; measure to it again",
                what(),
                face.name()
            )
        })?;
        seen_as(&Seen::by(self, view), &placed, part)
            .ok_or_else(|| format!("{}'s {} isn't seen edge on in this view, so there is no line to measure to", what(), face.name()))
    }

    /// The lines view `view` (none, a plan) sees of element `id`'s family's parts, but those that are its own lines
    /// ([`Model::reference_lines`]): the planes, the strong ones first, then its solids' faces.
    pub fn family_part_lines(&self, view: Option<Guid>, id: impl Key) -> Vec<(Reference, Line)> {
        let id = self.guid(id);
        let Some((parts, placed)) = self.placed_parts(id) else { return Vec::new() };
        let seen = Seen::by(self, view);
        let component = matches!(self.elements.get(id), Some(Element::Component(_)));
        let own = |p: &Part| component && !matches!(p.face, Face::Solid(_));
        let lines = parts
            .list
            .iter()
            .filter(|p| !own(p))
            .filter_map(|p| Some((Reference::line(id, held(component, p.face)), seen_as(&seen, &placed, p)?)));
        lines.collect()
    }

    /// A component's own lines in view `view`: its family's reference planes seen edge on, its centre lines among them.
    pub(crate) fn component_plane_lines(&self, view: Option<Guid>, id: Guid) -> Vec<(Face, Line)> {
        let Some((parts, placed)) = self.placed_parts(id) else { return Vec::new() };
        let seen = Seen::by(self, view);
        let planes = parts.list.iter().filter(|p| !matches!(p.face, Face::Solid(_)));
        planes.filter_map(|p| Some((p.face, seen_as(&seen, &placed, p)?))).collect()
    }
}

/// What Tab steps through inside element `id`'s family at `p` in view `view` (none, a plan) for a dimension whose first line is
/// `first`: the parts within `near` and parallel to it, the nearest first and, as near, a plane named for its side, another
/// plane, then a face. Those on one line are one, and one on a line of the element's own is that one, so it isn't here.
pub fn picks(m: &Model, view: Option<Guid>, id: impl Key, p: P2, near: f64, first: Option<Line>) -> Vec<(Reference, Line)> {
    let id = m.guid(id);
    let on = |(a, b): Line, (c, d): Line| geom::parallel(a, b, c, d) && (c - a).cross((b - a).unit()).abs() <= SAME;
    let own: Vec<Line> = match view.filter(|v| crate::drawing_plane::section_plane(m, *v).is_some()) {
        Some(v) => crate::drawing_plane::references(m, v, id).into_iter().map(|(_, l)| l).collect(),
        None => m.reference_lines(id).into_iter().map(|(_, l)| l).collect(),
    };
    let rank = |r: &Reference| match r.face {
        Face::Named(_) => 0,
        Face::Plane(_) => 1,
        _ => 2,
    };
    let mut found: Vec<(f64, Reference, Line)> = m
        .family_part_lines(view, id)
        .into_iter()
        .filter(|(_, l)| first.is_none_or(|(a, b)| geom::parallel(a, b, l.0, l.1)) && !own.iter().any(|o| on(*o, *l)))
        .map(|(r, l)| (geom::dist_to_segment(p, l.0, l.1), r, l))
        .filter(|(d, ..)| *d <= near)
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(Reference, Line)> = Vec::new();
    for (_, r, l) in found {
        match out.iter_mut().find(|(_, x)| on(*x, l)) {
            Some(held) if rank(&r) < rank(&held.0) => *held = (r, l),
            Some(_) => {}
            None => out.push((r, l)),
        }
    }
    out
}

/// What kind of line a part is: a reference plane, a solid's side or end, or the edge of a cut in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Plane,
    Side,
    End,
    Cut,
}

/// What to call part `r` beside the pointer: its element's family and type, and the part's own name: a plane's, or for a
/// solid's face, the subcategory its form is drawn in, empty where it has none; and what kind of line it is, as two of a form's
/// may lie side by side.
pub fn label(m: &Model, r: &Reference) -> Option<(String, String, Kind)> {
    if !r.face.of_family() || r.link.is_some() {
        return None;
    }
    let (family, type_name) = m.elements.get(r.id)?.family()?;
    let f = m.families.get(family)?;
    let part = match r.face {
        Face::Solid(s) => f.forms.iter().find(|x| x.guid == s.form).and_then(|x| x.subcategory.clone()),
        Face::Plane(g) => f.planes.iter().find(|p| p.guid == g).map(|p| p.name.clone()),
        Face::Named(n) => f.planes.iter().find(|p| p.reference == n).map(|p| p.name.clone()),
        _ => None,
    };
    let of = if type_name.is_empty() || type_name == family { family.to_string() } else { format!("{family} {type_name}") };
    let kind = match r.face {
        Face::Solid(SolidFace { cut: Some(_), .. }) => Kind::Cut,
        Face::Solid(SolidFace { side: Side::Start | Side::End, .. }) => Kind::End,
        Face::Solid(_) => Kind::Side,
        _ => Kind::Plane,
    };
    Some((of, part.unwrap_or_default(), kind))
}

/// What a reference holds plane `face` by: a component's centre lines are its own; a door's and a window's own centre is its
/// opening's, so its family's middles go by their names.
fn held(component: bool, face: Face) -> Face {
    match face {
        Face::Centre if !component => Face::Named(crate::family::Reference::CenterFrontBack),
        Face::Across if !component => Face::Named(crate::family::Reference::CenterLeftRight),
        f => f,
    }
}

/// Whether `part` of element `id` is what a reference holds as `face`: a named plane by its GUID too, as a file from before
/// planes were held by name has it.
fn part_is(m: &Model, id: Guid, part: &Part, face: Face) -> bool {
    let component = matches!(m.elements.get(id), Some(Element::Component(_)));
    if held(component, part.face) == face {
        return true;
    }
    let (Face::Plane(g), Face::Named(name), Some(family)) = (face, part.face, m.elements.get(id).and_then(Element::family)) else {
        return false;
    };
    m.families.get(family.0).is_some_and(|f| f.planes.iter().any(|p| p.guid == g && p.reference == name))
}

/// The line `part` is seen as, placed. A plan sees a reference plane as far as it was drawn; a section and an elevation, as far
/// as the family's solids reach, since a plane is drawn with no height.
fn seen_as(seen: &Seen, placed: &Placed, part: &Part) -> Option<Line> {
    match part.drawn.filter(|_| seen.plan) {
        Some([a, b, up]) => {
            seen.line([a, b, up].into_iter().map(|p| placed.place(p))).map(|_| (seen.at(placed.place(a)), seen.at(placed.place(b))))
        }
        None => seen.line(part.points.iter().map(|p| placed.place(*p))),
    }
}
