//! Scope boxes, as Revit's: a named outline in plan between two heights, which grids, levels and views follow.
//!
//! A grid on a box (`Grid::scope_box`) runs where its line crosses the box's outline, from where it first goes in to where it
//! last comes out, its start `start_offset` mm before that and its end `end_offset` mm past it (negative: inside). A level on
//! one stretches over the box's plan bounds, its south-west corner `start_offset` mm out and its north-east one `end_offset`
//! mm out. A view on one is cropped to it: a plan to its plan bounds, a section or an elevation to as much of its line as
//! the box spans and to its heights, a 3D view's section box to the box. [`keep`] holds them to it after every command, so a
//! box moved, turned, resized or redrawn takes everything on it along, in every view at once.
//!
//! The outline is any simple ring, counter-clockwise (an L or any other shape, not only a rectangle); a rectangle turned is
//! its four corners turned. Detail: [scope boxes](../../../docs/areas/scope-boxes.md).

use std::collections::BTreeSet;
use std::ops::Not;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::{self, P2, micron};
use crate::ids::{Changed, Guid, Id};
use crate::model::{Element, Model, Section, SectionBox, TOL};

/// The category of a scope box, as `Element::category` names it.
pub const CATEGORY: &str = "scopebox";

/// How far a new box reaches below the lowest level, and above the highest, mm, when no heights are given.
pub const BELOW: f64 = 1000.0;
pub const ABOVE: f64 = 4000.0;

/// A scope box: a name, an outline in plan and the heights between which it stands.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopeBox {
    pub name: String,
    /// Its outline in plan, counter-clockwise, without the first corner again at the end: a simple ring of 3 or more.
    pub outline: Vec<P2>,
    /// The elevation of its bottom, mm.
    pub bottom: f64,
    /// The elevation of its top, mm.
    pub top: f64,
    /// The views it is hidden in, whatever it crosses (Revit's Views Visible: Invisible).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_in: Vec<Guid>,
    /// The views it is drawn in although it doesn't cross their plane (Views Visible: Visible).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shown_in: Vec<Guid>,
}

/// Whether `x` is 0: a datum's offset from its box's boundary is left out of a file then.
pub fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

/// A rectangle from corner `lo` to corner `hi`, turned `rotation` degrees counter-clockwise about its middle: its four
/// corners, counter-clockwise.
pub fn rectangle(lo: P2, hi: P2, rotation: f64) -> Vec<P2> {
    let (lo, hi) = (P2(lo.0.min(hi.0), lo.1.min(hi.1)), P2(lo.0.max(hi.0), lo.1.max(hi.1)));
    let mid = (lo + hi) * 0.5;
    let (s, c) = rotation.to_radians().sin_cos();
    let turn = |p: P2| {
        let d = p - mid;
        micron(mid + P2(d.0 * c - d.1 * s, d.0 * s + d.1 * c))
    };
    [lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)].into_iter().map(turn).collect()
}

