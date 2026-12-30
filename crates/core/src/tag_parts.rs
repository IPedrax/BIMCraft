//! Material tags: a tag that names one layer of a wall, a floor, a ceiling or a roof, or the face its leader ends on, and says what the
//! material there does.
//!
//! Which material that is is worked out each time and never stored ([`Model::tagged_material`]). A layer's place comes from the same
//! solids the views cut ([`view3d::layered_with_at`]): a line through the leader's end, across the assembly as the view sees it, says how
//! far each layer goes along it.

use crate::geom::P2;
use crate::ids::{Changed, Guid, Id};
use crate::materials;
use crate::model::{Element, Layer, Model, Tag};
use crate::view3d;
use serde_json::Value;

/// The kind of a tag type for materials.
pub const KIND: &str = materials::CATEGORY;

/// What a material's name is called among its fields.
pub const NAME: &str = "Name";

/// How far off a layer a point may be and still be on it, mm.
const ON: f64 = 0.5;

/// How far off a layer a point may be and still mean it, where the view cuts what it is a layer of, mm on paper.
const REACH: f64 = 1.0;

/// Why a tag names the material it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    /// The layer it names is of it.
    Layer,
    /// The wall sweep or fascia it names is of it.
    Trim,
    /// The face it is on is painted with it.
    Paint,
    /// It is the outermost layer's on the side seen.
    Face,
    /// What it names is all of it.
    Whole,
}

impl From {
    pub fn name(self) -> &'static str {
        match self {
            From::Layer => "layer",
            From::Trim => "trim",
            From::Paint => "paint",
            From::Face => "face",
            From::Whole => "element",
        }
    }
}

/// How far a layer goes along a line across its element, from the point the line goes through.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Span {
    layer: usize,
    lo: f64,
    hi: f64,
}

/// An element's layers along a line across it in a view: the way it runs there, and each layer it passes through, in order along it.
#[derive(Clone, Debug, PartialEq)]
struct Across {
    way: P2,
    spans: Vec<Span>,
}

/// The phase view `view` shows, which a floor's layers are of; none, the project's last.
fn phase_in(m: &Model, view: Guid) -> Option<&str> {
    crate::graphics::graphics_of(m, view).and_then(|g| crate::graphics::phase_of(m, g))
}

/// The layers of what an element is built of in `phase` (none, the last): a floor's composition's then; none for one of no layers.
pub(crate) fn layers<'a>(m: &'a Model, e: &'a Element, phase: Option<&str>) -> std::borrow::Cow<'a, [Layer]> {
    match e {
        Element::Wall(w) => m.wall_layers_at(w, phase),
        Element::Floor(f) => m.floor_layers_at(f, phase),
        Element::Roof(r) => std::borrow::Cow::Borrowed(m.type_layers("roof", &r.type_name)),
        Element::Ceiling(c) => std::borrow::Cow::Borrowed(m.type_layers("ceiling", &c.type_name)),
        _ => std::borrow::Cow::Borrowed(&[]),
    }
}

/// Where the line from `o` along `d` goes through the closed shape of `tris`: in and out, by how far along it.
fn through(tris: &[[[f64; 3]; 3]], o: [f64; 3], d: [f64; 3]) -> Vec<(f64, f64)> {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let mut at: Vec<f64> = (tris.iter())
        .filter_map(|t| {
            let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
            let p = cross(d, e2);
            let det = dot(e1, p);
            if !det.is_finite() || det.abs() < 1e-9 {
                return None;
            }
            let s = sub(o, t[0]);
            let q = cross(s, e1);
            let (u, v) = (dot(s, p) / det, dot(d, q) / det);
            (u >= -1e-9 && v >= -1e-9 && u + v <= 1.0 + 1e-9).then(|| dot(e2, q) / det)
        })
        .filter(|t| t.is_finite())
        .collect();
    at.sort_by(f64::total_cmp);
    // Two triangles that share an edge the line goes through are one crossing.
    at.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    at.as_chunks::<2>().0.iter().map(|c| (c[0], c[1])).collect()
}

