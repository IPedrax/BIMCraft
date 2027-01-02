//! Framing systems that lay beams: the project's own beams, of one of its beam types (steel, concrete or timber alike), side by
//! side across a contour: at regular intervals strictly between its start and end. Edge beams are drawn separately. The type
//! (`FramingSystemType::beam_type`, with its `start`, `spacing`, `end`, `layout` and `direction`) says what every system of it
//! lays, and a system's `rule` what it lays otherwise. Its beams are elements like any other beam, so schedules, tags,
//! quantities and IFC have them as they have the others. A system of studs, plates and headers follows a Framing Rule instead
//! ([`super`]).
//!
//! What a system lays is worked out from the model whenever it is asked for ([`laid`]). After each command the systems whose
//! answer changed follow it ([`keep`]), whatever command changed it and in that command's undo step. Laid otherwise (another
//! spacing, start, end, layout, direction or outer contour), a system lays all its beams again ([`lay`]), each keeping its id and
//! GUID while there is a place for it, so its tags and dimensions stay. Whatever else changes, its beam type, its level or
//! where it stands, goes to the beams it has ([`follow`]): those deleted by hand stay out, and those moved, shortened or given
//! another type by hand stay so. Adding an inner loop cuts the beams as they stand ([`cut`]). A host floor and the system
//! have independent openings.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::Layout;
use crate::engine::Session;
use crate::geom::{P2, Similarity, micron};
use crate::model::{Element, FramingSystem, FramingSystemType, Guid, Id, Justify, MAX_COORD, Model, Run, SystemKind, TOL};
use crate::phasing::{CREATED, DEMOLISHED, OPTION};
use crate::walls;

/// The most members a system may lay.
pub const MAX_MEMBERS: usize = 5000;
/// How far apart a system's beams stand until it says, mm.
pub const SPACING: f64 = 1200.0;
/// How far apart two points may be and still be one, mm: what rounding leaves of a contour that was turned.
const SAME: f64 = 0.1;

/// How to use the spacing across a bay. Fixed centres start at the chosen reference. A maximum divides the
/// distance between the two limits into equal spaces, including the spaces next to those limits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpacingRule {
    #[default]
    Fixed,
    Maximum,
}

impl SpacingRule {
    fn pitch(self, span: f64, spacing: f64) -> f64 {
        match self {
            Self::Fixed => spacing,
            Self::Maximum => {
                let count = span / spacing;
                // Unit conversions can put a whole number of spaces just above an integer.
                let n = if (count.round() - count).abs() < 1e-9 { count.round() } else { count.ceil() };
                span / n.max(1.0)
            }
        }
    }
}

/// What a system of beams lays: its beam type, how far apart its beams stand and what that is measured from, the way they
/// run, in degrees from east, 0 up to 180, and the two limits of the layout measured from the contour
/// ([`Grid`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub beam_type: String,
    pub spacing: f64,
    pub layout: Layout,
    pub spacing_rule: SpacingRule,
    pub direction: f64,
    pub start: Option<f64>,
    pub end: Option<f64>,
}

/// What system `sys` lays, its own settings over its type's; none, it lays no beams: it follows a Framing Rule, or holds
/// what was put in it.
pub fn settings(m: &Model, sys: &FramingSystem) -> Option<Settings> {
    let t = m.types.framing_system.get(&sys.type_name).filter(|t| t.lays_beams());
    let own = sys.rule.beam_type.as_ref().filter(|n| !n.trim().is_empty());
    let beam_type = own.or_else(|| t.and_then(|t| t.beam_type.as_ref()))?.clone();
    let direction = sys.rule.direction.as_deref().or_else(|| t.and_then(|t| t.direction.as_deref()));
    Some(Settings {
        beam_type,
        spacing: sys.rule.spacing.or_else(|| t.and_then(|t| t.spacing)).unwrap_or(SPACING),
        spacing_rule: sys.rule.spacing_rule.or_else(|| t.and_then(|t| t.spacing_rule)).unwrap_or_default(),
        layout: sys.rule.layout.or_else(|| t.and_then(|t| t.layout)).unwrap_or_default(),
        direction: bearing(direction).unwrap_or(0.0),
        start: sys.rule.start.or_else(|| t.and_then(|t| t.start)),
        end: sys.rule.end.or_else(|| t.and_then(|t| t.end)),
    })
}

/// The centres resulting from a maximum, independent of any holes or beams edited individually.
pub fn actual_spacing(m: &Model, sys: &FramingSystem, set: &Settings) -> Option<f64> {
    let (ring, _) = across(m, sys)?;
    let (_, normal) = axes(set.direction);
    let (lo, hi) = ring.iter().map(|p| p.dot(normal)).fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
    let span = hi - lo - set.start.unwrap_or(0.0) - set.end.unwrap_or(0.0);
    (span > 0.01).then(|| set.spacing_rule.pitch(span, set.spacing))
}

/// The degrees from east, 0 up to 180, of a direction as a type or a system gives it: `x` (east, as none), `y` (north) or a
/// number of degrees.
pub fn bearing(direction: Option<&str>) -> Result<f64, String> {
    match direction.map(str::trim) {
        None | Some("" | "x" | "X") => Ok(0.0),
        Some("y" | "Y") => Ok(90.0),
        Some(n) => match n.trim_end_matches('°').trim().parse::<f64>() {
            Ok(d) if (-360.0..=360.0).contains(&d) => Ok(tidy(d)),
            _ => Err(format!("`direction` is x, y or degrees from east (-360 to 360), not `{n}`")),
        },
    }
}