impl ScopeBox {
    /// Its plan bounds: its south-west and north-east corners.
    pub fn bounds(&self) -> [P2; 2] {
        let mut lo = P2(f64::INFINITY, f64::INFINITY);
        let mut hi = P2(f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in &self.outline {
            lo = P2(lo.0.min(p.0), lo.1.min(p.1));
            hi = P2(hi.0.max(p.0), hi.1.max(p.1));
        }
        [lo, hi]
    }

    /// Where the line through `a` and `b` first goes into its outline and where it last comes out, as distances from `a`
    /// toward `b`, mm; none if it misses it, or only touches a corner.
    pub fn chord(&self, a: P2, b: P2) -> Option<(f64, f64)> {
        let u = (b - a).unit();
        if u == P2(0.0, 0.0) {
            return None;
        }
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        let mut take = |t: f64| {
            lo = lo.min(t);
            hi = hi.max(t);
        };
        for (p, q) in geom::ring_edges(&self.outline) {
            let d = q - p;
            let across = u.cross(d);
            if across.abs() < 1e-12 * d.length().max(1.0) {
                // Along it: its ends are where the line runs on it.
                if (p - a).cross(u).abs() <= 1e-6 {
                    take((p - a).dot(u));
                    take((q - a).dot(u));
                }
                continue;
            }
            let s = (p - a).cross(u) / across;
            if (-1e-9..=1.0 + 1e-9).contains(&s) {
                take((p - a).cross(d) / across);
            }
        }
        (hi - lo > TOL).then_some((lo, hi))
    }

    /// A grid's ends on it: the line from `start` to `end` as far as it crosses the outline, `start_offset` mm longer at
    /// its start and `end_offset` mm at its end. None when it misses the box or the offsets leave it no length.
    pub fn grid_ends(&self, start: P2, end: P2, start_offset: f64, end_offset: f64) -> Option<(P2, P2)> {
        let (t0, t1) = self.chord(start, end)?;
        let (t0, t1) = (t0 - start_offset, t1 + end_offset);
        // NaN offsets give no length either.
        if (t1 - t0 > TOL).not() {
            return None;
        }
        let u = (end - start).unit();
        Some((micron(start + u * t0), micron(start + u * t1)))
    }

    /// A level's extent on it: its plan bounds, the south-west corner `start_offset` mm out and the north-east one
    /// `end_offset` mm out. None when the offsets leave it no area.
    pub fn level_extent(&self, start_offset: f64, end_offset: f64) -> Option<[P2; 2]> {
        let [lo, hi] = self.bounds();
        let (lo, hi) = (micron(lo - P2(start_offset, start_offset)), micron(hi + P2(end_offset, end_offset)));
        (lo.0 < hi.0 - TOL && lo.1 < hi.1 - TOL).then_some([lo, hi])
    }

    /// A section's or an elevation's line and crop on it: the line kept where it runs, from as far back as the box reaches
    /// along it to as far on, and cropped to its heights.
    pub fn section_frame(&self, v: &Section) -> Option<(P2, P2, [f64; 2])> {
        let u = (v.end - v.start).unit();
        if u == P2(0.0, 0.0) {
            return None;
        }
        let along = self.outline.iter().map(|q| (*q - v.start).dot(u));
        let (lo, hi) = along.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), t| (lo.min(t), hi.max(t)));
        (hi - lo > TOL).then(|| (micron(v.start + u * lo), micron(v.start + u * hi), [self.bottom, self.top]))
    }

    /// A 3D view's section box on it: its plan bounds, from its bottom to its top.
    pub fn section_box(&self) -> SectionBox {
        let [lo, hi] = self.bounds();
        SectionBox { min: [lo.0, lo.1, self.bottom], max: [hi.0, hi.1, self.top], on: true }
    }

    /// Its outline with edge `k` (from corner `k` to the next) moved `offset` mm out (in, negative), square to itself: the
    /// edges either side keep their lines, so their corners slide along them. None for an edge it hasn't.
    pub fn edge_moved(&self, k: usize, offset: f64) -> Option<Vec<P2>> {
        let n = self.outline.len();
        if k >= n || n < 3 || !offset.is_finite() {
            return None;
        }
        let at = |i: usize| self.outline[i % n];
        let (a, b) = (at(k), at(k + 1));
        // Counter-clockwise, the inside is to the left: out is to the right.
        let out = (b - a).unit().perp() * -1.0;
        if out == P2(0.0, 0.0) {
            return None;
        }
        let (a2, b2) = (a + out * offset, b + out * offset);
        // Each moved corner where the moved edge meets its neighbour's line, or straight out where they run on together.
        let meet = |p: P2, q: P2, fallback: P2| geom::line_intersection(a2, b2, p, q).filter(|x| x.is_finite()).unwrap_or(fallback);
        let mut ring = self.outline.clone();
        ring[k] = micron(meet(at(k + n - 1), a, a2));
        ring[(k + 1) % n] = micron(meet(b, at(k + 2), b2));
        Some(ring)
    }

    /// Whether it is drawn in view `view` (a plan, a section, an elevation or a 3D view, by GUID): hidden there, never;
    /// shown there, always; else where it `crosses` the view's plane, as Revit's Automatic.
    pub fn drawn_in(&self, view: Option<Guid>, crosses: bool) -> bool {
        match view {
            Some(v) if self.hidden_in.contains(&v) => false,
            Some(v) if self.shown_in.contains(&v) => true,
            _ => crosses,
        }
    }

    /// Whether a plan at `elevation` crosses it: its cut is between its bottom and its top.
    pub fn crossed_at(&self, elevation: f64) -> bool {
        (self.bottom - TOL..=self.top + TOL).contains(&elevation)
    }
}

