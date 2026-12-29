//! The solver (WP9–WP11): at each joint where runs of one carrier meet, the fitting their type's routing preference picks,
//! sized, turned and placed so its connectors meet the runs, and the runs cut back to it ([`super::fitting`]).
//!
//! **Classify.** The directions out of the joint and the runs' sections say what is wanted:
//! - one end is open: nothing, unless a cap was put there (`cap_open_ends`), which is kept;
//! - two ends in line: nothing when they are one size, a transition when not; at an angle, an elbow, unless the segment is
//!   flexible and bends that far over the shorter run;
//! - three ends, two in line: a tee when the third is square to them, else a wye, as the junction rules allow;
//! - four ends, two lines square to each other: a cross;
//! - an end on another run's side: that run is split into two at a tee (A11), or, where the type prefers taps, a tap
//!   leaves it whole.
//!
//! **Select.** The preference of the type of the joint's largest run (then its lowest GUID): its rules of the part's group,
//! in order, the first whose size range holds the largest size, whose family's angle range holds the angle, whose
//! connectors' shapes are the runs', and whose orientation (a cable tray's bend) is the bend's.
//!
//! **Place.** The fitting's origin at the joint; connector 1 facing back along the inlet run (x = −d₀); its y toward the
//! bend or the branch. A frame that isn't level tilts the component (`Component::tilt`).
//!
//! **Doesn't fit.** A fitting whose take-off leaves less than [`MIN_STUB`] of a run, alone or with the fitting the other
//! end of that run wants (the joint of the larger key gives way), isn't placed: the joint stays mitred, and the reply and
//! `inspect` warn why ("needs 85 mm, 40 left").
//!
//! [`keep`] solves after every undoable command only the joints the command touched (the ports index's dirty joints, and
//! the joints at the far ends of their runs, whose fit they decide), so an edit costs what is near it. [`solve_all`] solves
//! every joint, which tests hold the step to.

use crate::irrigation::follow;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::contract::{FittingRole, Part, TrayOrientation};
use super::dwv::{FittingsByOrientation, Orientation, Verdict};
use super::fitting::{FittingOf, dist, dot, node_of};
use super::ports::{End as PortEnd, Ports};
use super::preference::{Junction, RunSection, routed};
use super::{Carrier, RoutingPreference};
use crate::engine::Session;
use crate::geom::P2;
use crate::ids::{Changed, Guid};
use crate::model::{Component, Element, Id, Model, TOL};
use crate::view3d::{P3, cross, sub};

/// Under this many degrees two runs are in line, and a branch is square to its main.
pub const STRAIGHT: f64 = 0.5;
/// The least of a run a fitting's take-off may leave, mm.
pub const MIN_STUB: f64 = 1.0;
/// The most joints one command's step solves; past it, it solves none and says to run `fittings`.
pub const MAX_JOINTS_PER_STEP: usize = 20_000;
/// How far off square a tee's branch may come in, degrees: a branch falling at a drain's slope into a stack is pitched
/// by it (a sanitary tee's branch is made for it), and the fitting stands square to the run it joins.
pub const PITCH: f64 = 3.0;

const UP: P3 = [0.0, 0.0, 1.0];

fn norm(v: P3) -> f64 {
    dot(v, v).sqrt()
}

fn unit(v: P3) -> P3 {
    let n = norm(v);
    if n > 1e-12 { v.map(|x| x / n) } else { [0.0; 3] }
}

fn scale(v: P3, k: f64) -> P3 {
    v.map(|x| x * k)
}

fn plus(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// The angle between two directions, degrees.
fn degrees(a: P3, b: P3) -> f64 {
    let (la, lb) = (norm(a), norm(b));
    if la < 1e-12 || lb < 1e-12 {
        return 180.0;
    }
    (dot(a, b) / (la * lb)).clamp(-1.0, 1.0).acos().to_degrees()
}

/// The level direction square to `x`, to the left of it looking down: along the family's y where its z is up.
fn level_across(x: P3) -> P3 {
    let y = cross(UP, x);
    if norm(y) > 1e-9 { unit(y) } else { [0.0, 1.0, 0.0] }
}

/// A run's end at a joint.
#[derive(Clone, Debug)]
pub(crate) struct Arm {
    pub id: Id,
    pub guid: Guid,
    pub at_end: bool,
    /// Out of the joint, along the run.
    pub dir: P3,
    pub len: f64,
    pub sec: RunSection,
    /// What a rule's size range is held to: its nominal size, else its width.
    pub size: f64,
    pub category: &'static str,
    pub type_name: String,
    pub level: Guid,
    pub imported: bool,
    pub join: bool,
    /// Its end at the joint.
    pub here: P3,
    /// Its far end, where the next joint is.
    pub other: P3,
    /// The system it belongs to, by name.
    pub system: String,
}

/// A run whose side a joint lies on.
#[derive(Clone, Debug)]
pub(crate) struct Host {
    pub id: Id,
    pub guid: Guid,
    pub axis: P3,
    pub sec: RunSection,
    pub type_name: String,
    pub category: &'static str,
    pub imported: bool,
    pub join: bool,
}

/// What meets at a point, of one carrier.
#[derive(Clone, Debug)]
pub(crate) struct Site {
    pub at: P3,
    pub carrier: Carrier,
    pub arms: Vec<Arm>,
    pub hosts: Vec<Host>,
    /// A component's connector of the carrier is there (a fixture's, a valve's, a fitting placed by hand): it serves the
    /// joint, which takes no fitting.
    pub blocked: bool,
    /// The runs the fitting standing there joins, in its connectors' order: of two ways round as good as each other, the way
    /// it stands is kept. Copies have GUIDs of their own, which would turn half of them round.
    pub kept: Vec<Guid>,
}

impl Site {
    /// What sets one joint before another where their fittings want more of a run than it has: its ends, sorted.
    fn key(&self) -> Vec<(Guid, bool)> {
        let mut k: Vec<(Guid, bool)> = self.arms.iter().map(|a| (a.guid, a.at_end)).collect();
        k.sort();
        k
    }
}

fn arm_of(m: &Model, id: Id, at_end: bool) -> Option<Arm> {
    let e = m.elements.get(id)?;
    let (_, r) = routed(e)?;
    let t = m.run_type(e)?;
    let g = m.run_geom(e)?;
    // Along the ground where it follows it: its way out of the joint is its first stretch's.
    let course = follow::course(m, e)?;
    let len = follow::length(&course);
    if len <= 1e-9 {
        return None;
    }
    let [start, end] = follow::ways(&course);
    let (here, other, out) = if at_end { (g.b, g.a, end) } else { (g.a, g.b, start) };
    let sec = m.run_section(r, t);
    Some(Arm {
        id,
        guid: m.elements.guid(id)?,
        at_end,
        dir: scale(out, -1.0),
        len,
        sec,
        size: sec.dn.unwrap_or(sec.width),
        category: {
            Carrier::of(e.category())?;
            e.category()
        },
        type_name: r.type_name.clone(),
        level: r.level,
        imported: r.imported.is_some(),
        join: r.join,
        here,
        other,
        system: m.run_system(e.category(), r).to_string(),
    })
}

/// The sites at `at`: for each carrier, the runs' ends there, the runs whose side it lies on, and whether a component's
/// connector serves it. Ports come from `ports`; the sides from `index`.
pub(crate) fn sites(m: &Model, at: P3, ports: &Ports, index: &crate::walls::Index) -> Vec<Site> {
    let mut out: BTreeMap<Carrier, Site> = BTreeMap::new();
    fn site(out: &mut BTreeMap<Carrier, Site>, at: P3, c: Carrier) -> &mut Site {
        out.entry(c).or_insert_with(|| Site { at, carrier: c, arms: Vec::new(), hosts: Vec::new(), blocked: false, kept: Vec::new() })
    }
    for p in ports.near(at) {
        match p.end {
            PortEnd::Start | PortEnd::End => {
                if let Some(a) = arm_of(m, p.id, p.end == PortEnd::End) {
                    site(&mut out, at, p.carrier).arms.push(a);
                }
            }
            PortEnd::Connector(_) => {
                // A fitting the solver placed stands at its connectors, not at the joint: only another component serves one.
                let auto = matches!(m.elements.get(p.id), Some(Element::Component(c)) if c.fitting.as_ref().is_some_and(|f| f.auto));
                if !auto {
                    site(&mut out, at, p.carrier).blocked = true;
                }
            }
        }
    }
    // The runs it lies on, away from their ends.
    for id in index.runs_near(P2(at[0], at[1]), at[2] - TOL, at[2] + TOL) {
        let Some(e) = m.elements.get(id) else { continue };
        let Some((carrier, r)) = routed(e) else { continue };
        let (Some(t), Some(course)) = (m.run_type(e), follow::course(m, e)) else { continue };
        let len = follow::length(&course);
        let Some(on) = follow::place(&course, at).filter(|_| len > 2.0 * TOL) else { continue };
        if on.along <= TOL || on.along >= len - TOL || on.off > TOL {
            continue;
        }
        let Some(guid) = m.elements.guid(id) else { continue };
        site(&mut out, at, carrier).hosts.push(Host {
            id,
            guid,
            axis: on.way,
            sec: m.run_section(r, t),
            type_name: r.type_name.clone(),
            category: e.category(),
            imported: r.imported.is_some(),
            join: r.join,
        });
    }
    for s in out.values_mut() {
        s.arms.sort_by_key(|a| (a.guid, a.at_end));
        // Ends join a tolerance apart: the joint stands at one of them, the same whichever it was come to by.
        if let Some(a) = s.arms.first() {
            s.at = a.here;
        }
        s.hosts.sort_by_key(|h| h.guid);
    }
    out.into_values().filter(|s| !s.arms.is_empty()).collect()
}

/// A fitting as the solver would have it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Placed {
    pub family: String,
    pub type_name: String,
    pub part: Part,
    pub level: Guid,
    pub at: P2,
    pub offset: f64,
    pub angle: f64,
    pub mirrored: bool,
    pub tilt: Option<[P3; 2]>,
    pub params: BTreeMap<String, Value>,
    pub joins: Vec<Option<Guid>>,
    pub kept_type: bool,
    /// How far it cuts back each run it joins, by its GUID.
    pub cuts: Vec<(Guid, f64)>,
}

