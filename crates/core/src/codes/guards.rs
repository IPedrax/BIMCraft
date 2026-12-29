//! Railings held to a building code: the `guards` section (what may pass through a guard, and over how deep a drop one is due),
//! and where a railing is outside it or the `handrails` section (`railing_findings`). A railing is read by its type, never by
//! its pieces: as fast as every check has to be.

use serde::{Deserialize, Serialize};

use super::handrails::HandrailRules;
use super::{Discipline, Finding, Section, StairRules};
use crate::model::{AtPosts, BracketTo, Element, Model, PartShape, PostKind, RailEnd, RailPart, RailRole, Railing, RailingType};
use crate::railings;

/// Lengths nearer than this are the same: a type drawn in inches is a hair off in millimetres.
const EPS: f64 = 0.05;

/// What a guard is held to, lengths in millimetres; its height is the stairs section's `guard_min`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuardRules {
    /// A guard is due along the edge of a drop deeper than this. 0: along none.
    pub drop: f64,
    /// How far out from the edge that drop is looked for: at the deepest within it. 0: right under the edge.
    pub drop_within: f64,
    /// The widest ball that may pass through it; and through its part from `opening_from` up. 0 for no such rule.
    pub opening: f64,
    pub opening_above: f64,
    pub opening_from: f64,
    /// The widest that may pass where a stair's riser and tread meet its bottom rail.
    pub triangle: f64,
}

impl Section for GuardRules {
    const DISCIPLINE: Discipline = Discipline::Architectural;
    const KEY: &'static str = "guards";
    fn check(&self) -> Result<(), String> {
        for (k, v) in [
            ("drop", self.drop),
            ("drop_within", self.drop_within),
            ("opening", self.opening),
            ("opening_above", self.opening_above),
            ("opening_from", self.opening_from),
            ("triangle", self.triangle),
        ] {
            if !v.is_finite() || !(0.0..=100_000.0).contains(&v) {
                return Err(format!("guards: `{k}` is a length from 0 to 100000 mm, not {v}"));
            }
        }
        Ok(())
    }
}

