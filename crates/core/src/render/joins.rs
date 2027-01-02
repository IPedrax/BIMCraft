//! Join cleanup in a section's cut (T23). Every cut that meets another is one outline already ([`super::cut_edges`]): one
//! poché, its patterns in one lattice, no line where the two meet. Two elements Join Geometry joins draw a thin line where
//! they meet only where the layers touching there differ: another material, unless the two cut alike (the same fill
//! pattern, and their categories cut in the same pen), as two layers of one compound element have a line between them. Only
//! a pair the section cuts both of does any of this work: a model with no joins draws as it did. What materials' priorities
//! cut ([`crate::view3d::weave`]) is drawn from what is left of each layer ([`Bands`]), and has the same line between it and
//! what it meets.

use std::borrow::Cow;
use std::collections::BTreeMap;

use super::{Drawing, INK, Part, cut_layer, edge_pieces, status_band, style_of};
use crate::geom::{self, P2};
use crate::graphics::Look;
use crate::model::{Element, Function, Id, Layer, LayerStatus, Model, Pattern};
use crate::pen::Pen;
use crate::view3d::{self, Solid, weave};

/// How far past an edge, outward, a point is looked for in the other element's layers: mm, as [`super::cut_edges`] looks.
const PAST: f64 = 1.0;

#[cfg(test)]
thread_local! {
    static WORK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many pieces of edge the cleanup has looked at on this thread since [`joint_work_reset`].
#[cfg(test)]
pub(crate) fn joint_work() -> usize {
    WORK.with(std::cell::Cell::get)
}

#[cfg(test)]
pub(crate) fn joint_work_reset() {
    WORK.with(|w| w.set(0));
}

/// The joined pairs the section cuts both of: (the one cut, the one cutting it).
pub(super) fn pairs(m: &Model, cuts: &BTreeMap<Id, Vec<Vec<P2>>>) -> Vec<(Id, Id)> {
    let mut out = Vec::new();
    for &a in cuts.keys() {
        let Some(e) = m.elements.get(a) else { continue };
        for g in e.joined_by() {
            if let Some(b) = m.elements.id(*g).filter(|b| *b != a && cuts.contains_key(b)) {
                out.push((a, b));
            }
        }
    }
    out
}

/// The layers of the elements in `pairs`, where the section cuts them: (owner, material, ring), as they were drawn.
#[derive(Default)]
pub(super) struct Layers {
    owners: Vec<Id>,
    rings: Vec<(Id, String, Vec<P2>)>,
}

impl Layers {
    pub(super) fn of(pairs: &[(Id, Id)]) -> Self {
        let mut owners: Vec<Id> = pairs.iter().flat_map(|(a, b)| [*a, *b]).collect();
        owners.sort_unstable();
        owners.dedup();
        Layers { owners, rings: Vec::new() }
    }

    /// Layer `material` of `owner` over `ring`, kept if `owner` is one of a pair.
    pub(super) fn add(&mut self, owner: Id, material: &str, ring: &[P2]) {
        if ring.len() >= 3 && self.owners.binary_search(&owner).is_ok() {
            self.rings.push((owner, material.to_string(), ring.to_vec()));
        }
    }

    /// `owner`'s layers; for one whose layers weren't drawn (a type of none, or a shape the section's layers don't follow),
    /// its cut pieces, each its structure's material (none for a type of no layers).
    fn of_owner<'a>(
        &'a self,
        m: &'a Model,
        owner: Id,
        cuts: &'a BTreeMap<Id, Vec<Vec<P2>>>,
        phase: Option<&str>,
    ) -> Vec<(Cow<'a, str>, &'a [P2])> {
        let own: Vec<(Cow<'a, str>, &[P2])> =
            self.rings.iter().filter(|(o, ..)| *o == owner).map(|(_, mat, r)| (Cow::Borrowed(mat.as_str()), r.as_slice())).collect();
        if !own.is_empty() {
            return own;
        }
        let layers = match m.elements.get(owner) {
            Some(Element::Wall(w)) => m.wall_layers_at(w, phase),
            Some(Element::Floor(f)) => m.floor_layers_at(f, phase),
            Some(Element::Roof(r)) => Cow::Borrowed(m.type_layers("roof", &r.type_name)),
            Some(Element::Ceiling(c)) => m.ceiling_layers_at(c, phase),
            _ => Cow::Borrowed(&[][..]),
        };
        let material =
            layers.iter().find(|l| l.function == Function::Structure).or(layers.first()).map_or_else(String::new, |l| l.material.clone());
        cuts.get(&owner).into_iter().flatten().map(|r| (Cow::Owned(material.clone()), r.as_slice())).collect()
    }
}

/// Whether layer `x` of element `a` and layer `y` of element `b` read as one where they meet: one material, or two that cut
/// alike, the same fill pattern (one that shows) in the same cut pen.
fn alike(m: &Model, (a, x): (Id, &str), (b, y): (Id, &str)) -> bool {
    if x == y {
        return true;
    }
    let (Some(p), Some(q)) = (m.materials.get(x), m.materials.get(y)) else { return false };
    let pattern = match (&p.cut_pattern, &q.cut_pattern) {
        (Some(f), Some(g)) => f == g,
        (None, None) => p.cut != Pattern::None && p.cut == q.cut,
        _ => false,
    };
    pattern && style_of(m, Some(a), None).cut == style_of(m, Some(b), None).cut
}

/// The line between each joined pair where the layers meeting differ, thin, as between two layers of one element, in the
/// one cut's name.
pub(super) fn seams(
    d: &mut Drawing,
    m: &Model,
    pairs: &[(Id, Id)],
    cuts: &BTreeMap<Id, Vec<Vec<P2>>>,
    layers: &Layers,
    phase: Option<&str>,
) {
    for &(a, b) in pairs {
        let theirs = layers.of_owner(m, b, cuts, phase);
        let rings: Vec<&[P2]> = theirs.iter().map(|(_, r)| *r).collect();
        let mut runs: Vec<Vec<P2>> = Vec::new();
        for (material, ring) in layers.of_owner(m, a, cuts, phase) {
            runs.extend(against(ring, &rings, |k| theirs.get(k).is_some_and(|(other, _)| !alike(m, (a, &material), (b, other)))));
        }
        if runs.is_empty() {
            continue;
        }
        d.owner = Some(a);
        let part = std::mem::replace(&mut d.part, Part::Pattern);
        for run in runs {
            d.line(&run, Pen::PROJECTION, INK, false);
        }
        d.part = part;
    }
}

/// One layer of an element as the line cuts what stronger materials left of it.
struct Band {
    owner: Id,
    layer: Option<usize>,
    material: String,
    function: Function,
    /// How thick it is, mm: none of what has no layers.
    thickness: Option<f64>,
    /// What the layer is in the phase the bands were cut in, where it is a wall's: a
    /// layer new or demolished there is washed in its status's override, as the wall's
    /// own bands are where priorities have no say.
    status: Option<LayerStatus>,
    ring: Vec<P2>,
}

/// The layers of the elements that materials' priorities have a say over, where the line cuts them: of each that something
/// stronger cut, and of each that is of one material, which is patterned as a layer is.
#[derive(Default)]
pub(super) struct Bands {
    owners: std::collections::BTreeSet<Id>,
    bands: Vec<Band>,
}

impl Bands {
    /// Those `solids` are of.
    pub(super) fn of(m: &Model, solids: &[&Solid], phase: Option<&str>) -> Bands {
        let mut out = Bands::default();
        if !m.material_priorities {
            return out;
        }
        for s in solids {
            let id = s.owner();
            let Some(e) = m.elements.get(id).filter(|_| !out.owners.contains(&id)) else { continue };
            if weave::kind(m, id, e).is_some() && (s.skin().is_some() || weave::layers(m, e, phase).is_empty()) {
                out.owners.insert(id);
            }
        }
        out
    }

    /// Those of a plan's cut: of each element, its layers' `rings` as [`weave::level`] leaves them.
    pub(super) fn level(m: &Model, cut: Vec<(Id, Vec<weave::Ring>)>, phase: Option<&str>) -> Bands {
        let mut out = Bands::default();
        for (owner, rings) in cut {
            let Some(e) = m.elements.get(owner) else { continue };
            out.owners.insert(owner);
            // A hollow column's holes are no part of what it is made of.
            let holes = m.column_holes(e);
            let solid = |(layer, ring): weave::Ring| {
                let pieces = holes.iter().fold(vec![ring], |pieces, hole| crate::walls::minus(&pieces, hole));
                pieces.into_iter().map(move |r| (layer, r))
            };
            let layers = weave::layers(m, e, phase);
            let statuses = match e {
                Element::Wall(w) => m.wall_layer_statuses_at(w, phase),
                _ => Vec::new(),
            };
            for (layer, ring) in rings.into_iter().flat_map(solid) {
                let of = layer.and_then(|k| layers.get(k));
                out.bands.push(Band {
                    owner,
                    layer,
                    material: weave::material(m, e, layer, phase).into_owned(),
                    function: of.map_or(Function::Structure, |l| l.function),
                    thickness: of.map(|l| l.thickness),
                    status: layer.and_then(|k| statuses.get(k)).copied(),
                    ring,
                });
            }
        }
        out
    }

    /// The rings of what isn't `owner`'s and is stronger than `than`.
    pub(super) fn stronger<'a>(&'a self, m: &'a Model, owner: Id, than: u16, phase: Option<&'a str>) -> impl Iterator<Item = &'a [P2]> {
        self.bands
            .iter()
            .filter(move |b| {
                let strong = || m.elements.get(b.owner).and_then(|e| weave::strength(m, b.owner, e, b.layer, phase));
                b.owner != owner && strong().is_some_and(|s| s > than)
            })
            .map(|b| b.ring.as_slice())
    }

    pub(super) fn has(&self, id: Id) -> bool {
        self.owners.contains(&id)
    }

    /// Solid `s`'s layers, each cut by `cut`.
    pub(super) fn add(&mut self, m: &Model, s: &Solid, phase: Option<&str>, cut: impl Fn(&Solid) -> Vec<Vec<P2>>) {
        let owner = s.owner();
        let Some(e) = m.elements.get(owner) else { return };
        // A sweep or a fascia stands out from its element in its own material, none of its layers.
        if s.vis() & crate::family::visibility::SWEEP != 0 {
            return;
        }
        let member = crate::family::visibility::framing(s.vis()) == Some(true);
        let layers = weave::layers(m, e, phase);
        let statuses = match e {
            Element::Wall(w) => m.wall_layer_statuses_at(w, phase),
            _ => Vec::new(),
        };
        for (piece, layer) in view3d::layered_with_at(m, s.clone(), phase) {
            let of = layer.and_then(|k| layers.get(k));
            let framing = if member { framing_material(m, e, phase) } else { None };
            let material = framing.map_or_else(|| weave::material(m, e, layer, phase).into_owned(), str::to_string);
            for ring in cut(&piece).into_iter().filter(|r| r.len() >= 3) {
                self.bands.push(Band {
                    owner,
                    layer,
                    material: material.clone(),
                    function: of.map_or(Function::Structure, |l| l.function),
                    thickness: of.map(|l| l.thickness),
                    status: layer.and_then(|k| statuses.get(k)).copied(),
                    ring,
                });
            }
        }
    }

    /// The layers of those not drawn, put with the ones that were.
    pub(super) fn rest(&self, drawn: &mut Layers, gaps: &super::gaps::Gaps) {
        let done: std::collections::BTreeSet<Id> = drawn.rings.iter().map(|(o, ..)| *o).collect();
        for b in self.bands.iter().filter(|b| !done.contains(&b.owner)) {
            for ring in super::outside_columns(vec![b.ring.clone()], &super::gaps::of(gaps, b.owner)) {
                drawn.add(b.owner, &b.material, &ring);
            }
        }
    }

    /// The pairs of them that meet in the cut, and aren't in `joined` already.
    pub(super) fn pairs(&self, joined: &[(Id, Id)]) -> Vec<(Id, Id)> {
        let bounds: Vec<[f64; 4]> = self.bands.iter().map(|b| geom::ring_box(&b.ring, PAST)).collect();
        let mut out = std::collections::BTreeSet::new();
        // Across the line in order, so each looks at those that begin before it ends.
        let mut order: Vec<usize> = (0..self.bands.len()).collect();
        order.sort_by(|a, b| bounds[*a][0].total_cmp(&bounds[*b][0]));
        for (n, &i) in order.iter().enumerate() {
            for &j in order.iter().skip(n + 1).take_while(|j| bounds[**j][0] <= bounds[i][2]) {
                let (a, b) = (self.bands[i].owner, self.bands[j].owner);
                if a != b && bounds[i][1] <= bounds[j][3] && bounds[j][1] <= bounds[i][3] {
                    out.insert((a.min(b), a.max(b)));
                }
            }
        }
        out.into_iter().filter(|(a, b)| !joined.contains(&(*a, *b)) && !joined.contains(&(*b, *a))).collect()
    }

    /// `owner`'s layers: each its material's cut pattern, and a thin line between two that meet, as a compound element's
    /// have; what is drawn goes into `drawn` for the lines between elements. Nothing is drawn in its `gaps`.
    pub(super) fn draw(&self, d: &mut Drawing, m: &Model, owner: Id, drawn: &mut Layers, gaps: &super::gaps::Gaps, look: &Look) {
        d.owner = Some(owner);
        let open = super::gaps::of(gaps, owner);
        let own: Vec<&Band> = self.bands.iter().filter(|b| b.owner == owner).collect();
        for b in &own {
            let [x0, y0, x1, y1] = geom::ring_box(&b.ring, 0.0);
            let room = (x1 - x0).min(y1 - y0).min(b.thickness.unwrap_or(f64::INFINITY)) * d.view.scale;
            let layer = Layer { function: b.function, material: b.material.clone(), thickness: room, ..Layer::default() };
            for ring in super::outside_columns(vec![b.ring.clone()], &open) {
                cut_layer(d, m, &layer, &ring, run_of(m, owner, &b.ring), room);
                match b.status {
                    Some(LayerStatus::Demolished) => status_band(d, look.demolished(), &ring),
                    Some(LayerStatus::New) => status_band(d, look.new_work(), &ring),
                    _ => {}
                }
                drawn.add(owner, &b.material, &ring);
            }
        }
        d.part(Part::Pattern);
        for b in &own {
            // Those over it in its type: each line drawn once.
            let next: Vec<&[P2]> = own.iter().filter(|o| o.layer > b.layer).map(|o| o.ring.as_slice()).collect();
            if next.is_empty() {
                continue;
            }
            for run in against(&b.ring, &next, |_| true) {
                for part in super::lines_outside_columns(&run, &open) {
                    d.line(&part, Pen::PROJECTION, INK, false);
                }
            }
        }
        d.part(Part::Cut);
    }
}

