//! Elements that overlap cut each other by what they are made of ([`crate::priority`]): where the skins of two of them (a
//! compound one's layers, the whole of any other) fill the same place, the stronger keeps it and the weaker is cut round it.
//!
//! What an element is cut with is what every stronger skin near it fills *before* anything here cuts that one: its own solids,
//! less its openings, its shafts and what Join Geometry cuts of it. So nothing recurses, no order of work matters, and each
//! place has one owner, the strongest of the skins that fill it: a skin cut out of another's place there is weaker than it,
//! and so than the owner. Every view that draws an element's solids draws them cut so: the 3D view, sections, elevations and
//! what a section box cuts. See `docs/areas/material-priorities.md`.

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, hash_map::DefaultHasher};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use super::mend::{Planes, mended};
use super::{
    MeshDetails, P3, Solid, Tri, cross, curve_tag, curves_of, dot, facets, layered_with_omitting, mul, shared_faces, sub, tri_box, unit,
};
use crate::family::visibility;
use crate::geom::{self, P2};
use crate::ids::Guid;
use crate::model::{Element, Id, Layer, Model};
use crate::priority;
use crate::walls::{self, run_on::RunOn};

/// Two skins that share less than this along any axis only touch, mm.
const TOUCHES: f64 = 0.01;
/// The most triangles times faces looked at to set one solid's corners on another's; more are cut as they are.
const MOST_SETTLED: usize = 20_000_000;
/// The side of a tile of the plan the elements that take part are kept by, mm.
const TILE: f64 = 5_000.0;
/// An element over more tiles than this is looked at from everywhere.
const MAX_TILES: i64 = 4_096;
/// The most triangles of skins kept with a model.
pub(crate) const KEPT_TRIANGLES: usize = 3_000_000;

/// How strong a skin is: its material's priority, then its element's kind, then its GUID, the lower the stronger. No two
/// elements' are the same, so of two skins that overlap one always gives way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Rank(u16, u8, Reverse<Guid>);

/// One skin of an element, before another's cuts it.
#[derive(Debug, PartialEq)]
pub(crate) struct Skin {
    pub(crate) layer: Option<usize>,
    pub(crate) rank: Rank,
    pub(crate) tris: Vec<[P3; 3]>,
    /// Its triangles' curved surfaces, numbered from 1; 0, a flat one's.
    curves: Vec<u32>,
    lo: P3,
    hi: P3,
}

impl Skin {
    fn reaches(&self, (lo, hi): (P3, P3)) -> bool {
        (0..3).all(|c| self.lo[c] + TOUCHES < hi[c] && lo[c] + TOUCHES < self.hi[c])
    }
}

/// Which kind element `e` is where materials are as strong: the higher keeps the place. None for one that takes no part.
pub(crate) fn kind(m: &Model, id: Id, e: &Element) -> Option<u8> {
    let kind = match e {
        Element::Wall(w) => (w.panel_of.is_none() && crate::curtain::pattern(m, w).is_none()).then_some(3)?,
        Element::Column(_) | Element::StructuralColumn(_) => 7,
        Element::Beam(_) => 6,
        Element::Footing(_) | Element::StripFooting(_) => 5,
        Element::Floor(_) => 4,
        Element::Roof(_) => 2,
        Element::Ceiling(_) => 1,
        _ => return None,
    };
    // Drawn as another program drew it, it is whole.
    (e.imported().is_none() || crate::imported::live(m, id).is_none()).then_some(kind)
}

/// The layers of `e` in `phase`: none where it is of one material, or of none. A structural
/// column's or a beam's are its finish layers, side by side in side order, gathered from its
/// snapshot, so they are owned; a type's are borrowed.
pub(crate) fn layers<'a>(m: &'a Model, e: &'a Element, phase: Option<&str>) -> Cow<'a, [Layer]> {
    match e {
        Element::Wall(w) => m.wall_layers_at(w, phase),
        Element::Floor(f) => m.floor_layers_at(f, phase),
        Element::Roof(r) => Cow::Borrowed(m.type_layers("roof", &r.type_name)),
        Element::Ceiling(c) => m.ceiling_layers_at(c, phase),
        Element::Column(_) | Element::StructuralColumn(_) | Element::Beam(_) => Cow::Owned(m.member_layers_flat(e, phase)),
        _ => Cow::Borrowed(&[]),
    }
}

