//! A structural code's detailing rules for the bars `reinforce` makes, as notes: the cover a code computes, the clear distance
//! between bars, and how far a bar must run past an end to be anchored or lapped. One shape holds both NBR 6118's and EN
//! 1992-1-1's: the factors are named for what they do, and the code's data gives them (`bond`, `anchorage`, `lap`, `spacing`,
//! `cover` in its Concrete section). Each is optional: a check whose rules the code hasn't is skipped, and a note says so.
//!
//! What a bar list doesn't hold is taken on the safe side and the note says it: the bar is stressed to fyd (no As,req / As,prov
//! and no α5, which need the load), α2 and α3 are 1 (they need the transverse bars and cd in detail), an anchorage is in
//! tension, and the bars a column carries past its top all lap there with the bars above.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::norm::{EPS, Norm, Said, on};
use super::{Bar, Cover, Frame, along};
use crate::model::TOL;

/// How a code finds the nominal cover.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverMethod {
    /// Looked up in the section's `covers`, by member and class (NBR 6118 Tabela 7.2).
    #[default]
    Table,
    /// Computed from the exposure class, the bar and the structural class (EN 1992-1-1 4.4.1).
    Computed,
}

/// The cover's method, and what the computed one reads: c_nom = max(`c_min_b` φ, c_min,dur + `dc_dur_gamma` − `dc_dur_st` −
/// `dc_dur_add`, `c_min`) + `dc_dev`, with c_min,dur by the exposure class and the structural class, which goes down one for a
/// concrete as strong as `class_down_fck` gives for the class, and `class_down_slab` for a floor.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoverRules {
    pub method: CoverMethod,
    /// The structural class the code starts from (S4 is 4), counted from 1, the first of each `c_min_dur` row.
    #[serde(default)]
    pub structural_class: usize,
    /// c_min,dur, mm, by exposure class: one for each structural class, from the first.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub c_min_dur: BTreeMap<String, Vec<f64>>,
    /// The fck, MPa, from which the structural class goes one down, by exposure class.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub class_down_fck: BTreeMap<String, f64>,
    /// How many classes down for a slab, whose bars the building doesn't move.
    #[serde(default)]
    pub class_down_slab: usize,
    /// c_min,b: the bar's diameter times this, and `large_aggregate`'s more for an aggregate over its size.
    #[serde(default)]
    pub c_min_b: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub large_aggregate: Option<LargeAggregate>,
    /// The least c_min, mm.
    #[serde(default)]
    pub c_min: f64,
    /// Δc_dur,γ, Δc_dur,st, Δc_dur,add and Δc_dev, mm.
    #[serde(default)]
    pub dc_dur_gamma: f64,
    #[serde(default)]
    pub dc_dur_st: f64,
    #[serde(default)]
    pub dc_dur_add: f64,
    #[serde(default)]
    pub dc_dev: f64,
    /// Δc_dev of a slab, mm, where the code gives one of its own (Romania's annex: 5 mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dc_dev_slab: Option<f64>,
}

/// c_min,b is `add` mm more for an aggregate over `over` mm.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LargeAggregate {
    pub over: f64,
    pub add: f64,
}

/// A thick bar's bond: over `over` mm (from it, with `inclusive`) it bonds (`of` − φ) / `per` as well.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LargeBar {
    pub over: f64,
    #[serde(default, skip_serializing_if = "super::norm::is_false")]
    pub inclusive: bool,
    pub of: f64,
    pub per: f64,
}

/// The design bond stress, fbd = (surface) (bond position) (diameter) fctd, with fctd = `alpha_ct` fctk,0.05 / `gamma_c`, and
/// from it the basic anchorage length lb,rqd = φ / 4 · fyd / fbd, fyd = fyk / `gamma_s`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BondRules {
    /// The factor of a bar's surface, by its name (`ribbed`, `indented`, `plain`): EN 1992-1-1's 2.25, NBR 6118's η1.
    pub surface: BTreeMap<String, f64>,
    /// The surface of a steel by its grade; a grade not here is `ribbed`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub grades: BTreeMap<String, String>,
    /// The factor where bond is poor (EN 1992-1-1's η1 = 0.7, NBR 6118's η2).
    pub poor: f64,
    /// Where a lying bar's bond is good: anywhere in a member up to `good_depth` mm deep; in one over `deep` mm, at least
    /// `good_top` mm under its top; between the two, within `good_bottom` mm of its bottom. A standing bar's is good.
    pub good_depth: f64,
    pub good_bottom: f64,
    pub deep: f64,
    pub good_top: f64,
    pub large: LargeBar,
    pub gamma_c: f64,
    pub gamma_s: f64,
    pub alpha_ct: f64,
    /// fctk,0.05 is taken at most at this fck, MPa (EN 1992-1-1 8.4.2 (2): C60/75's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fck_max: Option<f64>,
    /// lb,rqd is at least this many diameters (NBR 6118's 25).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lb_bars_min: Option<f64>,
}