/// The layers of element `id` across it at point `p` of view `view` (a level or a view), as the view cuts it: none where it has no layers,
/// or the view doesn't cut across them there.
fn across(m: &Model, id: Id, view: Guid, p: P2) -> Option<Across> {
    let e = m.elements.get(id)?;
    let phase = phase_in(m, view);
    let of = layers(m, e, phase);
    if of.is_empty() || !p.0.is_finite() || !p.1.is_finite() {
        return None;
    }
    let (at, along, way) = if m.vertical_view(view) {
        let plane = crate::drawing_plane::DrawingPlane::of(m, view)?;
        let way = match e {
            // One that runs the way the view does shows its side, not its layers.
            Element::Wall(w) => {
                let axis = crate::walls::Axis::of(w);
                let q = plane.point(p);
                let (s, _) = axis.project(P2(q[0], q[1]));
                let side = axis.tangent(s).perp();
                let seen = plane.vector(P2(1.0, 0.0));
                if (side.0 * seen[0] + side.1 * seen[1]).abs() < 0.1 {
                    return None;
                }
                P2(1.0, 0.0)
            }
            _ => P2(0.0, 1.0),
        };
        (plane.point(p), plane.vector(way), way)
    } else {
        // In a plan only what stands up shows its layers.
        let Element::Wall(w) = e else { return None };
        let axis = crate::walls::Axis::of(w);
        let (s, _) = axis.project(p);
        let way = axis.tangent(s).perp();
        let (lo, hi) = (m.base_z(w), m.top_z(w));
        let cut = m.plan_level(view).map_or(lo, |l| m.elevation(l)) + m.view_range_of(view).cut;
        // Cut by the plan or not, its layers are those at that height, or the nearest it has.
        let z = if (lo..hi).contains(&cut) { cut } else { lo + (hi - lo) / 2.0 };
        ([p.0, p.1, z], [way.0, way.1, 0.0], way)
    };
    let mut spans: Vec<Span> = view3d::solids_of_at(m, id, phase)
        .into_iter()
        .flat_map(|s| view3d::layered_with_at(m, s, phase))
        .filter_map(|(s, k)| Some((s.triangles(), k.filter(|k| *k < of.len())?)))
        .flat_map(|(tris, layer)| through(&tris, at, along).into_iter().map(move |(lo, hi)| Span { layer, lo, hi }))
        .filter(|s| s.hi - s.lo > 1e-6)
        .collect();
    spans.sort_by(|a, b| a.lo.total_cmp(&b.lo));
    // Pieces of one layer that touch are one.
    let mut whole: Vec<Span> = Vec::new();
    for s in spans {
        match whole.last_mut() {
            Some(last) if last.layer == s.layer && s.lo <= last.hi + 1e-3 => last.hi = last.hi.max(s.hi),
            _ => whole.push(s),
        }
    }
    (!whole.is_empty()).then_some(Across { way, spans: whole })
}

/// The trim run along element `e`, each its GUID and its material's name (none, its element's look): a wall's sweeps, a roof's fascias.
fn trims<'a>(m: &'a Model, e: &'a Element) -> Vec<(Guid, &'a str)> {
    match e {
        Element::Wall(w) => w.sweeps.iter().map(|s| (s.guid, s.material.as_str())).collect(),
        Element::Roof(r) => {
            let of = |f: &'a crate::fascia::Fascia| m.types.fascia.get(&f.type_name).map_or("", |t| t.material.as_str());
            r.fascias.iter().map(|f| (f.guid, of(f))).collect()
        }
        _ => Vec::new(),
    }
}

/// The pieces of the trim of element `id` as it is built, each by the GUID of its trim.
fn trim_pieces(m: &Model, id: Id) -> Vec<(Guid, Vec<[view3d::P3; 3]>)> {
    match m.elements.get(id) {
        Some(Element::Wall(w)) if !w.sweeps.is_empty() => {
            let built = crate::walls::sweeps::built_each(m, id, Some(&*m.wall_index()));
            let of = |(i, pieces): (usize, Vec<crate::walls::sweeps::Built>)| {
                let guid = w.sweeps.get(i).map(|s| s.guid);
                pieces.into_iter().filter_map(move |b| Some((guid?, b.tris)))
            };
            built.into_iter().flat_map(of).collect()
        }
        Some(Element::Roof(r)) => (r.fascias.iter())
            .flat_map(|f| crate::fascia::mesh(m, r, f).unwrap_or_default().into_iter().map(|b| (f.guid, b.tris)))
            .collect(),
        _ => Vec::new(),
    }
}