/// What skin `layer` of `e` is made of: empty, it doesn't say.
pub(crate) fn material<'a>(m: &'a Model, e: &'a Element, layer: Option<usize>, phase: Option<&str>) -> Cow<'a, str> {
    match layer {
        Some(k) => match layers(m, e, phase) {
            Cow::Borrowed(ls) => Cow::Borrowed(ls.get(k).map_or("", |l| l.material.as_str())),
            Cow::Owned(ls) => Cow::Owned(ls.into_iter().nth(k).map_or_else(String::new, |l| l.material)),
        },
        None => Cow::Borrowed(priority::whole(m, e).unwrap_or_default()),
    }
}

/// How strong skin `layer` of element `id` is; none for an element that takes no part.
pub(crate) fn rank(m: &Model, id: Id, e: &Element, layer: Option<usize>, phase: Option<&str>) -> Option<Rank> {
    Some(Rank(strength(m, id, e, layer, phase)?, kind(m, id, e)?, Reverse(m.guid(id))))
}

/// What the material of skin `layer` of element `id` counts as; none for an element that takes no part.
pub(crate) fn strength(m: &Model, id: Id, e: &Element, layer: Option<usize>, phase: Option<&str>) -> Option<u16> {
    let kind = kind(m, id, e)?;
    let of = material(m, e, layer, phase);
    // Only the whole of a carrying element, its core, is strong for saying no material: a finish
    // layer that says none is unset, as any other layer is, and never inherits the core's 900.
    Some(if layer.is_none() && of.is_empty() && kind >= 5 { priority::CARRIES } else { priority::of(m, &of) })
}

/// Whether Join Geometry has a say between `a` and `b`: theirs is what it says, whatever they are made of.
pub(crate) fn joined_by_hand(m: &Model, a: Id, b: Id) -> bool {
    let by = |x: Id, y: Id| m.elements.get(x).is_some_and(|e| e.joined_by().contains(&m.guid(y)));
    by(a, b) || by(b, a)
}

/// Whether solid `s` of an element is one of its skins: not a wall's sweep, nor a roof's fascia or gutter, which stand out
/// from it whole.
fn is_skin(s: &Solid) -> bool {
    s.vis() & visibility::SWEEP == 0
}

/// Where the elements that take part are: a box round each, never smaller than what it fills, by tile of the plan.
#[derive(Default)]
pub(crate) struct Near {
    boxes: Vec<(Id, [P3; 2])>,
    tiles: HashMap<(i64, i64), Vec<usize>>,
    /// Those over too many tiles, or of no box.
    wide: Vec<usize>,
}

impl Near {
    pub(crate) fn of(m: &Model) -> Near {
        let mut out = Near::default();
        for (&id, e) in m.elements.iter() {
            if kind(m, id, e).is_none() {
                continue;
            }
            let at = out.boxes.len();
            let b = reach(m, e);
            out.boxes.push((id, b));
            match tiles(&b) {
                Some([x0, y0, x1, y1]) => {
                    for cell in (x0..=x1).flat_map(|x| (y0..=y1).map(move |y| (x, y))) {
                        out.tiles.entry(cell).or_default().push(at);
                    }
                }
                None => out.wide.push(at),
            }
        }
        out
    }

    /// The elements whose boxes reach into `lo` to `hi`, in the order of their ids.
    fn touching(&self, (lo, hi): (P3, P3)) -> BTreeSet<Id> {
        let meets = |at: &usize| {
            let (id, [a, b]) = self.boxes.get(*at)?;
            (0..3).all(|c| a[c] < hi[c] && lo[c] < b[c]).then_some(*id)
        };
        match tiles(&[lo, hi]) {
            Some([x0, y0, x1, y1]) => {
                let near = (x0..=x1).flat_map(|x| (y0..=y1).map(move |y| (x, y))).filter_map(|c| self.tiles.get(&c)).flatten();
                near.chain(&self.wide).filter_map(meets).collect()
            }
            None => (0..self.boxes.len()).collect::<Vec<_>>().iter().filter_map(meets).collect(),
        }
    }
}