impl BondRules {
    /// The surface of a bar of steel `grade`, by the name its factor has: the one `grades` gives the grade, as the code
    /// writes it, else as a user may, as a `check` names its standard (`ca-60` and `CA 60` are `CA-60`), else `ribbed`.
    pub(crate) fn surface_of(&self, grade: &str) -> &str {
        let key = crate::reinforce::plain(grade);
        let loose = || self.grades.iter().find(|(g, _)| crate::reinforce::plain(g) == key).map(|(_, s)| s);
        self.grades.get(grade).or_else(loose).map_or("ribbed", String::as_str)
    }
}

/// A least length: the most of `lb` times the length it is of, `bars` diameters and `mm`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Least {
    pub lb: f64,
    pub bars: f64,
    pub mm: f64,
}

impl Least {
    pub(super) fn of(&self, l: f64, d: f64) -> f64 {
        (self.lb * l).max(self.bars * d).max(self.mm)
    }
}

/// The design anchorage length, lbd = α1 lb,rqd, at least `tension_min` (or `compression_min`) of lb,rqd.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnchorageRules {
    pub tension_min: Least,
    pub compression_min: Least,
    /// α1 of a bar in tension ending in a bend or a hook whose cover cd is over `bent_cover` diameters; 1 else.
    pub bent: f64,
    pub bent_cover: f64,
}

/// What laps closer than `of_l0` times l0 are at one section: measured between their centres or between their ends.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SameSection {
    pub of_l0: f64,
    pub between: Between,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Between {
    #[default]
    Centres,
    Ends,
}

/// The design lap length, l0 = α6 lb,rqd, α6 (NBR 6118's α0t) by the share of the bars lapped at one section, at least
/// `least` (its `lb` of α6 lb,rqd).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LapRules {
    /// α6 by the share lapped at one section, %: rows of [share, α6], read in between, the first row's below it.
    pub share: Vec<[f64; 2]>,
    /// α6 over the last row's share.
    pub over: f64,
    pub least: Least,
    /// Not read yet: `reinforce` laps no bars of its own but a column's over its top, which lap at one section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub same_section: Option<SameSection>,
    /// The thickest bar a lap may join, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar_max: Option<f64>,
}

impl LapRules {
    /// α6 for `share` % of the bars lapped at one section.
    pub fn factor(&self, share: f64) -> f64 {
        let Some(first) = self.share.first() else { return self.over };
        if share <= first[0] {
            return first[1];
        }
        for w in self.share.windows(2) {
            let ([s0, f0], [s1, f1]) = (w[0], w[1]);
            if share <= s1 {
                return if s1 - s0 > EPS { f0 + (f1 - f0) * (share - s0) / (s1 - s0) } else { f1 };
            }
        }
        self.over
    }
}

/// The least clear distance between parallel bars: the most of `mm`, `bars` diameters and `aggregate` dg + `plus`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clear {
    pub mm: f64,
    pub bars: f64,
    pub aggregate: f64,
    pub plus: f64,
}

/// The least clear distance between bars side by side (`horizontal`) and between layers (`vertical`, not read yet:
/// `reinforce` lays one layer a face).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpacingRules {
    pub horizontal: Clear,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical: Option<Clear>,
}

fn within(v: f64, lo: f64, hi: f64) -> bool {
    v.is_finite() && (lo..=hi).contains(&v)
}

fn least_ok(l: &Least) -> bool {
    within(l.lb, 0.0, 2.0) && within(l.bars, 0.0, 200.0) && within(l.mm, 0.0, 5000.0)
}