/// What the members of framed element `e` are made of, where its framing type says.
fn framing_material<'a>(m: &'a Model, e: &'a Element, phase: Option<&str>) -> Option<&'a str> {
    match e {
        Element::Wall(w) => crate::framing::material(m, w),
        Element::Floor(f) => crate::framing::floor::material_at(m, f, phase),
        Element::Roof(r) => crate::framing::roof::material(m, r),
        _ => None,
    }
}

/// Which way the courses of a layer's pattern run: level in a wall, a column or a beam, along a floor's, a roof's or a
/// ceiling's slope, which its longest edge runs along.
fn run_of(m: &Model, owner: Id, ring: &[P2]) -> P2 {
    if !matches!(m.elements.get(owner), Some(Element::Floor(_) | Element::Roof(_) | Element::Ceiling(_))) {
        return P2(1.0, 0.0);
    }
    let longest = geom::ring_edges(ring).max_by(|a, b| a.0.dist(a.1).total_cmp(&b.0.dist(b.1)));
    let run = longest.map_or(P2(1.0, 0.0), |(a, b)| (b - a).unit());
    let run = if run.0 < 0.0 { run * -1.0 } else { run };
    // Upright, it is the end of a piece narrower than it is deep.
    if run.0 > 0.5 { run } else { P2(1.0, 0.0) }
}

/// The stretches of `ring`'s edges that lie against one of `rings` that `shows` takes, joined end to end.
fn against(ring: &[P2], rings: &[&[P2]], shows: impl Fn(usize) -> bool) -> Vec<Vec<P2>> {
    let ccw = geom::area(ring) > 0.0;
    let mut runs: Vec<Vec<P2>> = Vec::new();
    for (p, q) in geom::ring_edges(ring) {
        if p.dist(q) <= 0.0 {
            continue;
        }
        let out_of = ((q - p).perp() * if ccw { -1.0 } else { 1.0 }).unit() * PAST;
        for (s, e, other) in edge_pieces(p, q, rings, out_of) {
            #[cfg(test)]
            WORK.with(|w| w.set(w.get() + 1));
            if !other.is_some_and(&shows) {
                continue;
            }
            match runs.last_mut() {
                Some(run) if run.last().is_some_and(|l| l.dist(s) < 1e-9) => run.push(e),
                _ => runs.push(vec![s, e]),
            }
        }
    }
    runs
}