/// The scope boxes element `e` follows: a grid's or a level's as a datum, and a view's (a level's own plan's, a plan view's,
/// a section's, an elevation's, a 3D view's) that crops it.
pub fn followed(e: &Element) -> impl Iterator<Item = Guid> {
    let (datum, view) = match e {
        Element::Grid(g) => (g.scope_box, None),
        Element::Level(l) => (l.scope_box, l.view_scope_box),
        Element::PlanView(v) => (None, v.scope_box),
        Element::Section(v) | Element::Elevation(v) => (None, v.scope_box),
        Element::View3D(v) => (None, v.scope_box),
        _ => (None, None),
    };
    datum.into_iter().chain(view)
}

/// Element `e` as its scope boxes in `m` make it: none when they change nothing (or it follows none, or one it can't reach).
pub fn follow(m: &Model, e: &Element) -> Option<Element> {
    let boxed = |g: Option<Guid>| match g.and_then(|g| m.elements.get(g)) {
        Some(Element::ScopeBox(b)) => Some(b),
        _ => None,
    };
    let mut new = e.clone();
    match &mut new {
        Element::Grid(g) => {
            let b = boxed(g.scope_box)?;
            (g.start, g.end) = b.grid_ends(g.start, g.end, g.start_offset, g.end_offset)?;
        }
        Element::Level(l) => {
            if let Some(b) = boxed(l.scope_box)
                && let Some(extent) = b.level_extent(l.start_offset, l.end_offset)
            {
                l.extent = Some(extent);
            }
            if let Some(b) = boxed(l.view_scope_box) {
                l.crop = Some(b.bounds().map(micron));
            }
        }
        Element::PlanView(v) => v.crop = Some(boxed(v.scope_box)?.bounds().map(micron)),
        Element::Section(v) | Element::Elevation(v) => {
            let (start, end, crop) = boxed(v.scope_box)?.section_frame(v)?;
            (v.start, v.end, v.crop) = (start, end, Some(crop));
        }
        Element::View3D(v) => v.section_box = Some(boxed(v.scope_box)?.section_box()),
        _ => return None,
    }
    (new != *e).then_some(new)
}

