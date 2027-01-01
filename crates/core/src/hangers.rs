//! Hangers: what a duct, a pipe, a conduit, a cable tray or a unit hangs by from the structure over it. A hanger is a component of a
//! family of category [`Category::Hanger`] that remembers what it holds and where along it ([`Hangs`]); where it stands, the
//! length of its rod and the size of what it holds are worked out from the model after each command, never typed.
//!
//! **The rule.** Straight up from the hanger's point, among the floors and the roofs whose underside is over that point (an opening
//! a shaft or what a component cuts there is no support) and the beams whose footprint holds it, those whose underside is at or over the top of what
//! hangs are candidates, and the lowest underside is the support. The rod runs from where the family takes hold (the underside
//! of what a trapeze carries, the top of what a clevis or a rod holds) up to it. Ceilings, walls, columns and other services never
//! support. Where nothing does, the hanger stays, its `Supported` is no, its rod is as long as its family draws it, and the
//! command's reply and the project's warnings say so. How far apart hangers may be and what a rod carries are a standard's to
//! say, so no number of either is here. A run's insulation is part of what hangs, and never of what has to clear the structure.
//!
//! What is worked out again follows what a command changed ([`Model::unsettled_hangers`]); a hanger goes with its host when that
//! is deleted, and with the piece it is on when that is split (`split` below: a branch drawn onto a duct parts it at a tee).

use std::collections::{BTreeMap, BTreeSet};

use bimcraft_i18n::msg;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::family::{Category, Family};
use crate::geom::{self, P2};
use crate::hosting::{HostRef, Hosted};
use crate::ids::{Changed, Guid, Id};
use crate::model::{Component, Element, Model, TOL, heading};
use crate::runs::Geom;
use crate::view3d::P3;

/// What a hanger holds and where on it. On a run, `at` is how far along its line in plan from its start and how far to its left,
/// mm; on a component, the point in its own x and y.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hangs {
    pub host: Guid,
    pub at: [f64; 2],
}

/// The runs a hanger holds.
pub const RUNS: [&str; 5] = ["duct", "pipe", "conduit", "cabletray", "cable"];

/// The instance parameters of a hanger's family this sets, by their English names; a family may have any of them, under these
/// names or the project's language's.
pub const ROD_LENGTH: &str = msg!("Rod Length");
pub const SUPPORTED: &str = msg!("Supported");

/// How far under what hangs' top a support's underside may be and still be over it, mm: a duct drawn against the slab.
const TOUCH: f64 = 1.0;

/// Where a hanger holds its host: the point in plan, the way it is turned (degrees), the host's top and underside there, its
/// size across and up, all with its insulation, how thick that is, and whether the point is on the host.
#[derive(Clone, Copy, Debug)]
struct Hold {
    at: P2,
    angle: f64,
    top: f64,
    bottom: f64,
    width: f64,
    height: f64,
    skin: f64,
    on: bool,
    level: Guid,
}

/// A piece of floor or roof `id`, less the shafts through it: the box round it, its outline and the planes of its underside and
/// its top.
struct Slab {
    id: Id,
    reach: [f64; 4],
    ring: Vec<P2>,
    under: crate::walls::Plane,
    top: crate::walls::Plane,
}

/// The structure that may support hangers, gathered once for a pass.
struct Structure {
    slabs: Vec<Slab>,
    /// The voids components cut those with, by the floor or roof.
    voids: BTreeMap<Id, Vec<Vec<[P3; 3]>>>,
    /// The runs by plan tile, beams among them.
    runs: std::sync::Arc<crate::walls::Index>,
}

/// Where along `g` in plan (from its start) and to its left `p` is.
fn on_run(g: &Geom, p: P2) -> [f64; 2] {
    let (a, b) = (P2(g.a[0], g.a[1]), P2(g.b[0], g.b[1]));
    let u = (b - a).unit();
    let d = p - a;
    [d.dot(u), d.dot(u.perp())]
}

/// How high `g`'s line is where `p` is along it, z.
fn axis_at(g: &Geom, p: P2) -> f64 {
    g.a[2] + (g.b[2] - g.a[2]) * on_run(g, p)[0] / g.plan_length()
}