fn clear_ok(c: &Clear) -> bool {
    within(c.mm, 0.0, 500.0) && within(c.bars, 0.0, 10.0) && within(c.aggregate, 0.0, 10.0) && within(c.plus, 0.0, 100.0)
}

/// What can't be the detailing rules of `classes`' code.
pub(super) fn check(
    classes: &[String],
    cover: Option<&CoverRules>,
    bond: Option<&BondRules>,
    anchorage: Option<&AnchorageRules>,
    lap: Option<&LapRules>,
    spacing: Option<&SpacingRules>,
) -> Result<(), String> {
    if let Some(c) = cover.filter(|c| c.method == CoverMethod::Computed) {
        let n = c.c_min_dur.values().next().map_or(0, Vec::len);
        if n == 0 || n > 10 || c.c_min_dur.values().any(|r| r.len() != n || r.iter().any(|v| !within(*v, 0.0, 500.0))) {
            return Err("concrete: `cover` `c_min_dur` gives each class 1 to 10 covers, as many for each, from 0 to 500 mm".into());
        }
        if let Some(k) = classes.iter().find(|k| !c.c_min_dur.contains_key(*k)) {
            return Err(format!("concrete: `cover` `c_min_dur` has no row for class {k}"));
        }
        if c.c_min_dur.len() > classes.len() || c.class_down_fck.keys().any(|k| !classes.contains(k)) {
            return Err("concrete: `cover` names only the section's classes".into());
        }
        if !(1..=n).contains(&c.structural_class) || c.class_down_slab >= n {
            return Err(format!("concrete: `cover` `structural_class` is 1 to {n}, and `class_down_slab` under it"));
        }
        if c.class_down_fck.values().any(|v| !within(*v, 10.0, 150.0)) {
            return Err("concrete: `cover` `class_down_fck` is a concrete's fck, 10 to 150 MPa".into());
        }
        if !within(c.c_min_b, 0.1, 10.0)
            || ![c.c_min, c.dc_dur_gamma, c.dc_dur_st, c.dc_dur_add, c.dc_dev, c.dc_dev_slab.unwrap_or(0.0)]
                .iter()
                .all(|v| within(*v, 0.0, 200.0))
        {
            return Err("concrete: `cover` `c_min_b` is a share of the bar, 0.1 to 10, and `c_min` and the Δc are 0 to 200 mm".into());
        }
        if c.large_aggregate.as_ref().is_some_and(|l| !within(l.over, 1.0, 125.0) || !within(l.add, 0.0, 100.0)) {
            return Err("concrete: `cover` `large_aggregate` is over 1 to 125 mm, and 0 to 100 mm more".into());
        }
    }
    if let Some(b) = bond {
        if b.surface.is_empty() || b.surface.len() > 10 || b.surface.values().any(|v| !within(*v, 0.01, 10.0)) {
            return Err("concrete: `bond` gives 1 to 10 surfaces a factor, over 0 and at most 10".into());
        }
        if b.grades.len() > 50 || b.grades.values().any(|s| !b.surface.contains_key(s)) {
            return Err("concrete: `bond` `grades` names 50 at most, each with one of its surfaces".into());
        }
        let depths = [b.good_depth, b.good_bottom, b.deep, b.good_top];
        if !within(b.poor, 0.01, 1.0) || !depths.iter().all(|v| within(*v, 0.0, 10_000.0)) {
            return Err("concrete: `bond` `poor` is over 0 and at most 1, and its depths 0 to 10000 mm".into());
        }
        let l = &b.large;
        if !within(l.over, 1.0, 100.0) || !within(l.of, l.over, 1000.0) || !within(l.per, 1.0, 1000.0) {
            return Err("concrete: `bond` `large` is over 1 to 100 mm, and (of − φ) / per bonds at a bar that thick".into());
        }
        if !within(b.gamma_c, 1.0, 3.0) || !within(b.gamma_s, 1.0, 3.0) || !within(b.alpha_ct, 0.1, 2.0) {
            return Err("concrete: `bond` `gamma_c` and `gamma_s` are 1 to 3, and `alpha_ct` 0.1 to 2".into());
        }
        if b.fck_max.is_some_and(|v| !within(v, 10.0, 150.0)) || b.lb_bars_min.is_some_and(|v| !within(v, 0.0, 200.0)) {
            return Err("concrete: `bond` `fck_max` is 10 to 150 MPa, and `lb_bars_min` 0 to 200 diameters".into());
        }
    }
    if let Some(a) = anchorage
        && (!least_ok(&a.tension_min) || !least_ok(&a.compression_min) || !within(a.bent, 0.1, 1.0) || !within(a.bent_cover, 0.0, 20.0))
    {
        return Err("concrete: `anchorage` least lengths are 0 to 2 lb, 0 to 200 diameters and 0 to 5000 mm, `bent` 0.1 to 1 and `bent_cover` 0 to 20 diameters".into());
    }
    if let Some(l) = lap {
        let rows = &l.share;
        if rows.is_empty() || rows.len() > 20 || rows.iter().any(|[s, f]| !within(*s, 0.0, 100.0) || !within(*f, 0.1, 5.0)) {
            return Err("concrete: `lap` `share` is 1 to 20 rows of a share, 0 to 100 %, and a factor, 0.1 to 5".into());
        }
        if rows.windows(2).any(|w| w[1][0] < w[0][0]) || !within(l.over, 0.1, 5.0) || !least_ok(&l.least) {
            return Err("concrete: `lap` `share` goes up, `over` is 0.1 to 5, and its least length as `anchorage`'s".into());
        }
        if l.same_section.as_ref().is_some_and(|s| !within(s.of_l0, 0.0, 10.0)) || l.bar_max.is_some_and(|v| !within(v, 1.0, 100.0)) {
            return Err("concrete: `lap` `same_section` is 0 to 10 l0, and `bar_max` 1 to 100 mm".into());
        }
    }
    if let Some(s) = spacing
        && (!clear_ok(&s.horizontal) || s.vertical.as_ref().is_some_and(|v| !clear_ok(v)))
    {
        return Err("concrete: `spacing` is 0 to 500 mm, 0 to 10 diameters, 0 to 10 times the aggregate and 0 to 100 mm more".into());
    }
    Ok(())
}