/// What a joint wants.
#[derive(Clone, Debug)]
pub(crate) enum Want {
    /// Leave what is there: an imported run, a fitting placed by hand.
    Leave,
    /// No fitting.
    Nothing,
    /// No fitting, and why.
    Warn(String),
    Place(Box<Placed>),
}

/// The fittings standing at a site's joint: those that name its runs (or `extra`, runs a command took away) and whose
/// joint it is, by id.
fn existing(m: &Model, site: &Site, extra: &BTreeSet<Guid>) -> Vec<(Id, Component)> {
    let look = m.lookup();
    let mut ids: BTreeSet<Id> = BTreeSet::new();
    for g in site.arms.iter().map(|a| a.guid).chain(site.hosts.iter().map(|h| h.guid)).chain(extra.iter().copied()) {
        ids.extend(look.referrers(&g));
    }
    ids.into_iter()
        .filter_map(|id| match m.elements.get(id) {
            Some(Element::Component(c)) if c.fitting.is_some() => Some((id, c.clone())),
            _ => None,
        })
        .filter(|(_, c)| {
            let carrier = m.families.get(&c.family).and_then(|f| f.routing.as_ref().map(|r| r.carrier));
            carrier.is_none_or(|k| k == site.carrier) && dist(node_of(m, c), site.at) <= TOL
        })
        .collect()
}

fn role_of<'a>(m: &'a Model, family: &str) -> Option<&'a FittingRole> {
    m.families.get(family)?.routing.as_ref()
}

/// The arm a site's preference is the type of: its largest, then its lowest GUID.
fn first(site: &Site) -> Option<&Arm> {
    site.arms.iter().max_by(|a, b| {
        let (sa, sb) = (a.sec.width.max(a.sec.depth), b.sec.width.max(b.sec.depth));
        sa.total_cmp(&sb).then(b.guid.cmp(&a.guid))
    })
}

fn preference<'a>(m: &'a Model, arm: &Arm) -> Option<&'a RoutingPreference> {
    m.types.runs.get(arm.category)?.get(&arm.type_name)?.routing.as_ref()
}

/// What the site's joint wants, by its own runs alone.
pub(crate) fn raw_want(m: &Model, site: &Site, existing: &[(Id, Component)]) -> Want {
    if site.arms.iter().any(|a| a.imported) || site.hosts.iter().any(|h| h.imported && site.arms.len() == 1) {
        return Want::Leave;
    }
    if existing.iter().any(|(_, c)| c.fitting.as_ref().is_some_and(|f| !f.auto)) {
        return Want::Leave;
    }
    if site.blocked || site.arms.iter().any(|a| !a.join) {
        return Want::Nothing;
    }
    let kept: Vec<Guid> = existing.iter().filter_map(|(_, c)| c.fitting.as_ref()).flat_map(|f| f.joins.iter().flatten().copied()).collect();
    let standing = Site { kept, ..site.clone() };
    let site = &standing;
    let Some(lead) = first(site) else { return Want::Nothing };
    let Some(pref) = preference(m, lead) else { return Want::Nothing };
    // A family and type chosen by hand: kept, and sized. One that no longer fits its runs gives way to what the rules pick.
    if let Some((_, c)) = existing.iter().find(|(_, c)| c.fitting.as_ref().is_some_and(|f| f.auto && f.kept_type))
        && let Some(role) = role_of(m, &c.family)
        && let Some(mut p) = fit(m, site, &c.family, &c.type_name, role, true)
    {
        p.kept_type = true;
        return Want::Place(Box::new(p));
    }
    let n = site.arms.len();
    let (parts, group): (&[Part], &[super::FittingRule]) = if !site.hosts.is_empty() {
        let host_pref = site.hosts.first().and_then(|h| m.types.runs.get(h.category)?.get(&h.type_name)?.routing.as_ref());
        match host_pref {
            Some(hp) if n == 1 && hp.preferred_junction == Junction::Tap && site.hosts.iter().all(|h| h.join) => (&[Part::Tap], &hp.tap),
            _ => return Want::Nothing,
        }
    } else {
        match n {
            1 => {
                let capped = existing
                    .iter()
                    .any(|(_, c)| c.fitting.as_ref().is_some_and(|f| f.auto) && role_of(m, &c.family).is_some_and(|r| r.part == Part::Cap));
                if !capped {
                    return Want::Nothing;
                }
                (&[Part::Cap], &pref.cap)
            }
            2 => {
                let (a, b) = (&site.arms[0], &site.arms[1]);
                let theta = degrees(a.dir, scale(b.dir, -1.0));
                if theta < STRAIGHT {
                    if same_section(&a.sec, &b.sec) {
                        return Want::Nothing;
                    }
                    (&[Part::Transition], &pref.transition)
                } else {
                    if bends(m, pref, site, theta) {
                        return Want::Nothing;
                    }
                    // A conduit bent in the run is its own bend (`super::carriers::bend`).
                    if pref.bend_in_run && site.carrier == Carrier::Conduit {
                        return Want::Nothing;
                    }
                    if !pref.angles.is_empty() && !pref.angles.iter().any(|x| (x - theta).abs() < STRAIGHT) {
                        return Want::Warn(format!(
                            "the runs at {} turn {:.1}°: their type's elbows come in {}",
                            shown(site.at),
                            theta,
                            pref.angles.iter().map(|x| format!("{x}°")).collect::<Vec<_>>().join(", ")
                        ));
                    }
                    (&[Part::Elbow], &pref.elbow)
                }
            }
            3 => {
                if inline_pair(site).is_none() {
                    return Want::Warn(format!("three {}s meet at {} with no straight run through", noun(site), shown(site.at)));
                }
                (&[Part::Tee, Part::Wye], &pref.junction)
            }
            4 => (&[Part::Cross], &pref.cross),
            _ => return Want::Warn(format!("{n} {}s meet at {}: no fitting joins so many", noun(site), shown(site.at))),
        }
    };
    if group.is_empty() {
        return Want::Nothing;
    }
    let way = way_of(m, site);
    let table = (site.carrier == Carrier::Pipe).then(|| m.rules::<FittingsByOrientation>());
    // What the plumbing code's table refused, and what it allows there instead.
    let mut refused: Option<String> = None;
    for rule in group {
        if rule.min.is_some_and(|lo| lead.size < lo - 1e-6) || rule.max.is_some_and(|hi| lead.size > hi + 1e-6) {
            continue;
        }
        if let Some(w) = &rule.when
            && !w.holds(way.domain.as_deref(), way.from, way.to, way.either)
        {
            continue;
        }
        let Some(f) = m.families.get(&rule.family) else { continue };
        let Some(role) = &f.routing else { continue };
        if role.carrier != site.carrier || !parts.contains(&role.part) {
            continue;
        }
        if let (Some(table), Some(domain)) = (&table, &way.domain)
            && matches!(role.part, Part::Elbow | Part::Tee | Part::Wye)
            // An elbow's turn is held to the code less the pitch a drain falls at, as a tee's branch is (`PITCH`).
            && let Verdict::Refused(instead) =
                table.verdict(domain, way.from, way.to, role.part, way.angle.filter(|_| role.part == Part::Elbow).map(|a| a - PITCH))
        {
            refused = Some(instead);
            continue;
        }
        // The rule's type; else the one the fitting there has, of the same family; else the family's first.
        let kept =
            existing.iter().find(|(_, c)| c.family == rule.family && f.types.contains_key(&c.type_name)).map(|(_, c)| c.type_name.clone());
        let type_name = match (&rule.type_name, kept) {
            (Some(t), _) => t.clone(),
            (None, Some(t)) => t,
            (None, None) => match f.types.keys().next() {
                Some(t) => t.clone(),
                None => continue,
            },
        };
        if let Some(p) = fit(m, site, &rule.family, &type_name, role, false) {
            // A rule that applies only where it fits gives way to the next where its take-off leaves a run too short.
            let short = |p: &Placed| site.arms.iter().any(|a| p.cuts.iter().any(|(g, cut)| *g == a.guid && *cut > a.len - MIN_STUB));
            if rule.when.as_ref().is_some_and(|w| w.fits) && short(&p) {
                continue;
            }
            return Want::Place(Box::new(p));
        }
    }
    let what = match parts {
        [Part::Tee, Part::Wye] => "junction".to_string(),
        [p] => p.word().to_string(),
        _ => "fitting".to_string(),
    };
    let angle = match n {
        2 if !site.arms.is_empty() => format!(" turning {:.1}°", degrees(site.arms[0].dir, scale(site.arms[1].dir, -1.0))),
        _ => String::new(),
    };
    if let (Some(instead), Some(domain)) = (refused, &way.domain) {
        return Want::Warn(format!(
            "a {domain} {} going from {} to {} at {} takes {instead} by the plumbing code's fittings by direction: no {what} rule of {} \
             type `{}` gives one for {}{angle}",
            noun(site),
            way.from.word(),
            way.to.word(),
            shown(site.at),
            lead.category,
            lead.type_name,
            size_shown(&lead.sec)
        ));
    }
    Want::Warn(format!(
        "no {what} rule of {} type `{}` fits {}{angle} at {}",
        lead.category,
        lead.type_name,
        size_shown(&lead.sec),
        shown(site.at)
    ))
}