/// `degrees` within 0 up to 180, to a millionth.
fn tidy(degrees: f64) -> f64 {
    let d = (degrees.rem_euclid(180.0) * 1e6).round() / 1e6;
    if d >= 180.0 { 0.0 } else { d }
}

/// A direction of `degrees` from east as a type or a system holds it: [`bearing`]'s other way.
pub fn direction_name(degrees: f64) -> String {
    match tidy(degrees) {
        0.0 => "x".into(),
        90.0 => "y".into(),
        d => format!("{d}"),
    }
}

/// The unit way members running at `degrees` go, and the one their spacing is counted along: north for those along x, east for
/// those along y, and between them for the others.
fn axes(degrees: f64) -> (P2, P2) {
    match tidy(degrees) {
        0.0 => (P2(1.0, 0.0), P2(0.0, 1.0)),
        90.0 => (P2(0.0, 1.0), P2(1.0, 0.0)),
        d => {
            let (sin, cos) = d.to_radians().sin_cos();
            let along = P2(cos, sin);
            (along, if d < 90.0 { along.perp() } else { along.perp() * -1.0 })
        }
    }
}

/// The start and end offsets set the limits of the layout. Only a Framing Rule places members at those limits
/// (by default half a section in). A beam system leaves both limits free for independent beams.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub include_edges: bool,
    pub width: f64,
    pub spacing: f64,
    pub layout: Layout,
    pub spacing_rule: SpacingRule,
    pub direction: f64,
    pub start: Option<f64>,
    pub end: Option<f64>,
}

/// A member of a [`Grid`]: how far along the spacing its axis lies, which piece of it this is where the contour cuts it in
/// several, and its ends.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub station: f64,
    pub piece: usize,
    pub start: P2,
    pub end: P2,
}

/// The members across the contour, clipped to its outline and any holes drawn in it.
pub fn lines(ring: &[P2], holes: &[Vec<P2>], grid: &Grid) -> Result<Vec<Line>, String> {
    if ring.len() < 3 {
        return Err("its contour has fewer than three points".into());
    }
    if !(grid.spacing.is_finite() && grid.spacing > 0.0) {
        return Err("its spacing is not a length above zero".into());
    }
    let (along, across) = axes(grid.direction);
    // In the grid's own frame: along the members, and across them.
    let local = |ring: &[P2]| ring.iter().map(|p| P2(p.dot(along), p.dot(across))).collect::<Vec<P2>>();
    let (ring, holes) = (local(ring), holes.iter().map(|h| local(h)).collect::<Vec<_>>());
    let (lo, hi) = ring.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.1), hi.max(p.1)));
    let edge = |given: Option<f64>| given.unwrap_or(if grid.include_edges { grid.width.max(0.0) / 2.0 } else { 0.0 });
    let (mut first, mut last) = (lo + edge(grid.start), hi - edge(grid.end));
    if ![lo, hi, first, last].iter().all(|x| x.is_finite()) {
        return Err("its contour has no finite extent".into());
    }
    // A Framing Rule still lays a single member if the two edge members would cross.
    if grid.include_edges && last < first {
        first = (first + last) / 2.0;
        last = first;
    }
    let over = || format!("its contour needs more than {MAX_MEMBERS} members: use a wider spacing");
    let mut stations = if grid.include_edges { vec![first] } else { Vec::new() };
    if last - first > 0.01 {
        let spacing = grid.spacing_rule.pitch(last - first, grid.spacing);
        let fit = (last - first) / spacing;
        if fit > (MAX_MEMBERS + 1) as f64 {
            return Err(over());
        }
        // Treat an integral number of spaces as such even after a rotation or a unit conversion.
        let between = if (fit.round() - fit).abs() < 1e-9 { fit.round() } else { fit.floor() };
        let rest = (last - first) - between * spacing;
        let lead = match grid.layout {
            Layout::Start => 0.0,
            Layout::End => rest,
            Layout::Centre => rest / 2.0,
        };
        let inner = (0..=between as usize).map(|k| first + lead + k as f64 * spacing);
        stations.extend(inner.filter(|s| *s > first + 0.01 && *s < last - 0.01));
        if grid.include_edges {
            stations.push(last);
        }
    }
    let mut out = Vec::new();
    for station in stations.into_iter().filter(|s| (lo - 0.01..=hi + 0.01).contains(s)) {
        // One along an edge is as long as the contour is there.
        let inside = station.max(lo + 0.01).min(hi - 0.01);
        for (piece, (a, b)) in spans(&ring, &holes, inside).into_iter().enumerate() {
            if b - a < TOL {
                continue;
            }
            if out.len() >= MAX_MEMBERS {
                return Err(over());
            }
            let at = |s: f64| micron(along * s + across * station);
            out.push(Line { station, piece, start: at(a), end: at(b) });
        }
    }
    Ok(out)
}