/// Point `p` of view `view` in the model, and the way the view looks: down from where a plan cuts, or straight at an elevation.
fn sight(m: &Model, view: Guid, p: P2) -> Option<([f64; 3], [f64; 3])> {
    if !p.0.is_finite() || !p.1.is_finite() {
        return None;
    }
    if m.vertical_view(view) {
        let to = m.section_geometry(view)?.looking();
        return Some((crate::drawing_plane::DrawingPlane::of(m, view)?.point(p), [to.0, to.1, 0.0]));
    }
    let z = m.elevation(m.plan_level(view)?) + m.view_range_of(view).cut;
    Some(([p.0, p.1, z], [0.0, 0.0, -1.0]))
}

/// The trim of element `id` that view `view` shows at point `p`: the one it cuts there, else the first it looks at, before the element's
/// own body.
fn trim_at(m: &Model, id: Id, view: Guid, p: P2) -> Option<Guid> {
    let pieces = trim_pieces(m, id);
    if pieces.is_empty() {
        return None;
    }
    let (at, way) = sight(m, view, p)?;
    // How far along the way it looks something starts; what the view's own plane goes through starts at it.
    let starts = |tris: &[[view3d::P3; 3]]| through(tris, at, way).into_iter().filter(|(_, out)| *out > 0.0).map(|(into, _)| into.max(0.0));
    let (guid, first) = (pieces.iter())
        .filter_map(|(guid, tris)| Some((*guid, starts(tris).min_by(f64::total_cmp)?)))
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    let body = view3d::solids_of(m, id)
        .into_iter()
        .filter(|s| s.vis() & (crate::family::visibility::SWEEP | crate::family::visibility::FASCIA) == 0)
        .flat_map(|s| starts(&s.triangles()).min_by(f64::total_cmp))
        .min_by(f64::total_cmp);
    body.is_none_or(|b| first <= b + 1e-6).then_some(guid)
}

/// Whether vertical view `view` shows element `id` at `p`, or within `reach` of it; one with no solids is taken to be there.
fn in_sight(m: &Model, id: Id, view: Guid, p: P2, reach: f64) -> bool {
    let tris: Vec<_> = view3d::solids_of(m, id).into_iter().map(|s| s.triangles()).collect();
    let steps = [P2(0.0, 0.0), P2(reach, 0.0), P2(-reach, 0.0), P2(0.0, reach), P2(0.0, -reach)];
    tris.is_empty()
        || (steps.into_iter().filter_map(|step| sight(m, view, p + step)))
            .any(|(at, way)| tris.iter().any(|t| through(t, at, way).into_iter().any(|(_, out)| out > 0.0)))
}

/// Where the leader of a tag of trim `part` of element `id` ends for `at` in view `view`: there while the trim is, else in the middle of
/// the nearest of it, where the trim went.
fn trim_end(m: &Model, id: Id, part: Guid, view: Guid, at: P2) -> Option<P2> {
    let pieces = trim_pieces(m, id);
    let plane = if m.vertical_view(view) { Some(crate::drawing_plane::DrawingPlane::of(m, view)?) } else { None };
    let seen = |p: [f64; 3]| plane.map_or(P2(p[0], p[1]), |plane| plane.project(p));
    let mut near: Option<(f64, P2)> = None;
    for t in pieces.iter().filter(|(g, _)| *g == part).flat_map(|(_, tris)| tris) {
        let t = t.map(seen);
        if crate::geom::area(&t).abs() < 1e-6 {
            continue;
        }
        if crate::geom::contains(&t, at) {
            return Some(at);
        }
        let mid = (t[0] + t[1] + t[2]) * (1.0 / 3.0);
        let far = mid.dist(at);
        if far.is_finite() && near.is_none_or(|(d, _)| far < d) {
            near = Some((far, mid));
        }
    }
    near.map(|(_, p)| p)
}

/// Where the leader of a material tag ends, and the way its words go from there to be off what it names, and how far that is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct End {
    pub at: P2,
    /// The ways off the element across its layers; none for a face, which has no side to go to.
    pub off: Option<Off>,
}

/// The way to the nearer side of an element from a point in a layer of it, how far that is, and how far the other side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Off {
    pub way: P2,
    pub near: f64,
    pub other: f64,
}

impl Model {
    /// Whether tag `t` says a material's words rather than its host's.
    pub fn tags_material(&self, t: &Tag) -> bool {
        t.part.is_some() || self.tag_type(t).is_some_and(|ty| ty.of == KIND)
    }