/// The concrete's characteristic tensile strength (5 % fractile), MPa, from its mean (EN 1992-1-1 Table 3.1; NBR 6118 8.2.5
/// has the same): the material's physics.
fn fctk(fck: f64) -> f64 {
    0.7 * super::norm::fctm(fck)
}

/// A row of parallel bars: where each stands across the row, and its diameter.
pub(super) type Row = Vec<(f64, f64)>;

/// The least clear distance between neighbours of `row` (bars within `TOL` of each other taken as one), and the thicker of
/// the two.
fn tightest(mut row: Row) -> Option<(f64, f64)> {
    row.sort_by(|a, b| a.0.total_cmp(&b.0));
    row.dedup_by(|a, b| (a.0 - b.0).abs() < TOL);
    row.windows(2).map(|w| (w[1].0 - w[0].0 - (w[0].1 + w[1].1) / 2.0, w[0].1.max(w[1].1))).min_by(|a, b| a.0.total_cmp(&b.0))
}

/// The least clear distance between any two of `spots` (where each stands in the section, and its diameter).
fn tightest_2d(spots: &[((f64, f64), f64)]) -> Option<(f64, f64)> {
    let mut best: Option<(f64, f64)> = None;
    for (i, ((x0, y0), d0)) in spots.iter().enumerate() {
        for ((x1, y1), d1) in &spots[i + 1..] {
            let centres = (x1 - x0).hypot(y1 - y0);
            if centres < TOL {
                continue;
            }
            let clear = centres - (d0 + d1) / 2.0;
            if best.is_none_or(|b| clear < b.0) {
                best = Some((clear, d0.max(*d1)));
            }
        }
    }
    best
}

/// Which end of a member a bar runs past.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum End {
    Start,
    Finish,
}

/// A bar's run past one end of its member: how far, whether it ends in a bend or a hook, and its height from the member's
/// bottom (none for a standing bar).
struct Past {
    end: End,
    reach: f64,
    bent: bool,
    height: Option<f64>,
}