/// The stretches of `ring` the line at `station` crosses, less those inside any of `holes`: `(from, to)` along it, paired
/// across the polygon so a concave contour leaves its gaps, and split where a hole cuts them.
fn spans(ring: &[P2], holes: &[Vec<P2>], station: f64) -> Vec<(f64, f64)> {
    without_holes(crossings(ring, station), holes.iter().flat_map(|h| crossings(h, station)))
}

fn crossings(ring: &[P2], station: f64) -> Vec<(f64, f64)> {
    let mut hits: Vec<f64> = Vec::new();
    for (p, q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        if (p.1 <= station) == (q.1 <= station) || (p.1 - q.1).abs() < 1e-9 {
            continue;
        }
        hits.push(p.0 + (station - p.1) / (q.1 - p.1) * (q.0 - p.0));
    }
    hits.sort_by(f64::total_cmp);
    hits.iter().step_by(2).zip(hits.iter().skip(1).step_by(2)).map(|(&a, &b)| (a, b)).filter(|(a, b)| b > a).collect::<Vec<_>>()
}

fn without_holes(mut spans: Vec<(f64, f64)>, cuts: impl Iterator<Item = (f64, f64)>) -> Vec<(f64, f64)> {
    for (a, b) in cuts {
        spans = spans
            .into_iter()
            .flat_map(|(s, e)| if b <= s || a >= e { [Some((s, e)), None] } else { [Some((s, a.min(e))), Some((b.max(s), e))] })
            .flatten()
            .filter(|(s, e)| e - s > 1e-9)
            .collect();
    }
    spans
}

/// A system's contour in plan: its `outline`, else its `envelope`, else its host's outline, with the holes no member is laid in.
pub fn contour(m: &Model, sys: &FramingSystem) -> Option<(Vec<P2>, Vec<Vec<P2>>)> {
    // The box its grips gave it wins, as it does in a plan; Edit Boundary clears it, leaving `outline`.
    if let Some([lo, hi]) = sys.envelope {
        return Some((vec![P2(lo[0], lo[1]), P2(hi[0], lo[1]), P2(hi[0], hi[1]), P2(lo[0], hi[1])], Vec::new()));
    }
    if let Some(outline) = &sys.outline
        && outline.len() >= 3
    {
        return Some((outline.clone(), sys.holes.clone()));
    }
    let host = sys.host.and_then(|g| m.elements.id(g))?;
    match m.elements.get(host) {
        Some(Element::Wall(_)) => Some((walls::outline_in(m, host, None), Vec::new())),
        Some(Element::Floor(f)) => Some((f.boundary.clone(), f.openings.clone())),
        Some(Element::Roof(r)) => Some((m.roof_outline(r), r.courtyards.iter().chain(r.holes()).cloned().collect())),
        Some(Element::Ceiling(c)) => Some((c.boundary.clone(), c.openings.clone())),
        _ => None,
    }
}

/// What a system's beams are laid across: its contour, and the holes drawn in it. The openings of its host cut none of them.
pub(crate) fn across(m: &Model, sys: &FramingSystem) -> Option<(Vec<P2>, Vec<Vec<P2>>)> {
    let drawn = sys.envelope.is_none() && sys.outline.as_ref().is_some_and(|o| o.len() >= 3);
    contour(m, sys).map(|(ring, holes)| (ring, if drawn { holes } else { Vec::new() }))
}

/// The level a system's beams stand on and how high over it their tops are: its own, else under the floor it is hosted on,
/// else the top of the box its grips gave it, over the highest level under that; else the lowest level.
pub fn stands_on(m: &Model, sys: &FramingSystem) -> Option<(Guid, f64)> {
    let round = |x: f64| (x * 1e6).round() / 1e6 + 0.0;
    if let Some(level) = sys.level {
        return m.level(level).map(|_| (level, sys.offset));
    }
    if let Some(Element::Floor(f)) = sys.host.and_then(|h| m.elements.get(h)) {
        let prisms = m.floor_prisms(f);
        let under = prisms.iter().flat_map(|(ring, bottom, _)| ring.iter().map(move |q| bottom.at(*q))).fold(f64::MAX, f64::min);
        let over = if prisms.is_empty() { f.offset } else { under - m.elevation(f.level) };
        return Some((f.level, round(over + sys.offset)));
    }
    let levels = m.levels();
    let lowest = levels.first();
    match sys.envelope.map(|[_, hi]| hi[2]).filter(|z| z.is_finite()) {
        Some(z) => {
            let (id, l) = levels.iter().rev().find(|(_, l)| l.elevation <= z + TOL).or(lowest)?;
            Some((m.guid(*id), round(z - l.elevation)))
        }
        None => lowest.map(|(id, _)| (m.guid(*id), sys.offset)),
    }
}

/// How low and how high a system's members lie, where it lays beams or has a level: from their undersides to their tops.
pub fn heights(m: &Model, sys: &FramingSystem) -> Option<(f64, f64)> {
    let depth = match settings(m, sys) {
        Some(set) => m.types.runs.get("beam").and_then(|t| t.get(&set.beam_type)).map(|t| if t.round { t.width } else { t.depth }),
        None => sys.level.and(Some(sys.rule.depth.unwrap_or(300.0))),
    }?;
    let (level, offset) = stands_on(m, sys)?;
    let top = m.elevation(level) + offset;
    Some((top - depth, top))
}