    /// The part of element `id` at point `p` of plan, section or elevation `view` that has a material of its own: its trim there, or the
    /// layer the view cuts; none where the view cuts none.
    pub fn part_at(&self, id: Id, view: Guid, p: P2) -> Option<Guid> {
        trim_at(self, id, view, p).or_else(|| self.layer_at(id, view, p))
    }

    /// The layer of element `id` at point `p` of plan, section or elevation `view`; none where the view cuts none of its there.
    pub fn layer_at(&self, id: Id, view: Guid, p: P2) -> Option<Guid> {
        let found = across(self, id, view, p)?;
        let off = |s: &Span| s.lo.max(-s.hi).max(0.0);
        let near = found.spans.iter().filter(|s| off(s) <= ON).min_by(|a, b| off(a).total_cmp(&off(b)))?;
        layers(self, self.elements.get(id)?, phase_in(self, view)).get(near.layer).map(|l| l.guid)
    }

    /// The part a new `tag` of element `id` means at `at` of view `view` (none, wherever it is): what is there, or the nearest layer
    /// within [`REACH`]; none, the face the view sees, and only where it cuts none of its layers. With it the point its leader is to end
    /// at: `at`, or the nearest on what is cut. Or why there is nothing there.
    pub(crate) fn part_meant(&self, tag: &Tag, id: Id, view: Guid, at: Option<P2>) -> Result<(Option<Guid>, Option<P2>), String> {
        if let Some(part) = at.and_then(|at| self.part_at(id, view, at)) {
            return Ok((Some(part), at));
        }
        let of = self.elements.get(id).map_or(std::borrow::Cow::Borrowed(&[][..]), |e| layers(self, e, phase_in(self, view)));
        let reach = REACH * crate::graphics::scale_of(self, view);
        let mut cut = at.or_else(|| self.tag_anchor(tag)).and_then(|p| Some((p, across(self, id, view, p)?)));
        // Just past the end of what a section cuts (over a wall's top, off a floor's edge) is on it still.
        if let (None, Some(at)) = (&cut, at)
            && self.vertical_view(view)
            && !of.is_empty()
            && !in_sight(self, id, view, at, 0.0)
        {
            let ways = [P2(0.0, -1.0), P2(0.0, 1.0), P2(-1.0, 0.0), P2(1.0, 0.0)];
            let near = (1..=4).flat_map(|k| ways.map(|way| at + way * (reach * f64::from(k) / 4.0)));
            cut = near.into_iter().find_map(|p| Some((p, across(self, id, view, p)?)));
        }
        if let Some((there, found)) = cut {
            if at.is_none() {
                return Err(format!("element {id}: the view cuts its layers, so say which: `layer`, or `at` a point on it"));
            }
            let off = |s: &Span| s.lo.max(-s.hi).max(0.0);
            let near = found.spans.iter().min_by(|a, b| off(a).total_cmp(&off(b))).filter(|s| off(s) <= reach);
            let part = near.and_then(|s| of.get(s.layer)).map(|l| l.guid);
            return part
                .map(|part| (Some(part), at.map(|_| there)))
                .ok_or_else(|| format!("element {id} isn't there: give `at` a point on one of its layers, or its `layer`"));
        }
        // A wall stands across a plan: a face of it is never what is seen.
        if !self.vertical_view(view) && !of.is_empty() && matches!(self.elements.get(id), Some(Element::Wall(_))) {
            return Err(format!("element {id}: the plan cuts none of its layers there; give `at` a point on one, or its `layer`"));
        }
        if at.is_some_and(|at| self.vertical_view(view) && !in_sight(self, id, view, at, reach)) {
            return Err(format!("element {id} isn't there in this view: give `at` a point on it"));
        }
        Ok((None, at))
    }