fn mm(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// Type `t` with the rails and balusters its one height and spacing stand for, where it has no parts of its own.
pub fn stacked(t: &RailingType) -> RailingType {
    let (rails, posts, panel) = railings::stack(t);
    RailingType { rails, posts, panel, ..t.clone() }
}

/// Whether rail `r` of type `t` is a guard's: said to be one, or the highest of a type that says of none what it is for.
pub fn guards(t: &RailingType) -> Option<&RailPart> {
    let said = |r: &&RailPart| matches!(r.role, RailRole::Guard | RailRole::Both);
    let high = |a: &&RailPart, b: &&RailPart| a.height.total_cmp(&b.height);
    t.rails.iter().filter(said).max_by(high).or_else(|| {
        let none = t.rails.iter().all(|r| r.role == RailRole::None);
        t.rails.iter().filter(|_| none).max_by(high)
    })
}

/// Whether type `t` has a rail to hold: one that is said to be, or in a type that says of none what it is for, one as high as a
/// handrail is.
pub fn holds(t: &RailingType, rules: &StairRules) -> bool {
    let none = t.rails.iter().all(|r| r.role == RailRole::None);
    t.rails.iter().any(|r| match r.role {
        RailRole::Handrail | RailRole::Both => true,
        RailRole::Guard => false,
        RailRole::None => none && r.height >= rules.handrail_min - EPS && r.height <= rules.handrail_max + EPS,
    })
}

/// A way through a guard: the widest ball that passes there, how high its middle is about, and whether a stair's steps are under it.
struct Way {
    ball: f64,
    from: f64,
    steps: bool,
}

/// The ways through a railing of type `t` up to its guard's top, over steps of `step` (a riser and a going) or level.
fn ways(t: &RailingType, step: Option<(f64, f64)>) -> Vec<Way> {
    let Some(top) = guards(t).map(|r| r.height) else { return Vec::new() };
    let named = |n: &Option<String>| n.as_ref().and_then(|n| t.rails.iter().find(|r| r.name == *n));
    // Rails in the guard's own plane: one on brackets beside it stops nothing.
    let mut rails: Vec<(f64, f64)> = t
        .rails
        .iter()
        .filter(|r| r.height <= top && !(r.at_posts == AtPosts::Beside && r.offset.abs() > r.width))
        .map(|r| (r.height - railings::rail_depth(r), r.height))
        .collect();
    rails.sort_by(|a, b| a.0.total_cmp(&b.0));
    // What fills it between its rails: from how high to how high, and how wide a ball passes through.
    let mut fills: Vec<(f64, f64, f64)> = Vec::new();
    for p in t.posts.iter().filter(|p| p.spacing > 0.0 && !p.single) {
        let along = if p.shape == PartShape::Circle { p.width } else { p.depth.max(1.0) };
        let apart = match step {
            Some((_, going)) if p.per_tread > 0 => going / f64::from(p.per_tread),
            _ => p.spacing,
        };
        let low = named(&p.bottom).map_or(0.0, |r| r.height) + p.bottom_offset;
        let high = named(&p.top).map_or(top, |r| r.height - railings::rail_depth(r));
        let low = if p.kind == PostKind::Post { 0.0 } else { low };
        fills.push((low, high, (apart - along).max(0.0)));
    }
    if let Some(pn) = &t.panel {
        let high = named(&pn.top).map_or(top, |r| r.height - railings::rail_depth(r)) - pn.top_gap;
        let through = pn.mesh.as_ref().map_or(0.0, |x| x.across.min(x.up) - x.wire);
        let sides = if t.posts.iter().any(|p| p.kind == PostKind::Post) { pn.side_gap } else { 0.0 };
        fills.push((pn.bottom, high, through.max(sides)));
    }
    let slope = step.map_or(1.0, |(riser, going)| going / riser.hypot(going));
    // Between two rails, and between a rail and the end of what fills it.
    let mut cuts: Vec<f64> = vec![0.0, top];
    cuts.extend(rails.iter().flat_map(|r| [r.0, r.1]).chain(fills.iter().flat_map(|f| [f.0, f.1])));
    cuts.retain(|z| (0.0..=top).contains(z));
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < EPS);
    let mut out: Vec<Way> = Vec::new();
    for w in cuts.windows(2) {
        let &[a, b] = w else { continue };
        let middle = (a + b) / 2.0;
        if rails.iter().any(|r| r.0 <= middle && middle <= r.1) {
            continue;
        }
        let through = fills.iter().filter(|f| f.0 <= middle && middle <= f.1).map(|f| f.2).fold(f64::INFINITY, f64::min);
        // Up to the next rail, or to what fills it closer over or under it.
        let ends = |z: f64, over: bool| {
            let rail = rails.iter().map(|r| if over { r.0 } else { r.1 });
            // (Posts stand under a panel all the way down, and it stops what passes between them.)
            let fill = fills.iter().filter(|f| f.2 < through - EPS).map(|f| if over { f.0 } else { f.1 });
            let all = rail.chain(fill).filter(|q| if over { *q >= z - EPS } else { *q <= z + EPS });
            if over { all.fold(top, f64::min) } else { all.fold(0.0, f64::max) }
        };
        let (low, high) = (ends(a, false), ends(b, true));
        // Steps under it let a wider ball in, into the corner of a tread and its riser.
        let up = match step {
            Some((riser, going)) if low <= EPS => {
                let (corner, long) = (riser * going, riser.hypot(going));
                let deep = corner / long;
                (high * slope + deep) / deep * (riser + going - long)
            }
            _ => (high - low) * slope,
        };
        out.push(Way { ball: up.min(through), from: low, steps: step.is_some() && low <= EPS && up <= through });
    }
    out
}