/// What beams are laid across, and how: a contour, the holes drawn in it, and their grid.
#[derive(Clone, Debug, PartialEq)]
pub struct Bay {
    pub ring: Vec<P2>,
    pub holes: Vec<Vec<P2>>,
    pub grid: Grid,
}

/// The beams a system lays: of what type, on which level with their tops how high over it, across what, and each one's ends;
/// and why it lays none, where it has no contour to lay them across yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    pub beam_type: String,
    pub level: Guid,
    pub offset: f64,
    pub bay: Option<Bay>,
    pub lines: Vec<(P2, P2)>,
    pub note: Option<String>,
}

/// The beams system `sys` lays, or why it can't; none where it lays no beams at all ([`settings`]).
pub fn laid(m: &Model, sys: &FramingSystem) -> Option<Result<Laid, String>> {
    let set = settings(m, sys)?;
    let made = || {
        let t = m
            .types
            .runs
            .get("beam")
            .and_then(|t| t.get(&set.beam_type))
            .ok_or_else(|| format!("there's no beam type `{}`", set.beam_type))?;
        let (level, offset) = stands_on(m, sys).ok_or("the project has no level to lay its beams on")?;
        let bay = across(m, sys).map(|(ring, holes)| {
            let Settings { spacing, layout, spacing_rule, direction, start, end, .. } = set;
            Bay { ring, holes, grid: Grid { include_edges: false, width: t.width, spacing, layout, spacing_rule, direction, start, end } }
        });
        let lines = bay.as_ref().map_or_else(|| Ok(Vec::new()), |b| lines(&b.ring, &b.holes, &b.grid))?;
        let note = match &bay {
            None => Some("it has no contour: drag its grips, edit its boundary, or give it a host".to_string()),
            Some(_) if lines.is_empty() => Some("its contour left no room for a beam".to_string()),
            Some(_) => None,
        };
        let lines = lines.into_iter().map(|l| (l.start, l.end)).collect();
        Ok(Laid { beam_type: set.beam_type.clone(), level, offset, bay, lines, note })
    };
    Some(made())
}

/// The beams among a system's members, in the order it laid them.
pub fn beams(m: &Model, sys: &FramingSystem) -> Vec<Id> {
    let beam = |id: &Id| matches!(m.elements.get(*id), Some(Element::Beam(_)));
    sys.members.iter().filter_map(|g| m.elements.id(*g)).filter(beam).collect()
}

/// The framing system element `id` is a member of: the one that laid a beam, or the one a framing member is in.
pub fn system_of(m: &Model, id: Id) -> Option<Id> {
    match m.elements.get(id)? {
        Element::FramingMember(mb) => mb.system.and_then(|g| m.elements.id(g)),
        Element::Beam(_) => {
            let guid = m.guid(id);
            let holds = |x: &Id| matches!(m.elements.get(*x), Some(Element::FramingSystem(sys)) if sys.members.contains(&guid));
            m.lookup().referrers(&guid).find(holds)
        }
        _ => None,
    }
}

/// `ids`, with the members of the framing systems among them: a copy of a system has members of its own.
pub(crate) fn with_members(m: &Model, ids: &[Id]) -> Vec<Id> {
    let mut seen: BTreeSet<Id> = ids.iter().copied().collect();
    let mut out = ids.to_vec();
    for id in ids {
        if let Some(Element::FramingSystem(sys)) = m.elements.get(*id) {
            out.extend(sys.members.iter().filter_map(|g| m.elements.id(*g)).filter(|member| seen.insert(*member)));
        }
    }
    out
}

/// System `id`, copied by `mo` as `sys` without its host: one by itself, across the contour it had where the copy takes it, at
/// the level its beams lay at. Why it can't be, where it lays none.
pub(crate) fn freed(m: &Model, id: Id, sys: &mut FramingSystem, mo: &crate::commands::Motion) -> Result<(), String> {
    let was = match m.elements.get(id) {
        Some(Element::FramingSystem(was)) if settings(m, was).is_some() => was,
        _ => return Err("follows a Framing Rule, which works its members out from its host".into()),
    };
    let (ring, holes) = across(m, was).ok_or("has no contour of its own")?;
    let (level, offset) = stands_on(m, was).ok_or("stands on no level")?;
    let taken = |ring: Vec<P2>| {
        let mut ring: Vec<P2> = ring.into_iter().map(|p| micron((mo.map)(p))).collect();
        if mo.mirror {
            ring.reverse();
        }
        ring
    };
    (sys.host, sys.kind, sys.envelope) = (None, SystemKind::Manual, None);
    (sys.outline, sys.holes) = (Some(taken(ring)), holes.into_iter().map(taken).collect());
    (sys.level, sys.offset) = (Some(level), offset);
    Ok(())
}

/// Whether two beams lie along one line, whichever way each runs.
fn same_line((a, b): (P2, P2), (c, d): (P2, P2)) -> bool {
    let one = |p: P2, q: P2| p.dist(q) < SAME;
    (one(a, c) && one(b, d)) || (one(a, d) && one(b, c))
}