/// The tiles a box is over; none where it has no such number of them.
fn tiles([lo, hi]: &[P3; 2]) -> Option<[i64; 4]> {
    let t = |v: f64| (v.is_finite() && v.abs() < 1e12).then(|| (v / TILE).floor() as i64);
    let [x0, y0, x1, y1] = [t(lo[0])?, t(lo[1])?, t(hi[0])?, t(hi[1])?];
    ((x1 - x0 + 1).checked_mul(y1 - y0 + 1)? <= MAX_TILES).then_some([x0, y0, x1, y1])
}

const NOWHERE: [P3; 2] = [[f64::NEG_INFINITY; 3], [f64::INFINITY; 3]];

/// A box round what `e` may fill, before anything is made of it: as high as there is where its heights take working out.
pub(crate) fn reach(m: &Model, e: &Element) -> [P3; 2] {
    let tall = |[x0, y0, x1, y1]: [f64; 4], z: Option<(f64, f64)>| {
        let (z0, z1) = z.unwrap_or((f64::NEG_INFINITY, f64::INFINITY));
        [[x0, y0, z0 - 1.0], [x1, y1, z1 + 1.0]]
    };
    let grown = |[x0, y0, x1, y1]: [f64; 4], by: f64| [x0 - by, y0 - by, x1 + by, y1 + by];
    let ring = |r: &[P2]| geom::ring_box(r, 1.0);
    let thick = |layers: &[Layer], or: Option<f64>| or.unwrap_or(0.0).max(layers.iter().map(|l| l.thickness).sum()) + 1.0;
    let b = match e {
        _ if m.is_shaped(e) => {
            let finish = m.member_sides(e).iter().map(|side| m.member_max_side_thickness(e, *side)).fold(0.0, f64::max);
            m.member_corners(e, finish + 1.0).into_iter().fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |[lo, hi], p| {
                [std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k]))]
            })
        }
        // Its ends may run on into the walls they join, as far as those are thick.
        Element::Wall(w) if w.slant == 0.0 => {
            let widest = m.types.wall.values().map(|t| t.thickness).filter(|t| t.is_finite()).fold(0.0, f64::max);
            let plain = w.attach_top.is_none() && w.attach_base.is_none() && w.profile.is_empty();
            tall(grown(crate::derived::axis_box(w), 4.0 * widest + 10.0), plain.then(|| walls::heights(m, w)))
        }
        Element::Floor(f) => {
            let t = thick(&m.floor_layers_at(f, None), m.types.floor.get(&f.type_name).map(|t| t.thickness));
            let level = f.slope == 0.0 && f.arrow.is_none() && f.shape == Default::default() && f.compositions.is_empty();
            let z = m.elevation(f.level) + f.offset;
            tall(ring(&f.boundary), level.then_some((z - t, z + t)))
        }
        Element::Ceiling(c) => {
            let t = thick(&m.ceiling_layers_at(c, None), Some(m.ceiling_thickness(c)));
            // A sloped one's top is over its highest underside by its thickness along the slope.
            let (lo, hi) = m.ceiling_heights(c);
            let steep = c.slopes.iter().map(|s| s.to_radians().tan().abs()).fold(0.0, f64::max);
            tall(ring(&c.boundary), Some((lo - t, hi + t * steep.hypot(1.0))))
        }
        Element::Column(c) | Element::StructuralColumn(c) | Element::Footing(c) => {
            let plain = c.attach_top.is_none() && c.attach_base.is_none();
            // Round its finish at its thickest, in whichever phase that is.
            let grow = crate::model::MemberSide::COLUMN.iter().map(|side| m.member_max_side_thickness(e, *side)).fold(0.0, f64::max);
            tall(grown(ring(&m.column_max_finished_outline(e)), grow), plain.then(|| m.column_span(e)))
        }
        _ => match (m.run_geom(e), e.run()) {
            (Some(g), Some(r)) => {
                let finish = crate::model::MemberSide::BEAM.iter().map(|side| m.member_max_side_thickness(e, *side)).fold(0.0, f64::max);
                let by = g.width.abs() + g.depth.abs() + r.start_extension.abs() + r.end_extension.abs() + finish + 1.0;
                let by = 2.0 * by;
                let (a, b) = (g.a, g.b);
                [std::array::from_fn(|c| a[c].min(b[c]) - by), std::array::from_fn(|c| a[c].max(b[c]) + by)]
            }
            _ => NOWHERE,
        },
    };
    if b.iter().flatten().any(|v| v.is_nan()) { NOWHERE } else { b }
}