/// After a command: every scope box it made or changed wound counter-clockwise, and every grid, level and view on one it
/// made or changed, or on a box it changed, held to its box ([`follow`]). Without the command's changes to go by, all of them.
pub(crate) fn keep(s: &mut Session, before: &Model, verified: bool) {
    let m = &s.model;
    let changed: Vec<Id> = match (verified, m.changed_since(before)) {
        (true, Changed::Ids(ids)) => ids.into_iter().collect(),
        _ => m.elements.keys().copied().collect(),
    };
    // Its outline counter-clockwise, as the rules for a box and its edges' numbers take it.
    let wound: Vec<(Id, ScopeBox)> = changed
        .iter()
        .filter_map(|id| match m.elements.get(*id) {
            Some(Element::ScopeBox(b)) if geom::area(&b.outline) < 0.0 => {
                let mut b = b.clone();
                b.outline.reverse();
                Some((*id, b))
            }
            _ => None,
        })
        .collect();
    if !wound.is_empty() {
        let m = s.model_mut();
        for (id, b) in wound {
            m.elements.insert(id, Element::ScopeBox(b));
        }
    }
    let m = &s.model;
    let boxes: Vec<Guid> =
        changed.iter().filter(|id| matches!(m.elements.get(**id), Some(Element::ScopeBox(_)))).map(|id| m.guid(*id)).collect();
    let mut on: BTreeSet<Id> =
        changed.iter().copied().filter(|id| m.elements.get(*id).is_some_and(|e| followed(e).next().is_some())).collect();
    if !boxes.is_empty() {
        let lookup = m.lookup();
        on.extend(boxes.iter().flat_map(|g| lookup.referrers(g)));
    }
    let moved: Vec<(Id, Element)> = on.into_iter().filter_map(|id| Some((id, follow(m, m.elements.get(id)?)?))).collect();
    if moved.is_empty() {
        return;
    }
    let m = s.model_mut();
    for (id, e) in moved {
        m.elements.insert(id, e);
    }
}