/// Where the beams of `was` lie in `now`, where a system lays the same ones: as far apart across the same contour, wherever
/// that was taken. What takes a point there, and the line of `now` each of `was` is; none, where it lays others.
fn carried(was: &Laid, now: &Laid) -> Option<(Similarity, Vec<(P2, P2)>)> {
    let (old, new) = match (&was.bay, &now.bay) {
        (Some(old), Some(new)) => (old, new),
        (None, None) => return Some((Similarity::STILL, Vec::new())),
        _ => return None,
    };
    let n = old.ring.len();
    // A new spacing restores deleted and moved beams even when it gives the same number of positions.
    if old.grid.spacing != new.grid.spacing || n != new.ring.len() || was.lines.len() != now.lines.len() {
        return None;
    }
    if old.ring == new.ring && was.lines == now.lines {
        return Some((Similarity::STILL, Vec::new()));
    }
    let places = |to: &Similarity| -> Option<Vec<(P2, P2)>> {
        let place = |(a, b): &(P2, P2)| {
            let line = (to.at(*a), to.at(*b));
            now.lines.iter().find(|&&l| same_line(line, l)).copied()
        };
        was.lines.iter().map(place).collect()
    };
    let still = old.ring.iter().zip(&new.ring).all(|(p, q)| p.dist(*q) < SAME);
    // A box's corners are written from its lower left, wherever the first of them was turned to.
    let firsts = if n == 4 && !still { 4 } else { 1 };
    for mirror in [false, true].into_iter().take(if still { 1 } else { 2 }) {
        for first in 0..firsts {
            let corner = |i: usize| (first + if mirror { n - 1 - i } else { i }) % n;
            let pairs: Vec<(P2, P2)> = old.ring.iter().enumerate().filter_map(|(i, p)| Some((*p, *new.ring.get(corner(i))?))).collect();
            if let Some(to) = Similarity::of(&pairs, mirror, SAME)
                && let Some(lines) = places(&to)
            {
                return Some((to, lines));
            }
        }
    }
    None
}

/// System `id` brought to what it lays now, `was` what it had laid. Where it lays the same beams, those it has go with it: to
/// where its contour was taken, to its level and to its beam type, each as it was changed by hand, and none it no longer has is
/// made. Else it lays them all again ([`lay`]). `before`, the model as the command found it, tells the beams the command took
/// along itself, as Move does. Replies as [`lay`] does.
pub(crate) fn follow(s: &mut Session, id: Id, was: Option<&Laid>, before: Option<&Model>) -> Result<Value, String> {
    let m = &s.model;
    let Some(Element::FramingSystem(sys)) = m.elements.get(id) else { return Err(format!("{id} is not a framing system")) };
    let now = laid(m, sys).transpose().map_err(|e| format!("framing system {id}: {e}"))?;
    let (Some(was), Some(now)) = (was, now) else { return lay(s, id) };
    if let Some(holes) = added_holes(was, &now) {
        return cut(s, id, &holes, &now);
    }
    let Some((to, places)) = carried(was, &now) else { return lay(s, id) };
    let by = now.offset - was.offset;
    let up = |z: f64| ((z + by) * 1e6).round() / 1e6 + 0.0;
    let go = |p: P2, q: P2| if p.dist(q) < 1e-3 { p } else { q };
    let mut changed: Vec<(Id, Run)> = Vec::new();
    for beam in beams(m, sys) {
        let Some(old) = m.elements.get(beam).and_then(Element::run) else { continue };
        let stood = before.and_then(|b| b.elements.get(m.guid(beam))).and_then(Element::run);
        let mut r = old.clone();
        if !places.is_empty() && stood.is_none_or(|b| (b.start, b.end) == (old.start, old.end)) {
            let (a, b) = (to.at(old.start), to.at(old.end));
            let place = was.lines.iter().position(|l| same_line(*l, (old.start, old.end))).and_then(|i| places.get(i));
            let (a, b) = match place {
                Some(&(c, d)) if a.dist(c) <= a.dist(d) => (c, d),
                Some(&(c, d)) => (d, c),
                None => (micron(a), micron(b)),
            };
            (r.start, r.end) = (go(old.start, a), go(old.end, b));
        }
        if old.level == was.level && stood.is_none_or(|b| (b.level, b.offset) == (old.level, old.offset)) {
            (r.level, r.offset, r.end_offset) = (now.level, up(old.offset), old.end_offset.map(up));
        }
        if old.type_name == was.beam_type {
            r.type_name.clone_from(&now.beam_type);
        }
        if r != *old {
            changed.push((beam, r));
        }
    }
    let updated = changed.len();
    if updated > 0 {
        let m = s.model_mut();
        for (beam, r) in changed {
            m.elements.insert(beam, Element::Beam(r));
        }
    }
    let warnings: Vec<String> = now.note.into_iter().collect();
    Ok(json!({"created": 0, "updated": updated, "removed": 0, "warnings": warnings}))
}