    /// `tag`, a new one, naming what is at `at` of plan, section or elevation `shown`, or its host's layer `layer`: that layer or, where the
    /// view cuts none there, the face it sees. Or why there is nothing to name.
    pub fn material_tag(&self, tag: Tag, shown: Guid, at: Option<P2>, layer: Option<Guid>) -> Result<Tag, String> {
        let id = self.elements.id(tag.host).ok_or("what it names doesn't exist")?;
        let (part, at) = match layer {
            Some(layer) => (Some(layer), at),
            None => self.part_meant(&tag, id, shown, at)?,
        };
        let mut tag = Tag { part, ..tag };
        let anchor = self.tag_anchor(&tag).ok_or_else(|| format!("element {id} has no place in this view"))?;
        if let Some(at) = at {
            tag.leader_end = Some(at - anchor);
            // Its end goes with the layer's middle, so it is kept there, not where the click was.
            let end = self.tag_end(&tag, anchor) - anchor;
            tag.leader_end = Some(P2((end.0 * 1e3).round() / 1e3, (end.1 * 1e3).round() / 1e3));
        }
        if tag.type_name.is_none() && part.is_none() {
            return Err(format!("element {id}: the view cuts no layer there, and a tag of a face needs a type for materials (`tag_type`)"));
        }
        if self.tagged_trim(&tag).is_some_and(|material| material.trim().is_empty()) {
            return Err(format!(
                "element {id}: its trim there takes the look of what it runs along; give it a material of its own to name"
            ));
        }
        if self.tagged_material(&tag).is_none() {
            return Err(format!("element {id} has no material there to name"));
        }
        Ok(tag)
    }

    /// The phase tag `t` is read in: its view's.
    fn tag_phase(&self, t: &Tag) -> Option<&str> {
        phase_in(self, self.tag_view(t)?)
    }

    /// The layer tag `t` names, of its host's type as it is now; none when it names none, or one that is gone.
    pub fn tagged_layer(&self, t: &Tag) -> Option<Layer> {
        let part = t.part?;
        layers(self, self.elements.get(t.host)?, self.tag_phase(t)).iter().find(|l| l.guid == part).cloned()
    }

    /// The layer tag `t` names and how far through its host it is.
    pub(crate) fn placed_layer(&self, t: &Tag) -> Option<Placed> {
        placed(&layers(self, self.elements.get(t.host)?, self.tag_phase(t)), t.part?)
    }

    /// The part of element `id` that `said` is the id or the GUID of: a layer of it as view `view` shows it, or a trim's GUID.
    pub(crate) fn part_called(&self, id: Id, view: Option<Guid>, said: &Value) -> Result<Guid, String> {
        let e = self.elements.get(id).ok_or_else(|| format!("element {id} doesn't exist"))?;
        let of = layers(self, e, view.and_then(|v| phase_in(self, v)));
        let is = |g: Guid| said.as_str().is_some_and(|s| g.to_string() == s);
        (of.iter().find(|l| said.as_u64().is_some_and(|n| n as Id == l.id) || is(l.guid)).map(|l| l.guid))
            .or_else(|| trims(self, e).into_iter().map(|(g, _)| g).find(|g| is(*g)))
            .ok_or_else(|| {
                let there: Vec<String> = of.iter().map(|l| format!("{} ({})", l.id, l.material)).collect();
                format!("element {id} has no layer {said}; its layers are: {}", there.join(", "))
            })
    }

    /// The name of the material of the trim tag `t` names (none, the look of what it runs along); none when it names no trim there is.
    fn tagged_trim(&self, t: &Tag) -> Option<&str> {
        let part = t.part?;
        trims(self, self.elements.get(t.host)?).into_iter().find(|(g, _)| *g == part).map(|(_, material)| material)
    }

    /// Whether tag `t` names a layer or a trim its host no longer has.
    pub fn tag_lost_part(&self, t: &Tag) -> bool {
        t.part.is_some() && self.tagged_layer(t).is_none() && self.tagged_trim(t).is_none()
    }

    /// The material tag `t` names and why: its layer's; else, on a face, the paint there, the outermost layer's on the side its view sees, or
    /// what all of its element is made of. None where nothing says, and for a tag of a layer that is gone.
    pub fn tagged_material(&self, t: &Tag) -> Option<(String, From)> {
        let said = |name: &str, from: From| (!name.trim().is_empty()).then(|| (name.to_string(), from));
        if t.part.is_some() {
            return match self.tagged_layer(t) {
                Some(l) => said(&l.material, From::Layer),
                None => said(self.tagged_trim(t)?, From::Trim),
            };
        }
        let e = self.elements.get(t.host)?;
        let face = self.face_seen(t, e);
        let paint = e.params().and_then(|p| p.get(crate::paint::KEY)).and_then(Value::as_object);
        if let Some(name) = paint.and_then(|p| p.get(face.unwrap_or("all"))).and_then(Value::as_str) {
            return said(name, From::Paint);
        }
        let of = layers(self, e, self.tag_phase(t));
        let outermost = match face {
            Some("interior" | "bottom") => of.last(),
            _ => of.first(),
        };
        match outermost {
            Some(l) => said(&l.material, From::Face),
            None => said(crate::schedule::material_of(self, t.host)?.as_str(), From::Whole),
        }
    }