/// The lowest and the highest that `void` reaches straight over and under plan point `at`; none where it isn't there.
fn reach(void: &[[P3; 3]], at: P2) -> Option<(f64, f64)> {
    let mut out: Option<(f64, f64)> = None;
    for [a, b, c] in void {
        let det = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
        // An upright face is an edge in plan: the faces over and under it say how high it goes.
        if det.abs() < 1e-9 {
            continue;
        }
        let u = ((at.0 - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (at.1 - a[1])) / det;
        let v = ((b[0] - a[0]) * (at.1 - a[1]) - (at.0 - a[0]) * (b[1] - a[1])) / det;
        if u < -1e-9 || v < -1e-9 || u + v > 1.0 + 1e-9 {
            continue;
        }
        let z = a[2] + u * (b[2] - a[2]) + v * (c[2] - a[2]);
        out = Some(out.map_or((z, z), |(lo, hi)| (lo.min(z), hi.max(z))));
    }
    out
}

/// The underside at plan point `at` of a slab from `under` to `top` that `voids` cut: over a recess in it; none where it is cut
/// through.
fn cut_under(voids: &[Vec<[P3; 3]>], at: P2, under: f64, top: f64) -> Option<f64> {
    let mut cuts: Vec<(f64, f64)> = voids.iter().filter_map(|v| reach(v, at)).collect();
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let z = cuts.into_iter().fold(under, |z, (lo, hi)| if lo <= z + TOL { z.max(hi) } else { z });
    (z < top - TOL).then_some(z)
}

/// A point of component `c`'s own x and y as its family draws it, in its placement's axes, or back: the other way in y where it is
/// mirrored, as its shape is.
fn drawn(c: &Component, y: f64) -> f64 {
    if c.mirrored { -y } else { y }
}

fn micron(x: f64) -> f64 {
    (x * 1e3).round() / 1e3 + 0.0
}

impl Model {
    /// The hangers that hold element `host`, by id.
    pub fn hangers_on(&self, host: Guid) -> Vec<Id> {
        let mut out: Vec<Id> = self
            .lookup()
            .referrers(&host)
            .filter(|id| matches!(self.elements.get(*id), Some(Element::Component(c)) if c.hangs.is_some_and(|h| h.host == host)))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Why a hanger can't hold `host`, where it can't.
    pub fn hanger_refusal(&self, host: Guid) -> Option<String> {
        let Some(e) = self.elements.get(host) else { return Some(format!("element {} doesn't exist", self.shown(host))) };
        match e {
            Element::Component(c) if c.hangs.is_some() || self.families.get(&c.family).is_some_and(|f| f.category == Category::Hanger) => {
                Some(format!("component {} is a hanger itself", self.shown(host)))
            }
            Element::Component(_) => None,
            e if e.run().is_some() && RUNS.contains(&e.category()) => match self.run_geom(e) {
                Some(g) if g.vertical() => {
                    Some(format!("{} {} stands upright: a hanger holds a run across", e.category(), self.shown(host)))
                }
                Some(_) => None,
                None => Some(format!("{} {} has no type", e.category(), self.shown(host))),
            },
            e => Some(format!(
                "{} {} doesn't hang: a hanger holds a duct, a pipe, a conduit, a cable tray, a cable or a component",
                e.category(),
                self.shown(host)
            )),
        }
    }

    /// The run a hanger placed at plan point `q` would hold, wherever across the run `q` is: of those there that `shown` is true
    /// of, the uppermost, which a plan draws over the others. What a front end's click means where only outlines are drawn.
    pub fn run_to_hang_at(&self, q: P2, shown: &dyn Fn(Id) -> bool) -> Option<Id> {
        let runs = self.wall_index().runs_near(q, f64::NEG_INFINITY, f64::INFINITY);
        let there = runs.into_iter().filter_map(|id| {
            let g = self.run_geom(self.elements.get(id)?)?;
            let there = geom::contains(&g.footprint(), q) && self.hanger_refusal(self.guid(id)).is_none() && shown(id);
            there.then(|| (id, axis_at(&g, q) + g.half()))
        });
        there.max_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0))).map(|(id, _)| id)
    }

    /// The point `p` in plan on host `host`, as [`Hangs::at`] says it; none on a component that stands on edge, whose x and y no
    /// plan point tells apart.
    pub fn hanger_at(&self, host: Guid, p: P2) -> Option<[f64; 2]> {
        match self.elements.get(host)? {
            Element::Component(c) => {
                // Where the upright line through `p` meets its plane of x and y, tilted or not.
                let placed = self.component_placement(c);
                let [a, b, _] = placed.axes;
                let d = [p.0 - placed.origin[0], p.1 - placed.origin[1]];
                let det = a[0] * b[1] - a[1] * b[0];
                if det.abs() < 1e-6 {
                    return None;
                }
                let (x, y) = ((d[0] * b[1] - d[1] * b[0]) / det, (a[0] * d[1] - a[1] * d[0]) / det);
                Some([micron(x), micron(drawn(c, y))])
            }
            e => Some(on_run(&self.run_geom(e)?, p).map(micron)),
        }
    }

    /// The corners in plan of the box round component `host`, as [`Hangs::at`] says them; none for a run, or one with no shape.
    pub(crate) fn hanger_corners(&self, host: Guid) -> Vec<[f64; 2]> {
        let Some(Element::Component(c)) = self.elements.get(host) else { return Vec::new() };
        let placement = self.component_placement(c);
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for p in self.component_pieces(c).iter().flat_map(|p| &p.tris).flatten() {
            let q = placement.local(*p);
            let y = drawn(c, q[1]);
            b = [b[0].min(q[0]), b[1].min(y), b[2].max(q[0]), b[3].max(y)];
        }
        if b[0] > b[2] {
            return Vec::new();
        }
        [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]].map(|p| p.map(micron)).to_vec()
    }

    /// Where a hanger holds its host.
    fn hold(&self, h: &Hangs) -> Option<Hold> {
        match self.elements.get(h.host)? {
            Element::Component(c) => {
                let w = self.component_placement(c).place([h.at[0], drawn(c, h.at[1]), 0.0]);
                let corners = self.hanger_corners(h.host);
                let ([lo, _, hi, _], pieces) = (corners.try_into().ok()?, self.component_pieces(c));
                let (lo, hi): ([f64; 2], [f64; 2]) = (lo, hi);
                let zs = || pieces.iter().flat_map(|p| &p.tris).flatten().map(|p| p[2]);
                let (bottom, top) = (zs().fold(f64::MAX, f64::min), zs().fold(f64::MIN, f64::max));
                let on = (0..2).all(|k| h.at[k] >= lo[k] - TOL && h.at[k] <= hi[k] + TOL);
                Some(Hold {
                    at: P2(w[0], w[1]),
                    angle: c.angle,
                    top,
                    bottom,
                    width: hi[0] - lo[0],
                    height: top - bottom,
                    skin: 0.0,
                    on,
                    level: c.level,
                })
            }
            e => {
                let (r, g) = (e.run()?, self.run_geom(e)?);
                if g.vertical() {
                    return None;
                }
                let skin = self.run_type(e).and_then(|t| t.insulation.as_ref()).map_or(0.0, |i| i.thickness);
                let (a, b) = (P2(g.a[0], g.a[1]), P2(g.b[0], g.b[1]));
                let (u, len) = ((b - a).unit(), g.plan_length());
                let at = a + u * h.at[0] + u.perp() * h.at[1];
                let axis = g.a[2] + (g.b[2] - g.a[2]) * h.at[0] / len;
                Some(Hold {
                    at,
                    angle: u.1.atan2(u.0).to_degrees(),
                    top: axis + g.half() + skin,
                    bottom: axis - g.half() - skin,
                    width: g.width + 2.0 * skin,
                    height: 2.0 * (g.half() + skin),
                    skin,
                    on: h.at[0] >= -TOL && h.at[0] <= len + TOL && h.at[1].abs() <= g.width / 2.0 + TOL,
                    level: r.level,
                })
            }
        }
    }

    fn structure(&self) -> Structure {
        let look = self.lookup();
        let slabs = look.rare("floor").chain(look.rare("roof")).filter_map(|id| Some((id, self.elements.get(id)?)));
        let mut pieces = Vec::new();
        let mut voids = BTreeMap::new();
        for (id, e) in slabs {
            let kept: &[Guid] = if let Element::Floor(f) = e { &f.shaft_exclusions } else { &[] };
            for (ring, under, top) in self.slab_pieces(e) {
                let rise = ring.iter().map(|q| top.at(*q) - under.at(*q)).fold(0.0, f64::max);
                let rings = self.less_shafts_excluding(&under.lift(&ring), rise, None, kept).0;
                pieces
                    .extend(rings.into_iter().filter_map(|ring| Some(Slab { id, reach: boxed(ring.iter().copied())?, ring, under, top })));
            }
            let cuts: Vec<_> = self.hosted_voids(id).into_iter().flat_map(|(_, v)| v).collect();
            if !cuts.is_empty() {
                voids.insert(id, cuts);
            }
        }
        Structure { slabs: pieces, voids, runs: self.wall_index() }
    }

    /// What is over `at` with its underside at or over `top`, the lowest: the element and the height of its underside.
    fn support(&self, s: &Structure, at: P2, top: f64) -> Option<(Id, f64)> {
        let near = |b: &[f64; 4]| at.0 >= b[0] - TOL && at.1 >= b[1] - TOL && at.0 <= b[2] + TOL && at.1 <= b[3] + TOL;
        let over = |r: &[P2]| geom::contains(r, at) || geom::ring_edges(r).any(|(a, b)| geom::dist_to_segment(at, a, b) <= TOL);
        let slabs = s.slabs.iter().filter(|p| near(&p.reach) && over(&p.ring)).filter_map(|p| {
            let (z, cuts) = (p.under.at(at), s.voids.get(&p.id));
            Some((p.id, cuts.map_or(Some(z), |v| cut_under(v, at, z, p.top.at(at)))?))
        });
        let runs = s.runs.runs_near(at, top - TOUCH, f64::INFINITY);
        let beams = runs.into_iter().filter_map(|id| {
            let e = self.elements.get(id).filter(|e| matches!(e, Element::Beam(_)))?;
            // Of a beam of several segments, the one over the place.
            self.member_parts(e).iter().find_map(|part| {
                if self.is_shaped(part) {
                    return self.member_underside(part, at).map(|z| (id, z));
                }
                let g = self.run_geom(part).filter(|g| !g.vertical())?;
                geom::contains(&g.footprint(), at).then(|| (id, axis_at(&g, at) - g.half()))
            })
        });
        slabs.chain(beams).filter(|(_, z)| *z >= top - TOUCH).min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
    }

    /// What supports hanger `id` now: the element, or none.
    pub fn hanger_support(&self, id: Id) -> Option<Id> {
        let Some(Element::Component(c)) = self.elements.get(id) else { return None };
        let hold = self.hold(&c.hangs?).filter(|h| h.on)?;
        self.support(&self.structure(), hold.at, hold.top - hold.skin).map(|(id, _)| id)
    }

    /// `c`, a hanger, as its host and the structure over it make it.
    fn hung(&self, c: &Component, s: &Structure) -> Option<Component> {
        let (h, f) = (c.hangs?, self.families.get(&c.family)?);
        let hold = self.hold(&h)?;
        let under = if hold.on { self.support(s, hold.at, hold.top - hold.skin) } else { None };
        // A trapeze carries what hangs on a bar under it; the others take hold of its top.
        let from = if f.kind.as_deref() == Some("trapeze") { hold.bottom } else { hold.top };
        let mut next = c.clone();
        next.level = hold.level;
        next.at = P2(micron(hold.at.0), micron(hold.at.1));
        next.offset = micron(from - self.elevation(hold.level));
        next.angle = (hold.angle * 1e9).round() / 1e9 + 0.0;
        let mut set = |name: &str, v: Option<Value>| {
            let Some(p) = own(self, f, name) else { return };
            match v {
                Some(v) => next.params.insert(p.to_string(), v),
                None => next.params.remove(p),
            };
        };
        set(ROD_LENGTH, under.map(|(_, z)| json!(micron((z - from).max(0.0)))));
        set(SUPPORTED, Some(json!(under.is_some())));
        set(crate::family::WIDTH, Some(json!(micron(hold.width))));
        set(crate::family::HEIGHT, Some(json!(micron(hold.height))));
        Some(next)
    }

    /// Hanger `c`, which its host no longer reaches since a command (`before` is the model it started from) parted it, on the
    /// new run that carries its place, where one of `made` does.
    fn on_piece(&self, before: &Model, c: &Component, made: &[Id]) -> Option<Hangs> {
        let h = c.hangs?;
        let old = before.elements.get(h.host)?;
        let was = before.hold(&h)?;
        made.iter().find_map(|id| {
            self.elements.get(*id).filter(|e| e.category() == old.category() && e.run().is_some())?;
            let next = Hangs { host: self.guid(*id), at: self.hanger_at(self.guid(*id), was.at)? };
            let hold = self.hold(&next).filter(|x| x.on)?;
            ((hold.top - was.top).abs() <= TOUCH).then_some(next)
        })
    }

    /// Hangers `ids`, each as its host and the structure over it make it now.
    pub(crate) fn placed_hangers(&self, ids: &[Id]) -> Vec<(Id, Component)> {
        let s = self.structure();
        ids.iter()
            .filter_map(|id| match self.elements.get(*id) {
                Some(Element::Component(c)) => Some((*id, self.hung(c, &s)?)),
                _ => None,
            })
            .collect()
    }

    /// The length of hanger `id`'s rod, mm; none where nothing supports it, or its family has no rod.
    pub fn hanger_rod(&self, id: Id) -> Option<f64> {
        let Some(Element::Component(c)) = self.elements.get(id) else { return None };
        c.hangs?;
        c.params.get(own(self, self.families.get(&c.family)?, ROD_LENGTH)?)?.as_f64()
    }

    /// The box in plan round each floor and roof component `c`, element `id`, may cut: what it is on a face of, and what names it.
    fn slabs_cut_by(&self, id: Id, c: &Component) -> Vec<[f64; 4]> {
        if !self.families.get(&c.family).is_some_and(|f| f.forms.iter().any(|x| x.void)) {
            return Vec::new();
        }
        let on = match c.host {
            Some(Hosted { host: HostRef::Face { element, .. }, .. }) => self.elements.id(element),
            _ => None,
        };
        let named = self.elements.guid(id).map(|g| self.lookup().referrers(&g).collect::<Vec<_>>()).unwrap_or_default();
        on.into_iter()
            .chain(named)
            .filter_map(|slab| self.elements.get(slab).filter(|e| matches!(e, Element::Floor(_) | Element::Roof(_))))
            .filter_map(|e| boxed(self.slab_pieces(e).iter().flat_map(|(r, ..)| r.iter().copied())))
            .collect()
    }

    /// The hangers to work out again, each as it is to be: with `before` (the model a command started from), those the command
    /// made, moved or gave another host or type, those whose host it changed, and those near a floor, a roof or a beam it
    /// changed; without, every one. One the command moved keeps its new place on its host; one whose host moved goes with it,
    /// keeping its distance from the end that stayed.
    pub(crate) fn unsettled_hangers(&self, before: Option<&Model>) -> Vec<(Id, Component)> {
        let look = self.lookup();
        if look.hangers().next().is_none() {
            return Vec::new();
        }
        let hanger = |m: &Model, id: Id| match m.elements.get(id) {
            Some(Element::Component(c)) => c.hangs.map(|_| c.clone()),
            _ => None,
        };
        // A type's size, a family's shape or a language's words reach hangers no element's change names.
        let same = |b: &Model| self.types == b.types && self.families == b.families && self.language == b.language;
        // The runs the command made, which may be pieces of one it parted.
        let mut made: Vec<Id> = Vec::new();
        let candidates: BTreeSet<Id> = match before.filter(|b| same(b)).map(|b| (b, self.changed_since(b))) {
            Some((b, Changed::Ids(ids))) => {
                let mut out = BTreeSet::new();
                let mut boxes: Vec<[f64; 4]> = Vec::new();
                let mut all = false;
                for id in ids {
                    out.insert(id);
                    if b.elements.get(id).is_none() && self.elements.get(id).is_some_and(|e| RUNS.contains(&e.category())) {
                        made.push(id);
                    }
                    if let Some(g) = self.elements.guid(id) {
                        for r in look.referrers(&g) {
                            out.insert(r);
                            // What it cuts, or what stands on it, may reach another height now, and what holds that with it.
                            if matches!(self.elements.get(r), Some(Element::Component(_))) {
                                out.extend(self.hangers_on(self.guid(r)));
                            }
                        }
                    }
                    for e in [b.elements.get(id).map(|e| (b, e)), self.elements.get(id).map(|e| (self, e))].into_iter().flatten() {
                        match e.1.category() {
                            // What holds others up, or cuts what does, or stands them higher or lower.
                            "level" | "shaft" | "wall" => all = true,
                            "floor" | "roof" => boxes.extend(boxed(e.0.slab_pieces(e.1).iter().flat_map(|(r, ..)| r.iter().copied()))),
                            "beam" => boxes.extend(e.0.run_geom(e.1).and_then(|g| boxed(g.footprint().into_iter()))),
                            _ => {
                                if let Element::Component(c) = e.1 {
                                    boxes.extend(e.0.slabs_cut_by(id, c));
                                }
                            }
                        }
                    }
                }
                if all {
                    look.hangers().collect()
                } else {
                    if !boxes.is_empty() {
                        out.extend(look.hangers().filter(|id| {
                            hanger(self, *id).is_some_and(|c| {
                                boxes
                                    .iter()
                                    .any(|b| c.at.0 >= b[0] - 1.0 && c.at.1 >= b[1] - 1.0 && c.at.0 <= b[2] + 1.0 && c.at.1 <= b[3] + 1.0)
                            })
                        }));
                    }
                    out
                }
            }
            _ => look.hangers().collect(),
        };
        made.sort_unstable();
        let mut structure = None;
        let mut out = Vec::new();
        for id in candidates {
            let Some(mut c) = hanger(self, id) else { continue };
            let was = c.clone();
            let Some(mut h) = c.hangs else { continue };
            if let Some(b) = before {
                let moved = match b.elements.get(id) {
                    Some(Element::Component(p)) => p.hangs == c.hangs && (p.at != c.at || p.mirrored != c.mirrored),
                    // One made as a copy of another: its point says where it is.
                    _ => self.hold(&h).is_some_and(|x| x.at.dist(c.at) > 1e-3),
                };
                if moved {
                    if let Some(at) = self.hanger_at(h.host, c.at) {
                        h.at = at;
                    }
                } else if let (Some(from), Some(to)) =
                    (b.elements.get(h.host).and_then(|e| b.run_geom(e)), self.elements.get(h.host).and_then(|e| self.run_geom(e)))
                {
                    // Trimmed or stretched at its start alone, a run keeps what hangs from it where it is from its end.
                    let near = |p: [f64; 3], q: [f64; 3]| (0..2).all(|k| (p[k] - q[k]).abs() <= TOL);
                    if near(from.b, to.b) && !near(from.a, to.a) {
                        h.at[0] = micron(h.at[0] + to.plan_length() - from.plan_length());
                    }
                }
                c.hangs = Some(h);
                if !made.is_empty()
                    && self.hold(&h).is_some_and(|x| !x.on)
                    && let Some(piece) = b.elements.get(id).and_then(|_| self.on_piece(b, &was, &made))
                {
                    c.hangs = Some(piece);
                }
            }
            let s = structure.get_or_insert_with(|| self.structure());
            if let Some(next) = self.hung(&c, s)
                && next != was
            {
                out.push((id, next));
            }
        }
        out
    }

    /// The hangers in need of a word, by id: no structure over them, or off the end of what they hold.
    pub fn hanger_warnings(&self) -> Vec<String> {
        let look = self.lookup();
        let ids: Vec<Id> = look.hangers().collect();
        self.hanger_words(&ids)
    }

    /// [`Model::hanger_warnings`] of hangers `ids` alone.
    pub(crate) fn hanger_words(&self, ids: &[Id]) -> Vec<String> {
        let mut out = Vec::new();
        let mut structure = None;
        for &id in ids {
            let Some(Element::Component(c)) = self.elements.get(id) else { continue };
            let (Some(h), Some(hold)) = (c.hangs, c.hangs.and_then(|h| self.hold(&h))) else { continue };
            let host = self.elements.get(h.host).map_or("element", |e| e.category());
            let host = format!("{host} {}", self.shown(h.host));
            if !hold.on {
                out.push(format!("hanger {id} is off {host}, which it holds: move it back onto it, or delete it"));
                continue;
            }
            let s = structure.get_or_insert_with(|| self.structure());
            if self.support(s, hold.at, hold.top - hold.skin).is_none() {
                out.push(format!(
                    "hanger {id} of {host} has no structure over it: no floor, roof or beam is straight up from {}, {}, so its rod \
                     has no length; move it under one, or model the structure",
                    micron(hold.at.0).round(),
                    micron(hold.at.1).round()
                ));
            }
        }
        out
    }

    /// Whether component `c`, which says what it hangs, may: of a hanger's family, on something that hangs, and on nothing else.
    pub(crate) fn check_hanger(&self, who: &str, c: &Component, f: &Family) -> Result<(), String> {
        let Some(h) = &c.hangs else { return Ok(()) };
        if f.category != Category::Hanger {
            return Err(format!("{who}: it says what it hangs, and family `{}` isn't of category hanger", c.family));
        }
        if c.host.is_some() || c.tilt.is_some() || self.placed_by_points(c) {
            return Err(format!("{who}: a hanger is placed by what it holds: it takes no work plane, tilt or points of its own"));
        }
        if let Some(why) = self.hanger_refusal(h.host) {
            return Err(format!("{who}: {why}"));
        }
        if !h.at.iter().all(|v| v.is_finite() && v.abs() <= crate::model::MAX_COORD) {
            return Err(format!("{who}: its place on its host must be up to {} mm away, not {:?}", crate::model::MAX_COORD, h.at));
        }
        Ok(())
    }
}

