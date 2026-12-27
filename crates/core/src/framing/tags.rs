//! What a framing tag and a framing callout read and where they stand, worked out from the host's framing whenever they are
//! drawn or listed, never stored: Revit's structural framing tag on one member and its beam system span tag across a field of
//! them (a line square to the members with the type and spacing along it, "2x10 JOISTS @ 16" O.C.").
//!
//! A tag ([`crate::model::Tag`]) names its host (a framed wall, floor or roof) and, for one member, the member's lasting `key`;
//! a callout, the line it is drawn on (`span`). A member whose key the host's framing no longer has (fewer joists after the
//! spacing widened) leaves its tag pointing at nothing: drawn nowhere and reading `?`, until the member is back. A field's
//! members are keyed by their station from the start of the field (`joist/<n>`), so after a new spacing a tag stays on the
//! nth joist, wherever that now stands.

use super::{Framing, FramingType, Member, Role};
use crate::geom::P2;
use crate::model::{Id, Model};
use crate::units::Units;
use bimcraft_i18n::msg;

/// A roof's members on slope `n` have keys that start `face/<n>/`.
fn on_slope(key: &str, n: usize) -> bool {
    key.strip_prefix("face/").and_then(|k| k.split('/').next()).and_then(|k| k.parse::<usize>().ok()) == Some(n)
}

/// The slope a roof's member is on, from its key; none for a wall's or a floor's.
fn slope_of(key: &str) -> Option<usize> {
    key.strip_prefix("face/").and_then(|k| k.split('/').next()).and_then(|k| k.parse().ok())
}

/// The members a field is made of: a roof's rafters, else a floor's joists, else a wall's studs.
pub fn main_role(f: &Framing) -> Role {
    [Role::Rafter, Role::Joist, Role::Stud].into_iter().find(|r| f.members.iter().any(|m| m.role == *r)).unwrap_or(Role::Stud)
}

/// Host `host`'s framing type, by the framing's name.
fn framing_type<'a>(m: &'a Model, f: &Framing) -> Option<&'a FramingType> {
    m.types.framing.get(&f.type_name)
}

/// The section most of a field's main members have: a hip rafter or a doubled trimmer among them is another.
fn field_section(f: &Framing) -> Option<[f64; 2]> {
    let role = main_role(f);
    let mut counts = std::collections::BTreeMap::<(i64, i64), ([f64; 2], usize)>::new();
    for x in f.members.iter().filter(|x| x.role == role) {
        let key = ((x.section[0] * 10.0).round() as i64, (x.section[1] * 10.0).round() as i64);
        counts.entry(key).or_insert((x.section, 0)).1 += 1;
    }
    counts.into_values().max_by_key(|(_, n)| *n).map(|(section, _)| section)
}

/// Softwood lumber's sizes as sold in North America, nominal inches, and as dressed dry, in inches: the American Softwood Lumber
/// Standard (NIST Voluntary Product Standard PS 20, table 3).
const DRESSED: [(u8, f64); 9] = [(1, 0.75), (2, 1.5), (3, 2.5), (4, 3.5), (6, 5.5), (8, 7.25), (10, 9.25), (12, 11.25), (14, 13.25)];

/// The nominal size (`2x8`) of a member `section` mm (its thickness and its depth) where each is a dressed one, to the
/// millimetre a type's are rounded to. None for any other: an LVL's, a timber's.
pub fn nominal(section: [f64; 2]) -> Option<String> {
    let of = |mm: f64| DRESSED.iter().find(|(_, inches)| (inches * 25.4 - mm).abs() < 0.75).map(|(n, _)| *n);
    let (thick, deep) = (of(section[0])?, of(section[1])?);
    Some(format!("{thick}x{deep}"))
}

/// One ply's section in words: the type's `size` where the member is as the field's members are, else as sawn, in mm in a
/// metric project (`38x184`), and in an imperial one by its nominal size where it is a stock one (`2x8`, [`nominal`]), else in
/// inches (`1 3/4" x 9 1/2"`).
fn section_text(m: &Model, f: &Framing, mem: &Member) -> String {
    let same = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 0.5 && (a[1] - b[1]).abs() < 0.5;
    let field = field_section(f);
    if let (Some(size), Some(field)) = (framing_type(m, f).and_then(|t| t.size.as_ref()), field)
        && same(mem.section, field)
    {
        return size.clone();
    }
    let [t, d] = mem.section;
    if m.units.imperial() {
        if let Some(name) = nominal([t, d]) {
            return name;
        }
        format!("{} x {}", Units::Inches.length(t), Units::Inches.length(d))
    } else {
        format!("{}x{}", t.round(), d.round())
    }
}

/// What a tag on one member reads: its section, with its plies before it where it has more than one, the framing type's
/// species and grade after it, and a header's word (`(2) 2x10 DF-L No.2 HDR`).
pub fn member_text(m: &Model, f: &Framing, mem: &Member) -> String {
    let mut text = size_text(m, f, mem);
    if mem.plies > 1 {
        text = format!("({}) {text}", mem.plies);
    }
    if mem.role == Role::Header {
        text = format!("{text} {}", m.language.word(msg!("HDR")));
    }
    text
}

