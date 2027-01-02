//! What a plan shows through a door, a window or a void in a wall it cuts. The wall is cut away there, its fills, its layers and
//! its lines, and nothing is painted in its place: an area's or a room's colour and the flooring run through a doorway as they do
//! beside it. Where the wall goes on under the gap (a window's sill), its top hides what lies lower, but not the colours, which
//! are over the building.

use std::collections::BTreeMap;

use super::*;

/// A gap in a cut wall: convex, and a little past its faces, where its outline's outer half is.
#[derive(Clone)]
pub(crate) struct Gap {
    pub(super) ring: Vec<P2>,
    /// The height it starts at.
    bottom: f64,
}

/// The gaps in each cut wall.
pub(super) type Gaps = BTreeMap<Id, Vec<Gap>>;

/// Wall `id`'s gaps, as what is drawn of it is cut by them.
pub(super) fn of(gaps: &Gaps, id: Id) -> Vec<&[P2]> {
    gaps.get(&id).into_iter().flatten().map(|g| g.ring.as_slice()).collect()
}

/// Of each wall, the gaps the plan sees down through: those the wall doesn't go on under ([`goes_on_under`]), on a level `floor` high.
pub(super) fn through<'a>(m: &Model, gaps: &'a Gaps, floor: f64) -> BTreeMap<Id, Vec<&'a [P2]>> {
    let of = |(id, all): (&Id, &'a Vec<Gap>)| {
        let base = m.elements.get(*id).map_or(floor, |e| if let Element::Wall(w) = e { m.own_base(w) } else { floor });
        (*id, all.iter().filter(|g| !goes_on_under(g.bottom, base, floor)).map(|g| g.ring.as_slice()).collect())
    };
    gaps.iter().map(of).collect()
}

/// Whether a wall from `base` up goes on under a gap from `bottom` up, over a floor `floor` high.
fn goes_on_under(bottom: f64, base: f64, floor: f64) -> bool {
    bottom > base.max(floor) + TOL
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
    let found: Vec<(Id, Vec<Gap>)> = elements
        .par_iter()
        .filter(|(id, _)| !omitted.contains(id))
        .filter_map(|&(id, e)| {
            let (host, wall, voids) = match e {
                Element::Door(o) | Element::Window(o) => {
                    let host = m.elements.id(o.host).filter(|id| mine(*id))?;
                    return Some((host, of_opening(m, e, look.phase(), cut, past)));
                }
                Element::Wall(w) if mine(id) && look.shows(id) && m.spans(w, cut) => {
                    let hosted = m.hosted_voids(id).into_iter().filter(|(by, _)| !omitted.contains(by)).flat_map(|(_, voids)| voids);
                    (id, w, hosted.chain(plan_reveals(m, id, detail, None)).collect::<Vec<_>>())
                }
                _ => return None,
            };
            if voids.is_empty() {
                return None;
            }
            Some((host, of_voids(m, wall, &voids, look.phase(), cut, past)))
        })
        .collect();
    let mut gaps = Gaps::new();
    for (host, pieces) in found {
        gaps.entry(host).or_default().extend(pieces.into_iter().filter(|p| p.ring.len() >= 3));
    }
    gaps
}

/// The gap door or window `e` leaves in its wall at height `cut`, `past` beyond its faces, in convex pieces: none where the cut
/// misses either.
fn of_opening(m: &Model, e: &Element, phase: Option<&str>, cut: f64, past: f64) -> Vec<Gap> {
    let (Element::Door(o) | Element::Window(o)) = e else { return Vec::new() };
    let Some(w) = m.wall(o.host).filter(|w| m.spans(w, cut)) else { return Vec::new() };
    let Some(h) = walls::hole_in_phase(m, w, e, o, phase).filter(|h| h.bottom <= cut && cut < h.top) else { return Vec::new() };
    let voids = if o.family.is_some() { m.opening_voids_in_phase(e, phase) } else { Vec::new() };
    if voids.is_empty() {
        let faces = walls::faces_at_in_phase(m, w, Some(cut), phase);
        let pieces = walls::convex_pieces(&opening_gap(&Axis::of(w), (h.s0, h.s1), faces, past));
        return pieces.into_iter().map(|ring| Gap { ring, bottom: h.bottom }).collect();
    }
    of_voids(m, w, &voids, phase, cut, past)
}

/// The height void `v` starts at.
pub(super) fn lowest(v: &[[view3d::P3; 3]]) -> f64 {
    v.iter().flatten().map(|q| q[2]).fold(f64::INFINITY, f64::min)
}