/// Only inner loops were added. The sketch solver may change the first vertex or reverse a loop.
fn added_holes<'a>(was: &Laid, now: &'a Laid) -> Option<Vec<&'a [P2]>> {
    let (a, b) = (was.bay.as_ref()?, now.bay.as_ref()?);
    if a.holes.len() >= b.holes.len()
        || a.grid != b.grid
        || was.beam_type != now.beam_type
        || was.level != now.level
        || was.offset != now.offset
    {
        return None;
    }
    let same = |p: &[P2], q: &[P2]| {
        p.len() == q.len()
            && q.iter().position(|x| Some(x) == p.first()).is_some_and(|i| {
                p.iter().eq(q.iter().cycle().skip(i).take(q.len()))
                    || p.iter().eq(q.iter().rev().cycle().skip(q.len() - 1 - i).take(q.len()))
            })
    };
    if !same(&a.ring, &b.ring) {
        return None;
    }
    let mut added: Vec<_> = b.holes.iter().map(Vec::as_slice).collect();
    for old in &a.holes {
        added.swap_remove(added.iter().position(|h| same(old, h))?);
    }
    Some(added)
}

/// Cut the existing beams at the new openings, including any that moved by hand. The first surviving piece retains
/// the beam's identity. Each further piece is a separate beam of the same system. Never refill a deleted position.
fn cut(s: &mut Session, id: Id, holes: &[&[P2]], now: &Laid) -> Result<Value, String> {
    let m = &s.model;
    let Some(Element::FramingSystem(sys)) = m.elements.get(id) else { return Err(format!("{id} is not a framing system")) };
    let (mut order, mut changed, mut gone) = (Vec::new(), Vec::new(), Vec::new());
    for beam in beams(m, sys) {
        let Some(r) = m.elements.get(beam).and_then(Element::run) else { continue };
        let length = r.start.dist(r.end);
        let along = (r.end - r.start).unit();
        let across = if along.0 < 0.0 || (along.0 == 0.0 && along.1 > 0.0) { along.perp() * -1.0 } else { along.perp() };
        let cuts = holes.iter().flat_map(|h| {
            let local: Vec<_> = h.iter().map(|p| P2((*p - r.start).dot(along), (*p - r.start).dot(across))).collect();
            crossings(&local, 0.0)
        });
        let spans = without_holes(vec![(0.0, length)], cuts);
        let mut kept = false;
        for (a, b) in spans {
            if b - a < TOL {
                continue;
            }
            if order.len() >= MAX_MEMBERS {
                return Err(format!("this opening would leave more than {MAX_MEMBERS} beams"));
            }
            let mut piece = r.clone();
            let height = |d: f64| r.offset + (r.end_offset.unwrap_or(r.offset) - r.offset) * d / length;
            if a > 0.0 {
                piece.start = micron(r.start + along * a);
                piece.offset = height(a);
                piece.start_extension = 0.0;
            }
            if b < length {
                piece.end = micron(r.start + along * b);
                piece.end_offset = r.end_offset.map(|_| height(b));
                piece.end_extension = 0.0;
            }
            if kept {
                if let Some(first) = m.phases.first()
                    && s.phase.as_ref().is_some_and(|now| now != first)
                {
                    piece.params.entry(CREATED.into()).or_insert_with(|| json!(first));
                }
                order.push(Err(piece));
            } else {
                if piece != *r {
                    changed.push((beam, piece));
                }
                order.push(Ok(beam));
                kept = true;
            }
        }
        if !kept {
            gone.push(beam);
        }
    }
    write_beams(s, id, Some(now), order, changed, gone)
}