    /// The face of `e` that the view of tag `t` shows; none for one whose paint is all over it.
    fn face_seen(&self, t: &Tag, e: &Element) -> Option<&'static str> {
        let vertical = t.view.filter(|v| self.vertical_view(*v));
        match e {
            Element::Wall(w) => {
                let axis = crate::walls::Axis::of(w);
                let out = axis.tangent(axis.length() / 2.0).perp();
                let looking = vertical.and_then(|v| self.section_geometry(v)).map(|s| s.looking());
                Some(match looking {
                    // Exterior is the side to the left of its line: seen when the view looks the other way.
                    Some(to) if to.dot(out) > 0.0 => "interior",
                    _ => "exterior",
                })
            }
            Element::Ceiling(_) => Some("bottom"),
            Element::Floor(_) | Element::Roof(_) | Element::Toposolid(_) => Some("top"),
            _ => None,
        }
    }

    /// Field `name` of material `material` as a tag says it; none where it has no value.
    pub fn material_field(&self, material: &str, name: &str) -> Option<String> {
        if name == NAME {
            return Some(material.to_string()).filter(|n| !n.trim().is_empty());
        }
        let held = materials::value(self, material, name)?;
        let kind = materials::built_in(name).or_else(|| self.parameters.get(name).map(|p| p.kind))?;
        Some(crate::schedule::shown_to(self.units, self.decimals, crate::schedule::held(kind), held)).filter(|v| !v.trim().is_empty())
    }

    /// Where material tag `t`'s leader ends: in the middle of its layer, `leader_end` from the point it names, whatever the thickness of
    /// the layer or its place in the element; the point itself on a face, or where the view no longer cuts its layer there.
    pub(crate) fn find_material_end(&self, t: &Tag) -> Option<End> {
        let anchor = self.tag_anchor(t)?;
        let at = anchor + t.leader_end.unwrap_or(P2(0.0, 0.0));
        let id = self.elements.id(t.host)?;
        if let Some(part) = t.part.filter(|_| self.tagged_trim(t).is_some()) {
            return Some(End { at: trim_end(self, id, part, self.tag_view(t)?, at).unwrap_or(at), off: None });
        }
        let place = t.part.and_then(|part| {
            let of = layers(self, self.elements.get(id)?, self.tag_phase(t));
            let k = of.iter().position(|l| l.guid == part)?;
            let found = across(self, id, self.tag_view(t)?, at)?;
            let off = |s: &Span| s.lo.max(-s.hi).max(0.0);
            let span = found.spans.iter().filter(|s| s.layer == k).min_by(|a, b| off(a).total_cmp(&off(b)))?;
            let mid = (span.lo + span.hi) / 2.0;
            let (lo, hi) = (found.spans.first()?.lo, found.spans.iter().map(|s| s.hi).fold(f64::NEG_INFINITY, f64::max));
            let (up, down) = (hi - mid, mid - lo);
            let off = if up <= down + 1e-6 {
                Off { way: found.way, near: up, other: down }
            } else {
                Off { way: found.way * -1.0, near: down, other: up }
            };
            Some(End { at: at + found.way * mid, off: Some(off) })
        });
        Some(place.unwrap_or(End { at, off: None }))
    }
}

/// A layer and how far through its assembly it is, 0 for the first and 1 for the last.
pub(crate) type Placed = (Layer, f64);

fn how_far(k: usize, of: usize) -> f64 {
    if of < 2 { 0.0 } else { k as f64 / (of - 1) as f64 }
}

/// The layer `part` of `of`, and how far through it is.
fn placed(of: &[Layer], part: Guid) -> Option<Placed> {
    let k = of.iter().position(|l| l.guid == part)?;
    Some((of.get(k)?.clone(), how_far(k, of.len())))
}

/// The layer of `now` that was `layer`, by what it is: the same function and material (of two, the one as far through); the only one of its
/// material; the only one of its function.
fn same((layer, far): &Placed, now: &[Layer]) -> Option<Guid> {
    let one = |is: &dyn Fn(&Layer) -> bool| {
        let mut like = now.iter().filter(|l| is(l));
        like.next().filter(|_| like.next().is_none()).map(|l| l.guid)
    };
    let alike = now.iter().enumerate().filter(|(_, l)| l.function == layer.function && l.material == layer.material);
    let off = |k: usize| (how_far(k, now.len()) - far).abs();
    (alike.min_by(|a, b| off(a.0).total_cmp(&off(b.0))).map(|(_, l)| l.guid))
        .or_else(|| one(&|l| l.material == layer.material && !l.material.trim().is_empty()))
        .or_else(|| one(&|l| l.function == layer.function))
}