/// What the site's joint wants, given what the joints at its runs' far ends want of the same runs.
pub(crate) fn want(m: &Model, site: &Site, ports: &Ports, index: &crate::walls::Index, extra: &BTreeSet<Guid>) -> Want {
    let here = existing(m, site, extra);
    let raw = raw_want(m, site, &here);
    let Want::Place(p) = &raw else { return raw };
    for arm in &site.arms {
        let Some(&(_, cut)) = p.cuts.iter().find(|(g, _)| *g == arm.guid) else { continue };
        if cut > arm.len - MIN_STUB {
            return Want::Warn(format!(
                "the {} at {} needs {:.0} mm of {} {}, which is {:.0} mm long",
                p.part.word(),
                shown(site.at),
                cut,
                noun(site),
                arm.id,
                arm.len
            ));
        }
        // The fitting the far end wants of the same run.
        let Some(far) = sites(m, arm.other, ports, index).into_iter().find(|s| s.carrier == site.carrier) else { continue };
        let there = existing(m, &far, extra);
        let Want::Place(q) = raw_want(m, &far, &there) else { continue };
        let Some(&(_, theirs)) = q.cuts.iter().find(|(g, _)| *g == arm.guid) else { continue };
        if cut + theirs > arm.len - MIN_STUB && site.key() > far.key() {
            return Want::Warn(format!(
                "the {} at {} needs {:.0} mm of {} {}; {:.0} mm are left past the {} at its other end",
                p.part.word(),
                shown(site.at),
                cut,
                noun(site),
                arm.id,
                (arm.len - theirs).max(0.0),
                q.part.word()
            ));
        }
    }
    raw
}

/// What a joint is to a rule's `when` and to the plumbing code's table: the classification of its runs' system, where its
/// flow goes from and to (a junction's branch into its run; else its first two runs, either way round), and its turn.
struct Way {
    domain: Option<String>,
    from: Orientation,
    to: Orientation,
    either: bool,
    angle: Option<f64>,
}

fn way_of(m: &Model, site: &Site) -> Way {
    let table = m.rules::<FittingsByOrientation>();
    let systems = m.systems(site.carrier);
    let lead = first(site);
    let domain = lead.into_iter().chain(site.arms.iter()).find_map(|a| systems.get(&a.system)).map(|s| s.classification.clone());
    let o = |a: &Arm| table.orientation(a.dir);
    let level = lead.map_or(Orientation::Horizontal, o);
    match site.arms.as_slice() {
        [a, b] => Way { domain, from: o(a), to: o(b), either: true, angle: Some(degrees(a.dir, scale(b.dir, -1.0))) },
        [_, _, _] => match inline_pair(site) {
            Some((i, _, k)) => Way { domain, from: o(&site.arms[k]), to: o(&site.arms[i]), either: false, angle: None },
            None => Way { domain, from: level, to: level, either: true, angle: None },
        },
        _ => Way { domain, from: level, to: level, either: true, angle: None },
    }
}

fn noun(site: &Site) -> &'static str {
    site.carrier.noun()
}

fn shown(p: P3) -> String {
    format!("({:.0}, {:.0}, {:.0})", p[0], p[1], p[2])
}

fn size_shown(s: &RunSection) -> String {
    match (s.dn, s.round) {
        (Some(dn), _) => format!("DN {dn}"),
        (None, true) => format!("Ø {}", s.width),
        (None, false) => format!("{} × {}", s.width, s.depth),
    }
}

fn same_section(a: &RunSection, b: &RunSection) -> bool {
    a.round == b.round && (a.width - b.width).abs() < 1e-6 && (a.depth - b.depth).abs() < 1e-6
}

/// Whether a flexible segment's run bends round angle `theta` (degrees) without a fitting: over the shorter of the two runs,
/// on the least radius it bends round.
fn bends(m: &Model, pref: &RoutingPreference, site: &Site, theta: f64) -> bool {
    let Some(lead) = first(site) else { return false };
    let Some(dn) = lead.sec.dn else { return false };
    let segments = m.segments(pref.carrier);
    let Some((_, seg)) = pref.segment_for(&segments, dn) else { return false };
    let Some(ratio) = seg.flexible else { return false };
    let radius = ratio * lead.sec.width;
    let shortest = site.arms.iter().map(|a| a.len).fold(f64::INFINITY, f64::min);
    radius > 0.0 && (shortest / radius).to_degrees() >= theta
}

/// The two arms of a three-way site that are in line, and the third.
fn inline_pair(site: &Site) -> Option<(usize, usize, usize)> {
    let n = site.arms.len();
    for i in 0..n {
        for j in i + 1..n {
            if degrees(site.arms[i].dir, scale(site.arms[j].dir, -1.0)) < STRAIGHT {
                let k = (0..n).find(|k| *k != i && *k != j)?;
                return Some((i, j, k));
            }
        }
    }
    None
}

/// The family's axes in the model, its origin there, and which arm each of its connectors joins.
struct Frame {
    x: P3,
    y: P3,
    z: P3,
    origin: P3,
    joins: Vec<Option<usize>>,
    angle: Option<f64>,
    /// A rectangular run turned on its side: the family's width along the run's depth.
    swap: bool,
}

/// Which of two arms comes first as an inlet: the larger, then the one the fitting there has first, then the lower GUID.
fn inlet_order(site: &Site, a: usize, b: usize) -> [(usize, usize); 2] {
    let (x, y) = (&site.arms[a], &site.arms[b]);
    let bigger = |p: &Arm| p.sec.width.max(p.sec.depth);
    let stands = |p: &Arm| site.kept.iter().position(|g| *g == p.guid);
    let second = match (stands(x), stands(y)) {
        (Some(i), Some(j)) if i != j => j < i,
        _ => y.guid < x.guid,
    };
    if bigger(y) > bigger(x) + 1e-9 || ((bigger(y) - bigger(x)).abs() <= 1e-9 && second) { [(b, a), (a, b)] } else { [(a, b), (b, a)] }
}