/// Lays system `id`'s beams, all of them and as its settings now say, whatever was changed by hand: a beam still in its place
/// is left there, the others are moved to the places left, in order, and what is over or short is deleted or made. A system
/// that lays no beams any more loses those it had. Replies with how many beams were made, changed and removed.
pub(crate) fn lay(s: &mut Session, id: Id) -> Result<Value, String> {
    let m = &s.model;
    let Some(Element::FramingSystem(sys)) = m.elements.get(id) else { return Err(format!("{id} is not a framing system")) };
    let now = laid(m, sys).transpose().map_err(|e| format!("framing system {id}: {e}"))?;
    let run = |id: &Id| m.elements.get(*id).and_then(Element::run).map(|r| (*id, r.clone()));
    let had: Vec<(Id, Run)> = beams(m, sys).iter().filter_map(run).collect();
    // What a Framing Rule laid in it before it took a beam type goes.
    let ruled = |id: &Id| now.is_some() && matches!(m.elements.get(*id), Some(Element::FramingMember(mb)) if mb.key.starts_with("auto/"));
    let mut gone: Vec<Id> = sys.members.iter().filter_map(|g| m.elements.id(*g)).filter(ruled).collect();
    // The phase and the option they are in, which what is laid beside them takes.
    let mut beside: BTreeMap<String, Value> = had
        .first()
        .map(|(_, r)| &r.params)
        .or_else(|| gone.first().and_then(|id| m.elements.get(*id)).and_then(Element::params))
        .map(|p| [CREATED, DEMOLISHED, OPTION].into_iter().filter_map(|k| Some((k.to_string(), p.get(k)?.clone()))).collect())
        .unwrap_or_default();
    // Those of the first phase say none, and one made while the session is in another would be in that one.
    if let Some(first) = m.phases.first().filter(|_| !(had.is_empty() && gone.is_empty()))
        && s.phase.as_ref().is_some_and(|now| now != first)
    {
        beside.entry(CREATED.into()).or_insert_with(|| json!(first));
    }
    // A line by its two ends, whichever way it runs.
    let place = |a: P2, b: P2| {
        let k = |p: P2| ((p.0 * 1e3).round() as i64, (p.1 * 1e3).round() as i64);
        (k(a).min(k(b)), k(a).max(k(b)))
    };
    let mut stood: BTreeMap<_, usize> = had.iter().enumerate().map(|(i, (_, r))| (place(r.start, r.end), i)).collect();
    let lines = now.as_ref().map(|l| l.lines.as_slice()).unwrap_or_default();
    // Each line's beam and whether it stands there already; the lines with none take what is left, in order.
    let mut of: Vec<Option<(usize, bool)>> = lines.iter().map(|(a, b)| stood.remove(&place(*a, *b)).map(|i| (i, true))).collect();
    let kept: BTreeSet<usize> = of.iter().flatten().map(|(i, _)| *i).collect();
    let mut free = (0..had.len()).filter(|i| !kept.contains(i));
    for slot in of.iter_mut().filter(|x| x.is_none()) {
        *slot = free.next().map(|i| (i, false));
    }
    gone.extend(free.filter_map(|i| had.get(i)).map(|(id, _)| *id));
    let mut changed: Vec<(Id, Run)> = Vec::new();
    // The beams in the order of the lines: one there is, or one to make.
    let mut order: Vec<Result<Id, Run>> = Vec::new();
    if let Some(now) = &now {
        for ((a, b), slot) in now.lines.iter().zip(&of) {
            let Some(((beam, old), in_place)) = slot.and_then(|(i, here)| Some((had.get(i)?, here))) else {
                order.push(Err(beam_of(now, *a, *b, beside.clone())));
                continue;
            };
            let mut r = old.clone();
            if !in_place {
                (r.start, r.end) = (*a, *b);
            }
            r.type_name.clone_from(&now.beam_type);
            (r.level, r.offset, r.end_offset, r.justify) = (now.level, now.offset, None, Justify::Top);
            (r.start_extension, r.end_extension, r.roll) = (0.0, 0.0, 0.0);
            if r != *old {
                changed.push((*beam, r));
            }
            order.push(Ok(*beam));
        }
    }
    write_beams(s, id, now.as_ref(), order, changed, gone)
}

/// Apply the changes and record the final member order in the same undo step.
fn write_beams(
    s: &mut Session,
    id: Id,
    now: Option<&Laid>,
    order: Vec<Result<Id, Run>>,
    changed: Vec<(Id, Run)>,
    gone: Vec<Id>,
) -> Result<Value, String> {
    let Some(Element::FramingSystem(sys)) = s.model.elements.get(id) else { return Err(format!("{id} is not a framing system")) };
    let (updated, removed) = (changed.len(), gone.len());
    let created = order.iter().filter(|x| x.is_err()).count();
    // Where it stands, said on it from now on, so that its Properties show it.
    let level = now.filter(|_| sys.level.is_none() && sys.host.is_none()).map(|l| (l.level, l.offset));
    if !gone.is_empty() {
        crate::commands::delete_ids(s, &gone)?;
    }
    let m = s.model_mut();
    for (beam, r) in changed {
        m.elements.insert(beam, Element::Beam(r));
    }
    let laid: Vec<Id> = order.into_iter().map(|x| x.unwrap_or_else(|r| m.insert(Element::Beam(r)))).collect();
    let laid: Vec<Guid> = laid.into_iter().map(|id| m.guid(id)).collect();
    let placed: Vec<Guid> = match m.elements.get(id) {
        Some(Element::FramingSystem(sys)) => {
            sys.members.iter().copied().filter(|g| matches!(m.elements.get(*g), Some(Element::FramingMember(_)))).collect()
        }
        _ => Vec::new(),
    };
    if let Some(Element::FramingSystem(sys)) = m.elements.get_mut(id) {
        sys.members = placed.into_iter().chain(laid).collect();
        if let Some((level, offset)) = level {
            (sys.level, sys.offset) = (Some(level), offset);
        }
    }
    let warnings: Vec<String> = now.and_then(|l| l.note.clone()).into_iter().collect();
    Ok(json!({"created": created, "updated": updated, "removed": removed, "warnings": warnings}))
}

/// A beam of what is `laid`, from `start` to `end`, with `params`.
fn beam_of(laid: &Laid, start: P2, end: P2, params: BTreeMap<String, Value>) -> Run {
    Run {
        type_name: laid.beam_type.clone(),
        level: laid.level,
        start,
        end,
        offset: laid.offset,
        end_offset: None,
        start_extension: 0.0,
        end_extension: 0.0,
        justify: Justify::Top,
        join: true,
        system: String::new(),
        size: None,
        roll: 0.0,
        slope_arrow: true,
        follow: None,
        drip: None,
        params,
        imported: None,
        curb: None,
        compositions: Vec::new(),
        segment: None,
        curve: Default::default(),
    }
}