/// The view an element's solids are of: what its phase leaves out, the shafts that don't cut in it, and that phase.
pub(crate) type In<'a> = (Option<&'a walls::Index>, Option<&'a BTreeSet<Id>>, Option<&'a str>);

/// What a view is known by among the skins kept: 0, the model whole.
fn view_key((index, shafts, phase): In) -> u64 {
    let left_out = index.map(walls::Index::omitted).filter(|ids| !ids.is_empty());
    let shafts = shafts.filter(|ids| !ids.is_empty());
    if left_out.is_none() && shafts.is_none() && phase.is_none() {
        return 0;
    }
    let mut h = DefaultHasher::new();
    (left_out, shafts, phase).hash(&mut h);
    h.finish().max(1)
}

/// Element `id`'s skins as `view` has them, kept with the model.
pub(crate) fn skins(m: &Model, id: Id, e: &Element, view: In) -> Arc<Vec<Skin>> {
    m.derived.skins(m, (id, view_key(view)), || made(m, id, e, view))
}

fn made(m: &Model, id: Id, e: &Element, view: In) -> Vec<Skin> {
    let (index, shafts, phase) = view;
    let mut components = crate::component_geometry::Components::new(m);
    let own = super::unwoven(m, &[(id, e)], index, &mut components, (shafts, phase, &super::Finer::new()), None);
    let ends = RunOn::of(m, id, index);
    let mut out = Vec::new();
    for s in own.into_iter().filter(is_skin) {
        // A framed wall fills its structure layer whole: its members stand in it.
        if visibility::framing(s.vis()) == Some(true) {
            continue;
        }
        let layers = layers(m, e, phase);
        for (s, layer) in layered_with_omitting(m, s, shafts, phase) {
            if layer.and_then(|k| layers.get(k)).is_some_and(|l| l.demolished) {
                continue;
            }
            let Some(rank) = rank(m, id, e, layer, phase) else { continue };
            let s = m.wall(id).and_then(|w| ends.piece(m, w, &s, rank.0)).unwrap_or(s);
            let tris: Vec<[P3; 3]> = surface(&s).into_iter().map(|t| t.p).collect();
            if tris.is_empty() || !tris.iter().flatten().flatten().all(|v| v.is_finite()) {
                continue;
            }
            let (lo, hi) = tri_box(&tris);
            let curves = facets(&tris).0.into_iter().map(|k| k.map_or(0, |k| (k as u32).saturating_add(1))).collect();
            out.push(Skin { layer, rank, tris, curves, lo, hi });
        }
    }
    out
}

/// The triangles of `s` as cutting takes them, a closed surface: a wall's layer trimmed at a corner may have an edge that runs out
/// and straight back, whose two sides, face to face, would be taken for the inside of what they stand on.
fn surface(s: &Solid) -> Vec<Tri> {
    let mut out = Vec::new();
    match s {
        Solid::Prism { ring, .. } if let Some(rings) = geom::without_fins(ring) => {
            for part in rings {
                let mut s = s.clone();
                if let Solid::Prism { ring, .. } = &mut s {
                    *ring = part;
                }
                s.tris(&mut out);
            }
        }
        _ => s.tris(&mut out),
    }
    out
}

/// The skins that may cut element `id`'s in the box from `lo` to `hi`, the strongest first: those of every element near it but
/// one Join Geometry has a say over, one that never stands with it (taken down before it is made, or of another option), and what
/// `view` leaves out.
pub(crate) fn cutters(m: &Model, id: Id, bounds: (P3, P3), view: In) -> Vec<(Id, Arc<Vec<Skin>>)> {
    let near = m.derived.near(m);
    let own = m.elements.get(id).filter(|_| crate::phasing::any(m));
    let together = |o: Id| own.is_none_or(|e| m.elements.get(o).is_some_and(|o| crate::phasing::stand_together(m, e, o)));
    near.touching(bounds)
        .into_iter()
        .filter(|o| *o != id && !view.0.is_some_and(|index| index.omits(*o)) && !joined_by_hand(m, id, *o) && together(*o))
        .filter_map(|o| Some((o, skins(m, o, m.elements.get(o)?, view))))
        .collect()
}

/// What each layer of an element (none, the whole of one of no layers) gains and loses, mm³, where elements cut each other by
/// material. A layer nothing changes isn't in it.
pub(crate) type Changes = BTreeMap<Option<usize>, f64>;

