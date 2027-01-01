//! What a plan shows through a door, a window or a void in a wall it cuts. The wall is cut away there, its fills, its layers and
//! its lines, and nothing is painted in its place: an area's or a room's colour and the flooring run through a doorway as they do
//! beside it. Where the wall goes on under the gap (a window's sill), its top hides what lies lower, but not the colours, which
//! are over the building.

use std::collections::BTreeMap;

use super::*;

/// The gaps in each cut wall, convex and a little past its faces, where its outline's outer half is.
pub(super) type Gaps = BTreeMap<Id, Vec<Vec<P2>>>;

/// Wall `id`'s gaps, as what is drawn of it is cut by them.
pub(super) fn of(gaps: &Gaps, id: Id) -> Vec<&[P2]> {
    gaps.get(&id).into_iter().flatten().map(Vec::as_slice).collect()
}

/// What of a cut wall is clear at height `cut`: for each wall `mine` says, the gaps its doors, its windows, the voids of what is on
/// its faces and its upright reveals leave.
#[allow(clippy::too_many_arguments)]
pub(super) fn cut_out(
    m: &Model,
    elements: &[(Id, &Element)],
    look: &Look,
    cut: f64,
    past: f64,
    omitted: &std::collections::BTreeSet<Id>,
    detail: Detail,
    mine: &(dyn Fn(Id) -> bool + Sync),
) -> Gaps {
    use rayon::prelude::*;
    let found: Vec<(Id, Vec<Vec<P2>>)> = elements
        .par_iter()
        .filter(|(id, _)| !omitted.contains(id))
        .filter_map(|&(id, e)| {
            let (host, wall, voids) = match e {
                Element::Door(o) | Element::Window(o) => {
                    let host = m.elements.id(o.host).filter(|id| mine(*id))?;
                    let w = m.wall(o.host).filter(|w| m.spans(w, cut))?;
                    let h = walls::hole_in_phase(m, w, e, o, look.phase()).filter(|h| h.bottom <= cut && cut < h.top)?;
                    let voids = if o.family.is_some() { m.opening_voids_in_phase(e, look.phase()) } else { Vec::new() };
                    if voids.is_empty() {
                        let faces = walls::faces_at_in_phase(m, w, Some(cut), look.phase());
                        return Some((host, walls::convex_pieces(&opening_gap(&Axis::of(w), (h.s0, h.s1), faces, past))));
                    }
                    (host, w, voids)
                }
                Element::Wall(w) if mine(id) && look.shows(id) && m.spans(w, cut) => {
                    let hosted = m.hosted_voids(id).into_iter().filter(|(by, _)| !omitted.contains(by)).flat_map(|(_, voids)| voids);
                    (id, w, hosted.chain(plan_reveals(m, id, detail, None)).collect())
                }
                _ => return None,
            };
            if voids.is_empty() {
                return None;
            }
            let (axis, faces) = (Axis::of(wall), walls::faces_at_in_phase(m, wall, Some(cut), look.phase()));
            let rings = voids.iter().flat_map(|v| view3d::level_slice(v, cut));
            Some((host, rings.flat_map(|ring| walls::convex_pieces(&void_gap(&axis, faces, past, &ring))).collect()))
        })
        .collect();
    let mut gaps = Gaps::new();
    for (host, pieces) in found {
        gaps.entry(host).or_default().extend(pieces.into_iter().filter(|p| p.len() >= 3));
    }
    gaps
}

/// A colour laid over the building's plan (an area's or a room's): the convex pieces of its region, and the box round each.
pub(super) struct Tint {
    /// The area or the room it is of, whose look it takes: not the window's, which a plan may show in halftone.
    of: Id,
    color: Rgb,
    pieces: Vec<Vec<P2>>,
}

impl Tint {
    /// Of the region `rings`, as [`holed`] gives them.
    pub(super) fn of(of: Id, color: Rgb, rings: &[Vec<P2>]) -> Tint {
        Tint { of, color, pieces: rings.iter().flat_map(|r| walls::convex_pieces(r)).collect() }
    }
}

/// What lies in a gap: the top of the wall under it, where it goes on there.
pub(super) struct Sill<'a> {
    /// The level's height: a gap from there, or from under it, shows the floor.
    pub(super) floor: f64,
    /// Whether the gap is filled whatever lies under it: a ceiling plan's, which looks up at the wall over the opening.
    pub(super) always: bool,
    /// The colours over it, found once one is laid.
    pub(super) tints: &'a dyn Fn() -> &'a [Tint],
}

impl Sill<'_> {
    /// Whether a gap from `bottom` up has the wall, which starts at `base`, under it.
    fn under(&self, bottom: f64, base: f64) -> bool {
        self.always || bottom > base.max(self.floor) + TOL
    }

    /// The wall's top in the gap `ring`, which starts at `bottom`, where the wall goes on under it: paper, and the colours over it.
    pub(super) fn lay(&self, d: &mut Drawing, ring: &[P2], bottom: f64, base: f64) {
        if self.under(bottom, base) {
            self.cover(d, ring);
        }
    }

    /// `ring` in paper, and in the colours over it. Each where the other isn't: laid over paper, a colour would leave a pale line
    /// at its edge.
    pub(super) fn cover(&self, d: &mut Drawing, ring: &[P2]) {
        let mut bare = walls::convex_pieces(ring);
        for tint in (self.tints)() {
            let mut inside = Vec::new();
            for piece in &tint.pieces {
                let mut left = Vec::new();
                for part in std::mem::take(&mut bare) {
                    if boxes_meet(&part, piece) {
                        let (within, rest) = walls::split(part, piece);
                        inside.extend(within);
                        left.extend(rest);
                    } else {
                        left.push(part);
                    }
                }
                bare = left;
            }
            if !inside.is_empty() {
                let (owner, part) = (d.owner.replace(tint.of), std::mem::replace(&mut d.part, Part::Projection));
                d.fill(&inside, tint.color);
                (d.owner, d.part) = (owner, part);
            }
        }
        if !bare.is_empty() {
            d.fill(&bare, PAPER);
        }
    }
}