/// Brings each system that lays otherwise than it did in `before` to what it lays now ([`follow`]), and says whether any was:
/// its settings, its type, its contour, its host or its level changed. One new to the project comes with its beams (a copy, an
/// insert), or lays them.
pub(crate) fn keep(s: &mut Session, before: &Model) -> Result<bool, String> {
    let ids: Vec<Id> = s.model.lookup().rare("framingsystem").collect();
    let mut any = false;
    for id in ids {
        let m = &s.model;
        let Some(Element::FramingSystem(sys)) = m.elements.get(id) else { continue };
        let old = match before.elements.get(m.guid(id)) {
            Some(Element::FramingSystem(old)) => Some(old),
            _ => None,
        };
        if old.is_none() && !beams(m, sys).is_empty() {
            continue;
        }
        let (was, now) = (old.and_then(|old| laid(before, old)), laid(m, sys));
        if was == now {
            continue;
        }
        follow(s, id, was.and_then(Result::ok).as_ref(), Some(before))?;
        any = true;
    }
    Ok(any)
}

/// System `sys` turned or mirrored by `turn`, which takes a direction to where it points then: its members run the way that
/// takes them, and are counted from the edge they were counted from.
pub(crate) fn turned(m: &Model, sys: &mut FramingSystem, turn: impl Fn(P2) -> P2) {
    let set = settings(m, sys);
    let from = set.as_ref().map_or_else(|| bearing(sys.rule.direction.as_deref()).unwrap_or(0.0), |s| s.direction);
    let (along, across) = axes(from);
    let (along, across) = (turn(along), turn(across));
    if !(along.is_finite() && across.is_finite()) {
        return;
    }
    let to = tidy(along.1.atan2(along.0).to_degrees());
    if to != tidy(from) {
        sys.rule.direction = Some(direction_name(to));
    }
    if let Some(set) = set
        && across.dot(axes(to).1) < 0.0
    {
        sys.rule.layout = match set.layout {
            Layout::Start => Some(Layout::End),
            Layout::End => Some(Layout::Start),
            Layout::Centre => sys.rule.layout,
        };
        if set.start != set.end {
            (sys.rule.start, sys.rule.end) = (Some(set.end.unwrap_or(0.0)), Some(set.start.unwrap_or(0.0)));
        }
    }
}

/// Why a type, or a system's own rule, can't be laid by: it names both a beam type and a Framing Rule, or a beam type the
/// project hasn't, or a spacing, a direction, a `start` or an `end` (`ends`) there is no laying a beam by.
fn check_settings(
    m: &Model,
    beam_type: &str,
    framing_type: Option<&str>,
    spacing: Option<f64>,
    direction: Option<&str>,
    ends: [Option<f64>; 2],
) -> Result<(), String> {
    if framing_type.is_some_and(|n| !n.trim().is_empty()) {
        return Err("it has a beam type and a Framing Rule: it lays beams (`beam_type`) or follows a rule (`framing_type`)".into());
    }
    let types = m.types.runs.get("beam");
    if !types.is_some_and(|t| t.contains_key(beam_type)) {
        let there: Vec<&str> = types.into_iter().flat_map(|t| t.keys()).map(String::as_str).collect();
        return Err(format!("there's no beam type `{beam_type}` (there are: {})", there.join(", ")));
    }
    if let Some(x) = spacing
        && !(x.is_finite() && x > 0.0)
    {
        return Err(format!("the spacing of its beams must be a length above zero, not {x}"));
    }
    for (what, x) in ["start", "end"].into_iter().zip(ends) {
        if let Some(x) = x.filter(|x| !(0.0..=MAX_COORD).contains(x)) {
            return Err(format!("`{what}`, the distance from the edge to the layout limit, must be 0 to {MAX_COORD} mm, not {x}"));
        }
    }
    bearing(direction).map(|_| ())
}

/// Why the Framing System type `t` can't be one, where it can't.
pub(crate) fn check_type(m: &Model, t: &FramingSystemType) -> Result<(), String> {
    match &t.beam_type {
        Some(beam_type) if t.lays_beams() => {
            check_settings(m, beam_type, t.framing_type.as_deref(), t.spacing, t.direction.as_deref(), [t.start, t.end])
        }
        _ => Ok(()),
    }
}

/// Why system `id`, `sys`, can't lay the beams it says or holds, where it can't; `of`, the system each beam seen so far is in.
pub(crate) fn check(m: &Model, id: Id, sys: &FramingSystem, of: &mut BTreeMap<Guid, Id>) -> Result<(), String> {
    let laid = beams(m, sys);
    let Some(set) = settings(m, sys) else {
        return match laid.first() {
            Some(beam) => Err(format!("its member {beam} is a beam, and it lays none: give it, or its type, a `beam_type`")),
            None => Ok(()),
        };
    };
    if !matches!(sys.kind, SystemKind::Joists | SystemKind::Manual) {
        return Err(format!(
            "a {} system follows a Framing Rule (`framing_type`): beams are laid by a `joists` or a `manual` system",
            sys.kind.name()
        ));
    }
    if sys.rule.offset.is_some() {
        return Err("use `start` and `end` to set the layout limits: a system of beams takes no `offset` in its rule".into());
    }
    let given = sys.rule.direction.as_deref();
    check_settings(m, &set.beam_type, sys.rule.framing_type.as_deref(), Some(set.spacing), given, [set.start, set.end])?;
    for beam in laid {
        if let Some(other) = of.insert(m.guid(beam), id)
            && other != id
        {
            return Err(format!("beam {beam} is a member of framing system {other} too: a beam is in one system"));
        }
    }
    Ok(())
}