/// How far each of `bars` runs past its member's ends, along the frame's `a` from 0 to `len`; `height` gives a lying bar's
/// height over the bottom from a point.
fn past(f: &Frame, len: f64, bar: &Bar, height: &dyn Fn(&[f64; 3]) -> Option<f64>) -> Vec<Past> {
    let at = |p: &[f64; 3]| along(f, f.a, *p);
    let mut out = Vec::new();
    let (Some(first), Some(last)) = (bar.path.first(), bar.path.last()) else { return out };
    let lo = bar.path.iter().map(at).fold(f64::INFINITY, f64::min);
    let hi = bar.path.iter().map(at).fold(f64::NEG_INFINITY, f64::max);
    // An end bends where its last leg doesn't run along the member.
    let turns = |p: &[f64; 3], q: Option<&[f64; 3]>| q.is_some_and(|q| (at(p) - at(q)).abs() < TOL);
    if lo < -TOL {
        let bent = turns(first, bar.path.get(1));
        let end = if bent { bar.path.get(1).unwrap_or(first) } else { first };
        out.push(Past { end: End::Start, reach: -lo, bent, height: height(end) });
    }
    if hi > len + TOL {
        let n = bar.path.len();
        let bent = n >= 2 && turns(last, bar.path.get(n - 2));
        let end = if bent { &bar.path[n - 2] } else { last };
        out.push(Past { end: End::Finish, reach: hi - len, bent, height: height(end) });
    }
    out
}

impl Norm {
    /// The nominal cover a code computes, for a member of `kind` whose outer bars (the stirrups, or the bars where there are
    /// none) are `outer` mm and whose main bars inside them are `main` mm.
    pub(super) fn cover_computed(&self, kind: &str, ground: bool, cv: &Cover, bars: &[Bar], notes: &mut Said) {
        let r = &self.rules;
        let Some(c) = r.cover.as_ref() else { return };
        let stirrup = bars.iter().filter(|b| b.layer == "stirrup").map(|b| b.diameter).fold(0.0, f64::max);
        let main = bars.iter().filter(|b| !matches!(b.layer, "stirrup" | "tie")).map(|b| b.diameter).fold(0.0, f64::max);
        let named = self.class.and_then(|i| r.classes.get(i)).and_then(|k| Some((k, c.c_min_dur.get(k)?)));
        let mut s = c.structural_class;
        if let Some((k, _)) = named
            && self.fck.zip(c.class_down_fck.get(k)).is_some_and(|(f, from)| f >= from - EPS)
        {
            s = s.saturating_sub(1);
        }
        if kind == "floor" {
            s = s.saturating_sub(c.class_down_slab);
        }
        let s = s.max(1);
        let dur = named.and_then(|(_, row)| row.get(s - 1)).map(|d| d + c.dc_dur_gamma - c.dc_dur_st - c.dc_dur_add);
        let coarse = match (&c.large_aggregate, self.aggregate) {
            (Some(l), Some(g)) if g > l.over + EPS => l.add,
            _ => 0.0,
        };
        let dev = if kind == "floor" { c.dc_dev_slab.unwrap_or(c.dc_dev) } else { c.dc_dev };
        let need = |d: f64| (c.c_min_b * d + coarse).max(dur.unwrap_or(0.0)).max(c.c_min) + dev;
        let (outer, inside) = if stirrup > 0.0 { (stirrup, Some(main).filter(|m| *m > 0.0)) } else { (main, None) };
        let by_class = dur.map(|_| need(outer).max(inside.map_or(0.0, |m| need(m) - stirrup)));
        let on_ground = if ground { r.ground_least } else { None };
        let least = by_class.unwrap_or(0.0).max(on_ground.unwrap_or(0.0));
        if least <= 0.0 {
            return;
        }
        for (face, have) in [("top", cv.top), ("bottom", cv.bottom), ("sides", cv.sides)] {
            if have >= least - EPS {
                continue;
            }
            notes.push(match (by_class, named) {
                (Some(t), Some((k, _))) if t >= least => format!(
                    "{}: the {kind}'s {face} cover of {have} mm is under the {least} mm c_nom for class {k} (structural class S{s}, bars of {outer} mm{}, Δc_dev {} mm)",
                    self.cite("cover"),
                    inside.map(|m| format!(" round {m} mm ones")).unwrap_or_default(),
                    dev
                ),
                _ => format!(
                    "{}: the {kind}'s {face} cover of {have} mm is under the {least} mm least for concrete cast on the ground",
                    self.cite(if r.items.contains_key("cover_ground") { "cover_ground" } else { "cover" })
                ),
            });
        }
    }