/// Where railing `rl` is outside the project's rules for guards and handrails; none when it is inside them all.
pub fn railing_findings(m: &Model, rl: &Railing) -> Vec<Finding> {
    let mut out = Vec::new();
    let Some(t) = m.types.railing.get(&rl.type_name) else { return out };
    let (stairs, guard, hand) = (m.stair_rules(), m.rules::<GuardRules>(), m.rules::<HandrailRules>());
    let (t, sections) = railings::profiled(m, &stacked(t));
    let host = rl.host.and_then(|h| m.elements.get(h));
    let step = match host {
        Some(Element::Stair(st)) => Some((m.flight(st).1, st.tread)).filter(|(r, g)| *r > 1.0 && *g > 1.0),
        _ => None,
    };
    // How deep a drop is beside it: as far as its stair or ramp climbs; one along a line of its own was drawn at an edge.
    let drop = match host {
        Some(Element::Stair(st)) => {
            let (n, riser, _) = m.flight(st);
            f64::from(n) * riser
        }
        Some(e @ Element::Ramp(_)) => climb(m, e),
        _ => f64::INFINITY,
    };
    let mut say = |rule: &'static str, value: f64, limit: f64, message: String| {
        out.push(Finding { rule, value: mm(value), limit: mm(limit), message });
    };
    if let Some(r) = guards(&t).filter(|_| guard.drop > 0.0 && drop > guard.drop + EPS) {
        let (name, least) = (&r.name, stairs.guard_min);
        if r.height < least - EPS {
            let message =
                format!("railing: its guard, `{name}`, is {} mm high, under the {} mm `guard_min`: raise it", mm(r.height), mm(least));
            say("guard_min", r.height, least, message);
        }
        // The worst way through of each rule.
        let mut worst: Option<(f64, f64)> = None;
        let mut under: Option<f64> = None;
        for w in ways(&t, step) {
            if w.steps {
                if guard.triangle > 0.0 && w.ball > guard.triangle + EPS {
                    under = Some(under.unwrap_or(0.0).max(w.ball));
                }
                continue;
            }
            let high = guard.opening_from > 0.0 && guard.opening_above > 0.0 && w.from >= guard.opening_from - EPS;
            let most = if high { guard.opening_above } else { guard.opening };
            if most > 0.0 && w.ball > most + EPS && worst.is_none_or(|(b, m)| w.ball - most > b - m) {
                worst = Some((w.ball, most));
            }
        }
        if let Some((ball, most)) = worst {
            let message = format!(
                "railing: a ball {} mm wide passes through it, and {} mm is the most (`opening`): stand its balusters or rails nearer",
                mm(ball),
                mm(most)
            );
            say("opening", ball, most, message);
        }
        if let Some(ball) = under {
            let most = guard.triangle;
            let message = format!(
                "railing: a ball {} mm wide passes between a step and its bottom rail, and {} mm is the most (`triangle`): lower that rail",
                mm(ball),
                mm(most)
            );
            say("triangle", ball, most, message);
        }
    }
    for (i, r) in t.rails.iter().enumerate().filter(|(_, r)| matches!(r.role, RailRole::Handrail | RailRole::Both)) {
        let name = &r.name;
        let (lo, hi) = (stairs.handrail_min, stairs.handrail_max);
        if r.height < lo - EPS {
            let message =
                format!("railing: handrail `{name}` is {} mm high, under the {} mm `handrail_min`: raise it", mm(r.height), mm(lo));
            say("handrail_min", r.height, lo, message);
        } else if r.height > hi + EPS {
            let message =
                format!("railing: handrail `{name}` is {} mm high, over the {} mm `handrail_max`: lower it", mm(r.height), mm(hi));
            say("handrail_max", r.height, hi, message);
        }
        for (rule, value, limit, what) in hand.grip(r, sections.get(i).and_then(Option::as_ref)) {
            let side = if value < limit { "under" } else { "over" };
            let message = format!(
                "railing: handrail `{name}` is {} mm {what}, {side} the {} mm `{rule}`: a hand can't close on it",
                mm(value),
                mm(limit)
            );
            say(rule, value, limit, message);
        }
        // Clear of what carries it.
        let clear = match &r.bracket {
            Some(b) if b.to == BracketTo::Wall => Some(b.reach - r.width / 2.0),
            _ if r.at_posts == AtPosts::Beside && r.offset.abs() > r.width / 2.0 => {
                let near = r.offset.abs() - r.width / 2.0;
                let post = t.posts.iter().map(|p| near - p.offset.abs() - p.width / 2.0);
                // Another rail as far as it is off aslant: a shoe at the floor is in no hand's way.
                let (under, over) = (r.height - railings::rail_depth(r), r.height);
                let rail = t.rails.iter().filter(|q| q.name != r.name).map(|q| {
                    let across = near - q.offset.abs() - q.width / 2.0;
                    let up = (under - q.height).max(q.height - railings::rail_depth(q) - over).max(0.0);
                    if up > 0.0 { across.max(0.0).hypot(up) } else { across }
                });
                let clear = post.chain(rail).fold(f64::INFINITY, f64::min);
                Some(if clear.is_finite() { clear } else { near })
            }
            _ => None,
        };
        if let Some(clear) = clear.filter(|c| *c < hand.wall_clearance - EPS) {
            let least = hand.wall_clearance;
            let message = format!(
                "railing: {} mm clear behind handrail `{name}`, under the {} mm `wall_clearance`: stand it further off",
                mm(clear.max(0.0)),
                mm(least)
            );
            say("wall_clearance", clear.max(0.0), least, message);
        }
        // One against a wall takes of the stair's width.
        if let (Some(Element::Stair(st)), Some(b)) = (host, r.bracket.as_ref().filter(|b| b.to == BracketTo::Wall)) {
            let out = b.reach + r.width / 2.0;
            if hand.projection_max > 0.0
                && out > hand.projection_max + EPS
                && st.width - (out - hand.projection_max) < stairs.width_min - EPS
            {
                let message = format!(
                    "railing: handrail `{name}` stands {} mm out from the wall, over the {} mm `projection_max`: bring it nearer, or widen the stair",
                    mm(out),
                    mm(hand.projection_max)
                );
                say("projection_max", out, hand.projection_max, message);
            }
        }
        if !matches!(host, Some(Element::Stair(_) | Element::Ramp(_))) || !rl.path.is_empty() {
            continue;
        }
        let run = r.run_on.clone().unwrap_or_default();
        let by_hand = |start: bool| {
            let own = rl.parts.iter().filter(|e| e.at.name == *name && e.at.kind == crate::model::RailingPartKind::Rail);
            own.map(|e| if start { e.extend_start } else { e.extend_end }).fold(0.0, f64::max)
        };
        let (foot, top) = (r.extend_start + by_hand(true), r.extend_end + by_hand(false));
        // A ramp's runs on level at both ends.
        let over = run.top + if step.is_some() { top } else { top.min(foot) };
        if over < hand.extension_top - EPS {
            let message = format!(
                "railing: handrail `{name}` runs on {} mm past the end, under the {} mm `extension_top`: set its `run_on` to \"code\"",
                mm(over),
                mm(hand.extension_top)
            );
            say("extension_top", over, hand.extension_top, message);
        }
        if let Some((_, going)) = step {
            let (has, due) = (run.bottom + foot / going, hand.extension_bottom_treads);
            if has * going < due * going - EPS {
                let message = format!(
                    "railing: handrail `{name}` runs on {} treads past the foot of the stair, under the {due} of `extension_bottom_treads`: set its `run_on` to \"code\"",
                    (has * 100.0).round() / 100.0
                );
                say("extension_bottom_treads", has, due, message);
            }
        }
        if hand.returned && run.ends == RailEnd::Open {
            let message = format!("railing: handrail `{name}` ends in the air: end it at a wall, a guard or the floor (`returned`)");
            say("returned", 0.0, 1.0, message);
        }
    }
    out
}

/// How high ramp `e` climbs.
pub(crate) fn climb(m: &Model, e: &Element) -> f64 {
    let z = crate::stairs::layout(m, e).map(|l| l.walk.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q.1), hi.max(q.1))));
    z.map_or(0.0, |(lo, hi)| (hi - lo).max(0.0))
}