/// The rules on scope box `id` and on what follows one, which [`Model::check`] holds every element to.
pub(crate) fn check(m: &Model, id: Id, e: &Element) -> Result<(), String> {
    let who = format!("{} {id}", e.category());
    let boxed = |g: Guid, what: &str| match m.elements.get(g) {
        Some(Element::ScopeBox(b)) => Ok(b),
        Some(other) => Err(format!("{who}: its {what} is {} {}, not a scope box", other.category(), m.elements.id(g).unwrap_or(0))),
        None => Err(format!("{who}: its {what} is no element of the project")),
    };
    let offsets = |a: f64, b: f64| -> Result<(), String> {
        for (k, x) in [("start_offset", a), ("end_offset", b)] {
            if !x.is_finite() || x.abs() > crate::model::MAX_COORD {
                return Err(format!("{who}: its `{k}` is {x}; give a finite number of mm, positive past the box's boundary"));
            }
        }
        Ok(())
    };
    match e {
        Element::ScopeBox(b) => {
            if b.name.trim().is_empty() || b.name.len() > crate::model::MAX_TEXT {
                return Err(format!("{who}: a scope box needs a name of 1 to {} bytes", crate::model::MAX_TEXT));
            }
            if b.outline.len() < 3 || b.outline.len() > crate::model::MAX_POINTS {
                return Err(format!("{who}: its outline needs 3 to {} corners", crate::model::MAX_POINTS));
            }
            for p in &b.outline {
                if !p.is_finite() || p.0.abs() > crate::model::MAX_COORD || p.1.abs() > crate::model::MAX_COORD {
                    return Err(format!("{who}: its outline has a corner at {p:?}, off the plan"));
                }
            }
            if geom::area(&b.outline).abs() <= TOL * TOL {
                return Err(format!("{who}: its outline encloses no area"));
            }
            crate::site::check(&who, &b.outline).map_err(|e| e.replace("its boundary", "its outline"))?;
            for (k, z) in [("bottom", b.bottom), ("top", b.top)] {
                if !z.is_finite() || z.abs() > crate::model::MAX_COORD {
                    return Err(format!("{who}: its `{k}` is {z}; give an elevation in mm"));
                }
            }
            if b.top <= b.bottom + TOL {
                return Err(format!("{who}: its top ({} mm) must be above its bottom ({} mm)", b.top, b.bottom));
            }
            for g in b.hidden_in.iter().chain(&b.shown_in) {
                if !m.elements.get(*g).is_some_and(is_view) {
                    return Err(format!("{who}: it is shown or hidden in {g:?}, which is no plan, section, elevation or 3D view"));
                }
            }
            if let Some(g) = b.hidden_in.iter().find(|g| b.shown_in.contains(g)) {
                return Err(format!("{who}: it is both hidden and shown in view {}: take it off one", m.elements.id(*g).unwrap_or(0)));
            }
            let guid = m.guid(id);
            for other in m.rare(CATEGORY) {
                if other != id
                    && let Some(Element::ScopeBox(o)) = m.elements.get(other)
                    && o.name == b.name
                {
                    return Err(format!("{who}: scope box {other} is already named `{}`; give this one another name", b.name));
                }
            }
            // What is on it must still meet it: a level within its heights, a grid across its outline.
            for on in m.lookup().referrers(&guid) {
                match m.elements.get(on) {
                    Some(Element::Level(l)) if l.scope_box == Some(guid) && !b.crossed_at(l.elevation) => {
                        return Err(format!(
                            "{who} `{}`: level {on} `{}` at {} mm is on it, but it runs from {} to {} mm: take its top or bottom past the level, or take the level off it (`scope_box: null`)",
                            b.name, l.name, l.elevation, b.bottom, b.top
                        ));
                    }
                    Some(Element::Grid(g))
                        if g.scope_box == Some(guid) && b.grid_ends(g.start, g.end, g.start_offset, g.end_offset).is_none() =>
                    {
                        return Err(format!(
                            "{who} `{}`: grid {on} `{}` is on it, but no longer crosses it (or its offsets leave it no length): move it or the box, or take the grid off it (`scope_box: null`)",
                            b.name, g.name
                        ));
                    }
                    _ => {}
                }
            }
        }
        Element::Grid(g) => {
            offsets(g.start_offset, g.end_offset)?;
            match g.scope_box {
                Some(sb) => {
                    let b = boxed(sb, "scope box")?;
                    if b.grid_ends(g.start, g.end, g.start_offset, g.end_offset).is_none() {
                        return Err(format!(
                            "{who}: it doesn't cross scope box `{}` (or its offsets leave it no length): move it to cross the box, or change its offsets",
                            b.name
                        ));
                    }
                }
                None if g.start_offset != 0.0 || g.end_offset != 0.0 => {
                    return Err(format!("{who}: its offsets are from a scope box's boundary, and it is on none: give it a `scope_box`"));
                }
                None => {}
            }
        }
        Element::Level(l) => {
            offsets(l.start_offset, l.end_offset)?;
            match l.scope_box {
                Some(sb) => {
                    let b = boxed(sb, "scope box")?;
                    if !b.crossed_at(l.elevation) {
                        return Err(format!(
                            "{who}: at {} mm it is outside scope box `{}`, which runs from {} to {} mm: change the box's heights or the level's elevation",
                            l.elevation, b.name, b.bottom, b.top
                        ));
                    }
                    if b.level_extent(l.start_offset, l.end_offset).is_none() {
                        return Err(format!("{who}: its offsets leave it no extent on scope box `{}`", b.name));
                    }
                }
                None if l.start_offset != 0.0 || l.end_offset != 0.0 => {
                    return Err(format!("{who}: its offsets are from a scope box's boundary, and it is on none: give it a `scope_box`"));
                }
                None => {}
            }
            if let Some(sb) = l.view_scope_box {
                boxed(sb, "plan's scope box")?;
            }
        }
        Element::PlanView(v) => {
            if let Some(sb) = v.scope_box {
                boxed(sb, "scope box")?;
            }
        }
        Element::Section(v) | Element::Elevation(v) => {
            if let Some(sb) = v.scope_box {
                let b = boxed(sb, "scope box")?;
                if b.section_frame(v).is_none() {
                    return Err(format!("{who}: its line has no length across scope box `{}`", b.name));
                }
            }
        }
        Element::View3D(v) => {
            if let Some(sb) = v.scope_box {
                boxed(sb, "scope box")?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Whether `e` is a view a scope box can be shown or hidden in.
pub fn is_view(e: &Element) -> bool {
    matches!(e, Element::Level(_) | Element::PlanView(_) | Element::Section(_) | Element::Elevation(_) | Element::View3D(_))
}

/// Element `e` let go of the scope boxes in `gone`: a datum keeps the extent it has, a view its crop, and its offsets go
/// (they were from that box's boundary); a box is no longer shown or hidden in a view that goes. Whether it changed.
pub(crate) fn release(e: &mut Element, gone: &BTreeSet<Guid>) -> bool {
    let off = |g: &mut Option<Guid>| g.take_if(|g| gone.contains(g)).is_some();
    match e {
        Element::Grid(g) => {
            let let_go = off(&mut g.scope_box);
            if let_go {
                (g.start_offset, g.end_offset) = (0.0, 0.0);
            }
            let_go
        }
        Element::Level(l) => {
            let let_go = off(&mut l.scope_box);
            if let_go {
                (l.start_offset, l.end_offset) = (0.0, 0.0);
            }
            off(&mut l.view_scope_box) | let_go
        }
        Element::PlanView(v) => off(&mut v.scope_box),
        Element::Section(v) | Element::Elevation(v) => off(&mut v.scope_box),
        Element::View3D(v) => off(&mut v.scope_box),
        Element::ScopeBox(b) => {
            let n = b.hidden_in.len() + b.shown_in.len();
            b.hidden_in.retain(|g| !gone.contains(g));
            b.shown_in.retain(|g| !gone.contains(g));
            n != b.hidden_in.len() + b.shown_in.len()
        }
        _ => false,
    }
}

/// The names the project's scope boxes have.
pub fn names(m: &Model) -> BTreeSet<String> {
    m.rare(CATEGORY)
        .into_iter()
        .filter_map(|id| match m.elements.get(id) {
            Some(Element::ScopeBox(b)) => Some(b.name.clone()),
            _ => None,
        })
        .collect()
}

/// `base`, or `base 2`, `base 3`… : a name no scope box of `m` has.
pub fn free_name(m: &Model, base: &str) -> String {
    let taken = names(m);
    if !taken.contains(base) {
        return base.to_string();
    }
    (2..).map(|k| format!("{base} {k}")).find(|n| !taken.contains(n)).unwrap_or_default()
}

/// `scope_box`: a new scope box, from its outline, a sketch or two corners (turned), between two heights.
pub(crate) fn command(s: &mut Session, p: &Value) -> Result<Value, String> {
    use crate::commands::{bad, num, only, point_opt, points, ring, sketched, string};
    let c = "scope_box";
    only(c, p, &["name", "outline", "sketch", "min", "max", "rotation", "bottom", "top"])?;
    let m = &s.model;
    let corners = (point_opt(c, p, "min")?, point_opt(c, p, "max")?);
    let rotation = num(c, p, "rotation")?;
    let given = |k: &str| p.get(k).is_some_and(|v| !v.is_null());
    let outline = match (sketched(c, p, "", &[])?, given("outline"), corners) {
        (Some(_), true, _) | (Some(_), _, (Some(_), _) | (_, Some(_))) | (None, true, (Some(_), _) | (_, Some(_))) => {
            return Err(bad(c, "give its outline one way: `outline`, `sketch`, or the corners `min` and `max`"));
        }
        (Some((r, _)), false, _) if r.holes.is_empty() => r.outer,
        (Some(_), false, _) => return Err(bad(c, "the sketch has a loop inside its outline; a scope box is one ring: draw it without")),
        (None, true, _) => ring(points(c, p, "outline")?),
        (None, false, (Some(lo), Some(hi))) => {
            let r = rotation.unwrap_or(0.0);
            if !r.is_finite() {
                return Err(bad(c, format!("`rotation` is {r}; give degrees, counter-clockwise")));
            }
            rectangle(lo, hi, r)
        }
        (None, false, _) => return Err(bad(c, "give its outline: `outline` [[x, y], …], a `sketch`, or the corners `min` and `max`")),
    };
    if rotation.is_some() && corners.0.is_none() {
        return Err(bad(c, "`rotation` turns the rectangle of `min` and `max`; an outline is turned as it is given"));
    }
    let mut outline: Vec<P2> = outline.into_iter().map(micron).collect();
    if geom::area(&outline) < 0.0 {
        outline.reverse();
    }
    let levels = m.levels();
    let lowest = levels.iter().map(|(_, l)| l.elevation).fold(f64::INFINITY, f64::min);
    let highest = levels.iter().map(|(_, l)| l.elevation).fold(f64::NEG_INFINITY, f64::max);
    let (lowest, highest) = if lowest.is_finite() { (lowest, highest) } else { (0.0, 0.0) };
    let bottom = num(c, p, "bottom")?.unwrap_or(lowest - BELOW);
    let top = num(c, p, "top")?.unwrap_or(highest + ABOVE);
    let name = match string(c, p, "name")? {
        Some(n) => n,
        None => {
            let word = m.language.word(bimcraft_i18n::msg!("Scope Box"));
            let taken = names(m);
            (1..).map(|k| format!("{word} {k}")).find(|n| !taken.contains(n)).unwrap_or_default()
        }
    };
    let b = ScopeBox { name: name.clone(), outline, bottom, top, hidden_in: Vec::new(), shown_in: Vec::new() };
    let [lo, hi] = b.bounds();
    let id = s.model_mut().insert(Element::ScopeBox(b));
    Ok(json!({"id": id, "name": name, "bounds": [lo, hi]}))
}

/// `scope_box_edge`: one edge of a scope box moved out (or in) square to itself, by a distance or to a point.
pub(crate) fn edge_command(s: &mut Session, p: &Value) -> Result<Value, String> {
    use crate::commands::{bad, id_opt, num, only, point_opt};
    let c = "scope_box_edge";
    only(c, p, &["id", "edge", "offset", "to"])?;
    let m = &s.model;
    let g = id_opt(c, p, "id")?.ok_or_else(|| bad(c, "`id`, the scope box, is required"))?;
    let id = m.elements.id(g).ok_or_else(|| bad(c, format!("no element {g:?}")))?;
    let Some(Element::ScopeBox(b)) = m.elements.get(id) else {
        return Err(bad(c, format!("{id} isn't a scope box")));
    };
    let n = b.outline.len();
    let k = p.get("edge").and_then(Value::as_u64).and_then(|k| usize::try_from(k).ok()).filter(|k| *k < n).ok_or_else(|| {
        bad(c, format!("`edge` is the number of one of its {n} edges, 0 to {}: edge k runs from corner k to the next", n - 1))
    })?;
    let offset = match (num(c, p, "offset")?, point_opt(c, p, "to")?) {
        (Some(_), Some(_)) => return Err(bad(c, "give `offset` or `to`, not both")),
        (Some(d), None) if d.is_finite() && d.abs() <= crate::model::MAX_COORD => d,
        (Some(d), None) => return Err(bad(c, format!("`offset` is {d}; give mm, out of the box positive"))),
        // To a point: as far out as the point stands past the edge's line.
        (None, Some(q)) => {
            let (a, b2) = (b.outline[k], b.outline[(k + 1) % n]);
            (q - a).dot((b2 - a).unit().perp() * -1.0)
        }
        (None, None) => return Err(bad(c, "give `offset` (mm, out of the box positive) or `to` [x, y]")),
    };
    let outline = b.edge_moved(k, offset).ok_or_else(|| bad(c, format!("edge {k} of scope box {id} can't be moved")))?;
    let mut new = b.clone();
    new.outline = outline;
    let [lo, hi] = new.bounds();
    s.model_mut().elements.insert(id, Element::ScopeBox(new));
    Ok(json!({"id": id, "edge": k, "offset": offset, "bounds": [lo, hi]}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> ScopeBox {
        ScopeBox {
            name: "A".into(),
            outline: rectangle(P2(0.0, 0.0), P2(10_000.0, 8_000.0), 0.0),
            bottom: -1000.0,
            top: 9000.0,
            hidden_in: vec![],
            shown_in: vec![],
        }
    }

    #[test]
    fn a_grid_runs_where_its_line_crosses_the_outline_and_its_offsets_take_it_past_or_short() {
        let b = square();
        assert_eq!(b.grid_ends(P2(2000.0, 3000.0), P2(2000.0, 4000.0), 0.0, 0.0), Some((P2(2000.0, 0.0), P2(2000.0, 8000.0))));
        assert_eq!(b.grid_ends(P2(2000.0, 3000.0), P2(2000.0, 4000.0), 500.0, -1000.0), Some((P2(2000.0, -500.0), P2(2000.0, 7000.0))));
        // Drawn the other way, its start is still where it started.
        assert_eq!(b.grid_ends(P2(2000.0, 4000.0), P2(2000.0, 3000.0), 0.0, 0.0), Some((P2(2000.0, 8000.0), P2(2000.0, 0.0))));
        assert_eq!(b.grid_ends(P2(20_000.0, 0.0), P2(20_000.0, 1.0), 0.0, 0.0), None, "a grid that misses it");
        assert_eq!(b.grid_ends(P2(2000.0, 0.0), P2(2000.0, 1.0), -4000.0, -4000.0), None, "offsets that leave it nothing");
    }

    #[test]
    fn an_l_shaped_box_takes_a_grid_from_where_it_first_goes_in_to_where_it_last_comes_out() {
        // An L: the full width along the south, the west half up to the north.
        let l = ScopeBox {
            outline: vec![P2(0.0, 0.0), P2(10_000.0, 0.0), P2(10_000.0, 4000.0), P2(5000.0, 4000.0), P2(5000.0, 8000.0), P2(0.0, 8000.0)],
            ..square()
        };
        assert_eq!(l.grid_ends(P2(8000.0, 1.0), P2(8000.0, 2.0), 0.0, 0.0), Some((P2(8000.0, 0.0), P2(8000.0, 4000.0))));
        assert_eq!(l.grid_ends(P2(2000.0, 1.0), P2(2000.0, 2.0), 0.0, 0.0), Some((P2(2000.0, 0.0), P2(2000.0, 8000.0))));
        // Along its inner edge.
        assert_eq!(l.grid_ends(P2(5000.0, 1.0), P2(5000.0, 2.0), 0.0, 0.0), Some((P2(5000.0, 0.0), P2(5000.0, 8000.0))));
        assert_eq!(l.level_extent(100.0, 200.0), Some([P2(-100.0, -100.0), P2(10_200.0, 8200.0)]));
    }

    #[test]
    fn an_edge_moves_square_to_itself_and_its_neighbours_keep_their_lines() {
        let b = square();
        let wider = b.edge_moved(1, 1000.0).unwrap();
        assert_eq!(wider, vec![P2(0.0, 0.0), P2(11_000.0, 0.0), P2(11_000.0, 8000.0), P2(0.0, 8000.0)]);
        let turned = ScopeBox { outline: rectangle(P2(0.0, 0.0), P2(10_000.0, 8_000.0), 90.0), ..square() };
        let moved = turned.edge_moved(0, 500.0).unwrap();
        assert!((geom::area(&moved) - (10_000.0 * 8500.0)).abs() < 1.0, "turned, an edge still moves square to itself: {moved:?}");
        assert_eq!(b.edge_moved(4, 1.0), None);
    }

    #[test]
    fn a_rectangle_turned_keeps_its_middle_and_its_size() {
        let r = rectangle(P2(0.0, 0.0), P2(4000.0, 2000.0), 90.0);
        assert_eq!(r, vec![P2(3000.0, -1000.0), P2(3000.0, 3000.0), P2(1000.0, 3000.0), P2(1000.0, -1000.0)]);
        assert!(geom::area(&r) > 0.0, "counter-clockwise");
    }
}