/// The box round points, `[x0, y0, x1, y1]`; none of no points.
fn boxed(pts: impl Iterator<Item = P2>) -> Option<[f64; 4]> {
    pts.fold(None, |b: Option<[f64; 4]>, p| {
        Some(b.map_or([p.0, p.1, p.0, p.1], |b| [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)]))
    })
}

/// The instance parameter of `f` this module sets by the English name `name`, as the family calls it.
fn own<'a>(m: &Model, f: &'a Family, name: &str) -> Option<&'a str> {
    let said = m.language.word(name);
    f.parameters.iter().find(|p| p.instance && p.formula.is_none() && (p.name == name || p.name == said)).map(|p| p.name.as_str())
}

/// The way a hanger is turned with, for a preview: along a run of heading `angle`.
pub fn across(angle: f64) -> P2 {
    heading(angle).perp()
}

/// The hangers a command places on a run `length` mm long in plan: at the middles of `count` even stretches, or of as few as keep
/// two no further apart than `spacing`.
pub(crate) fn spread(length: f64, count: Option<usize>, spacing: Option<f64>) -> Vec<f64> {
    let n = count.or_else(|| spacing.map(|s| (length / s - 1e-9).ceil().max(1.0) as usize)).unwrap_or(1);
    (0..n).map(|k| length * (k as f64 + 0.5) / n as f64).collect()
}

/// `hosts` to their copies, for a copied hanger of a copied host.
pub(crate) fn onto(c: &mut Component, hosts: &BTreeMap<Guid, Guid>) {
    if let Some(h) = &mut c.hangs {
        h.host = hosts.get(&h.host).copied().unwrap_or(h.host);
    }
}