/// What element `id`'s layers gain by running on at a join and lose to what is stronger, in the model whole. Added to what a layer
/// comes to by itself it is what stands: an element nothing overlaps keeps its own number, to the last digit.
pub(crate) fn changes(m: &Model, id: Id) -> Arc<Changes> {
    if !m.material_priorities {
        return Arc::default();
    }
    m.derived.changes(m, id, || {
        let Some(e) = m.elements.get(id).filter(|e| kind(m, id, e).is_some()) else { return Changes::new() };
        let view = (None, None, None);
        let mut components = crate::component_geometry::Components::new(m);
        let own = super::unwoven(m, &[(id, e)], None, &mut components, (None, None, &super::Finer::new()), None);
        let mut out = Changes::new();
        for (solids, sign) in [(woven(m, id, e, own.clone(), view), 1.0), (own, -1.0)] {
            // A framed wall's members stand in its structure layer, which is counted whole.
            for s in solids.into_iter().filter(|s| is_skin(s) && visibility::framing(s.vis()) != Some(true)) {
                for (s, layer) in layered_with_omitting(m, s, None, None) {
                    let mut made = Vec::new();
                    s.tris(&mut made);
                    let tris: Vec<[P3; 3]> = made.into_iter().map(|t| t.p).collect();
                    *out.entry(layer).or_default() += sign * super::mesh_volume(&tris);
                }
            }
        }
        // Less than a cubic centimetre is what cutting and measuring rounds.
        out.retain(|_, v| v.is_finite() && v.abs() > 1e3);
        out
    })
}

/// Element `id`'s `solids`, each skin of it less what stronger skins of other elements fill: where none reaches it, as they
/// were; else each layer a piece of its own, which says which it is ([`MeshDetails::Skin`]).
pub(super) fn woven(m: &Model, id: Id, e: &Element, solids: Vec<Solid>, view: In) -> Vec<Solid> {
    if !m.material_priorities || kind(m, id, e).is_none() {
        return solids;
    }
    let (index, shafts, phase) = view;
    let ends = RunOn::of(m, id, index);
    // As far out as its layers may run on.
    let more = ends.reach();
    let around = |s: &Solid| {
        let (lo, hi) = s.corners().iter().fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(lo, hi): (P3, P3), p| {
            (std::array::from_fn(|c| lo[c].min(p[c])), std::array::from_fn(|c| hi[c].max(p[c])))
        });
        ([lo[0] - more, lo[1] - more, lo[2]], [hi[0] + more, hi[1] + more, hi[2]])
    };
    let boxes: Vec<(P3, P3)> = solids.iter().map(around).collect();
    let all = solids
        .iter()
        .zip(&boxes)
        .filter(|(s, _)| is_skin(s))
        .fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(lo, hi): (P3, P3), (_, (a, b))| {
            (std::array::from_fn(|c| lo[c].min(a[c])), std::array::from_fn(|c| hi[c].max(b[c])))
        });
    let found = cutters(m, id, all, view);
    // The strongest first: what they fill is most of what is taken, and the order is the same whatever was asked before.
    let mut stronger: Vec<&Skin> = found.iter().flat_map(|(_, skins)| skins.iter()).filter(|s| s.reaches(all)).collect();
    stronger.sort_by(|a, b| b.rank.cmp(&a.rank).then(a.layer.cmp(&b.layer)));
    if stronger.is_empty() && ends.is_empty() {
        return solids;
    }
    let straight = m.wall(id).is_some_and(|w| w.arc == 0.0);
    let mut meter = crate::csg::Meter::default();
    let mut out = Vec::new();
    let mut any = false;
    for (solid, bounds) in solids.iter().zip(&boxes) {
        if !is_skin(solid) || (ends.is_empty() && !stronger.iter().any(|s| s.reaches(*bounds))) {
            // One that is a layer already says so in its bits; the rest are split as they always are.
            out.push(solid.clone());
            continue;
        }
        let Some(pieces) = cut(m, (id, e), solid, &stronger, (shafts, phase), (straight, &ends), &mut meter) else {
            // Too much to cut: the element whole, as it is drawn without priorities.
            return solids;
        };
        match pieces {
            Some(pieces) => {
                any = true;
                out.extend(pieces);
            }
            None => out.push(solid.clone()),
        }
    }
    if any { out } else { solids }
}