/// The gaps `voids` leave in wall `w` at height `cut`, likewise.
fn of_voids(m: &Model, w: &Wall, voids: &[Vec<[view3d::P3; 3]>], phase: Option<&str>, cut: f64, past: f64) -> Vec<Gap> {
    let (axis, faces) = (Axis::of(w), walls::faces_at_in_phase(m, w, Some(cut), phase));
    let of = |v: &Vec<[view3d::P3; 3]>| {
        let bottom = lowest(v);
        let rings = view3d::level_slice(v, cut).into_iter();
        rings
            .flat_map(|ring| walls::convex_pieces(&void_gap(&axis, faces, past, &ring)))
            .map(|ring| Gap { ring, bottom })
            .collect::<Vec<_>>()
    };
    voids.iter().flat_map(of).collect()
}

/// The gaps of the doors and windows that stand where `id`, taken down in phase `at`, comes down: what is drawn of it in its wall
/// gives way to them.
pub(super) fn of_replacements(
    m: &Model,
    elements: &[(Id, &Element)],
    (id, at): (Id, usize),
    omitted: &std::collections::BTreeSet<Id>,
    phase: Option<&str>,
    cut: f64,
    past: f64,
) -> Vec<Vec<P2>> {
    let host = |e: &Element| match e {
        Element::Door(o) | Element::Window(o) => Some(o.host),
        _ => None,
    };
    if !crate::phasing::taken_down_in(m, id, at) {
        return Vec::new();
    }
    let Some(wall) = m.elements.get(id).and_then(host) else { return Vec::new() };
    let others = elements.iter().filter(|(other, e)| {
        *other != id && host(e) == Some(wall) && !omitted.contains(other) && !crate::phasing::taken_down_in(m, *other, at)
    });
    others.flat_map(|(_, e)| of_opening(m, e, phase, cut, past)).map(|g| g.ring).filter(|p| p.len() >= 3).collect()
}

/// The elements of `boxes` the colour of a room may be laid over a sill of, where the room's box is among `rooms`: those a plan
/// draws again with the room ([`Sill`]).
pub(super) fn sills_near(m: &Model, boxes: &BTreeMap<Id, [f64; 4]>, rooms: &[[f64; 4]]) -> Vec<Id> {
    if rooms.is_empty() || m.room_area == crate::model::RoomArea::Finish {
        return Vec::new();
    }
    let sill = |id: Id| match m.elements.get(id) {
        Some(Element::Door(_) | Element::Window(_)) => true,
        Some(Element::Wall(w)) => !w.reveals.is_empty() || !m.hosted_voids(id).is_empty(),
        _ => false,
    };
    let meets = |a: &[f64; 4], b: &[f64; 4]| a[0] - TOL <= b[2] && b[0] <= a[2] + TOL && a[1] - TOL <= b[3] && b[1] <= a[3] + TOL;
    boxes.iter().filter(|(id, b)| rooms.iter().any(|r| meets(r, b)) && sill(**id)).map(|(id, _)| *id).collect()
}

/// A colour laid over the building's plan (an area's or a room's): the convex pieces of its region, and the box round each.
pub(super) struct Tint {
    /// The area or the room it is of, whose look it takes: not the window's, which a plan may show in halftone.
    of: Id,
    color: Rgb,
    /// The box round its region, and the pieces of it, found once something meets that.
    within: [f64; 4],
    pieces: std::cell::OnceCell<Vec<Vec<P2>>>,
}

impl Tint {
    /// Of the region `rings`, as [`holed`] gives them.
    pub(super) fn of(of: Id, color: Rgb, rings: &[Vec<P2>]) -> Tint {
        let points: Vec<P2> = rings.iter().flatten().copied().collect();
        let pieces = rings.iter().flat_map(|r| walls::convex_pieces(r)).collect::<Vec<_>>();
        Tint { of, color, within: geom::ring_box(&points, 0.0), pieces: pieces.into() }
    }

    /// Of room `of`, whose region is `within` a box: found when a sill there asks for it ([`Sill::region`]).
    pub(super) fn of_room(of: Id, color: Rgb, within: [f64; 4]) -> Tint {
        Tint { of, color, within, pieces: std::cell::OnceCell::new() }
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
    /// A room's region, as [`holed`] gives it.
    pub(super) region: &'a dyn Fn(Id) -> Vec<Vec<P2>>,
}

impl Sill<'_> {
    /// Whether a gap from `bottom` up has the wall, which starts at `base`, under it.
    fn under(&self, bottom: f64, base: f64) -> bool {
        self.always || goes_on_under(bottom, base, self.floor)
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
        let [left, low, right, high] = geom::ring_box(ring, 0.0);
        let near = |t: &&Tint| t.within[0] <= right && left <= t.within[2] && t.within[1] <= high && low <= t.within[3];
        for tint in (self.tints)().iter().filter(near) {
            let mut inside = Vec::new();
            for piece in tint.pieces.get_or_init(|| (self.region)(tint.of).iter().flat_map(|r| walls::convex_pieces(r)).collect()) {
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