/// A member's size as a framing plan writes it, with its framing type's species and grade (`2x10 DF-L No.2`), no plies.
pub fn size_text(m: &Model, f: &Framing, mem: &Member) -> String {
    let mut text = size_text_plain(m, f, mem);
    if let Some(t) = framing_type(m, f) {
        for x in [&t.species, &t.grade].into_iter().flatten() {
            text = format!("{text} {}", x.trim());
        }
    }
    text
}

/// A member's size as named, without species or grade: a header's by its rule, else the framing type's `size` where it is the
/// field's own size, else as sawn.
pub fn size_text_plain(m: &Model, f: &Framing, mem: &Member) -> String {
    header_size(m, f, mem).unwrap_or_else(|| section_text(m, f, mem))
}

/// A header's size by the framing type's header rule it is (the first whose depth, plies and lie it has), where that rule
/// names one; a header cut to fit under the plates is no rule's.
fn header_size(m: &Model, f: &Framing, mem: &Member) -> Option<String> {
    // A wall's header over an opening (`<guid>/header`); a floor's headers round its openings are no header rule's.
    if mem.role != Role::Header || !mem.key.ends_with("/header") {
        return None;
    }
    // The rule the framing picked for it: the first whose `up_to` holds the rough opening, else the last. The header runs
    // over the jacks either side, so the rough opening is its length less them.
    let t = framing_type(m, f)?;
    let rule = super::header_rule(t, (mem.s[1] - mem.s[0]) - 2.0 * super::header_bearing(t))?;
    // Still as the rule makes it: not cut to fit under the plates, nor edited to another size.
    let deep = if rule.flat { mem.section[0] } else { mem.section[1] };
    (rule.plies == mem.plies && (rule.depth - deep).abs() < 0.5).then(|| rule.size.clone()).flatten()
}

/// The member of `f` whose key is `key`.
pub fn member<'a>(f: &'a Framing, key: &str) -> Option<&'a Member> {
    f.members.iter().find(|m| m.key == key)
}

/// The middle of a member in plan, where its tag points.
pub fn member_point(f: &Framing, mem: &Member) -> P2 {
    let ring = f.ring(mem);
    ring.iter().fold(P2(0.0, 0.0), |sum, p| sum + *p) * (1.0 / ring.len().max(1) as f64)
}

/// A member's centre line in plan, from its start to its end: along its longer side (a joist's length, a block's across a bay).
pub fn member_axis(f: &Framing, mem: &Member) -> [P2; 2] {
    let r = f.ring(mem);
    let [a, b, c, d] = r[..] else {
        let p = member_point(f, mem);
        return [p, p];
    };
    if a.dist(b) >= b.dist(c) { [(a + d) * 0.5, (b + c) * 0.5] } else { [(a + b) * 0.5, (d + c) * 0.5] }
}

/// Where a framing tag points on its member: its start, middle or end, on its centre line.
pub fn member_point_at(f: &Framing, mem: &Member, attach: crate::model::Attach) -> P2 {
    let [a, b] = member_axis(f, mem);
    match attach {
        crate::model::Attach::Start => a,
        crate::model::Attach::Middle => member_point(f, mem),
        crate::model::Attach::End => b,
    }
}

/// The plural a callout names its members by, as framing plans letter it.
fn plural(role: Role) -> &'static str {
    match role {
        Role::Rafter => msg!("RAFTERS"),
        Role::Joist => msg!("JOISTS"),
        Role::Stud => msg!("STUDS"),
        _ => msg!("MEMBERS"),
    }
}

/// Whether segment `a`–`b` crosses member `mem`'s plan rectangle.
fn crosses(f: &Framing, mem: &Member, a: P2, b: P2) -> bool {
    let ring = f.ring(mem);
    if crate::geom::contains(&ring, a) || crate::geom::contains(&ring, b) {
        return true;
    }
    (0..ring.len()).any(|i| cross(a, b, ring[i], ring[(i + 1) % ring.len()]))
}

/// Whether segments `a`–`b` and `c`–`d` cross (touching counts).
fn cross(a: P2, b: P2, c: P2, d: P2) -> bool {
    let side = |p: P2, q: P2, r: P2| (q - p).cross(r - p);
    let (d1, d2, d3, d4) = (side(c, d, a), side(c, d, b), side(a, b, c), side(a, b, d));
    d1 * d2 <= 0.0 && d3 * d4 <= 0.0
}