/// `solid` of element `id` by its layers, each with its `ends` where they run on to and less the `stronger` skins that reach it:
/// `Some(None)` where nothing of it changes, none where cutting it is too much.
#[allow(clippy::type_complexity)]
fn cut(
    m: &Model,
    (id, e): (Id, &Element),
    solid: &Solid,
    stronger: &[&Skin],
    (shafts, phase): (Option<&BTreeSet<Id>>, Option<&str>),
    (straight, ends): (bool, &RunOn),
    meter: &mut crate::csg::Meter,
) -> Option<Option<Vec<Solid>>> {
    let mut out = Vec::new();
    let mut any = false;
    for (piece, layer) in layered_with_omitting(m, solid.clone(), shafts, phase) {
        let own = rank(m, id, e, layer, phase)?;
        let ran_on = m.wall(id).and_then(|w| ends.piece(m, w, &piece, own.0));
        any |= ran_on.is_some();
        let piece = ran_on.unwrap_or(piece);
        let lofted = matches!(&piece, Solid::Mesh { shared: true, round: true, .. });
        let (color, tex, vis, part) = match &piece {
            Solid::Box { color, tex, .. } | Solid::Slab { color, tex, .. } => (*color, *tex, 0, 0),
            Solid::Prism { color, tex, vis, part, .. } | Solid::Mesh { color, tex, vis, part, .. } => (*color, *tex, *vis, *part),
        };
        let bent = match &piece {
            Solid::Prism { curve, .. } => curve.is_some(),
            Solid::Mesh { details, .. } => !curves_of(details.as_deref()).is_empty(),
            _ => false,
        };
        let made = surface(&piece);
        let mut tags: Vec<u32> = if bent { made.iter().map(|t| curve_tag(t.curve)).collect() } else { Vec::new() };
        let mut tris: Vec<[P3; 3]> = made.into_iter().map(|t| t.p).collect();
        let bounds = tri_box(&tris);
        // Through the cuts each triangle carries the number of its face's plane, so that the faces can be made again whole.
        let mut planes = Planes::default();
        let mut faces: Vec<u32> =
            tris.iter().enumerate().map(|(i, t)| planes.of(t, tags.get(i).copied().unwrap_or_default(), false)).collect();
        // A cutter's curved surfaces are numbered past those the piece has.
        let mut touched = false;
        let mut last = tags.iter().copied().fold(2, u32::max);
        for s in stronger.iter().filter(|s| s.rank > own && s.reaches(bounds)) {
            let mark = |i: usize| match s.curves.get(i) {
                Some(c) if *c != 0 => last.saturating_add(*c),
                _ => 0,
            };
            // Its faces are the hole's, turned in.
            let void = settled(&s.tris, &tris);
            let marks: Vec<u32> = void.iter().enumerate().map(|(i, t)| planes.of(t, mark(i), true)).collect();
            last = (0..s.tris.len()).map(mark).fold(last, u32::max);
            let (left, marked) = crate::csg::subtract_near(&tris, &faces, &void, &marks, meter).ok()?;
            // What only touches it takes nothing: it stays in the triangles it was in.
            if super::mesh_volume(&tris) - super::mesh_volume(&left) <= 1.0 {
                continue;
            }
            any = true;
            (tris, faces) = (left, marked);
            touched = true;
            if tris.is_empty() {
                break;
            }
        }
        if tris.is_empty() || super::mesh_volume(&tris) < 1.0 {
            continue;
        }
        if touched {
            (tris, faces) = mended(tris, faces, &planes);
            // The recess a round one leaves is one curved surface, whatever it is in.
            tags = faces.iter().map(|k| planes.tag(*k)).collect();
        }
        let bends = tags.iter().any(|c| *c != 0);
        let mesh = Solid::Mesh {
            owner: id,
            color,
            tex,
            caps: 0,
            round: false,
            // A piece already shared (a member's finish) stays shared through the cut, so
            // its faces keep their planes and no line runs down a coplanar junction.
            shared: straight || bends || matches!(&piece, Solid::Mesh { shared: true, round: false, .. }),
            cut: true,
            tris,
            vis,
            part,
            flat_top: false,
            details: None,
        };
        // (A lofted curved wall's faces are found again; it keeps them as triangles past its caps.)
        let mut mesh = if lofted { shared_faces(m, mesh) } else { mesh };
        if let Solid::Mesh { details, .. } = &mut mesh {
            *details = Some(Arc::new(MeshDetails::Skin { layer, curves: if bends { tags } else { Vec::new() } }));
        }
        out.push(mesh);
    }
    Some(any.then_some(out))
}