/// The frames `role`'s part can stand in at `site`, the likeliest first. `open` lets a fitting chosen by hand keep
/// connectors that join nothing (a tee on an elbow's joint, after `fitting {upgrade}`).
fn frames(site: &Site, role: &FittingRole, open: bool) -> Vec<Frame> {
    let arms = &site.arms;
    let n = arms.len();
    let mut out = Vec::new();
    let tray = site.carrier == Carrier::CableTray;
    let frame = |x: P3, y: P3, joins: Vec<Option<usize>>, angle: Option<f64>| Frame {
        x,
        y,
        z: unit(cross(x, y)),
        origin: site.at,
        joins,
        angle,
        swap: false,
    };
    match role.part {
        Part::Elbow if n == 2 => {
            let mut orders = inlet_order(site, 0, 1).to_vec();
            if tray {
                // A tray's bend comes off its level run.
                orders.sort_by(|p, q| arms[p.0].dir[2].abs().total_cmp(&arms[q.0].dir[2].abs()));
            }
            for (a, b) in orders {
                let x = scale(arms[a].dir, -1.0);
                let c = dot(arms[b].dir, x);
                let theta = c.clamp(-1.0, 1.0).acos().to_degrees();
                let t = unit(sub(arms[b].dir, scale(x, c)));
                if norm(t) < 0.5 {
                    continue;
                }
                match role.orientation {
                    None | Some(TrayOrientation::Horizontal) => {
                        let f = frame(x, t, vec![Some(a), Some(b)], Some(theta));
                        if role.orientation.is_some() && f.z[2].abs() < 1.0 - 1e-9 {
                            continue;
                        }
                        let rect = !arms[a].sec.round;
                        let swap = rect && !tray && f.z[2].abs() < 0.5;
                        out.push(Frame { swap, ..f });
                    }
                    Some(o) => {
                        // Turning up off a level run is an inside bend; down, an outside one.
                        let up = unit(sub(UP, scale(x, x[2])));
                        if x[2].abs() > 1.0 - 1e-9 || norm(up) < 0.5 {
                            continue;
                        }
                        let rising = dot(t, up) > 1e-9;
                        let falling = dot(t, up) < -1e-9;
                        let z = match o {
                            TrayOrientation::VerticalInside if rising => t,
                            TrayOrientation::VerticalOutside if falling => scale(t, -1.0),
                            _ => continue,
                        };
                        out.push(Frame {
                            x,
                            y: unit(cross(z, x)),
                            z,
                            origin: site.at,
                            joins: vec![Some(a), Some(b)],
                            angle: Some(theta),
                            swap: false,
                        });
                    }
                }
            }
        }
        Part::Tee | Part::Wye if n == 3 => {
            let Some((i, j, k)) = inline_pair(site) else { return out };
            let mut orders = inlet_order(site, i, j);
            // On a run that falls (a drain, a stack) the flow goes on the way the fitting leads it: a sanitary tee's sweep
            // turns toward its +x, so its connector 1 goes on the higher side; a wye's branch leans toward its −x (a
            // combination wye's leg joins the run there), so its connector 1 goes on the lower side.
            if (arms[i].dir[2] - arms[j].dir[2]).abs() > 1e-9 {
                let (hi, lo) = if arms[i].dir[2] > arms[j].dir[2] { (i, j) } else { (j, i) };
                orders = if role.part == Part::Tee { [(hi, lo), (lo, hi)] } else { [(lo, hi), (hi, lo)] };
            }
            for (a, b) in orders {
                let x = scale(arms[a].dir, -1.0);
                let phi = degrees(arms[k].dir, arms[b].dir);
                let y = unit(sub(arms[k].dir, scale(x, dot(arms[k].dir, x))));
                if norm(y) < 0.5 {
                    continue;
                }
                match role.part {
                    Part::Tee if (phi - 90.0).abs() < PITCH => out.push(frame(x, y, vec![Some(a), Some(b), Some(k)], None)),
                    // A combination wye (a wye and an eighth bend) takes its branch square: its angle range holds 90°.
                    Part::Wye if phi < 90.0 + STRAIGHT => out.push(frame(x, y, vec![Some(a), Some(b), Some(k)], Some(phi.min(90.0)))),
                    _ => {}
                }
            }
        }
        Part::Tee if open && n == 2 => {
            let (a, b) = (0, 1);
            if (degrees(arms[a].dir, arms[b].dir) - 90.0).abs() < STRAIGHT {
                // An elbow's joint: the branch on the second run, the straight on through the first.
                for (p, q) in inlet_order(site, a, b) {
                    out.push(frame(scale(arms[p].dir, -1.0), arms[q].dir, vec![Some(p), None, Some(q)], None));
                }
            } else if degrees(arms[a].dir, scale(arms[b].dir, -1.0)) < STRAIGHT {
                for (p, q) in inlet_order(site, a, b) {
                    let x = scale(arms[p].dir, -1.0);
                    out.push(frame(x, level_across(x), vec![Some(p), Some(q), None], None));
                }
            }
        }
        Part::Cross if n == 4 => {
            for i in 0..4 {
                for j in 0..4 {
                    if i == j || degrees(arms[i].dir, scale(arms[j].dir, -1.0)) >= STRAIGHT {
                        continue;
                    }
                    let rest: Vec<usize> = (0..4).filter(|k| *k != i && *k != j).collect();
                    let (k, l) = (rest[0], rest[1]);
                    let x = scale(arms[i].dir, -1.0);
                    if (degrees(arms[k].dir, x) - 90.0).abs() >= STRAIGHT || degrees(arms[k].dir, scale(arms[l].dir, -1.0)) >= STRAIGHT {
                        continue;
                    }
                    out.push(frame(x, arms[k].dir, vec![Some(i), Some(j), Some(k), Some(l)], None));
                }
            }
            // The likeliest first: the largest inlet, then the lowest GUIDs.
            out.sort_by(|p, q| {
                let key = |f: &Frame| {
                    f.joins
                        .iter()
                        .map(|j| j.map_or((0.0, Guid::default()), |a| (-arms[a].sec.width.max(arms[a].sec.depth), arms[a].guid)))
                        .collect::<Vec<_>>()
                };
                let (kp, kq) = (key(p), key(q));
                kp.partial_cmp(&kq).unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        Part::Cross if open && n == 3 => {
            let Some((i, j, k)) = inline_pair(site) else { return out };
            for (a, b) in inlet_order(site, i, j) {
                let x = scale(arms[a].dir, -1.0);
                if (degrees(arms[k].dir, x) - 90.0).abs() < STRAIGHT {
                    out.push(frame(x, arms[k].dir, vec![Some(a), Some(b), Some(k), None], None));
                }
            }
        }
        Part::Transition | Part::Union if n == 2 => {
            if degrees(arms[0].dir, scale(arms[1].dir, -1.0)) < STRAIGHT {
                for (a, b) in inlet_order(site, 0, 1) {
                    let x = scale(arms[a].dir, -1.0);
                    out.push(frame(x, level_across(x), vec![Some(a), Some(b)], None));
                }
            }
        }
        Part::Cap if n == 1 => {
            let x = scale(arms[0].dir, -1.0);
            out.push(frame(x, level_across(x), vec![Some(0)], None));
        }
        Part::Tap if n == 1 => {
            let Some(h) = site.hosts.first() else { return out };
            let d = arms[0].dir;
            if dot(d, h.axis).abs() > STRAIGHT.to_radians().sin() {
                return out;
            }
            let y = unit(d);
            // Its origin on the main's side, where the branch leaves it.
            let reach = if h.sec.round || y[2].abs() < 0.7 { h.sec.width / 2.0 } else { h.sec.depth / 2.0 };
            let mut f = frame(h.axis, y, vec![Some(0)], None);
            f.origin = plus(site.at, scale(y, reach));
            out.push(f);
        }
        _ => {}
    }
    out
}

/// Fitting family `family` of type `type_name` with contract `role` placed at `site`, sized and turned to meet its runs;
/// none where it can't.
fn fit(m: &Model, site: &Site, family: &str, type_name: &str, role: &FittingRole, open: bool) -> Option<Placed> {
    let f = m.families.get(family)?;
    for fr in frames(site, role, open) {
        // Each connector's shape is its run's.
        let shapes_fit = fr.joins.iter().zip(&role.sizes).all(|(j, names)| j.is_none_or(|a| (names.len() == 1) == site.arms[a].sec.round));
        if !shapes_fit {
            continue;
        }
        if let (Some(theta), Some([lo, hi])) = (fr.angle, role.angle_range)
            && (theta < lo - 1e-9 || theta > hi + 1e-9)
        {
            continue;
        }
        let mut params: BTreeMap<String, Value> = BTreeMap::new();
        fn set(params: &mut BTreeMap<String, Value>, name: &str, v: f64) {
            let v = (v * 1e6).round() / 1e6;
            let keep = params.get(name).and_then(Value::as_f64).is_none_or(|old| v > old);
            if keep {
                params.insert(name.to_string(), json!(v));
            }
        }
        for (j, names) in fr.joins.iter().zip(&role.sizes) {
            let Some(a) = j else { continue };
            let sec = &site.arms[*a].sec;
            match names.as_slice() {
                [d] => set(&mut params, d, sec.width),
                [w, h] => {
                    let (sw, sd) = if fr.swap { (sec.depth, sec.width) } else { (sec.width, sec.depth) };
                    set(&mut params, w, sw);
                    set(&mut params, h, sd);
                }
                _ => {}
            }
        }
        // An open connector takes the size of one that shares its parameters, else of the inlet.
        if let Some(Some(inlet)) = fr.joins.first() {
            let sec = site.arms[*inlet].sec;
            for (j, names) in fr.joins.iter().zip(&role.sizes) {
                if j.is_some() {
                    continue;
                }
                match names.as_slice() {
                    [d] if !params.contains_key(d) => set(&mut params, d, sec.width),
                    [w, h] => {
                        if !params.contains_key(w) {
                            set(&mut params, w, sec.width);
                        }
                        if !params.contains_key(h) {
                            set(&mut params, h, sec.depth);
                        }
                    }
                    _ => {}
                }
            }
        }
        if let (Some(name), Some(theta)) = (&role.angle, fr.angle) {
            params.insert(name.clone(), json!((theta * 1e6).round() / 1e6));
        }
        // What the code sets: a conduit elbow's radius by its size, a duct transition's steepest side.
        if let Some(name) = &role.radius
            && site.carrier == Carrier::Conduit
        {
            let outer = fr.joins.iter().flatten().map(|a| site.arms[*a].sec.width).fold(0.0, f64::max);
            if let Some(r) = m.rules::<super::carriers::ConduitBends>().radius(outer) {
                params.insert(name.clone(), json!(r));
            }
        }
        if let Some(name) = &role.side_angle
            && site.carrier == Carrier::Duct
        {
            let most = m.rules::<super::carriers::DuctFittings>().transition_angle;
            if most > 0.0 && most < 90.0 {
                params.insert(name.clone(), json!(most));
            }
        }
        // A tap's host: the size of the run it is cut into.
        if let Some(h) = site.hosts.first() {
            match role.host.as_slice() {
                [d] => set(&mut params, d, h.sec.width),
                [w, d] => {
                    set(&mut params, w, h.sec.width);
                    set(&mut params, d, h.sec.depth);
                }
                _ => {}
            }
        }
        let Ok(values) = f.connector_values(type_name, &params) else { continue };
        if values.len() != fr.joins.len() {
            continue;
        }
        let model = |q: P3| plus(plus(scale(fr.x, q[0]), scale(fr.y, q[1])), scale(fr.z, q[2]));
        // Each connector stands on its run's line and faces along it.
        let mut cuts = Vec::new();
        let mut ok = true;
        for (k, j) in fr.joins.iter().enumerate() {
            let Some(a) = j else { continue };
            let arm = &site.arms[*a];
            let (Some(at), Some(d)) = (values[k].at, values[k].direction) else {
                ok = false;
                break;
            };
            // A tee's branch may come in pitched (`PITCH`); every other connector faces along its run.
            let give = if matches!(role.part, Part::Tee | Part::Cross) && k >= 2 { PITCH } else { 1.0 };
            if degrees(model(d), arm.dir) > give {
                ok = false;
                break;
            }
            let p = plus(fr.origin, model(at));
            cuts.push((arm.guid, dot(sub(p, site.at), arm.dir)));
        }
        if !ok {
            continue;
        }
        let lead = first(site)?;
        let level = lead.level;
        // Where the component stands: upright where its z is the vertical, mirrored where it is the vertical down, else
        // tilted.
        let (angle, mirrored, tilt) = if (fr.z[2] - 1.0).abs() < 1e-9 {
            (fr.x[1].atan2(fr.x[0]).to_degrees(), false, None)
        } else if (fr.z[2] + 1.0).abs() < 1e-9 {
            (fr.x[1].atan2(fr.x[0]).to_degrees(), true, None)
        } else {
            (0.0, false, Some([fr.x, fr.z]))
        };
        let round = |v: f64| (v * 1e9).round() / 1e9;
        let mut draft = Component {
            adaptive: None,
            family: family.to_string(),
            type_name: type_name.to_string(),
            level,
            at: P2(fr.origin[0], fr.origin[1]),
            angle: round(angle),
            offset: fr.origin[2] - m.elevation(level),
            mirrored,
            tilt,
            params: params.clone(),
            host: None,
            panel: None,
            void_cuts: Vec::new(),
            face_paint: Vec::new(),
            fitting: None,
            top_level: None,
            top_offset: 0.0,
            in_box: None,
            hangs: None,
        };
        // Its family's zero at the joint, wherever its insertion point is.
        let o = super::fitting::origin(m, &draft);
        let shift = sub(fr.origin, o);
        draft.at = P2(round(draft.at.0 + shift[0]), round(draft.at.1 + shift[1]));
        draft.offset = round(draft.offset + shift[2]);
        let joins = fr.joins.iter().map(|j| j.map(|a| site.arms[a].guid)).collect();
        return Some(Placed {
            family: family.to_string(),
            type_name: type_name.to_string(),
            part: role.part,
            level,
            at: draft.at,
            offset: draft.offset,
            angle: draft.angle,
            mirrored,
            tilt,
            params,
            joins,
            kept_type: false,
            cuts,
        });
    }
    None
}

/// What a step or a reconcile did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub placed: Vec<Id>,
    pub updated: Vec<Id>,
    pub removed: Vec<Id>,
    pub split: Vec<Id>,
    pub moved: Vec<Id>,
    pub warnings: Vec<String>,
}

impl Report {
    pub fn is_empty(&self) -> bool {
        self.placed.is_empty() && self.updated.is_empty() && self.removed.is_empty() && self.split.is_empty() && self.moved.is_empty()
    }

    pub fn json(&self) -> Value {
        json!({
            "placed": self.placed, "updated": self.updated, "removed": self.removed, "split": self.split, "moved": self.moved,
            "warnings": self.warnings
        })
    }
}

/// The fitting `p` is, as component `old` (or a new one) becomes it.
fn component(p: &Placed, old: Option<&Component>) -> Component {
    let same_family = old.is_some_and(|c| c.family == p.family);
    let mut c = old.cloned().unwrap_or(Component {
        adaptive: None,
        family: String::new(),
        type_name: String::new(),
        level: p.level,
        at: p.at,
        angle: 0.0,
        offset: 0.0,
        mirrored: false,
        tilt: None,
        params: BTreeMap::new(),
        host: None,
        panel: None,
        void_cuts: Vec::new(),
        face_paint: Vec::new(),
        top_level: None,
        top_offset: 0.0,
        fitting: None,
        in_box: None,
        hangs: None,
    });
    if !same_family {
        c.face_paint.clear();
        c.void_cuts.clear();
        c.params.clear();
    }
    c.family = p.family.clone();
    c.type_name = p.type_name.clone();
    c.level = p.level;
    c.at = p.at;
    c.angle = p.angle;
    c.offset = p.offset;
    c.mirrored = p.mirrored;
    c.tilt = p.tilt;
    c.host = None;
    c.adaptive = None;
    for (k, v) in &p.params {
        c.params.insert(k.clone(), v.clone());
    }
    c.fitting = Some(FittingOf { joins: p.joins.clone(), auto: true, kept_type: p.kept_type });
    c
}

/// Brings the joint of `site` to what it wants: its auto fittings made, changed or taken away.
fn reconcile(m: &mut Model, site: &Site, ports: &Ports, index: &crate::walls::Index, extra: &BTreeSet<Guid>, out: &mut Report) {
    let here = existing(m, site, extra);
    let w = want(m, site, ports, index, extra);
    let auto: Vec<&(Id, Component)> = here.iter().filter(|(_, c)| c.fitting.as_ref().is_some_and(|f| f.auto)).collect();
    match w {
        Want::Leave => {}
        Want::Nothing | Want::Warn(_) => {
            if let Want::Warn(s) = &w {
                out.warnings.push(s.clone());
            }
            for (id, _) in auto {
                m.elements.remove(*id);
                out.removed.push(*id);
            }
        }
        Want::Place(p) => {
            let mut rest = auto.into_iter();
            match rest.next() {
                Some((id, old)) => {
                    let c = component(&p, Some(old));
                    if c != *old {
                        if let Some(e) = m.elements.get_mut(*id) {
                            *e = Element::Component(c);
                        }
                        out.updated.push(*id);
                    }
                }
                None => {
                    let id = m.insert(Element::Component(component(&p, None)));
                    out.placed.push(id);
                }
            }
            for (id, _) in rest {
                m.elements.remove(*id);
                out.removed.push(*id);
            }
        }
    }
}

/// Whether any run type of `m` has a routing preference that names fittings: else there is nothing to solve.
pub fn active(m: &Model) -> bool {
    m.types
        .runs
        .values()
        .flat_map(|t| t.values())
        .any(|t| t.routing.as_ref().is_some_and(|p| p.groups().iter().any(|(_, g)| !g.is_empty())))
}

/// Whether `m` has a routed run or a fitting: else no joint is there to solve.
pub fn any_routed(m: &Model) -> bool {
    m.elements.values().any(|e| routed(e).is_some() || matches!(e, Element::Component(c) if c.fitting.is_some()))
}

/// A point's cell, for taking each joint once.
fn cell(p: P3) -> [i64; 3] {
    p.map(|x| if x.is_finite() { (x / TOL).round() as i64 } else { i64::MAX })
}

/// Splits each run a branch at `points` ends on the side of, where its type joins branches with tees (A11): the run keeps
/// its start, and a new run of the same type, size, system and values goes on from the branch to its end.
fn split_at(m: &mut Model, points: &[P3], out: &mut Report) {
    if !active(m) {
        return;
    }
    let (mut ports, mut index) = (m.ports(), m.wall_index());
    for &at in points {
        let before = out.split.len();
        for site in sites(m, at, &ports, &index) {
            if site.arms.iter().any(|a| a.imported || !a.join) {
                continue;
            }
            for h in &site.hosts {
                if h.imported || !h.join {
                    continue;
                }
                let Some(pref) = m.types.runs.get(h.category).and_then(|t| t.get(&h.type_name)).and_then(|t| t.routing.as_ref()) else {
                    continue;
                };
                if pref.preferred_junction == Junction::Tap || pref.junction.is_empty() {
                    continue;
                }
                if let Some(id) = split(m, h.id, at) {
                    out.split.push(id);
                }
            }
        }
        if out.split.len() > before {
            (ports, index) = (m.ports(), m.wall_index());
        }
    }
}

/// Run `id` split at point `at` on its line: it keeps its start and ends there; the new run, which this returns, starts there.
pub(crate) fn split(m: &mut Model, id: Id, at: P3) -> Option<Id> {
    let e = m.elements.get(id)?.clone();
    let g = m.run_geom(&e)?;
    let r = e.run()?;
    // One that follows the ground is parted in plan, where its line is straight: its heights are the ground's.
    let flat = |p: P3| if r.follow.is_some() { [p[0], p[1], 0.0] } else { p };
    let (a, b) = (flat(g.a), flat(g.b));
    let len = dist(a, b);
    let u = unit(sub(b, a));
    let s = dot(sub(flat(at), a), u);
    if s <= TOL || s >= len - TOL {
        return None;
    }
    let k = s / len;
    let (z0, z1) = (r.offset, r.end_offset.unwrap_or(r.offset));
    let mid = z0 + (z1 - z0) * k;
    let p = P2(r.start.0 + (r.end.0 - r.start.0) * k, r.start.1 + (r.end.1 - r.start.1) * k);
    let mut first = e.clone();
    let mut second = e;
    if let Some(a) = first.run_mut() {
        a.end = p;
        if a.end_offset.is_some() {
            a.end_offset = Some(mid);
        }
    }
    if let Some(b) = second.run_mut() {
        b.start = p;
        if b.end_offset.is_some() {
            b.offset = mid;
        }
    }
    *m.elements.get_mut(id)? = first;
    Some(m.insert(second))
}

/// Moves run `rid`'s end that stands at `old` to `new`, its height with it; whether it had one there.
pub(crate) fn move_end(m: &mut Model, rid: Id, old: P3, new: P3) -> bool {
    let Some(e) = m.elements.get(rid).cloned() else { return false };
    let Some(geom) = m.run_geom(&e) else { return false };
    let mut e2 = e;
    let Some(r) = e2.run_mut() else { return false };
    let end_z = r.end_offset.unwrap_or(r.offset);
    if dist(geom.a, old) <= TOL {
        r.start = P2(new[0], new[1]);
        r.offset += new[2] - geom.a[2];
        r.end_offset = Some(end_z);
    } else if dist(geom.b, old) <= TOL {
        r.end = P2(new[0], new[1]);
        r.end_offset = Some(end_z + new[2] - geom.b[2]);
    } else {
        return false;
    }
    if r.end_offset.is_some_and(|z| (z - r.offset).abs() < 1e-9) {
        r.end_offset = None;
    }
    match m.elements.get_mut(rid) {
        Some(slot) => {
            *slot = e2;
            true
        }
        None => false,
    }
}

/// What is joined follows what a command moved (WP10), as in Revit: a fitting moved by hand takes its runs' ends with it,
/// and a run whose end a fitting joined to others takes their ends there with it, so they stretch to stay joined.
fn follow_moved(m: &mut Model, before: &Model, ids: &BTreeSet<Id>, out: &mut Report) {
    for &id in ids {
        let (Some(Element::Component(was)), Some(Element::Component(now))) = (before.elements.get(id), m.elements.get(id)) else {
            continue;
        };
        if !now.fitting.as_ref().is_some_and(|f| f.auto) || was.fitting.is_none() {
            continue;
        }
        let (old, new) = (node_of(before, was), super::fitting::origin(m, now));
        let moved_origin = dist(super::fitting::origin(before, was), new);
        if moved_origin <= TOL || role_of(m, &now.family).is_some_and(|r| r.part == Part::Tap) {
            continue;
        }
        let joins: Vec<Guid> = now.fitting.iter().flat_map(|f| f.joins.iter().flatten().copied()).collect();
        for g in joins {
            let Some(rid) = m.elements.id(g) else { continue };
            if !ids.contains(&rid) && move_end(m, rid, old, new) {
                out.moved.push(rid);
            }
        }
    }
    // Runs the command moved: the runs their fittings joined them to, still where they were, follow; then a fitting whose
    // runs all moved off its joint by one step goes with them. An end whose place a run the command made has taken didn't
    // move: its run was parted (a valve put in it), and the joint there is the new run's.
    let look = before.lookup();
    let made: Vec<P3> = ids
        .iter()
        .filter(|id| before.elements.get(**id).is_none())
        .filter_map(|id| m.elements.get(*id).filter(|e| routed(e).is_some()))
        .filter_map(|e| m.run_geom(e))
        .flat_map(|g| [g.a, g.b])
        .collect();
    let taken = |old: P3| made.iter().any(|p| dist(*p, old) <= TOL);
    for &id in ids {
        let (Some(was), Some(now)) = (before.elements.get(id), m.elements.get(id)) else { continue };
        if routed(was).is_none() {
            continue;
        }
        let (Some(a), Some(b)) = (before.run_geom(was), m.run_geom(now)) else { continue };
        let Some(guid) = before.elements.guid(id) else { continue };
        for (old, new) in [(a.a, b.a), (a.b, b.b)] {
            if dist(old, new) <= TOL || taken(old) {
                continue;
            }
            for f in look.referrers(&guid) {
                let Some(Element::Component(c)) = before.elements.get(f) else { continue };
                let Some(fit) = c.fitting.as_ref().filter(|x| x.auto && x.joins.contains(&Some(guid))) else { continue };
                if dist(node_of(before, c), old) > TOL || role_of(before, &c.family).is_some_and(|r| r.part == Part::Tap) {
                    continue;
                }
                for g in fit.joins.iter().flatten() {
                    let Some(rid) = m.elements.id(*g) else { continue };
                    if rid == id || ids.contains(&rid) {
                        continue;
                    }
                    if move_end(m, rid, old, new) {
                        out.moved.push(rid);
                    }
                }
            }
        }
    }
    let mut seen: BTreeSet<Id> = BTreeSet::new();
    for &id in ids {
        let Some(guid) = before.elements.guid(id) else { continue };
        for f in look.referrers(&guid) {
            if !seen.insert(f) || ids.contains(&f) {
                continue;
            }
            let Some(Element::Component(c)) = before.elements.get(f) else { continue };
            let Some(fit) = c.fitting.as_ref().filter(|x| x.auto) else { continue };
            let old = node_of(before, c);
            if taken(old) {
                continue;
            }
            // Where each run's end at the joint went: one step for all, or the fitting stays.
            let mut step: Option<P3> = None;
            let mut all = true;
            for g in fit.joins.iter().flatten() {
                let (Some(rid), Some(was)) = (m.elements.id(*g), before.elements.id(*g).and_then(|r| before.elements.get(r))) else {
                    all = false;
                    break;
                };
                let (Some(a), Some(b)) = (before.run_geom(was), m.elements.get(rid).and_then(|e| m.run_geom(e))) else {
                    all = false;
                    break;
                };
                let d = if dist(a.a, old) <= TOL {
                    sub(b.a, a.a)
                } else if dist(a.b, old) <= TOL {
                    sub(b.b, a.b)
                } else {
                    all = false;
                    break;
                };
                match step {
                    None => step = Some(d),
                    Some(s) if dist(s, d) <= TOL => {}
                    Some(_) => {
                        all = false;
                        break;
                    }
                }
            }
            let Some(d) = step.filter(|d| all && norm(*d) > TOL) else { continue };
            if let Some(Element::Component(now)) = m.elements.get_mut(f) {
                now.at = P2(now.at.0 + d[0], now.at.1 + d[1]);
                now.offset += d[2];
            }
        }
    }
}

/// Every joint of `m` and the joint of every auto fitting: what a whole solve visits.
fn all_points(m: &Model) -> Vec<P3> {
    let mut out: Vec<P3> = super::ports::all_joints(m).into_iter().map(|j| j.at).collect();
    for e in m.elements.values() {
        if let Element::Component(c) = e
            && c.fitting.as_ref().is_some_and(|f| f.auto)
        {
            out.push(node_of(m, c));
        }
    }
    out
}

/// Solves the joints at `points` (each once), the runs' far ends' joints too when `reach`.
fn solve_points(m: &mut Model, points: Vec<P3>, extra: &BTreeSet<Guid>, reach: bool, out: &mut Report) {
    let (ports, index) = (m.ports(), m.wall_index());
    let mut seen: BTreeSet<[i64; 3]> = BTreeSet::new();
    let mut todo: Vec<P3> = Vec::new();
    let add = |p: P3, seen: &mut BTreeSet<[i64; 3]>, todo: &mut Vec<P3>| {
        let c = cell(p);
        let near = (-1..=1).any(|dx| (-1..=1).any(|dy| (-1..=1).any(|dz| seen.contains(&[c[0] + dx, c[1] + dy, c[2] + dz]))));
        if !near {
            seen.insert(c);
            todo.push(p);
        }
    };
    for p in &points {
        add(*p, &mut seen, &mut todo);
    }
    if reach {
        for p in points {
            for site in sites(m, p, &ports, &index) {
                for a in &site.arms {
                    add(a.other, &mut seen, &mut todo);
                }
            }
        }
    }
    for p in todo {
        for site in sites(m, p, &ports, &index) {
            reconcile(m, &site, &ports, &index, extra, out);
        }
        // A joint with no run left: a fitting there that names a run the model hasn't goes; one whose runs are all there,
        // moved off it, is stale and stays until `fittings {prune}`.
        if sites(m, p, &ports, &index).is_empty() {
            let empty = Site { at: p, carrier: Carrier::Pipe, arms: Vec::new(), hosts: Vec::new(), blocked: false, kept: Vec::new() };
            for carrier in Carrier::ALL {
                let site = Site { carrier, ..empty.clone() };
                for (id, c) in existing(m, &site, extra) {
                    let dangling = c.fitting.as_ref().is_some_and(|f| f.joins.iter().flatten().any(|g| m.elements.id(*g).is_none()));
                    if c.fitting.as_ref().is_some_and(|f| f.auto) && dangling {
                        m.elements.remove(id);
                        out.removed.push(id);
                    }
                }
            }
        }
    }
}

/// Every joint of the model solved: what [`keep`] is held to in tests, and `fittings` without a scope.
pub fn solve_all(m: &mut Model) -> Report {
    let mut out = Report::default();
    let points = super::ports::all_joints(m).into_iter().map(|j| j.at).collect::<Vec<_>>();
    split_at(m, &points, &mut out);
    let (extra, _) = gone_runs(m);
    solve_points(m, all_points(m), &extra, false, &mut out);
    out
}

/// The GUIDs auto fittings name that the model no longer has, which their fittings are found through, and where those stand.
fn gone_runs(m: &Model) -> (BTreeSet<Guid>, Vec<P3>) {
    let (mut out, mut stand) = (BTreeSet::new(), Vec::new());
    for e in m.elements.values() {
        if let Element::Component(c) = e
            && let Some(f) = &c.fitting
        {
            let gone: Vec<Guid> = f.joins.iter().flatten().filter(|g| m.elements.id(**g).is_none()).copied().collect();
            if !gone.is_empty() {
                stand.push(node_of(m, c));
                out.extend(gone);
            }
        }
    }
    (out, stand)
}

/// The fittings after a command (A9): the runs it changed split where branches end on them, the fittings it moved followed
/// by their runs, and the joints it touched solved. Only an undoable command's; none of an imported run.
pub(crate) fn keep(s: &mut Session, before: &Model) -> Result<Report, String> {
    let mut out = Report::default();
    if !active(before) && !active(&s.model) {
        return Ok(out);
    }
    let changed = s.model.changed_since(before);
    let ids: BTreeSet<Id> = match &changed {
        Changed::Ids(ids) => ids.clone(),
        Changed::All => BTreeSet::new(),
    };
    if matches!(changed, Changed::Ids(ref ids) if ids.is_empty()) {
        return Ok(out);
    }
    // The GUIDs of what the command changed or took away: a fitting naming one is found through it.
    // Runs that follow edited ground moved with it, though the command never touched them: they count as moved.
    let followers = crate::irrigation::follow::followers(&s.model, &ids);
    let ids: BTreeSet<Id> = ids.union(&followers).copied().collect();
    let mut extra: BTreeSet<Guid> = ids.iter().filter_map(|id| before.elements.guid(*id).or_else(|| s.model.elements.guid(*id))).collect();
    let fittings_changed: Vec<P3> = ids
        .iter()
        .flat_map(|id| {
            let was = match before.elements.get(*id) {
                Some(Element::Component(c)) if c.fitting.is_some() => Some(node_of(before, c)),
                _ => None,
            };
            let now = match s.model.elements.get(*id) {
                Some(Element::Component(c)) if c.fitting.is_some() => Some(node_of(&s.model, c)),
                _ => None,
            };
            was.into_iter().chain(now)
        })
        .collect();
    let m = s.model_mut();
    follow_moved(m, before, &ids, &mut out);
    let whole = matches!(changed, Changed::All);
    let dirty = if whole { None } else { super::ports::dirty(before, m) };
    let touched: Vec<P3> = match &dirty {
        Some(joints) => joints.iter().map(|j| j.at).collect(),
        None => super::ports::all_joints(m).into_iter().map(|j| j.at).collect(),
    };
    split_at(m, &touched, &mut out);
    let mut points = match (&dirty, out.split.is_empty()) {
        (None, _) => all_points(m),
        (Some(_), true) => touched,
        (Some(_), false) => match super::ports::dirty(before, m) {
            Some(joints) => joints.into_iter().map(|j| j.at).collect(),
            None => all_points(m),
        },
    };
    let whole = dirty.is_none();
    points.extend(fittings_changed);
    // A fitting naming a run the command took away goes with it, though it stands off that run's joints.
    let (gone, stand) = gone_runs(m);
    points.extend(stand);
    if points.len() > MAX_JOINTS_PER_STEP {
        out.warnings.push(format!("{} joints changed at once: too many to fit here; run `fittings`", points.len()));
        return Ok(out);
    }
    extra.extend(gone);
    solve_points(m, points, &extra, !whole, &mut out);
    Ok(out)
}

/// The joints that want a fitting and have none, each with why: what `inspect` and Show Disconnects list.
pub fn warnings(m: &Model) -> Vec<String> {
    if !active(m) {
        return Vec::new();
    }
    let (ports, index) = (m.ports(), m.wall_index());
    let extra = BTreeSet::new();
    let mut out = Vec::new();
    for j in super::ports::all_joints(m) {
        for site in sites(m, j.at, &ports, &index) {
            if let Want::Warn(w) = want(m, &site, &ports, &index, &extra) {
                out.push(w);
            }
        }
    }
    out
}

/// Which sites a scoped command reaches: of `carrier`, with a run on `level`, of `system`, or one of `ids`.
#[derive(Clone, Debug, Default)]
pub struct Scope {
    pub carrier: Option<Carrier>,
    pub level: Option<Guid>,
    pub system: Option<String>,
    pub ids: Option<BTreeSet<Id>>,
}

impl Scope {
    fn holds(&self, m: &Model, site: &Site) -> bool {
        if self.carrier.is_some_and(|c| c != site.carrier) {
            return false;
        }
        site.arms.iter().any(|a| {
            let e = m.elements.get(a.id);
            self.level.is_none_or(|l| a.level == l)
                && self.system.as_ref().is_none_or(|s| e.is_some_and(|e| m.system_of(e) == s))
                && self.ids.as_ref().is_none_or(|ids| ids.contains(&a.id))
        })
    }

    /// Whether run `id` is in it.
    fn has_run(&self, m: &Model, id: Id) -> bool {
        let Some(e) = m.elements.get(id) else { return false };
        let Some((carrier, r)) = routed(e) else { return false };
        self.carrier.is_none_or(|c| c == carrier)
            && self.level.is_none_or(|l| r.level == l)
            && self.system.as_ref().is_none_or(|s| m.system_of(e) == s)
            && self.ids.as_ref().is_none_or(|ids| ids.contains(&id))
    }
}

/// `fittings`: every joint in `scope` solved (#169's step 4), runs imported from another program taken over first when
/// `imported`. Auto fittings in scope at no joint are stale: listed, or taken away with `prune`.
pub fn reconcile_scope(m: &mut Model, scope: &Scope, prune: bool, imported: bool) -> (Report, Vec<Id>) {
    let mut out = Report::default();
    if imported {
        let ids: Vec<Id> =
            m.elements.iter().filter(|(id, e)| e.imported().is_some() && scope.has_run(m, **id)).map(|(id, _)| *id).collect();
        for id in ids {
            if let Some(slot) = m.elements.get_mut(id).and_then(Element::imported_mut) {
                *slot = None;
            }
        }
    }
    let points: Vec<P3> = super::ports::all_joints(m).into_iter().map(|j| j.at).collect();
    {
        let (ports, index) = (m.ports(), m.wall_index());
        let mine: Vec<P3> = points.iter().copied().filter(|p| sites(m, *p, &ports, &index).iter().any(|s| scope.holds(m, s))).collect();
        split_at(m, &mine, &mut out);
    }
    let (extra, _) = gone_runs(m);
    let (ports, index) = (m.ports(), m.wall_index());
    let mut seen: BTreeSet<Id> = BTreeSet::new();
    let mut done: BTreeSet<[i64; 3]> = BTreeSet::new();
    for p in super::ports::all_joints(m).into_iter().map(|j| j.at) {
        if !done.insert(cell(p)) {
            continue;
        }
        for site in sites(m, p, &ports, &index) {
            if !scope.holds(m, &site) {
                continue;
            }
            reconcile(m, &site, &ports, &index, &extra, &mut out);
            seen.extend(existing(m, &site, &extra).into_iter().map(|(id, _)| id));
        }
    }
    // What stands at no joint in scope: an auto fitting whose runs are gone or have moved off its joint.
    let mut stale = Vec::new();
    let candidates: Vec<(Id, Component)> = m
        .elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::Component(c) if c.fitting.as_ref().is_some_and(|f| f.auto) => Some((*id, c.clone())),
            _ => None,
        })
        .collect();
    for (id, c) in candidates {
        if seen.contains(&id) {
            continue;
        }
        let carrier = role_of(m, &c.family).map(|r| r.carrier);
        if scope.carrier.is_some_and(|k| Some(k) != carrier) {
            continue;
        }
        let node = node_of(m, &c);
        let at_joint = sites(m, node, &ports, &index)
            .iter()
            .any(|s| Some(s.carrier) == carrier && existing(m, s, &extra).iter().any(|(i, _)| *i == id));
        if at_joint {
            continue;
        }
        if prune {
            m.elements.remove(id);
            out.removed.push(id);
        } else {
            stale.push(id);
        }
    }
    (out, stale)
}