/// What a callout drawn from `a` to `b` reads: the section of the members of the field it crosses, the word for them and the
/// framing type's spacing, as a beam system's span tag reads its beam type and spacing (`2x10 RAFTERS @ 16" O.C.`). The
/// spacing is in inches in an imperial project, as framing plans write it, else in the project's units.
pub fn callout_text(m: &Model, f: &Framing, [a, b]: [P2; 2]) -> String {
    let role = main_role(f);
    let field: Vec<&Member> = f.members.iter().filter(|x| x.role == role).collect();
    // A line that crosses none of them (its host's outline moved away from it) reads `?`, not some member it doesn't cross.
    // Of those it crosses, one of the field's own size if any (not a hip rafter it meets near its end).
    let crossed: Vec<&Member> = field.iter().copied().filter(|x| crosses(f, x, a, b)).collect();
    let usual = field_section(f);
    let own = |x: &Member| usual.is_some_and(|u| (x.section[0] - u[0]).abs() < 0.5 && (x.section[1] - u[1]).abs() < 0.5);
    let Some(mem) = crossed.iter().copied().find(|x| own(x)).or(crossed.first().copied()) else { return "?".into() };
    let Some(t) = framing_type(m, f) else { return "?".into() };
    let spacing = if m.units.imperial() { Units::Inches.length(t.spacing) } else { m.units.length(t.spacing) };
    let words = m.language.word(plural(role));
    let oc = m.language.word("O.C.");
    format!("{} {words} @ {spacing} {oc}", member_text(m, f, mem))
}

/// The line a callout takes when none is given: square to the field's members, across the middle of them, from the first to
/// the last that reach that far; a roof's on slope `slope` (by default the one with the most rafters). None where the field has no members.
pub fn default_span(f: &Framing, slope: Option<usize>) -> Option<[P2; 2]> {
    let role = main_role(f);
    let mut field: Vec<&Member> = f.members.iter().filter(|x| x.role == role).collect();
    if role == Role::Rafter {
        let n = slope.or_else(|| {
            let mut counts = std::collections::BTreeMap::<usize, usize>::new();
            for x in &field {
                if let Some(n) = slope_of(&x.key) {
                    *counts.entry(n).or_default() += 1;
                }
            }
            counts.into_iter().max_by_key(|(n, c)| (*c, std::cmp::Reverse(*n))).map(|(n, _)| n)
        })?;
        field.retain(|x| on_slope(&x.key, n));
    }
    // The members of a field lie in one frame (a floor's, a roof's slope's): along it and across it. A hip rafter on the
    // slope has its own, along the hip, so the frame most of them share is the field's, and only they are measured in it.
    let same = |p: [P2; 2], q: [P2; 2]| p[0].dist(q[0]) < 1.0 && p[1].dist(q[1]) < 1e-6;
    let [origin, x] =
        field.iter().map(|mem| f.frame_of(mem)).max_by_key(|fr| field.iter().filter(|mem| same(f.frame_of(mem), *fr)).count())?;
    field.retain(|mem| same(f.frame_of(mem), [origin, x]));
    let across = x.perp();
    let mids: Vec<(f64, f64)> = field.iter().map(|mem| ((mem.s[0] + mem.s[1]) / 2.0, (mem.across[0] + mem.across[1]) / 2.0)).collect();
    let mut along: Vec<f64> = mids.iter().map(|(s, _)| *s).collect();
    along.sort_by(f64::total_cmp);
    let s = *along.get(along.len() / 2)?;
    // From the first to the last member it crosses there: on a hip's slope the short jacks by the corners stop short of the
    // middle, and a line out to them would run off the roof.
    let crossed = field.iter().zip(&mids).filter(|(mem, _)| mem.s[0].min(mem.s[1]) - 1.0 <= s && s <= mem.s[0].max(mem.s[1]) + 1.0);
    let (lo, hi) = crossed.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), (_, (_, a))| (lo.min(*a), hi.max(*a)));
    if !(lo.is_finite() && hi.is_finite()) || hi - lo < 1.0 {
        return None;
    }
    let at = |a: f64| origin + x * s + across * a;
    Some([at(lo), at(hi)])
}

/// Whether slope `n` is one of the roof's framed slopes.
pub fn has_slope(f: &Framing, n: usize) -> bool {
    f.members.iter().any(|x| on_slope(&x.key, n))
}

/// Host `id`'s framing, when it is framed: worked out once while the elements and the types stay as they are (the model's
/// derived cache, as walls' framing is), so a plan of many tags on one floor frames it once, not once a tag and a pass.
pub fn framing(m: &Model, id: Id) -> Option<std::sync::Arc<Framing>> {
    m.derived.framing(m, id, || super::of(m, id)).ok().flatten()
}

/// The member of floor's or roof's framing `f` under plan point `q`, or the nearest within `reach` mm of it: what a click
/// tags. Of several under it (a rim over a joist's end), the smallest.
pub fn member_at(f: &Framing, q: P2, reach: f64) -> Option<String> {
    let near = |mem: &Member| {
        let ring = f.ring(mem);
        if crate::geom::contains(&ring, q) {
            return 0.0;
        }
        (0..ring.len()).map(|i| crate::geom::dist_to_segment(q, ring[i], ring[(i + 1) % ring.len()])).fold(f64::INFINITY, f64::min)
    };
    f.members
        .iter()
        .map(|mem| (near(mem), crate::geom::area(&f.ring(mem)).abs(), mem))
        .filter(|(d, _, _)| *d <= reach)
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
        .map(|(_, _, mem)| mem.key.clone())
}