/// `void`, which is to cut `solid`, with each corner of it that only touches a corner or a face of `solid` set on it. Faces a hair
/// apart would leave a film between them, or a strip of one that closes nothing; so they are one face, and leave nothing.
fn settled<'a>(void: &'a [[P3; 3]], solid: &[[P3; 3]]) -> Cow<'a, [[P3; 3]]> {
    let (lo, hi) = tri_box(void);
    let near = |t: &&[P3; 3]| (0..3).all(|c| t.iter().any(|p| p[c] > lo[c] - 1.0) && t.iter().any(|p| p[c] < hi[c] + 1.0));
    let cell = |p: P3| p.map(|v| (v / TOUCHES).floor() as i64);
    let mut corners: HashMap<[i64; 3], Vec<P3>> = HashMap::new();
    let mut faces: Vec<(P3, f64)> = Vec::new();
    let mut known = HashSet::new();
    for t in solid.iter().filter(near) {
        for p in t {
            let there = corners.entry(cell(*p)).or_default();
            if !there.contains(p) {
                there.push(*p);
            }
        }
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        if dot(n, n) > 1e-6 {
            let n = unit(n);
            let w = dot(n, t[0]);
            if known.insert((n.map(|v| (v * 1e7).round() as i64), (w * 1e5).round() as i64)) {
                faces.push((n, w));
            }
        }
    }
    if void.len().saturating_mul(faces.len()) > MOST_SETTLED {
        return Cow::Borrowed(void);
    }
    let corner = |p: P3| {
        let [x, y, z] = cell(p);
        let cells = (-1..=1).flat_map(|i| (-1..=1).flat_map(move |j| (-1..=1).map(move |k| [x + i, y + j, z + k])));
        let off = |q: &P3| dot(sub(*q, p), sub(*q, p));
        cells.filter_map(|c| corners.get(&c)).flatten().filter(|q| off(q) < TOUCHES * TOUCHES).min_by(|a, b| off(a).total_cmp(&off(b)))
    };
    let set = |p: P3| {
        if let Some(q) = corner(p) {
            return *q;
        }
        let on: Vec<&(P3, f64)> = faces.iter().filter(|(n, w)| (dot(*n, p) - w).abs() < TOUCHES).collect();
        // From one to the next, round and round, it ends where they meet.
        let mut q = p;
        for _ in 0..12 {
            for (n, w) in &on {
                q = sub(q, mul(*n, dot(*n, q) - w));
            }
        }
        // Where they meet far off, it stays: they are as good as one another there.
        if dot(sub(q, p), sub(q, p)) < 9.0 * TOUCHES * TOUCHES { q } else { p }
    };
    let mut done: HashMap<[u64; 3], P3> = HashMap::new();
    void.iter().map(|t| t.map(|p| *done.entry(p.map(f64::to_bits)).or_insert_with(|| set(p)))).collect()
}

/// A layer (none, of an element that has none) and a ring of it in plan, mm.
pub(crate) type Ring = (Option<usize>, Vec<P2>);

/// What the level plane at height `z` cuts of `tris`, as regions.
fn across(tris: &[[P3; 3]], z: f64) -> Vec<Vec<P2>> {
    let loops = super::level_outlines(tris, z).unwrap_or_default();
    let loops: Vec<Vec<P2>> = loops.into_iter().map(super::straightened).filter(|l| l.len() >= 3).collect();
    super::regions(&loops)
}

/// Element `id`'s skins where a plan cuts them at height `z`, before any other's cuts them.
pub(crate) fn cut_at(m: &Model, id: Id, e: &Element, z: f64, view: In) -> Vec<Ring> {
    let at = z + 0.01;
    let cut = |s: &Skin| across(&s.tris, at).into_iter().map(|r| (s.layer, r)).collect::<Vec<_>>();
    skins(m, id, e, view).iter().filter(|s| s.lo[2] < at && at < s.hi[2]).flat_map(cut).collect()
}