/// `cap_open_ends`: a cap at each open end in `scope` that has none, of the first cap rule of its type that fits.
pub fn cap_open_ends(m: &mut Model, scope: &Scope) -> Report {
    let mut out = Report::default();
    let ends: Vec<P3> =
        m.elements.iter().filter(|(id, _)| scope.has_run(m, **id)).filter_map(|(_, e)| m.run_geom(e)).flat_map(|g| [g.a, g.b]).collect();
    let (ports, index) = (m.ports(), m.wall_index());
    let mut done: BTreeSet<[i64; 3]> = BTreeSet::new();
    for p in ends {
        if !done.insert(cell(p)) {
            continue;
        }
        for site in sites(m, p, &ports, &index) {
            if site.arms.len() != 1 || !site.hosts.is_empty() || site.blocked || !site.arms[0].join || site.arms[0].imported {
                continue;
            }
            if !existing(m, &site, &BTreeSet::new()).is_empty() {
                continue;
            }
            let arm = &site.arms[0];
            let Some(pref) = preference(m, arm) else { continue };
            let placed = pref.cap.iter().find_map(|rule| {
                if rule.min.is_some_and(|lo| arm.size < lo - 1e-6) || rule.max.is_some_and(|hi| arm.size > hi + 1e-6) {
                    return None;
                }
                let f = m.families.get(&rule.family)?;
                let role = f.routing.as_ref().filter(|r| r.part == Part::Cap && r.carrier == site.carrier)?;
                let t = rule.type_name.clone().or_else(|| f.types.keys().next().cloned())?;
                fit(m, &site, &rule.family, &t, role, false)
            });
            match placed {
                Some(p) => out.placed.push(m.insert(Element::Component(component(&p, None)))),
                None => out.warnings.push(format!(
                    "{} {}'s open end at {}: no cap rule of its type `{}` fits {}",
                    arm.category,
                    arm.id,
                    shown(p),
                    arm.type_name,
                    size_shown(&arm.sec)
                )),
            }
        }
    }
    out
}