    /// The clear distance between neighbours in each of `rows` (a row's name, the bars across it), and of `spots` (bars
    /// anywhere in a section, a column's).
    pub(super) fn spacing(&self, rows: Vec<(&str, Row)>, spots: Vec<((f64, f64), f64)>, notes: &mut Said) {
        let mut tight: Vec<(String, (f64, f64))> =
            rows.into_iter().filter_map(|(n, r)| Some((format!("the {n} bars"), tightest(r)?))).collect();
        if let Some(t) = tightest_2d(&spots) {
            tight.push(("bars".into(), t));
        }
        if tight.is_empty() {
            return;
        }
        let Some(s) = self.rules.spacing.as_ref() else {
            notes.skip("spacing (no `spacing` rules)".into());
            return;
        };
        let h = &s.horizontal;
        let cite = self.cite("spacing");
        for (name, (clear, d)) in tight {
            let need = (h.mm).max(h.bars * d).max(self.aggregate.map_or(0.0, |g| h.aggregate * g + h.plus));
            if clear < need - EPS {
                let said = match self.aggregate {
                    Some(g) => format!("max({} mm, {} φ, {} dg + {} mm) for dg = {g} mm", h.mm, h.bars, h.aggregate, h.plus),
                    None => format!("max({} mm, {} φ)", h.mm, h.bars),
                };
                notes.push(format!("{cite}: {name} have {clear:.1} mm clear between them, under the {need:.1} mm least, {said}"));
            }
        }
        if self.aggregate.is_none() && h.aggregate > 0.0 {
            notes.skip("spacing's dg term (no aggregate)".into());
        }
    }

    /// lb,rqd, mm, of a bar `d` mm thick of steel `grade`, in good bond or not, and what it was found from.
    pub(super) fn lb_rqd(&self, d: f64, grade: &str, good: bool) -> Result<f64, String> {
        let b = self.rules.bond.as_ref().ok_or("bond")?;
        let (fck, fyk) = self.fck.zip(self.fyk).ok_or("fck")?;
        let eta1 = *b.surface.get(b.surface_of(grade)).ok_or("surface")?;
        let l = &b.large;
        let eta2 = if d > l.over + EPS || (l.inclusive && d >= l.over - EPS) { (l.of - d) / l.per } else { 1.0 };
        let fctd = b.alpha_ct * fctk(b.fck_max.map_or(fck, |m| fck.min(m))) / b.gamma_c;
        let fbd = eta1 * if good { 1.0 } else { b.poor } * eta2 * fctd;
        if fbd <= EPS {
            return Err("surface".into());
        }
        Ok((d / 4.0 * fyk / b.gamma_s / fbd).max(b.lb_bars_min.map_or(0.0, |k| k * d)))
    }

    /// Whether a lying bar `height` mm over the bottom of a member `depth` mm deep is in good bond.
    pub(super) fn good(&self, height: Option<f64>, depth: f64) -> bool {
        let (Some(b), Some(hgt)) = (self.rules.bond.as_ref(), height) else { return true };
        if depth <= b.good_depth + EPS {
            true
        } else if depth > b.deep + EPS {
            depth - hgt >= b.good_top - EPS
        } else {
            hgt <= b.good_bottom + EPS
        }
    }

    /// Says once why the anchorage or the lap of the bars wasn't checked, if one can't be.
    pub(super) fn unchecked(&self, what: &str, needs: &[&str], notes: &mut Said) -> bool {
        let r = &self.rules;
        let missing: Vec<&str> = needs
            .iter()
            .copied()
            .filter(|n| match *n {
                "bond" => r.bond.is_none(),
                "anchorage" => r.anchorage.is_none(),
                "lap" => r.lap.is_none(),
                _ => false,
            })
            .collect();
        if !missing.is_empty() {
            let list = missing.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(" and ");
            notes.skip(format!("{what} (no {list} rules)"));
            return true;
        }
        if self.strengths().is_none() {
            notes.skip(format!("{what} (no fck, fyk)"));
            return true;
        }
        false
    }