/// The layer of element `id`, as view `view` shows it, that is the same as `layer`, of another's type ([`same`]).
pub(crate) fn layer_like(m: &Model, id: Id, view: Option<Guid>, layer: &Placed) -> Option<Guid> {
    let now = layers(m, m.elements.get(id)?, view.and_then(|v| phase_in(m, v)));
    now.iter().find(|l| l.guid == layer.0.guid).map(|l| l.guid).or_else(|| same(layer, &now))
}

/// A tag whose words the command changed by giving it another layer to name, and what it says now; none, nothing: its layer is gone.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Named {
    pub tag: Id,
    pub now: Option<String>,
}

/// After a command: a tag that has another host now, or whose host is of another type or lost its layer, names the layer that is the same there, or
/// keeps the one it had, which is not there to name (`Model::tag_lost_part`). Those that say another material now, or none.
pub(crate) fn keep(s: &mut crate::engine::Session, before: &Model) -> Vec<Named> {
    let m = &s.model;
    let retyped = !before.types.identity().is_of(&m.types);
    let tags: Vec<Id> = match m.changed_since(before) {
        Changed::Ids(ids) if !retyped => {
            let lookup = m.lookup();
            let on = |id: &Id| m.elements.guid(*id).into_iter().flat_map(|g| lookup.referrers(&g).collect::<Vec<_>>()).collect::<Vec<_>>();
            let hosts = ids.iter().filter(|id| m.elements.get(**id).is_some_and(|e| !layers(m, e, None).is_empty())).flat_map(on);
            let own = ids.iter().copied().filter(|id| matches!(m.elements.get(*id), Some(Element::Tag(t)) if t.part.is_some()));
            hosts.chain(own).collect::<std::collections::BTreeSet<Id>>().into_iter().collect()
        }
        _ => m.elements.iter().filter(|(_, e)| matches!(e, Element::Tag(t) if t.part.is_some())).map(|(id, _)| *id).collect(),
    };
    let mut moved: Vec<(Id, Option<Guid>, Named)> = Vec::new();
    for id in tags {
        let Some(Element::Tag(t)) = m.elements.get(id) else { continue };
        if !m.tag_lost_part(t) {
            continue;
        }
        // As it was: on what it named then.
        let Some(Element::Tag(old)) = before.elements.get(id) else { continue };
        if old.part == t.part && before.tagged_trim(old).is_some() {
            moved.push((id, None, Named { tag: id, now: None }));
            continue;
        }
        // One lost already stays so, unless its layer comes back.
        let Some(was) = before.elements.get(old.host).and_then(|e| placed(&layers(before, e, before.tag_phase(old)), t.part?)) else {
            continue;
        };
        let now = m.elements.get(t.host).map_or(std::borrow::Cow::Borrowed(&[][..]), |e| layers(m, e, m.tag_phase(t)));
        let to = same(&was, &now);
        let says = to.and_then(|g| now.iter().find(|l| l.guid == g)).map(|l| l.material.clone());
        if to.is_none() || says.as_ref() != Some(&was.0.material) {
            moved.push((id, to, Named { tag: id, now: says }));
        } else {
            moved.push((id, to, Named { tag: 0, now: None }));
        }
    }
    let mut named = Vec::new();
    if moved.is_empty() {
        return named;
    }
    let m = s.model_mut();
    for (id, to, said) in moved {
        if let (Some(to), Some(Element::Tag(t))) = (to, m.elements.get_mut(id)) {
            t.part = Some(to);
        }
        if said.tag != 0 {
            named.push(said);
        }
    }
    named
}

/// `v`, the reply of a command, naming the material tags that say something else now: `now_names`, with nothing for one whose layer is gone.
pub(crate) fn say(mut v: Value, named: &[Named]) -> Value {
    if let (false, Some(o)) = (named.is_empty(), v.as_object_mut()) {
        let each = named.iter().map(|n| serde_json::json!({"tag": n.tag, "material": n.now})).collect();
        o.insert("now_names".into(), Value::Array(each));
    }
    v
}