/// `rings` of element `id`, each of one of its layers where a plan cuts it at height `z`, as the materials there leave them: the
/// ends of a wall's layers where they run on to, less what stronger skins fill. Only what a plan draws cut cuts there: a floor,
/// a roof or a ceiling the plane happens to be in takes nothing, as the plan would leave its place blank.
pub(crate) fn level(m: &Model, id: Id, e: &Element, rings: Vec<Ring>, z: f64, view: In) -> Vec<Ring> {
    let (index, _, phase) = view;
    let ends = RunOn::of(m, id, index);
    let rings: Vec<(Option<usize>, Vec<P2>, Rank)> = rings
        .into_iter()
        .filter_map(|(layer, ring)| {
            let rank = rank(m, id, e, layer, phase)?;
            let ring = ends.ring(&ring, rank.0, z).unwrap_or(ring);
            Some((layer, ring, rank))
        })
        .collect();
    // A slice about the plane, cut as the solids are; it is looked at a hair over the plane, where what begins there stands.
    let (under, over, at) = (z - 1.0, z + 1.0, z + 0.01);
    let slice = |ring: &[P2]| {
        let [x0, y0, x1, y1] = geom::ring_box(ring, 0.0);
        ([x0, y0, at], [x1, y1, at + 2.0 * TOUCHES + 1e-6])
    };
    let all = rings
        .iter()
        .map(|(_, r, _)| slice(r))
        .reduce(|(a, b), (c, d)| (std::array::from_fn(|k| a[k].min(c[k])), std::array::from_fn(|k| b[k].max(d[k]))));
    let Some(all) = all else { return Vec::new() };
    let drawn = |o: Id| m.elements.get(o).and_then(|e| kind(m, o, e)).is_some_and(|k| matches!(k, 3 | 5..=7));
    let found: Vec<_> = cutters(m, id, all, view).into_iter().filter(|(o, _)| drawn(*o)).collect();
    let mut stronger: Vec<&Skin> = found.iter().flat_map(|(_, skins)| skins.iter()).filter(|s| s.reaches(all)).collect();
    stronger.sort_by(|a, b| b.rank.cmp(&a.rank).then(a.layer.cmp(&b.layer)));
    let mut meter = crate::csg::Meter::default();
    let mut out = Vec::new();
    for (layer, ring, rank) in rings {
        let near: Vec<&&Skin> = stronger.iter().filter(|s| s.rank > rank && s.reaches(slice(&ring))).collect();
        if near.is_empty() {
            out.push((layer, ring));
            continue;
        }
        let whole = ring.clone();
        let mut made = Vec::new();
        Solid::Prism {
            owner: id,
            color: crate::render::Rgb(0, 0, 0),
            tex: 0,
            ring,
            bottom: walls::Plane::flat(under),
            top: walls::Plane::flat(over),
            curve: None,
            part: 0,
            vis: 0,
        }
        .tris(&mut made);
        let mut tris: Vec<[P3; 3]> = made.into_iter().map(|t| t.p).collect();
        let mut fits = true;
        for s in near {
            match crate::csg::subtract_near(&tris, &[], &settled(&s.tris, &tris), &[], &mut meter) {
                Ok((left, _)) => tris = left,
                Err(_) => fits = false,
            }
        }
        if !fits {
            // Too much to cut: whole, as its solid is then.
            out.push((layer, whole));
            continue;
        }
        out.extend(across(&tris, at).into_iter().map(|r| (layer, r)));
    }
    out
}

/// Where element `id` cuts others otherwise in `after` than it did in `before`: round each skin of it that isn't the same in
/// both, each model with its walls' index. What another cut out of it counts too, which its own triangles say nothing of.
pub(crate) fn moved(before: (&Model, Option<&walls::Index>), after: (&Model, Option<&walls::Index>), id: Id) -> Vec<[P3; 2]> {
    let of = |(m, index): (&Model, Option<&walls::Index>)| {
        let e = m.elements.get(id).filter(|e| m.material_priorities && kind(m, id, e).is_some())?;
        Some(skins(m, id, e, (index, None, None)))
    };
    let (was, is) = (of(before), of(after));
    if was == is {
        return Vec::new();
    }
    was.iter().chain(&is).flat_map(|skins| skins.iter()).map(|s| [s.lo, s.hi]).collect()
}