    /// The bars of `layers` that run past the ends of a member `len` long and `depth` deep (in frame `f`, `depth` 0 for a
    /// standing member) are anchored there, in tension; `side` is a bar's cover to the side, for cd. A column's over its top
    /// (`lap_top`) lap with the bars above instead.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn ends(
        &self,
        member: &str,
        (f, len, depth): (&Frame, f64, f64),
        bars: &[Bar],
        layers: &[&str],
        side: f64,
        lap_top: bool,
        notes: &mut Said,
    ) {
        let height = |p: &[f64; 3]| (depth > 0.0).then(|| along(f, f.c, *p) + depth / 2.0);
        // One note for the bars alike: their layer, diameter, end, bend and bond.
        let mut seen: BTreeMap<(String, u64, bool, bool, bool), ()> = BTreeMap::new();
        let mut cases = Vec::new();
        for b in on(bars, layers) {
            for p in past(f, len, b, &height) {
                let lap = lap_top && p.end == End::Finish;
                let good = self.good(p.height, depth);
                let key = (b.layer.to_string(), (b.diameter * 1000.0) as u64, p.end == End::Finish, p.bent, good);
                if seen.insert(key, ()).is_none() {
                    cases.push((b, p, lap, good));
                }
            }
        }
        let anchored = cases.iter().any(|c| !c.2);
        let lapped = cases.iter().any(|c| c.2);
        let can_anchor = anchored && !self.unchecked("anchorage", &["bond", "anchorage"], notes);
        let can_lap = lapped && !self.unchecked("lap", &["bond", "lap"], notes);
        // cd: half the least clear distance between the bars, or their cover to the side.
        let spots: Vec<((f64, f64), f64)> = on(bars, layers)
            .filter_map(|b| b.path.get(b.path.len() / 2).map(|p| ((along(f, f.b, *p), along(f, f.c, *p)), b.diameter)))
            .collect();
        let cd = tightest_2d(&spots).map_or(side, |(clear, _)| (clear / 2.0).min(side));
        let r = &self.rules;
        for (b, p, lap, good) in cases {
            let d = b.diameter;
            let Ok(lb) = self.lb_rqd(d, &b.grade, good) else {
                if (lap && can_lap) || (!lap && can_anchor) {
                    notes.skip(format!(
                        "{} of {d} mm bars of {} (no bond factor for their surface)",
                        if lap { "lap" } else { "anchorage" },
                        b.grade
                    ));
                }
                continue;
            };
            let at = match (p.end, member) {
                (End::Start, "column") => "base",
                (End::Finish, "column") => "top",
                (End::Start, _) => "start",
                (End::Finish, _) => "end",
            };
            let bond = if good { "good" } else { "poor" };
            let layer = if b.layer == "bars" { String::new() } else { format!("{} ", b.layer) };
            if lap && can_lap {
                let Some(l) = r.lap.as_ref() else { continue };
                let a6 = l.factor(100.0);
                let l0 = (a6 * lb).max(l.least.of(a6 * lb, d));
                let cite = self.cite("lap");
                if p.reach < l0 - EPS {
                    notes.push(format!(
                        "{cite}: the {layer}bars of {d} mm run {:.0} mm past the {member}'s {at}, under the l0 of {l0:.0} mm to lap with the bars above, all lapped there (α6 {a6}, {bond} bond, σsd = fyd, C{})",
                        p.reach,
                        self.fck.unwrap_or_default()
                    ));
                }
                if let Some(most) = l.bar_max.filter(|m| d > m + EPS) {
                    notes.push(format!(
                        "{}: bars of {d} mm are over the {most} mm the code laps without conditions",
                        self.cite(if r.items.contains_key("lap_bar_max") { "lap_bar_max" } else { "lap" })
                    ));
                }
            } else if !lap && can_anchor {
                let Some(a) = r.anchorage.as_ref() else { continue };
                let a1 = if p.bent && cd > a.bent_cover * d + EPS { a.bent } else { 1.0 };
                let lbd = (a1 * lb).max(a.tension_min.of(lb, d));
                if p.reach < lbd - EPS {
                    notes.push(format!(
                        "{}: the {layer}bars of {d} mm run {:.0} mm past the {member}'s {at}, under the lbd of {lbd:.0} mm in tension ({}α1 {a1}, α2 to α5 1, {bond} bond, σsd = fyd, C{})",
                        self.cite("anchorage"),
                        p.reach,
                        if p.bent { "bent, " } else { "" },
                        self.fck.unwrap_or_default()
                    ));
                }
            }
        }
    }
}