/// What `fitting {id, upgrade | downgrade}` makes of fitting `id`: an elbow a tee open on the straight through its first run,
/// a tee a cross (Revit's +); a tee with an open connector an elbow, a cross with one a tee (Revit's −). The fitting is kept
/// as chosen; the step after the command places it.
pub fn change_part(m: &mut Model, id: Id, up: bool) -> Result<String, String> {
    let Some(Element::Component(c)) = m.elements.get(id).cloned() else { return Err(format!("{id} is no fitting")) };
    let Some(fit_of) = c.fitting.clone() else { return Err(format!("{id} is no fitting")) };
    let role = role_of(m, &c.family).cloned().ok_or_else(|| format!("family `{}` has no fitting contract", c.family))?;
    let node = node_of(m, &c);
    let (ports, index) = (m.ports(), m.wall_index());
    let site = sites(m, node, &ports, &index)
        .into_iter()
        .find(|s| s.carrier == role.carrier)
        .ok_or_else(|| format!("fitting {id} stands at no joint of its runs"))?;
    let lead = first(&site).ok_or_else(|| format!("fitting {id} joins no run"))?;
    let pref = preference(m, lead).ok_or_else(|| format!("{} type `{}` has no routing preference", lead.category, lead.type_name))?;
    let open = fit_of.joins.iter().any(Option::is_none);
    let target = match (role.part, up) {
        (Part::Elbow, true) => Some(Part::Tee),
        (Part::Tee, true) => Some(Part::Cross),
        (Part::Tee, false) | (Part::Cross, false) if !open => {
            return Err(format!("every connector of fitting {id} joins a run: delete the run its branch is first"));
        }
        (Part::Tee, false) => None,
        (Part::Cross, false) => Some(Part::Tee),
        (p, true) => return Err(format!("{} has nothing to upgrade to: an elbow becomes a tee, a tee a cross", p.named())),
        (p, false) => return Err(format!("{} has nothing to downgrade to: a tee becomes an elbow, a cross a tee", p.named())),
    };
    let mut c = c;
    match target {
        None => {
            // The rules pick again: an elbow, or nothing where the runs are in line.
            if let Some(f) = c.fitting.as_mut() {
                f.kept_type = false;
            }
        }
        Some(part) => {
            let group = if part == Part::Cross { &pref.cross } else { &pref.junction };
            let chosen = group.iter().find_map(|rule| {
                let f = m.families.get(&rule.family)?;
                let r = f.routing.as_ref().filter(|r| r.part == part && r.carrier == role.carrier)?;
                let t = rule.type_name.clone().or_else(|| f.types.keys().next().cloned())?;
                fit(m, &site, &rule.family, &t, r, true).map(|p| (p, f.connectors.len()))
            });
            let Some((p, connectors)) = chosen else {
                return Err(format!(
                    "no {} rule of {} type `{}` fits fitting {id}'s joint",
                    if part == Part::Cross { "cross" } else { "junction" },
                    lead.category,
                    lead.type_name
                ));
            };
            let mut p = p;
            p.kept_type = true;
            c = component(&p, Some(&c));
            if let Some(f) = c.fitting.as_mut() {
                f.joins.resize(connectors, None);
            }
        }
    }
    let word = match target {
        Some(p) => p.word(),
        None => "elbow",
    };
    if let Some(slot) = m.elements.get_mut(id) {
        *slot = Element::Component(c);
    }
    Ok(word.to_string())
}
